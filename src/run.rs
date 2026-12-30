use crate::error::AppResult;
use serde::Deserialize;
use serde_json::{json, Value};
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
) -> AppResult<Value> {
    {
        let cur = run_state.current.lock().map_err(|_| "lock".to_string())?;
        if let Some(r) = cur.as_ref() {
            return Err((format!("already running: {}", r.name)).into());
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

pub fn kill_running(run_state: &RunState) -> AppResult<Value> {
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
