use serde::Deserialize;
use serde_json::{json, Value};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::io::AsyncReadExt;
use tokio::process::Command;

#[derive(Clone, Deserialize, Default, Debug)]
pub struct RunOpts {
    pub state: Option<String>,
    pub autosave: Option<bool>,
    pub record: Option<bool>,
    pub playback: Option<bool>,
    pub input_dir: Option<String>,
    pub snapshot_dir: Option<String>,
    pub nvram_dir: Option<String>,
    pub mngwrite: Option<bool>,
    pub aviwrite: Option<bool>,
    pub wavwrite: Option<bool>,
    pub extra: Option<String>,
    pub software: Option<String>,
}

pub struct Running {
    pub name: String,
    pub pid: u32,
    pub started: i64,
    pub args: Vec<String>,
}

#[derive(Default)]
pub struct RunState {
    pub current: Mutex<Option<Running>>,
    pub last_exit: Mutex<Option<Value>>,
}

pub fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_q = false;
    for ch in s.chars() {
        if ch == '"' {
            in_q = !in_q;
        } else if ch.is_whitespace() && !in_q {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn build_args(
    machine: &str,
    opts: &RunOpts,
    cfg_extra: &str,
    ini_rompath: &str,
    ips_rom_dir: Option<&Path>,
    ips_cfg_dir: Option<&Path>,
) -> Vec<String> {
    let mut a: Vec<String> = vec![machine.to_string()];
    if let Some(sw) = opts.software.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        a.push(sw.to_string());
    }
    if let Some(st) = opts.state.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        a.push("-state".into());
        a.push(st.to_string());
    }
    // -autosave works on its own in MAME (save on exit, load on next start)
    if opts.autosave.unwrap_or(false) {
        a.push("-autosave".into());
    }
    if opts.record.unwrap_or(false) {
        a.push("-record".into());
        a.push(format!("{}.inp", machine));
    }
    if opts.playback.unwrap_or(false) {
        a.push("-playback".into());
        a.push(format!("{}.inp", machine));
    }
    if let Some(d) = opts.input_dir.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        a.push("-input_directory".into());
        a.push(d.to_string());
    }
    if let Some(d) = opts.snapshot_dir.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        a.push("-snapshot_directory".into());
        a.push(d.to_string());
    }
    if let Some(d) = opts.nvram_dir.as_ref().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        a.push("-nvram_directory".into());
        a.push(d.to_string());
    }
    if opts.mngwrite.unwrap_or(false) {
        a.push("-mngwrite".into());
        a.push(format!("{}.mng", machine));
    }
    if opts.aviwrite.unwrap_or(false) {
        a.push("-aviwrite".into());
        a.push(format!("{}.avi", machine));
    }
    if opts.wavwrite.unwrap_or(false) {
        a.push("-wavwrite".into());
        a.push(format!("{}.wav", machine));
    }
    for x in split_args(cfg_extra) {
        a.push(x);
    }
    if let Some(ex) = opts.extra.as_ref() {
        for x in split_args(ex) {
            a.push(x);
        }
    }
    if let Some(ips_dir) = ips_rom_dir {
        let mut rp = String::new();
        rp.push_str(&ips_dir.to_string_lossy());
        if !ini_rompath.is_empty() {
            rp.push(';');
            rp.push_str(ini_rompath);
        }
        a.push("-rompath".into());
        a.push(rp);
    }
    if let Some(cfg_dir) = ips_cfg_dir {
        a.push("-cfg_directory".into());
        a.push(cfg_dir.to_string_lossy().to_string());
    }
    a
}

