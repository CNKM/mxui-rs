// always GUI subsystem on Windows (debug too): no console window flashes next to the app window
// when the exe is started from Explorer. Console output still reaches a parent terminal (handles
// are inherited) and `--console` attaches to the parent console when needed.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod api;
mod art;
mod audit;
mod config;
mod dats;
mod error;
mod db;
mod folders;
mod i18n;
mod ips;
mod library;
mod listxml;
mod lock;
mod logging;
mod mameini;
mod pinyin;
mod run;
mod shell;
mod state;
mod update;

pub use library::{ensure_data, spawn_audit};
pub use state::{set_progress, AppState, Progress};

use db::Db;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};

/// Is another mxui-rs already serving on `port`? (used to avoid opening a second window when the
/// exe is launched twice: the second launch just focuses the existing window)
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
    logging::install_panic_hook();
    let args: Vec<String> = std::env::args().collect();
    // GUI-subsystem build: only attach to the parent console when explicitly asked (mxui-rs --console ...)
    #[cfg(windows)]
    if args.iter().any(|a| a == "--console") {
        attach_parent_console();
    }
    let (mut cfg, config_warning) = config::load();
    i18n::ensure_files();
    i18n::set_lang(&cfg.lang);
    let mut no_open = false;
    let mut force = false;
    let mut port_override: Option<u16> = None;
    let mut wait_port: Option<u16> = None;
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
            "--wait-port" => {
                if i + 1 < args.len() {
                    wait_port = args[i + 1].parse::<u16>().ok();
                    i += 1;
                }
            }
            "--no-open" => no_open = true,
            "--rebuild" => force = true,
            "--help" | "-h" => {
                println!("mxui-rs {} - modern MAME game shell (Rust + WebView2 window)", config::VERSION);
                println!("usage: mxui-rs [--mame <dir>] [--port <n>] [--no-open] [--rebuild]");
                println!("  the UI runs in a native window (WebView2); its data lives in <exe>\\data\\WEB");
                println!("  --no-open  start the server only (no window)");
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
    logging::log(format!("start mxui-rs {} mame_dir={:?} names_list={:?}", config::VERSION, cfg.mame_dir, cfg.names_list));
    // --port is a per-run override only: never persist it into config.json
    if let Some(p) = port_override {
        cfg.port = p;
    }
    // already running with the same config (double-clicked twice): bring the existing window to
    // the front instead of starting a second server + a second window
    if wait_port.is_none() && port_override.is_none() && existing_instance_port(cfg.port) {
        if cfg.open_browser && !no_open {
            shell::focus_existing_window("MXUI·RS");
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
        work: std::sync::atomic::AtomicU8::new(state::WORK_IDLE),
        pending_rebuild: AtomicBool::new(false),
        started: db::now_secs(),
        folders_cache: Mutex::new(None),
        update: Mutex::new(Default::default()),
        art_warm_gen: std::sync::atomic::AtomicU64::new(0),
        save_lock: Mutex::new(()),
        config_warning,
    });
    // check GitHub for a newer release in the background (the UI polls /api/update)
    update::spawn_check(st.clone());
    // a previous self-update leaves the old exe behind: remove it now that it is unlocked
    if let Ok(p) = std::env::current_exe() {
        if let Some(d) = p.parent() {
            let _ = std::fs::remove_file(d.join("mxui-rs.old.exe"));
        }
    }

    // HTTP server on its own thread with a tokio runtime; the main thread owns the app window.
    let (tx, rx) = std::sync::mpsc::channel::<u16>();
    let st_srv = st.clone();
    let start_port = cfg.port;
    let open_window = cfg.open_browser && !no_open;
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
            Ok(r) => r,
            Err(e) => {
                eprintln!("runtime error: {}", e);
                logging::log(format!("tokio runtime error: {}", e));
                return;
            }
        };
        rt.block_on(async move {
            // everything slow stays off the UI thread: schema init first, then the data import /
            // ROM audit task (ensure_data spawns its own blocking task and returns)
            set_progress(&st_srv, "init", 0, 0);
            let st_db = st_srv.clone();
            let _ = tokio::task::spawn_blocking(move || {
                if let Err(e) = st_db.db.init() {
                    eprintln!("db init failed: {}", e);
                    logging::log(format!("db init failed: {}", e));
                }
            })
            .await;
            ensure_data(st_srv.clone(), force);
            // after a self-update the new process waits for the old one to release its port
            if let Some(wp) = wait_port {
                for _ in 0..200 {
                    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], wp));
                    if std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(120)).is_err() {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
            }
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
                std::thread::spawn(move || folders::warm_caches(st_warm));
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

    if open_window {
        let (saved, maximized) = {
            let c = crate::lock::rd(&st.cfg);
            let g = if c.win_w > 0 && c.win_h > 0 {
                Some((c.win_x, c.win_y, c.win_w, c.win_h))
            } else {
                None
            };
            (g, c.win_max)
        };
        let st_close = st.clone();
        // closing the window exits the process: save the window geometry and stop a running game
        let on_close: Box<dyn FnMut(Option<shell::Geom>, bool)> = Box::new(move |geom, maxed| {
            let _save = crate::lock::lk(&st_close.save_lock);
            {
                let mut c = crate::lock::wr(&st_close.cfg);
                let mut dirty = false;
                if let Some((x, y, w, h)) = geom {
                    c.win_x = x;
                    c.win_y = y;
                    c.win_w = w;
                    c.win_h = h;
                    dirty = true;
                }
                if c.win_max != maxed {
                    c.win_max = maxed;
                    dirty = true;
                }
                if dirty {
                    let _ = config::save(&c);
                }
            }
            let _ = run::kill_running(&st_close.run);
        });
        shell::run(&url, &config::config_dir().join("WEB"), saved, maximized, on_close);
    }
    // --no-open (or open_browser=false): server only, keep running until killed
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}
