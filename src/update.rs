//! Update check + self-update against the GitHub release feed.
//!
//! Network access goes through WinHTTP without restricting the route: a direct connection is tried
//! first and the system proxy (automatic proxy / WPAD) is the fallback, so the check works whether
//! or not a proxy is running. The feed URL can be
//! overridden with `MXUI_RS_UPDATE_URL` for testing against a local feed.
use crate::error::AppResult;

use crate::state::AppState;
use serde::Serialize;
use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

pub const FEED_URL: &str = "https://api.github.com/repos/CNKM/mxui-rs/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/CNKM/mxui-rs/releases/latest";

#[derive(Clone, Default, Serialize)]
pub struct UpdateState {
    /// idle | checking | available | uptodate | downloading | ready | error
    pub status: String,
    pub available: bool,
    pub current: String,
    pub latest: String,
    pub tag: String,
    pub url: String,
    pub notes: String,
    pub published_at: String,
    pub asset_name: String,
    pub asset_url: String,
    pub asset_size: u64,
    pub downloaded: u64,
    pub threads: u32,
    pub error: String,
    pub checked_at: i64,
}

fn ver(s: &str) -> (u64, u64, u64) {
    let t = s.trim().trim_start_matches(['v', 'V']);
    let mut it = t.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty());
    let a = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    let b = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    let c = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
    (a, b, c)
}

/// Start the automatic check shortly after launch (never blocks the UI or the server).
pub fn spawn_check(st: Arc<AppState>) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1500));
        check_now(&st);
    });
}

/// Ask GitHub for the latest release and update the shared state.
pub fn check_now(st: &Arc<AppState>) {
    {
        let mut u = crate::lock::lk(&st.update);
        if u.status == "downloading" || u.status == "ready" {
            return;
        }
        u.status = "checking".into();
        u.error.clear();
    }
    let cur = crate::config::VERSION.to_string();
    let feed = std::env::var("MXUI_RS_UPDATE_URL")
        .ok()
        .filter(|s| s.starts_with("https://") || s.starts_with("http://"))
        .unwrap_or_else(|| FEED_URL.to_string());
    let headers = format!(
        "User-Agent: mxui-rs/{}\r\nAccept: application/vnd.github+json\r\n",
        cur
    );
    let mut body: Vec<u8> = Vec::new();
    let got = http_get(&feed, &headers, &mut |b| body.extend_from_slice(b));

    let mut u = crate::lock::lk(&st.update);
    u.current = cur.clone();
    u.checked_at = crate::db::now_secs();
    match got {
        Ok((200, _)) => {}
        Ok((code, _)) => {
            u.status = "error".into();
            u.error = crate::tr!("更新源返回 HTTP {}", code);
            crate::logging::log(format!("update check failed: {}", u.error));
            return;
        }
        Err(e) => {
            u.status = "error".into();
            u.error = e.to_string();
            crate::logging::log(format!("update check failed: {}", u.error));
            return;
        }
    }
    let j: serde_json::Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => {
            u.status = "error".into();
            u.error = crate::tr!("解析更新信息失败: {}", e);
            crate::logging::log(format!("update check failed: {}", u.error));
            return;
        }
    };
    let tag = j.get("tag_name").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let latest = tag.trim_start_matches(['v', 'V']).to_string();
    u.tag = tag;
    u.latest = latest.clone();
    u.url = j
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or(RELEASES_PAGE)
        .to_string();
    u.notes = j.get("body").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    u.published_at = j.get("published_at").and_then(|v| v.as_str()).unwrap_or("").to_string();
    u.asset_url.clear();
    u.asset_name.clear();
    u.asset_size = 0;
    if let Some(arr) = j.get("assets").and_then(|v| v.as_array()) {
        let pick = arr
            .iter()
            .find(|a| a.get("name").and_then(|n| n.as_str()) == Some("mxui-rs.exe"))
            .or_else(|| arr.first());
        if let Some(a) = pick {
            u.asset_url = a
                .get("browser_download_url")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            u.asset_name = a.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
            u.asset_size = a.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
        }
    }
    let newer = !latest.is_empty() && ver(&latest) > ver(&cur);
    u.available = newer;
    u.status = if newer { "available".into() } else { "uptodate".into() };
}