pub fn now_secs() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub async fn spawn_mame(
    run_state: std::sync::Arc<RunState>,
    exe: PathBuf,
    cwd: PathBuf,
    hide_console: bool,
    name: String,
    args: Vec<String>,
) -> Result<Value, String> {
    {
        let cur = run_state.current.lock().map_err(|_| "lock".to_string())?;
        if let Some(r) = cur.as_ref() {
            return Err(format!("already running: {}", r.name));
        }
    }
    let mut cmd = Command::new(&exe);
    cmd.args(&args);
    cmd.current_dir(&cwd);
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if hide_console {
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
    }
    let mut child = cmd.spawn().map_err(|e| format!("spawn failed: {}", e))?;
    let pid = child.id().unwrap_or(0);
    #[cfg(windows)]
    {
        // The game window must come to the front; the browser app window must not stay on top.
        let fpid = pid;
        tokio::task::spawn_blocking(move || crate::shell::focus_process_window(fpid));
    }
    let started = now_secs();
    {
        let mut cur = run_state.current.lock().map_err(|_| "lock".to_string())?;
        *cur = Some(Running { name: name.clone(), pid, started, args: args.clone() });
    }
    let rs = run_state.clone();
    tokio::spawn(async move {
        let mut out_buf = String::new();
        let mut err_buf = String::new();
        if let Some(mut so) = child.stdout.take() {
            let mut b = [0u8; 4096];
            loop {
                match so.read(&mut b).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if out_buf.len() < 16384 {
                            out_buf.push_str(&String::from_utf8_lossy(&b[..n]));
                        }
                    }
                }
            }
        }
        if let Some(mut se) = child.stderr.take() {
            let mut b = [0u8; 4096];
            loop {
                match se.read(&mut b).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if err_buf.len() < 16384 {
                            err_buf.push_str(&String::from_utf8_lossy(&b[..n]));
                        }
                    }
                }
            }
        }
        let code = match child.wait().await {
            Ok(st) => st.code().unwrap_or(-1),
            Err(_) => -1,
        };
        if let Ok(mut cur) = rs.current.lock() {
            if let Some(r) = cur.as_ref() {
                if r.name == name {
                    *cur = None;
                }
            }
        }
        if let Ok(mut le) = rs.last_exit.lock() {
            *le = Some(json!({
                "name": name,
                "code": code,
                "stdout": out_buf,
                "stderr": err_buf,
                "at": now_secs(),
            }));
        }
    });
    Ok(json!({ "ok": true, "pid": pid, "args": args }))
}

pub fn kill_running(run_state: &RunState) -> Result<Value, String> {
    let cur = run_state.current.lock().map_err(|_| "lock".to_string())?;
    let r = match cur.as_ref() {
        Some(r) => r,
        None => return Ok(json!({ "ok": false, "msg": "not running" })),
    };
    let pid = r.pid;
    let name = r.name.clone();
    drop(cur);
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    Ok(json!({ "ok": true, "pid": pid, "name": name }))
}

// ---------------- IPS ----------------

#[derive(Clone, serde::Serialize)]
pub struct IpsInfo {
    pub title: String,
    pub file: String,
    pub crc: String,
}

fn parse_ips_dat(path: &Path) -> Vec<IpsInfo> {
    let mut out = Vec::new();
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return out,
    };
    let mut title = String::new();
    for raw in text.lines() {
        let t = raw.trim();
        if t.is_empty() || t.starts_with(';') || t.starts_with('#') {
            continue;
        }
        if t.starts_with('[') && t.ends_with(']') {
            title = t[1..t.len() - 1].trim().to_string();
            continue;
        }
        let parts: Vec<&str> = t.split_whitespace().collect();
        if parts.len() >= 2 {
            let file = parts[0].to_string();
            let crc = parts[1].trim_start_matches("0x").to_lowercase();
            out.push(IpsInfo { title: title.clone(), file, crc });
        }
    }
    out
}

pub fn list_ips(mame_dir: &Path, machine: &str) -> Vec<IpsInfo> {
    let mut out = Vec::new();
    let ips = mame_dir.join("ips");
    let dat = ips.join(format!("{}.dat", machine));
    if dat.is_file() {
        out.extend(parse_ips_dat(&dat));
    }
    let dir = ips.join(machine);
    if let Ok(rd) = std::fs::read_dir(&dir) {
        let mut files: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().map(|x| x.eq_ignore_ascii_case("ips")).unwrap_or(false))
            .collect();
        files.sort();
        for f in files {
            let name = f.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            out.push(IpsInfo { title: name.clone(), file: name, crc: String::new() });
        }
    }
    out
}

