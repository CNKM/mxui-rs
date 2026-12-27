// always GUI subsystem on Windows (debug too): no console window flashes next to the app window
// when the exe is started from Explorer. Console output still reaches a parent terminal (handles
// are inherited) and `--console` attaches to the parent console when needed.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod api;
mod art;
mod audit;
mod browser;
mod config;
mod dats;
mod db;
mod listxml;
mod mameini;
mod pinyin;
mod run;

use config::Config;
use db::Db;
use mameini::MameIni;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::UNIX_EPOCH;

#[derive(Clone, Default, serde::Serialize)]
pub struct Progress {
    pub stage: String,
    pub cur: u64,
    pub total: u64,
    pub msg: String,
}

pub struct AppState {
    pub cfg: RwLock<Config>,
    pub db: Db,
    pub art: RwLock<art::ArtStore>,
    pub run: Arc<run::RunState>,
    pub progress: Mutex<Progress>,
    pub busy: AtomicBool,
    pub started: i64,
    pub folders_cache: Mutex<Option<(String, serde_json::Value)>>,
}

impl AppState {
    pub fn reset_mame_context(&self) {
        let cfg = self.cfg.read().unwrap().clone();
        *self.art.write().unwrap() = art::ArtStore::new(cfg.dir(), cfg.art_dirs.clone());
    }
}

pub fn set_progress(st: &AppState, stage: &str, cur: u64, total: u64) {
    if let Ok(mut p) = st.progress.lock() {
        p.stage = stage.to_string();
        p.cur = cur;
        p.total = total;
    }
}

fn file_sig(p: &Path) -> String {
    match std::fs::metadata(p) {
        Ok(m) => {
            let mt = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            format!("{}:{}:{}", p.to_string_lossy(), m.len(), mt)
        }
        Err(_) => format!("{}:missing", p.to_string_lossy()),
    }
}

fn cn_file_path(mame_dir: &Path) -> Option<PathBuf> {
    let cands = [
        mame_dir.join("Lang").join("Chinese_Simplified").join("mame_cn_utf8.lst"),
        mame_dir.join("Lang").join("Chinese_Simplified").join("mame_cn.lst"),
        mame_dir.join("mame_cn_utf8.lst"),
        mame_dir.join("mame_cn.lst"),
        mame_dir.join("lang").join("Chinese_Simplified").join("mame_cn.lst"),
    ];
    cands.into_iter().find(|p| p.is_file())
}

fn load_cn(mame_dir: &Path) -> HashMap<String, String> {
    if let Some(p) = cn_file_path(mame_dir) {
        if let Some(t) = dats::read_text_file(&p) {
            return dats::parse_cn_lst(&t);
        }
    }
    HashMap::new()
}

/// Run `mame -listxml`, parse, import into SQLite.
fn import_listxml_blocking(st: &AppState) {
    let cfg = st.cfg.read().unwrap().clone();
    let exe = cfg.mame_exe_path();
    let mame_dir = cfg.dir();
    if !exe.is_file() {
        set_progress(st, "idle", 0, 0);
        return;
    }
    set_progress(st, "listxml", 0, 0);
    let mut cmd = std::process::Command::new(&exe);
    cmd.arg("-listxml");
    cmd.current_dir(&mame_dir);
    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(_) => {
            set_progress(st, "idle", 0, 0);
            return;
        }
    };
    let stdout = child.stdout.take();
    let parsed = match stdout {
        Some(so) => {
            let br = std::io::BufReader::with_capacity(1 << 20, so);
            listxml::parse_listxml(br, |n| {
                set_progress(st, "listxml", n as u64, 0);
            })
        }
        None => Err("no stdout".to_string()),
    };
    let _ = child.wait();
    let (build, machines) = match parsed {
        Ok(v) => v,
        Err(e) => {
            eprintln!("listxml parse error: {}", e);
            set_progress(st, "idle", 0, 0);
            return;
        }
    };
    set_progress(st, "db-import", 0, machines.len() as u64);
    let cn = load_cn(&mame_dir);
    let sig = file_sig(&exe);
    if let Err(e) = st.db.replace_machines(&machines, &build, &sig, &cn) {
        eprintln!("db import error: {}", e);
    }
    let _ = st.db.import_cn(&cn);
    set_progress(st, "idle", 0, 0);
}