/// Kick off the download + swap + restart on a worker thread.
pub fn spawn_apply(st: Arc<AppState>) -> AppResult<()> {
    {
        let mut u = crate::lock::lk(&st.update);
        if !u.available {
            return Err(crate::i18n::t("当前没有可用更新").into());
        }
        if u.status == "downloading" || u.status == "ready" {
            return Err(crate::i18n::t("正在更新中").into());
        }
        // claim the state under the same lock as the check: a second apply request is refused
        // while the download is queued/running
        u.status = "downloading".into();
        u.downloaded = 0;
        u.error.clear();
    }
    std::thread::spawn(move || {
        if let Err(e) = do_apply(&st) {
            crate::logging::log(format!("update apply failed: {}", e));
            if let Ok(mut u) = st.update.lock() {
                u.status = "error".into();
                u.error = e.to_string();
            }
        }
    });
    Ok(())
}

fn do_apply(st: &Arc<AppState>) -> AppResult<()> {
    let (url, size) = {
        let u = crate::lock::lk(&st.update);
        (u.asset_url.clone(), u.asset_size)
    };
    if url.is_empty() {
        return Err(crate::i18n::t("发布页没有可下载的 mxui-rs.exe").into());
    }
    let exe = std::env::current_exe().map_err(|e| crate::tr!("找不到程序自身路径: {}", e))?;
    let dir = exe.parent().ok_or(crate::i18n::t("程序路径异常"))?.to_path_buf();
    let newp = dir.join("mxui-rs.new.exe");
    let _ = std::fs::remove_file(&newp);
    if let Err(e) = download_asset(st, &url, &newp, size) {
        let _ = std::fs::remove_file(&newp);
        return Err(e);
    }
    let got = std::fs::metadata(&newp).map(|m| m.len()).unwrap_or(0);
    if got < 100_000 || (size > 0 && got != size) {
        let _ = std::fs::remove_file(&newp);
        return Err((crate::tr!("下载不完整（{} / {} 字节）", got, size)).into());
    }
    let mut head = [0u8; 2];
    {
        use std::io::Read;
        if let Ok(mut hf) = std::fs::File::open(&newp) {
            let _ = hf.read_exact(&mut head);
        }
    }
    if &head != b"MZ" {
        let _ = std::fs::remove_file(&newp);
        return Err(crate::i18n::t("下载的文件不是可执行程序").into());
    }

    // swap: renaming the running exe is allowed on Windows, then the new file takes its place
    let old = dir.join("mxui-rs.old.exe");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(|e| {
        let _ = std::fs::remove_file(&newp);
        crate::tr!("替换失败（请把程序放到可写目录后再试）: {}", e)
    })?;
    if let Err(e) = std::fs::rename(&newp, &exe) {
        let _ = std::fs::rename(&old, &exe);
        let _ = std::fs::remove_file(&newp);
        return Err((crate::tr!("替换失败: {}", e)).into());
    }
    {
        let mut u = crate::lock::lk(&st.update);
        u.downloaded = got;
        u.status = "ready".into();
    }

    // restart: the new process waits for this one to let go of the port
    let port = crate::lock::rd(&st.cfg).port;
    let _ = crate::run::kill_running(&st.run);
    let mut args: Vec<String> = Vec::new();
    let mut skip = false;
    for a in std::env::args().skip(1) {
        if skip {
            skip = false;
            continue;
        }
        if a == "--wait-port" {
            skip = true;
            continue;
        }
        args.push(a);
    }
    let mut cmd = std::process::Command::new(&exe);
    cmd.args(&args).arg("--wait-port").arg(port.to_string());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0000_0008); // DETACHED_PROCESS
    }
    if let Err(e) = cmd.spawn() {
        return Err((crate::tr!("新版本已就位，但自动重启失败，请手动重新打开: {}", e)).into());
    }
    std::thread::sleep(Duration::from_millis(400));
    std::process::exit(0);
}