fn read_ips_file(p: &Path) -> Result<Vec<u8>, String> {
    let mut d = Vec::new();
    File::open(p).map_err(|e| e.to_string())?.read_to_end(&mut d).map_err(|e| e.to_string())?;
    if d.len() < 8 || &d[0..5] != b"PATCH" {
        return Err("not an IPS file".into());
    }
    Ok(d)
}

/// Apply an IPS patch to a rom buffer.
fn apply_ips_bytes(rom: &mut Vec<u8>, ips: &[u8]) -> Result<(), String> {
    let mut i = 5usize;
    while i + 3 <= ips.len() {
        let off = ((ips[i] as usize) << 16) | ((ips[i + 1] as usize) << 8) | (ips[i + 2] as usize);
        i += 3;
        if off == 0x454F46 {
            // EOF
            if i + 3 <= ips.len() {
                let tsize = ((ips[i] as usize) << 16) | ((ips[i + 1] as usize) << 8) | (ips[i + 2] as usize);
                if tsize < rom.len() {
                    rom.truncate(tsize);
                }
            }
            break;
        }
        if i + 2 > ips.len() {
            return Err("truncated ips".into());
        }
        let size = ((ips[i] as usize) << 8) | (ips[i + 1] as usize);
        i += 2;
        if size == 0 {
            if i + 3 > ips.len() {
                return Err("truncated ips rle".into());
            }
            let rle = ((ips[i] as usize) << 8) | (ips[i + 1] as usize);
            let val = ips[i + 2];
            i += 3;
            if off + rle > rom.len() {
                rom.resize(off + rle, 0);
            }
            for k in 0..rle {
                rom[off + k] = val;
            }
        } else {
            if i + size > ips.len() {
                return Err("truncated ips data".into());
            }
            if off + size > rom.len() {
                rom.resize(off + size, 0);
            }
            rom[off..off + size].copy_from_slice(&ips[i..i + size]);
            i += size;
        }
    }
    Ok(())
}