/// Import all DAT files into SQLite if they changed.
fn import_dats_blocking(st: &AppState) {
    let cfg = st.cfg.read().unwrap().clone();
    let mame_dir = cfg.dir();
    let ddir = mame_dir.join("dats");
    let files: Vec<(&str, PathBuf)> = vec![
        ("mameinfo", ddir.join("mameinfo.dat")),
        ("messinfo", ddir.join("messinfo.dat")),
        ("command", ddir.join("command.dat")),
        ("gameinit", ddir.join("gameinit.dat")),
        ("story", ddir.join("story.dat")),
        ("sysinfo", ddir.join("sysinfo.dat")),
        ("history", ddir.join("history.xml")),
        ("scores", ddir.join("scores3.htm")),
        ("cn", cn_file_path(&mame_dir).unwrap_or_else(|| ddir.join("mame_cn.lst"))),
    ];
    let mut sig_parts: Vec<String> = Vec::new();
    for (_, p) in &files {
        sig_parts.push(file_sig(p));
    }
    let sig = sig_parts.join("|");
    if st.db.get_meta("dats_sig").as_deref() == Some(sig.as_str()) {
        return;
    }
    set_progress(st, "dats", 0, files.len() as u64);
    // Parse every DAT concurrently (they are independent files), then import the results
    // sequentially — SQLite is single-writer.
    let hist_path = ddir.join("history.xml");
    let sc_path = ddir.join("scores3.htm");
    let (info_map, small_maps, hist, scores, cn) = std::thread::scope(|s| {
        let h_info = s.spawn(|| {
            let mut map: HashMap<String, String> = HashMap::new();
            for (name, p) in &files {
                if *name == "mameinfo" || *name == "messinfo" {
                    if let Some(t) = dats::read_text_file(p) {
                        for (names, body) in dats::parse_info_dat(&t) {
                            for n in names {
                                map.entry(n).or_insert_with(|| body.clone());
                            }
                        }
                    }
                }
            }
            map
        });
        let h_small = s.spawn(|| {
            let mut out: Vec<(&str, HashMap<String, String>)> = Vec::new();
            for (name, p) in &files {
                if matches!(*name, "command" | "gameinit" | "story" | "sysinfo") {
                    if let Some(t) = dats::read_text_file(p) {
                        let mut map: HashMap<String, String> = HashMap::new();
                        for (names, body) in dats::parse_info_dat(&t) {
                            for n in names {
                                map.entry(n).or_insert_with(|| body.clone());
                            }
                        }
                        if !map.is_empty() {
                            out.push((name, map));
                        }
                    }
                }
            }
            out
        });
        let h_hist = s.spawn(|| if hist_path.is_file() { Some(dats::parse_history_xml(&hist_path)) } else { None });
        let h_scores = s.spawn(|| {
            if sc_path.is_file() {
                dats::read_text_file(&sc_path).map(|t| dats::parse_scores_html(&t))
            } else {
                None
            }
        });
        let h_cn = s.spawn(|| load_cn(&mame_dir));
        (
            h_info.join().unwrap_or_default(),
            h_small.join().unwrap_or_default(),
            h_hist.join().ok().flatten(),
            h_scores.join().ok().flatten(),
            h_cn.join().unwrap_or_default(),
        )
    });
    let total_steps = files.len() as u64;
    let mut i = 0u64;
    if !info_map.is_empty() {
        let _ = st.db.import_dat_map("mameinfo", &info_map);
    }
    i += 1;
    set_progress(st, "dats", i, total_steps);
    for (name, map) in &small_maps {
        let _ = st.db.import_dat_map(name, map);
        i += 1;
        set_progress(st, "dats", i, total_steps);
    }
    if let Some(h) = hist {
        let _ = st.db.import_dat_map("history", &h.machines);
        let _ = st.db.import_sw_history(&h.software);
    }
    i += 1;
    set_progress(st, "dats", i, total_steps);
    if let Some(map) = scores {
        let _ = st.db.import_dat_map("scores", &map);
    }
    i += 1;
    set_progress(st, "dats", i, total_steps);
    let _ = st.db.import_cn(&cn);
    st.db.set_meta("dats_sig", &sig);
    set_progress(st, "idle", 0, 0);
}

