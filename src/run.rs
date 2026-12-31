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

impl RunState {
    /// Take the single run slot before the process is spawned (check and reserve under one lock):
    /// two concurrent launch requests can never both pass the "already running" check. The pid
    /// is filled in by `set_pid` once the process exists (0 = still starting).
    fn reserve(&self, name: &str, args: &[String]) -> Result<(), String> {
        let mut cur = crate::lock::lk(&self.current);
        if let Some(r) = cur.as_ref() {
            return Err(r.name.clone());
        }
        *cur = Some(Running { name: name.to_string(), pid: 0, started: now_secs(), args: args.to_vec() });
        Ok(())
    }
    fn set_pid(&self, name: &str, pid: u32, started: i64) {
        let mut cur = crate::lock::lk(&self.current);
        if let Some(r) = cur.as_mut() {
            if r.name == name {
                r.pid = pid;
                r.started = started;
            }
        }
    }
    /// Release the slot if it is still held by `name` (a failed spawn or a stale worker must not
    /// free another launch's slot).
    fn clear(&self, name: &str) {
        let mut cur = crate::lock::lk(&self.current);
        if cur.as_ref().map_or(false, |r| r.name == name) {
            *cur = None;
        }
    }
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

/// Quote one argument for a Windows command line (CommandLineToArgvW / MSVC rules).
fn quote_win_arg(s: &str) -> String {
    if !s.is_empty() && !s.chars().any(|c| c.is_whitespace() || c == '"') {
        return s.to_string();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0usize;
    for ch in s.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.push_str(&"\\".repeat(backslashes));
                backslashes = 0;
                out.push(ch);
            }
        }
    }
    out.push_str(&"\\".repeat(backslashes * 2));
    out.push('"');
    out
}

/// The command line that `run` would launch for a machine (for the right-click "copy launch
/// command" action). Mirrors `build_args`, including config extra args and an active IPS overlay.
pub fn format_command(exe: &Path, args: &[String]) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(args.len() + 1);
    parts.push(quote_win_arg(&exe.to_string_lossy()));
    for a in args {
        parts.push(quote_win_arg(a));
    }
    parts.join(" ")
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
    if let Err(holder) = run_state.reserve(&name, &args) {
        return Err((format!("already running: {}", holder)).into());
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
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            run_state.clear(&name);
            return Err((format!("spawn failed: {}", e)).into());
        }
    };
    let pid = child.id().unwrap_or(0);
    #[cfg(windows)]
    {
        // The game window must come to the front; the browser app window must not stay on top.
        let fpid = pid;
        tokio::task::spawn_blocking(move || crate::shell::focus_process_window(fpid));
    }
    let started = now_secs();
    run_state.set_pid(&name, pid, started);
    let rs = run_state.clone();
    tokio::spawn(async move {
        // drain stdout and stderr at the same time: reading one to EOF first would let the other
        // pipe fill up and block MAME on its own log output
        let so = child.stdout.take();
        let se = child.stderr.take();
        let (out_buf, err_buf) = tokio::join!(
            async { match so { Some(s) => drain_pipe(s, 16384).await, None => String::new() } },
            async { match se { Some(s) => drain_pipe(s, 16384).await, None => String::new() } },
        );
        let code = match child.wait().await {
            Ok(st) => st.code().unwrap_or(-1),
            Err(_) => -1,
        };
        rs.clear(&name);
        *crate::lock::lk(&rs.last_exit) = Some(json!({
            "name": name,
            "code": code,
            "stdout": out_buf,
            "stderr": err_buf,
            "at": now_secs(),
        }));
    });
    Ok(json!({ "ok": true, "pid": pid, "args": args }))
}

/// Read a child pipe to EOF, keeping at most `cap` bytes of text (the rest is drained and dropped).
async fn drain_pipe<R: tokio::io::AsyncRead + Unpin>(mut r: R, cap: usize) -> String {
    let mut buf = String::new();
    let mut b = [0u8; 4096];
    loop {
        match r.read(&mut b).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if buf.len() < cap {
                    buf.push_str(&String::from_utf8_lossy(&b[..n]));
                }
            }
        }
    }
    buf
}

pub fn kill_running(run_state: &RunState) -> AppResult<Value> {
    let cur = crate::lock::lk(&run_state.current);
    let r = match cur.as_ref() {
        Some(r) => r,
        None => return Ok(json!({ "ok": false, "msg": "not running" })),
    };
    let pid = r.pid;
    let name = r.name.clone();
    drop(cur);
    if pid == 0 {
        // the launch request reserved the slot but the process has not been spawned yet
        return Ok(json!({ "ok": false, "msg": "starting" }));
    }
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

    #[test]
    fn command_line_quotes_only_when_needed() {
        let exe = Path::new(r"G:\Game\Emue\MAME289\mame.exe");
        let args = vec!["pacman".to_string(), "-skip_gameinfo".to_string()];
        assert_eq!(format_command(exe, &args), r"G:\Game\Emue\MAME289\mame.exe pacman -skip_gameinfo");
        let args = vec!["pacman".to_string(), "-rompath".to_string(), r"C:\a b\roms;D:\r".to_string()];
        assert_eq!(
            format_command(Path::new(r"C:\Program Files\mame\mame.exe"), &args),
            r#""C:\Program Files\mame\mame.exe" pacman -rompath "C:\a b\roms;D:\r""#
        );
        assert_eq!(quote_win_arg(r#"a"b"#), r#""a\"b""#);
        assert_eq!(quote_win_arg(r"C:\dir with space\"), r#""C:\dir with space\\""#);
        assert_eq!(quote_win_arg(""), r#""""#);
    }

    #[test]
    fn run_slot_is_reserved_atomically() {
        let rs = RunState::default();
        assert!(rs.reserve("a", &[]).is_ok());
        assert_eq!(rs.reserve("b", &[]), Err("a".to_string()));
        rs.clear("b"); // not the owner: the slot stays taken
        assert!(rs.reserve("b", &[]).is_err());
        rs.set_pid("a", 123, 5);
        assert_eq!(crate::lock::lk(&rs.current).as_ref().unwrap().pid, 123);
        rs.clear("a");
        assert!(rs.reserve("b", &[]).is_ok());
    }
}
