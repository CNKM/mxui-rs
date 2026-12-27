//! Find the user's default browser the way the OS does (never a hardcoded path) and open the
//! app URL either in a standalone app window (Chromium family: `--app=URL`, no address bar,
//! uses the browser's own profile so the app itself writes no browser files) or in a normal tab.
//!
//! * Windows: `HKCU\...\UrlAssociations\http\UserChoice` -> `ProgId` -> `HKCR\<ProgId>\shell\open\command`,
//!   with the standard `App Paths` entries for Chromium browsers as a fallback.
//! * Linux/BSD: `xdg-settings get default-web-browser` -> `<name>.desktop` -> its `Exec=` line,
//!   with `$BROWSER` and a `PATH` scan as fallbacks.
//!
//! `MXUI_BROWSER=<exe path>` overrides the detected browser (useful for testing).

use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone)]
pub struct Browser {
    pub exe: PathBuf,
    pub chromium: bool,
}

fn looks_chromium(exe: &Path) -> bool {
    let name = exe
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    ["msedge", "chrome", "chromium", "brave", "vivaldi", "opera", "yandex", "thorium"]
        .iter()
        .any(|k| name.contains(k))
}

/// Default browser: `MXUI_BROWSER` override, otherwise ask the OS.
pub fn default_browser() -> Option<Browser> {
    if let Some(p) = std::env::var_os("MXUI_BROWSER") {
        let exe = PathBuf::from(p);
        if !exe.as_os_str().is_empty() {
            return Some(Browser { chromium: looks_chromium(&exe), exe });
        }
    }
    platform::detect()
}

/// Open `url` in a standalone app window when the default browser is Chromium-based,
/// otherwise fall back to a normal tab. Returns the browser that was picked.
pub fn open_app_window(url: &str) -> Option<Browser> {
    let b = default_browser()?;
    if b.chromium {
        let mut cmd = Command::new(&b.exe);
        cmd.arg(format!("--app={}", url));
        if let Some((w, h, x, y)) = platform::centered_geometry(1500, 940) {
            cmd.arg(format!("--window-size={},{}", w, h));
            cmd.arg(format!("--window-position={},{}", x, y));
        }
        let _ = cmd.spawn();
    } else {
        open_url(url);
    }
    Some(b)
}

/// Every top-level Chromium browser window (class `Chrome_WidgetWin_1`), visible or hidden.
#[cfg(windows)]
pub fn chromium_windows() -> Vec<isize> {
    platform::chromium_windows()
}

#[cfg(not(windows))]
pub fn chromium_windows() -> Vec<isize> {
    Vec::new()
}

/// Best effort: Chromium ignores `--window-position` when an instance is already running, so
/// once the *new* app window exists (still hidden) place it: at `saved` geometry if given and
/// still on screen, otherwise centred at 1500x940 DIP. Returns the window handle so the caller
/// can wait for it to be closed.
#[cfg(windows)]
pub fn center_app_window(
    title_hint: &str,
    alt_hint: &str,
    exclude: &[isize],
    saved: Option<(i32, i32, i32, i32)>,
) -> Option<isize> {
    platform::center_window_by_title(title_hint, alt_hint, exclude, saved)
}

#[cfg(not(windows))]
pub fn center_app_window(
    _title_hint: &str,
    _alt_hint: &str,
    _exclude: &[isize],
    _saved: Option<(i32, i32, i32, i32)>,
) -> Option<isize> {
    None
}

/// Outer rectangle of a window in screen pixels: (x, y, w, h).
#[cfg(windows)]
pub fn window_rect(hwnd: isize) -> Option<(i32, i32, i32, i32)> {
    platform::window_rect(hwnd)
}

#[cfg(not(windows))]
pub fn window_rect(_hwnd: isize) -> Option<(i32, i32, i32, i32)> {
    None
}

/// Whether a window handle returned by `center_app_window` still exists.
#[cfg(windows)]
pub fn is_window_alive(hwnd: isize) -> bool {
    platform::is_window_alive(hwnd)
}

#[cfg(not(windows))]
pub fn is_window_alive(_hwnd: isize) -> bool {
    false
}