/// Cheap signature of the rom directories (zip count + total size + newest mtime).
pub fn audit_sig(mame_dir: &Path, ini: &MameIni) -> String {
    let rom_dirs = audit::rom_dirs_from_ini(ini, mame_dir);
    let mut parts: Vec<String> = Vec::new();
    for d in &rom_dirs {
        let mut count = 0usize;
        let mut sum = 0u64;
        let mut maxmt = 0u64;
        if let Ok(rd) = std::fs::read_dir(d) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().map(|x| x.eq_ignore_ascii_case("zip")).unwrap_or(false) {
                    count += 1;
                    if let Ok(m) = p.metadata() {
                        sum = sum.wrapping_add(m.len());
                        if let Ok(t) = m.modified() {
                            if let Ok(dd) = t.duration_since(UNIX_EPOCH) {
                                maxmt = maxmt.max(dd.as_secs());
                            }
                        }
                    }
                }
            }
        }
        parts.push(format!("{}:{}:{}:{}", d.to_string_lossy(), count, sum, maxmt));
    }
    parts.join("|")
}

pub fn spawn_audit(st: Arc<AppState>) {
    let st2 = st.clone();
    tokio::task::spawn_blocking(move || {
        let cfg = st2.cfg.read().unwrap().clone();
        let mame_dir = cfg.dir();
        let ini = MameIni::load(&mame_dir.join("mame.ini"));
        let rom_dirs = audit::rom_dirs_from_ini(&ini, &mame_dir);
        let sample_dirs = audit::sample_dirs_from_ini(&ini, &mame_dir);
        let r = audit::run_audit(&st2.db, &rom_dirs, &sample_dirs, &|stage, cur, total| {
            set_progress(&st2, stage, cur as u64, total as u64);
        });
        match r {
            Ok(_) => {
                let sig = audit_sig(&mame_dir, &ini);
                st2.db.set_meta("audit_sig", &sig);
            }
            Err(e) => eprintln!("audit error: {}", e),
        }
        set_progress(&st2, "idle", 0, 0);
    });
}

/// Ensure DB is populated; runs in background.
pub fn ensure_data(st: Arc<AppState>, force: bool) {
    if st.busy.swap(true, Ordering::SeqCst) {
        return;
    }
    tokio::spawn(async move {
        let st2 = st.clone();
        let res = tokio::task::spawn_blocking(move || {
            let cfg = st2.cfg.read().unwrap().clone();
            let exe = cfg.mame_exe_path();
            let sig = file_sig(&exe);
            let have = st2.db.machine_count();
            let need_import = force || have == 0 || st2.db.get_meta("mame_sig").as_deref() != Some(sig.as_str());
            if need_import {
                import_listxml_blocking(&st2);
            }
            import_dats_blocking(&st2);
            let mame_dir = cfg.dir();
            let ini = MameIni::load(&mame_dir.join("mame.ini"));
            let asig = audit_sig(&mame_dir, &ini);
            let audit_stale = st2.db.get_meta("audit_at").is_none()
                || st2.db.get_meta("audit_sig").as_deref() != Some(asig.as_str())
                || need_import;
            if (cfg.auto_audit && audit_stale) || force {
                let rom_dirs = audit::rom_dirs_from_ini(&ini, &mame_dir);
                let sample_dirs = audit::sample_dirs_from_ini(&ini, &mame_dir);
                set_progress(&st2, "audit", 0, 0);
                let r = audit::run_audit(&st2.db, &rom_dirs, &sample_dirs, &|stage, cur, total| {
                    set_progress(&st2, stage, cur as u64, total as u64);
                });
                match r {
                    Ok(_) => st2.db.set_meta("audit_sig", &asig),
                    Err(e) => eprintln!("audit error: {}", e),
                }
            }
            // After a full (re)build, compact the database automatically — no user action needed:
            // VACUUM + PRAGMA optimize + WAL checkpoint(TRUNCATE).
            if need_import {
                set_progress(&st2, "compact", 0, 0);
                if let Err(e) = st2.db.compact() {
                    eprintln!("compact error: {}", e);
                }
            }
            set_progress(&st2, "idle", 0, 0);
        })
        .await;
        if let Err(e) = res {
            eprintln!("background task join error: {}", e);
        }
        st.busy.store(false, Ordering::SeqCst);
    });
}