fn find_zip_path(rom_dirs: &[PathBuf], stem: &str) -> Option<PathBuf> {
    for d in rom_dirs {
        let p = d.join(format!("{}.zip", stem));
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn read_rom_from_zips(rom_dirs: &[PathBuf], cands: &[String], lookup: &str) -> Option<Vec<u8>> {
    let l = lookup.to_lowercase();
    for c in cands {
        if let Some(zp) = find_zip_path(rom_dirs, c) {
            if let Ok(f) = File::open(&zp) {
                if let Ok(mut ar) = zip::ZipArchive::new(f) {
                    if let Some(idx) = ar.index_for_name(&l) {
                        if let Ok(mut zf) = ar.by_index(idx) {
                            let mut buf = Vec::new();
                            if zf.read_to_end(&mut buf).is_ok() {
                                return Some(buf);
                            }
                        }
                    }
                    // fallback: case-insensitive scan
                    for i in 0..ar.len() {
                        let nm = ar.name_for_index(i).unwrap_or("").to_lowercase();
                        if nm == l {
                            if let Ok(mut zf) = ar.by_index(i) {
                                let mut buf = Vec::new();
                                if zf.read_to_end(&mut buf).is_ok() {
                                    return Some(buf);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

/// Apply IPS patches for a machine; writes `ipscache/roms/<machine>.zip`.
pub fn apply_ips(
    mame_dir: &Path,
    machine: &str,
    rom_dirs: &[PathBuf],
    detail_roms: &[(String, u32, String, String)], // (name, crc, merge, region)
    cloneof: &str,
    romof: &str,
) -> Result<Value, String> {
    let infos = list_ips(mame_dir, machine);
    if infos.is_empty() {
        return Err("no ips patches for this machine".into());
    }
    let ips_root = mame_dir.join("ips");
    let mut cands: Vec<String> = vec![machine.to_lowercase()];
    if !cloneof.is_empty() {
        cands.push(cloneof.to_lowercase());
    }
    if !romof.is_empty() && !cands.contains(&romof.to_lowercase()) {
        cands.push(romof.to_lowercase());
    }

    // map rom crc -> rom index
    let mut by_crc: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (i, r) in detail_roms.iter().enumerate() {
        by_crc.insert(format!("{:08x}", r.1), i);
    }
    let mut patched: std::collections::HashMap<usize, Vec<u8>> = std::collections::HashMap::new();
    let mut applied = 0usize;

    for info in &infos {
        let p = if ips_root.join(machine).join(&info.file).is_file() {
            ips_root.join(machine).join(&info.file)
        } else {
            ips_root.join(&info.file)
        };
        if !p.is_file() {
            continue;
        }
        let ips_bytes = match read_ips_file(&p) {
            Ok(b) => b,
            Err(_) => continue,
        };
        // pick targets
        let mut targets: Vec<usize> = Vec::new();
        if !info.crc.is_empty() {
            if let Some(&idx) = by_crc.get(&info.crc) {
                targets.push(idx);
            }
        }
        if targets.is_empty() {
            // fallback: match ips file stem against rom names
            let stem = info.file.trim_end_matches(".ips").trim_end_matches(".IPS").to_lowercase();
            for (i, r) in detail_roms.iter().enumerate() {
                let rn = r.0.to_lowercase();
                if rn.contains(&stem) || stem.contains(&rn) {
                    targets.push(i);
                }
            }
        }
        for ti in targets {
            let r = &detail_roms[ti];
            let base = patched.get(&ti).cloned().or_else(|| {
                let lookup = if !r.2.is_empty() { r.2.as_str() } else { r.0.as_str() };
                read_rom_from_zips(rom_dirs, &cands, lookup)
            });
            if let Some(mut data) = base {
                if apply_ips_bytes(&mut data, &ips_bytes).is_ok() {
                    patched.insert(ti, data);
                    applied += 1;
                }
            }
        }
    }
    if applied == 0 {
        return Err("no patch could be applied (missing roms or crc mismatch)".into());
    }

    // Write ipscache/roms/<machine>.zip with all roms (patched ones replaced)
    let out_dir = mame_dir.join("ipscache").join("roms");
    std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    let cfg_dir = mame_dir.join("ipscache").join("cfg");
    let _ = std::fs::create_dir_all(&cfg_dir);
    let out_path = out_dir.join(format!("{}.zip", machine));
    let f = File::create(&out_path).map_err(|e| e.to_string())?;
    let mut zw = zip::ZipWriter::new(f);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut written = 0usize;
    for (i, r) in detail_roms.iter().enumerate() {
        let data = if let Some(d) = patched.get(&i) {
            Some(d.clone())
        } else {
            let lookup = if !r.2.is_empty() { r.2.as_str() } else { r.0.as_str() };
            read_rom_from_zips(rom_dirs, &cands, lookup)
        };
        if let Some(d) = data {
            zw.start_file(r.0.clone(), opts).map_err(|e| e.to_string())?;
            zw.write_all(&d).map_err(|e| e.to_string())?;
            written += 1;
        }
    }
    zw.finish().map_err(|e| e.to_string())?;
    Ok(json!({ "ok": true, "applied": applied, "written": written, "zip": out_path.to_string_lossy() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autosave_works_without_state() {
        let opts = RunOpts { autosave: Some(true), ..Default::default() };
        let a = build_args("pacman", &opts, "", "", None, None);
        assert!(a.contains(&"-autosave".to_string()));
        assert!(!a.contains(&"-state".to_string()));
    }

    #[test]
    fn state_and_autosave_together() {
        let opts = RunOpts { state: Some("s1".into()), autosave: Some(true), ..Default::default() };
        let a = build_args("pacman", &opts, "", "", None, None);
        let i = a.iter().position(|x| x == "-state").expect("-state present");
        assert_eq!(a[i + 1], "s1");
        assert!(a.contains(&"-autosave".to_string()));
    }

    #[test]
    fn no_autosave_unless_checked() {
        let opts = RunOpts::default();
        let a = build_args("pacman", &opts, "", "", None, None);
        assert!(!a.contains(&"-autosave".to_string()));
    }
}