/// Download the new exe. Range requests in several parallel connections when the server supports
/// them (GitHub release assets do), otherwise a single stream.
fn download_asset(
    st: &Arc<AppState>,
    url: &str,
    newp: &std::path::Path,
    size: u64,
) -> AppResult<u64> {
    use std::io::{Seek, SeekFrom};
    use std::sync::atomic::{AtomicU64, Ordering};

    let base_headers = format!(
        "User-Agent: mxui-rs/{}\r\nAccept: application/octet-stream\r\n",
        crate::config::VERSION
    );

    // parallel range download
    if size >= 2 * 1024 * 1024 {
        let mut probe = 0u64;
        let ph = format!("{}Range: bytes=0-0\r\n", base_headers);
        let ok_range = matches!(http_get(url, &ph, &mut |b| probe += b.len() as u64), Ok((206, _))) && probe == 1;
        if ok_range {
            let parts = (size / (1024 * 1024)).clamp(3, 8);
            let chunk = size / parts;
            let created = std::fs::File::create(newp)
                .and_then(|f| f.set_len(size))
                .is_ok();
            if created {
                {
                    let mut u = crate::lock::lk(&st.update);
                    u.threads = parts as u32;
                    u.downloaded = 0;
                }
                let done = Arc::new(AtomicU64::new(0));
                let mut hs = Vec::new();
                for i in 0..parts {
                    let start = i * chunk;
                    let end = if i + 1 == parts { size - 1 } else { (i + 1) * chunk - 1 };
                    let url = url.to_string();
                    let path = newp.to_path_buf();
                    let headers = format!("{}Range: bytes={}-{}\r\n", base_headers, start, end);
                    let done = done.clone();
                    hs.push(std::thread::spawn(move || -> AppResult<u64> {
                        let mut f = std::fs::OpenOptions::new()
                            .write(true)
                            .open(&path)
                            .map_err(|e| e.to_string())?;
                        f.seek(SeekFrom::Start(start)).map_err(|e| e.to_string())?;
                        let mut werr: Option<String> = None;
                        let mut got = 0u64;
                        let res = http_get(&url, &headers, &mut |b| {
                            if werr.is_some() {
                                return;
                            }
                            match f.write_all(b) {
                                Ok(()) => {
                                    got += b.len() as u64;
                                    done.fetch_add(b.len() as u64, Ordering::Relaxed);
                                }
                                Err(e) => werr = Some(e.to_string()),
                            }
                        });
                        if let Some(e) = werr {
                            return Err(e.into());
                        }
                        res?;
                        let want = end - start + 1;
                        if got != want {
                            return Err((crate::tr!("分片不完整 {}/{}", got, want)).into());
                        }
                        Ok(got)
                    }));
                }
                loop {
                    let n = done.load(Ordering::Relaxed);
                    if let Ok(mut u) = st.update.lock() {
                        u.downloaded = n.min(size);
                    }
                    if hs.iter().all(|h| h.is_finished()) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(80));
                }
                let mut total = 0u64;
                let mut err: Option<String> = None;
                for h in hs {
                    match h.join() {
                        Ok(Ok(n)) => total += n,
                        Ok(Err(e)) => err = Some(e.to_string()),
                        Err(_) => err = Some(crate::i18n::t("下载线程异常").into()),
                    }
                }
                if err.is_none() && total == size {
                    if let Ok(mut u) = st.update.lock() {
                        u.downloaded = total;
                    }
                    return Ok(total);
                }
                let _ = std::fs::remove_file(newp);
            }
        }
    }

    // single stream fallback
    {
        let mut u = crate::lock::lk(&st.update);
        u.threads = 1;
        u.downloaded = 0;
    }
    let mut f = std::fs::File::create(newp).map_err(|e| crate::tr!("无法写入 {}: {}", newp.display(), e))?;
    let mut total = 0u64;
    let mut last = std::time::Instant::now();
    let mut werr: Option<String> = None;
    let res = http_get(url, &base_headers, &mut |b| {
        if werr.is_some() {
            return;
        }
        match f.write_all(b) {
            Ok(()) => {
                total += b.len() as u64;
                if last.elapsed() > Duration::from_millis(120) {
                    last = std::time::Instant::now();
                    if let Ok(mut u) = st.update.lock() {
                        u.downloaded = total;
                    }
                }
            }
            Err(e) => werr = Some(e.to_string()),
        }
    });
    drop(f);
    if let Some(e) = werr {
        return Err(e.into());
    }
    match res {
        Ok((200, _)) => Ok(total),
        Ok((code, _)) => Err((crate::tr!("下载失败：HTTP {}", code)).into()),
        Err(e) => Err(e),
    }
}

/* ---------------- HTTP (WinHTTP) ---------------- */

/// Fetch `url` without pinning the route: direct first, then through the system proxy when the
/// direct attempt fails before any byte arrived (so `sink` never sees a half response).
#[cfg(windows)]
fn http_get(url: &str, headers: &str, sink: &mut dyn FnMut(&[u8])) -> AppResult<(u32, u64)> {
    use windows::Win32::Networking::WinHttp::*;
    let mut wrote = false;
    let res = {
        let mut wrapped = |b: &[u8]| {
            wrote = true;
            sink(b);
        };
        http_get_via(WINHTTP_ACCESS_TYPE_NO_PROXY, 5000, url, headers, &mut wrapped)
    };
    match res {
        Ok(v) => Ok(v),
        Err(direct) if wrote => Err(direct),
        Err(direct) => match http_get_via(WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, 8000, url, headers, sink) {
            Ok(v) => Ok(v),
            Err(proxy) => Err((crate::tr!("{}（系统代理：{}）", direct, proxy)).into()),
        },
    }
}