/// Bring the top-level window of process `pid` to the foreground (used for the MAME game window
/// so it shows in front of the browser app window). Polls briefly for the window to appear.
#[cfg(windows)]
pub fn focus_process_window(pid: u32) {
    platform::focus_process_window(pid);
}

#[cfg(not(windows))]
pub fn focus_process_window(_pid: u32) {}

/// Plain "open a normal tab" fallback — needs no browser path at all.
pub fn open_url(url: &str) {
    #[cfg(windows)]
    {
        let _ = Command::new("cmd")
            .args(["/c", "start", "", url])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("xdg-open").arg(url).spawn();
    }
}

#[cfg(windows)]
mod platform {
    use super::{looks_chromium, Browser};
    use std::path::PathBuf;
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegGetValueW, HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Read a REG_SZ value; `value = None` reads the key's default value.
    fn reg_sz(root: HKEY, subkey: &str, value: Option<&str>) -> Option<String> {
        let sub = wide(subkey);
        let val = value.map(wide);
        let val_ptr = match &val {
            Some(v) => PCWSTR(v.as_ptr()),
            None => PCWSTR::null(),
        };
        let sub_ptr = PCWSTR(sub.as_ptr());
        let mut len: u32 = 0;
        let rc = unsafe { RegGetValueW(root, sub_ptr, val_ptr, RRF_RT_REG_SZ, None, None, Some(&mut len)) };
        if rc.0 != 0 || len == 0 {
            return None;
        }
        let mut buf = vec![0u16; len as usize / 2 + 1];
        let rc = unsafe {
            RegGetValueW(
                root,
                sub_ptr,
                val_ptr,
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
                Some(&mut len),
            )
        };
        if rc.0 != 0 {
            return None;
        }
        let s = String::from_utf16_lossy(&buf);
        let s = s.trim_end_matches('\0').trim().to_string();
        if s.is_empty() { None } else { Some(s) }
    }

    /// `"C:\...\msedge.exe" --single-argument %1` -> `C:\...\msedge.exe`
    fn exe_from_command(cmd: &str) -> Option<PathBuf> {
        let c = cmd.trim();
        if let Some(rest) = c.strip_prefix('"') {
            let end = rest.find('"')?;
            return Some(PathBuf::from(&rest[..end]));
        }
        let lower = c.to_ascii_lowercase();
        if let Some(i) = lower.find(".exe") {
            return Some(PathBuf::from(&c[..i + 4]));
        }
        c.split_whitespace().next().map(PathBuf::from)
    }