fn import_mxui_favorites(st: &AppState) {
    let cfg = st.cfg.read().unwrap().clone();
    let mame_dir = cfg.dir();
    if !st.db.favorites().is_empty() {
        return;
    }
    let p = mame_dir.join(".MxUI").join("Favorite.ini");
    if p.is_file() {
        let names = db::read_folder_file(&p);
        let mut n = 0;
        for name in names {
            if st.db.set_favorite(&name, true).is_ok() {
                n += 1;
            }
        }
        if n > 0 {
            eprintln!("imported {} favorites from .MxUI/Favorite.ini", n);
        }
    }
}

fn open_browser(url: &str) {
    browser::open_url(url);
}

/// Is another mxui-rs already serving on `port`? (used to avoid opening a second window when the
/// exe is launched twice: the second launch just focuses the existing UI)
fn existing_instance_port(port: u16) -> bool {
    use std::io::{Read, Write};
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut s) = std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(400)) else {
        return false;
    };
    let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(900)));
    let _ = s.write_all(b"GET /api/state HTTP/1.0\r\nHost: 127.0.0.1\r\n\r\n");
    let mut buf = Vec::new();
    let mut tmp = [0u8; 2048];
    for _ in 0..8 {
        match s.read(&mut tmp) {
            Ok(0) | Err(_) => break,
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
        }
        if buf.windows(9).any(|w| w == b"\"version\"") {
            return true;
        }
        if buf.len() > 65536 {
            break;
        }
    }
    buf.windows(9).any(|w| w == b"\"version\"")
}