#[cfg(windows)]
fn http_get_via(
    access: windows::Win32::Networking::WinHttp::WINHTTP_ACCESS_TYPE,
    connect_ms: i32,
    url: &str,
    headers: &str,
    sink: &mut dyn FnMut(&[u8]),
) -> AppResult<(u32, u64)> {
    use windows::core::PCWSTR;
    use windows::Win32::Networking::WinHttp::*;

    struct Handle(*mut core::ffi::c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = WinHttpCloseHandle(self.0);
                }
            }
        }
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe {
        let agent = wide("mxui-rs");
        let session = Handle(WinHttpOpen(
            PCWSTR(agent.as_ptr()),
            access,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ));
        if session.0.is_null() {
            return Err(crate::i18n::t("初始化网络组件失败").into());
        }
        let _ = WinHttpSetTimeouts(session.0, connect_ms, connect_ms, 15000, 30000);

        let (secure, rest) = if let Some(r) = url.strip_prefix("https://") {
            (true, r)
        } else if let Some(r) = url.strip_prefix("http://") {
            (false, r)
        } else {
            return Err(crate::i18n::t("仅支持 http/https 地址").into());
        };
        let (hostport, path) = match rest.find('/') {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, "/"),
        };
        let def_port = if secure { 443 } else { 80 };
        let (host, port) = match hostport.rfind(':') {
            Some(i) => (&hostport[..i], hostport[i + 1..].parse::<u16>().unwrap_or(def_port)),
            None => (hostport, def_port),
        };
        let hostw = wide(host);
        let pathw = wide(path);
        let connect = Handle(WinHttpConnect(session.0, PCWSTR(hostw.as_ptr()), port, 0));
        if connect.0.is_null() {
            return Err((crate::tr!("无法连接 {}", host)).into());
        }
        let verbw = wide("GET");
        let req = Handle(WinHttpOpenRequest(
            connect.0,
            PCWSTR(verbw.as_ptr()),
            PCWSTR(pathw.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) },
        ));
        if req.0.is_null() {
            return Err(crate::i18n::t("创建请求失败").into());
        }
        // follow redirects (github.com -> objects.githubusercontent.com)
        let pol = WINHTTP_OPTION_REDIRECT_POLICY_ALWAYS.to_le_bytes();
        let _ = WinHttpSetOption(
            Some(req.0 as *const core::ffi::c_void),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(&pol),
        );
        let hw = wide(headers);
        WinHttpSendRequest(req.0, Some(&hw[..hw.len().saturating_sub(1)]), None, 0, 0, 0)
            .map_err(|e| crate::tr!("请求发送失败: {}", e))?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut()).map_err(|e| crate::tr!("等待响应失败: {}", e))?;

        let mut status: u32 = 0;
        let mut slen: u32 = 4;
        let _ = WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut core::ffi::c_void),
            &mut slen,
            std::ptr::null_mut(),
        );
        let mut clen: u32 = 0;
        let mut cl: u32 = 4;
        let _ = WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut clen as *mut u32 as *mut core::ffi::c_void),
            &mut cl,
            std::ptr::null_mut(),
        );

        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut avail: u32 = 0;
            WinHttpQueryDataAvailable(req.0, &mut avail).map_err(|e| crate::tr!("读取响应失败: {}", e))?;
            if avail == 0 {
                break;
            }
            let want = avail.min(buf.len() as u32);
            let mut got: u32 = 0;
            WinHttpReadData(req.0, buf.as_mut_ptr() as *mut core::ffi::c_void, want, &mut got)
                .map_err(|e| crate::tr!("读取响应失败: {}", e))?;
            if got == 0 {
                break;
            }
            sink(&buf[..got as usize]);
        }
        Ok((status, clen as u64))
    }
}

#[cfg(not(windows))]
fn http_get(_url: &str, _headers: &str, _sink: &mut dyn FnMut(&[u8])) -> AppResult<(u32, u64)> {
    Err(crate::i18n::t("自动更新仅支持 Windows").into())
}