    pub fn detect() -> Option<Browser> {
        // 1) the user's chosen default browser for http
        if let Some(prog) = reg_sz(
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\http\UserChoice",
            Some("ProgId"),
        ) {
            let key = format!(r"{}\shell\open\command", prog);
            if let Some(cmd) = reg_sz(HKEY_CLASSES_ROOT, &key, None) {
                if let Some(exe) = exe_from_command(&cmd) {
                    if exe.is_file() {
                        return Some(Browser { chromium: looks_chromium(&exe), exe });
                    }
                }
            }
        }
        // 2) well-known Chromium browsers registered under App Paths
        for name in ["msedge.exe", "chrome.exe", "brave.exe", "vivaldi.exe"] {
            for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
                let key = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{}", name);
                if let Some(p) = reg_sz(root, &key, None) {
                    let exe = PathBuf::from(p.trim().trim_matches('"'));
                    if exe.is_file() {
                        return Some(Browser { chromium: looks_chromium(&exe), exe });
                    }
                }
            }
        }
        None
    }

    #[repr(C)]
    struct Rect {
        l: i32,
        t: i32,
        r: i32,
        b: i32,
    }

    #[link(name = "user32")]
    extern "system" {
        fn SystemParametersInfoW(action: u32, param: u32, pv: *mut core::ffi::c_void, winini: u32) -> i32;
        fn GetDpiForSystem() -> u32;
    }

    /// Physical work area of the primary monitor (taskbar excluded).
    fn work_area_phys() -> Option<(i32, i32, i32, i32)> {
        const SPI_GETWORKAREA: u32 = 0x0030;
        let mut r = Rect { l: 0, t: 0, r: 0, b: 0 };
        let ok = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut r as *mut _ as *mut core::ffi::c_void, 0) };
        if ok == 0 || r.r <= r.l || r.b <= r.t {
            return None;
        }
        Some((r.l, r.t, r.r - r.l, r.b - r.t))
    }

    /// Centre a `w` x `h` DIP window inside the primary monitor's work area (taskbar excluded).
    /// Chromium's `--window-size` / `--window-position` take device-independent pixels.
    pub fn centered_geometry(w: i32, h: i32) -> Option<(i32, i32, i32, i32)> {
        let (al, at, aw, ah) = work_area_phys()?;
        let dpi = unsafe { GetDpiForSystem() };
        let scale = if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 };
        let sw = (aw as f64 / scale).round() as i32;
        let sh = (ah as f64 / scale).round() as i32;
        let w = w.min(sw - 40).max(400);
        let h = h.min(sh - 40).max(300);
        let x = (al as f64 / scale).round() as i32 + (sw - w) / 2;
        let y = (at as f64 / scale).round() as i32 + (sh - h) / 2;
        Some((w, h, x, y))
    }

    /// Poll for a *new* Chromium window (class `Chrome_WidgetWin_1`, HWND not in `exclude`)
    /// and centre it on the primary monitor's work area at 1500x940 DIP. Used for browser app
    /// windows (`--app`), because Chromium ignores `--window-position` when a browser instance
    /// is already running.
    /// All top-level Chromium browser windows (class `Chrome_WidgetWin_1`), visible or hidden.
    /// Snapshot before launching the browser so only the *new* app window is moved.
    pub fn chromium_windows() -> Vec<isize> {
        use windows::core::BOOL;
        use windows::Win32::Foundation::{HWND, LPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetClassNameW};
        struct Ctx {
            out: Vec<isize>,
        }
        unsafe extern "system" fn proc(hwnd: HWND, lp: LPARAM) -> BOOL {
            let ctx = &mut *(lp.0 as *mut Ctx);
            let mut buf = [0u16; 64];
            let n = GetClassNameW(hwnd, &mut buf);
            if n > 0 && String::from_utf16_lossy(&buf[..n as usize]) == "Chrome_WidgetWin_1" {
                ctx.out.push(hwnd.0 as isize);
            }
            BOOL(1)
        }
        let mut ctx = Ctx { out: Vec::new() };
        unsafe {
            let _ = EnumWindows(Some(proc), LPARAM(&mut ctx as *mut Ctx as isize));
        }
        ctx.out
    }

    /// A saved window rect is reused only when it is big enough and still reachable on screen
    /// (at least a title-bar strip must overlap the primary work area); oversized rects are
    /// clamped to the work area.
    fn visible_saved(r: (i32, i32, i32, i32), work: (i32, i32, i32, i32)) -> Option<(i32, i32, i32, i32)> {
        let (mut x, mut y, mut w, mut h) = r;
        if w < 400 || h < 300 {
            return None;
        }
        let (al, at, aw, ah) = work;
        w = w.min(aw);
        h = h.min(ah);
        let ix = (x + w).min(al + aw) - x.max(al);
        let iy = (y + h).min(at + ah) - y.max(at);
        if ix < 200 || iy < 60 {
            return None;
        }
        x = x.clamp(al, al + aw - w);
        y = y.clamp(at, at + ah - h);
        Some((x, y, w, h))
    }

    /// Outer rectangle of a window in screen pixels: (x, y, w, h).
    pub fn window_rect(hwnd: isize) -> Option<(i32, i32, i32, i32)> {
        use windows::Win32::Foundation::{HWND, RECT};
        use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
        let mut r = RECT::default();
        unsafe { GetWindowRect(HWND(hwnd as *mut core::ffi::c_void), &mut r).ok()? };
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        if w <= 0 || h <= 0 {
            return None;
        }
        Some((r.left, r.top, w, h))
    }

    pub fn center_window_by_title(
        hint: &str,
        alt_hint: &str,
        exclude: &[isize],
        saved: Option<(i32, i32, i32, i32)>,
    ) -> Option<isize> {
        use windows::core::BOOL;
        use windows::Win32::Foundation::{HWND, LPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetClassNameW, GetWindowTextW, SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER,
        };

        struct Ctx<'a> {
            hint: &'a str,
            alt_hint: &'a str,
            exclude: &'a [isize],
            found: isize,
        }
        unsafe extern "system" fn proc(hwnd: HWND, lp: LPARAM) -> BOOL {
            let ctx = &mut *(lp.0 as *mut Ctx);
            let raw = hwnd.0 as isize;
            if ctx.exclude.contains(&raw) {
                return BOOL(1);
            }
            // Chromium creates the app window hidden at its default bounds (top-left, its own size)
            // and only shows it ~50 ms later — long before any title or page is set. Match the new
            // window by class so it can be positioned while it is still invisible: it then appears
            // directly at its final centred geometry with no flash/jump at all.
            let mut cb = [0u16; 64];
            let cn = GetClassNameW(hwnd, &mut cb);
            let is_chromium = cn > 0 && String::from_utf16_lossy(&cb[..cn as usize]) == "Chrome_WidgetWin_1";
            let mut buf = [0u16; 256];
            let n = GetWindowTextW(hwnd, &mut buf);
            let title_hit = n > 0 && {
                let t = String::from_utf16_lossy(&buf[..n as usize]);
                t.contains(ctx.hint) || (!ctx.alt_hint.is_empty() && t.contains(ctx.alt_hint))
            };
            if is_chromium || title_hit {
                ctx.found = raw;
                return BOOL(0);
            }
            BOOL(1)
        }

        for _ in 0..400 {
            let mut ctx = Ctx { hint, alt_hint, exclude, found: 0 };
            unsafe {
                let _ = EnumWindows(Some(proc), LPARAM(&mut ctx as *mut Ctx as isize));
            }
            if ctx.found != 0 {
                let hwnd = HWND(ctx.found as *mut core::ffi::c_void);
                if let Some((al, at, aw, ah)) = work_area_phys() {
                    let (x, y, cw, ch) = match saved.and_then(|r| visible_saved(r, (al, at, aw, ah))) {
                        Some(r) => r,
                        None => {
                            // no usable saved geometry: 1500 x 940 DIP, centred in the work area
                            let dpi = unsafe { GetDpiForSystem() };
                            let scale = if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 };
                            let cw = ((1500.0 * scale).round() as i32).min(aw);
                            let ch = ((940.0 * scale).round() as i32).min(ah);
                            (al + (aw - cw).max(0) / 2, at + (ah - ch).max(0) / 2, cw, ch)
                        }
                    };
                    unsafe {
                        let _ = SetWindowPos(hwnd, None, x, y, cw, ch, SWP_NOZORDER | SWP_NOACTIVATE);
                    }
                }
                return Some(ctx.found);
            }
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
        None
    }

    pub fn is_window_alive(hwnd: isize) -> bool {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::IsWindow;
        unsafe { IsWindow(Some(HWND(hwnd as *mut core::ffi::c_void))).as_bool() }
    }

    /// Poll for a visible top-level window owned by `pid`, then force it to the front: restore if
    /// minimised, briefly raise it to topmost and back (this puts it at the top of the normal
    /// z-order even when SetForegroundWindow is refused because the caller is a background
    /// process — the browser app window is the foreground one here), then activate it.
    pub fn focus_process_window(pid: u32) {
        use windows::core::BOOL;
        use windows::Win32::Foundation::{HWND, LPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{
            BringWindowToTop, EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
            SetForegroundWindow, SetWindowPos, ShowWindow, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE,
            SWP_SHOWWINDOW, SW_RESTORE,
        };

        struct Ctx {
            pid: u32,
            found: isize,
        }
        unsafe extern "system" fn proc(hwnd: HWND, lp: LPARAM) -> BOOL {
            let ctx = &mut *(lp.0 as *mut Ctx);
            let mut wpid = 0u32;
            let _ = GetWindowThreadProcessId(hwnd, Some(&mut wpid));
            if wpid == ctx.pid && IsWindowVisible(hwnd).as_bool() {
                let mut buf = [0u16; 256];
                let n = GetWindowTextW(hwnd, &mut buf);
                if n > 0 {
                    ctx.found = hwnd.0 as isize;
                    return BOOL(0);
                }
            }
            BOOL(1)
        }

        for _ in 0..40 {
            let mut ctx = Ctx { pid, found: 0 };
            unsafe {
                let _ = EnumWindows(Some(proc), LPARAM(&mut ctx as *mut Ctx as isize));
            }
            if ctx.found != 0 {
                let hwnd = HWND(ctx.found as *mut core::ffi::c_void);
                unsafe {
                    if IsIconic(hwnd).as_bool() {
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                    }
                    let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
                    let _ = SetWindowPos(hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
                    let _ = BringWindowToTop(hwnd);
                    let _ = SetForegroundWindow(hwnd);
                }
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::{looks_chromium, Browser};
    use std::path::PathBuf;
    use std::process::Command;

    /// Window managers place new windows themselves; no explicit geometry is passed.
    pub fn centered_geometry(_w: i32, _h: i32) -> Option<(i32, i32, i32, i32)> {
        None
    }

    /// Resolve a `.desktop` file name (`google-chrome.desktop`) to the program in its `Exec=` line.
    fn desktop_exec(name: &str) -> Option<PathBuf> {
        let file = if name.ends_with(".desktop") { name.to_string() } else { format!("{}.desktop", name) };
        let mut dirs: Vec<PathBuf> = Vec::new();
        if let Some(home) = std::env::var_os("HOME") {
            let h = PathBuf::from(home);
            dirs.push(h.join(".local/share/applications"));
            dirs.push(h.join(".local/share/flatpak/exports/share/applications"));
        }
        match std::env::var_os("XDG_DATA_DIRS") {
            Some(xdg) => dirs.extend(std::env::split_paths(&xdg).map(|d| d.join("applications"))),
            None => {
                dirs.push(PathBuf::from("/usr/local/share/applications"));
                dirs.push(PathBuf::from("/usr/share/applications"));
            }
        }
        dirs.push(PathBuf::from("/var/lib/flatpak/exports/share/applications"));
        dirs.push(PathBuf::from("/var/lib/snapd/desktop/applications"));
        for d in dirs {
            let Ok(txt) = std::fs::read_to_string(d.join(&file)) else { continue };
            for line in txt.lines() {
                if let Some(rest) = line.strip_prefix("Exec=") {
                    if let Some(exe) = exec_exe(rest) {
                        return Some(exe);
                    }
                }
            }
        }
        None
    }

    /// Program part of an `Exec=` line (`env FOO=1 /usr/bin/chromium %U` -> `/usr/bin/chromium`).
    fn exec_exe(exec: &str) -> Option<PathBuf> {
        let mut parts = exec.split_whitespace();
        let first = parts.next()?.trim_matches('"');
        if first == "env" {
            for p in parts {
                if !p.contains('=') {
                    return Some(PathBuf::from(p.trim_matches('"')));
                }
            }
            return None;
        }
        Some(PathBuf::from(first))
    }

    fn which(name: &str) -> Option<PathBuf> {
        let path = std::env::var_os("PATH")?;
        std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file())
    }

    pub fn detect() -> Option<Browser> {
        // 1) the desktop's configured default browser
        if let Ok(out) = Command::new("xdg-settings").args(["get", "default-web-browser"]).output() {
            let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !name.is_empty() {
                if let Some(exe) = desktop_exec(&name) {
                    if exe.is_file() {
                        return Some(Browser { chromium: looks_chromium(&exe), exe });
                    }
                }
            }
        }
        // 2) $BROWSER (may hold several candidates)
        if let Some(b) = std::env::var_os("BROWSER") {
            for p in std::env::split_paths(&b) {
                if p.is_file() {
                    return Some(Browser { chromium: looks_chromium(&p), exe: p });
                }
            }
        }
        // 3) well-known binaries on PATH
        for name in [
            "google-chrome-stable",
            "google-chrome",
            "chromium",
            "chromium-browser",
            "microsoft-edge-stable",
            "microsoft-edge",
            "brave-browser",
            "vivaldi-stable",
        ] {
            if let Some(exe) = which(name) {
                return Some(Browser { chromium: looks_chromium(&exe), exe });
            }
        }
        None
    }
}