#[cfg(windows)]
fn attach_parent_console() {
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(pid: u32) -> i32;
    }
    unsafe {
        AttachConsole(0xFFFF_FFFF);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // GUI-subsystem build: only attach to the parent console when explicitly asked (mxui-rs --console ...)
    #[cfg(windows)]
    if args.iter().any(|a| a == "--console") {
        attach_parent_console();
    }
    let mut cfg = config::load();
    let mut no_open = false;
    let mut force = false;
    let mut port_override: Option<u16> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--mame" => {
                if i + 1 < args.len() {
                    cfg.mame_dir = args[i + 1].clone();
                    i += 1;
                }
            }
            "--port" => {
                if i + 1 < args.len() {
                    port_override = args[i + 1].parse::<u16>().ok();
                    i += 1;
                }
            }
            "--no-open" => no_open = true,
            "--print-browser" => {
                match browser::default_browser() {
                    Some(b) => println!("browser: {} chromium={}", b.exe.display(), b.chromium),
                    None => println!("browser: <none>"),
                }
                return;
            }
            "--rebuild" => force = true,
            "--help" | "-h" => {
                println!("mxui-rs {} - modern MAME game shell (Rust + web UI in the system browser)", config::VERSION);
                println!("usage: mxui-rs [--mame <dir>] [--port <n>] [--no-open] [--rebuild] [--print-browser]");
                println!("  (the UI opens as an app window of the system default browser: Chromium --app=URL; other browsers get a tab)");
                println!("  --print-browser  print the detected default browser and exit");
                return;
            }
            _ => {}
        }
        i += 1;
    }
    if cfg.mame_dir.is_empty() || !Path::new(&cfg.mame_dir).is_dir() {
        if let Some(d) = config::detect_mame_dir() {
            cfg.mame_dir = d;
        }
    }
    let _ = config::save(&cfg);
    // --port is a per-run override only: never persist it into config.json
    if let Some(p) = port_override {
        cfg.port = p;
    }
    // already running with the same config (double-clicked twice): bring up the existing UI
    // instead of starting a second server + a second browser window
    if port_override.is_none() && existing_instance_port(cfg.port) {
        let url = format!("http://127.0.0.1:{}/", cfg.port);
        if cfg.open_browser && !no_open {
            let _ = browser::open_app_window(&url);
        }
        return;
    }
    let dbp = config::db_path();
    let db = Db::new(dbp.clone());
    let art_store = art::ArtStore::new(cfg.dir(), cfg.art_dirs.clone());
    let st = Arc::new(AppState {
        cfg: RwLock::new(cfg.clone()),
        db,
        art: RwLock::new(art_store),
        run: Arc::new(run::RunState::default()),
        progress: Mutex::new(Progress::default()),
        busy: AtomicBool::new(false),
        started: db::now_secs(),
        folders_cache: Mutex::new(None),
    });

    // Server runs on its own thread with a tokio runtime; the main thread owns the WebView / event loop.
    let (tx, rx) = std::sync::mpsc::channel::<u16>();
    let st_srv = st.clone();
    let start_port = cfg.port;
    let browser_auto = cfg.open_browser;
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
            Ok(r) => r,
            Err(e) => {
                eprintln!("runtime error: {}", e);
                return;
            }
        };
        rt.block_on(async move {
            // everything slow stays off the UI thread: schema init + favorites import first, then the
            // data import / ROM audit task (ensure_data spawns its own blocking task and returns)
            set_progress(&st_srv, "init", 0, 0);
            let st_db = st_srv.clone();
            let _ = tokio::task::spawn_blocking(move || {
                if let Err(e) = st_db.db.init() {
                    eprintln!("db init failed: {}", e);
                }
                import_mxui_favorites(&st_db);
            })
            .await;
            ensure_data(st_srv.clone(), force);
            let mut port = start_port;
            let mut listener = None;
            for _ in 0..20 {
                match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
                    Ok(l) => {
                        listener = Some(l);
                        break;
                    }
                    Err(_) => port += 1,
                }
            }
            let listener = match listener {
                Some(l) => l,
                None => {
                    eprintln!("cannot bind any port");
                    return;
                }
            };
            let _ = tx.send(port);
            // warm the expensive caches (art zip indexes, folder counters) off the UI path
            {
                let st_warm = st_srv.clone();
                std::thread::spawn(move || api::warm_caches(st_warm));
            }
            let app = api::router(st_srv.clone());
            if let Err(e) = axum::serve(listener, app).await {
                eprintln!("server error: {}", e);
            }
        });
    });

    let port = match rx.recv_timeout(std::time::Duration::from_secs(30)) {
        Ok(p) => p,
        Err(_) => {
            eprintln!("server did not start in time");
            return;
        }
    };
    let url = format!("http://127.0.0.1:{}/", port);
    println!("mxui-rs {} listening on {}", config::VERSION, url);
    println!("mame dir: {}", cfg.mame_dir);
    println!("db: {}", dbp.to_string_lossy());
    println!("config dir: {}", config::config_dir().to_string_lossy());

    // UI shell (the only one): the system default browser hosts the UI as an app window
    // (Chromium: --app=URL, browser's own profile -> no browser files are written next to the
    // exe). Non-Chromium default browsers simply get a normal tab.
    let mut app_window: Option<isize> = None;
    if browser_auto && !no_open {
        // snapshot existing windows with the same title so only the *new* app window is moved
            let before = browser::chromium_windows();
        match browser::open_app_window(&url) {
            Some(b) => {
                println!("opened in app window: {} (chromium={})", b.exe.display(), b.chromium);
                if b.chromium {
                    let host_hint = format!("127.0.0.1:{}", port);
                    let saved = {
                        let c = st.cfg.read().unwrap();
                        if c.win_w > 0 && c.win_h > 0 {
                            Some((c.win_x, c.win_y, c.win_w, c.win_h))
                        } else {
                            None
                        }
                    };
                    app_window = browser::center_app_window("MXUI", &host_hint, &before, saved);
                }
            }
            None => {
                eprintln!("no default browser detected — opening {}", url);
                open_browser(&url);
            }
        }
    }
    // exit once the app window has been closed (so the server doesn't linger in the background)
    if let Some(hwnd) = app_window {
        // track the window's position/size while it lives; on close write it to config so the
        // next start restores the same geometry
        let mut last_rect: Option<(i32, i32, i32, i32)> = None;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(250));
            if !browser::is_window_alive(hwnd) {
                if let Some((x, y, w, h)) = last_rect {
                    let mut c = st.cfg.write().unwrap();
                    c.win_x = x;
                    c.win_y = y;
                    c.win_w = w;
                    c.win_h = h;
                    let _ = config::save(&c);
                }
                let _ = run::kill_running(&st.run);
                return;
            }
            if let Some(r) = browser::window_rect(hwnd) {
                // skip minimised / transient rects (a minimised window sits at -32000)
                if r.2 >= 300 && r.3 >= 200 && r.0 > -20000 && r.1 > -20000 {
                    last_rect = Some(r);
                }
            }
        }
    }
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}
