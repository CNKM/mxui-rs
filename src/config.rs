use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct RunDefaults {
    pub state: String,
    pub autosave: bool,
    pub record: bool,
    pub playback: bool,
    pub input_dir: String,
    pub snapshot_dir: String,
    pub nvram_dir: String,
    pub mngwrite: bool,
    pub aviwrite: bool,
    pub wavwrite: bool,
    pub extra: String,
}

impl Default for RunDefaults {
    fn default() -> Self {
        RunDefaults {
            state: String::new(),
            autosave: false,
            record: false,
            playback: false,
            input_dir: String::new(),
            snapshot_dir: String::new(),
            nvram_dir: String::new(),
            mngwrite: false,
            aviwrite: false,
            wavwrite: false,
            extra: String::new(),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub mame_dir: String,
    pub mame_exe: String,
    pub port: u16,
    pub open_browser: bool,
    pub lang: String,
    pub theme: String,
    pub view: String,
    pub icon_size: u32,
    pub hide_console: bool,
    pub extra_args: String,
    /// 游戏名称列表（任意语言的 mame_cn.lst 等）：文件名，文件放在 MAME 目录（ui.ini 同级）；
    /// 同时写入 ui.ini 的 system_names；空 = 默认（MAME 内置名称）。
    pub names_list: String,
    pub last_machine: String,
    pub last_folder: String,
    pub art_dirs: HashMap<String, String>,
    pub auto_audit: bool,
    /// Left rail (游戏库/筛选侧栏) collapsed state, saved by the UI toggle and restored on start.
    pub rail_collapsed: bool,
    pub run_defaults: RunDefaults,
    /// Last app-window geometry (screen pixels: x, y, w, h), written when the window closes and
    /// restored on the next start. win_w/win_h = 0 means "no saved geometry yet".
    pub win_x: i32,
    pub win_y: i32,
    pub win_w: i32,
    pub win_h: i32,
    /// Whether the window was maximized when it closed (restored on the next start).
    pub win_max: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            mame_dir: String::new(),
            mame_exe: "mame.exe".to_string(),
            port: 17890,
            open_browser: true,
            lang: "zh".to_string(),
            theme: "aurora".to_string(),
            view: "list".to_string(),
            icon_size: ICON_DEFAULT,
            hide_console: true,
            extra_args: String::new(),
            names_list: String::new(),
            last_machine: String::new(),
            last_folder: "all".to_string(),
            art_dirs: HashMap::new(),
            auto_audit: true,
            rail_collapsed: false,
            run_defaults: RunDefaults::default(),
            win_x: 0,
            win_y: 0,
            win_w: 0,
            win_h: 0,
            win_max: false,
        }
    }
}

/// Bounds for `icon_size` (list row icon, px): the settings page and the API use the same range.
pub const ICON_MIN: u32 = 24;
pub const ICON_MAX: u32 = 96;
pub const ICON_DEFAULT: u32 = 32;

impl Config {
    /// Fix values that an old or hand-edited config.json may carry.
    pub fn normalize(&mut self) {
        self.icon_size = self.icon_size.clamp(ICON_MIN, ICON_MAX);
        if self.view != "grid" {
            self.view = "list".to_string();
        }
        if self.lang != "en" {
            self.lang = "zh".to_string();
        }
    }
}

/// Data directory: always `<exe dir>\data` (portable layout: config.json + mxui.db live next to
/// the executable). `MXUI_RS_DIR` overrides it.
pub fn config_dir() -> PathBuf {
    if let Ok(d) = std::env::var("MXUI_RS_DIR") {
        if !d.is_empty() {
            return PathBuf::from(d);
        }
    }
    exe_dir().join("data")
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

pub fn db_path() -> PathBuf {
    config_dir().join("mxui.db")
}

pub fn load() -> Config {
    let p = config_path();
    if let Ok(s) = std::fs::read_to_string(&p) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&s) {
            if let Ok(mut c) = serde_json::from_value::<Config>(v.clone()) {
                c.normalize();
                // 旧配置里没有 names_list 字段：沿用 MAME 目录里已有的名称列表（老用户升级后名称不丢）
                if v.get("names_list").is_none() && c.names_list.is_empty() {
                    c.names_list = detect_names_list(&c.mame_dir);
                }
                return c;
            }
        }
    }
    Config::default()
}

/// 旧配置迁移：MAME 目录（ui.ini 同级）里直接放着的游戏名称列表文件。
fn detect_names_list(mame_dir: &str) -> String {
    if mame_dir.trim().is_empty() {
        return String::new();
    }
    let dir = Path::new(mame_dir);
    for name in ["mame_cn.lst", "mame_cn_utf8.lst"] {
        if dir.join(name).is_file() {
            return name.to_string();
        }
    }
    String::new()
}

pub fn save(cfg: &Config) -> std::io::Result<()> {
    let dir = config_dir();
    std::fs::create_dir_all(&dir)?;
    let s = serde_json::to_string_pretty(cfg).unwrap_or_else(|_| "{}".to_string());
    // write a temp file and rename it over config.json: a crash or a full disk mid-write must
    // never leave a truncated config behind (rename replaces the file atomically on Windows too)
    let tmp = dir.join("config.json.tmp");
    std::fs::write(&tmp, s)?;
    std::fs::rename(&tmp, config_path())
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|x| x.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn looks_like_mame_dir(p: &Path) -> bool {
    if !p.is_dir() {
        return false;
    }
    p.join("mame.exe").is_file() || p.join("mame.ini").is_file()
}

/// Try to find a MAME installation directory when the config has none.
pub fn detect_mame_dir() -> Option<String> {
    let mut cands: Vec<PathBuf> = Vec::new();
    cands.push(exe_dir());
    if let Ok(v) = std::env::var("MAME_DIR") {
        if !v.is_empty() {
            cands.push(PathBuf::from(v));
        }
    }
    // Sibling of the exe dir (e.g. exe in a tools folder next to mame)
    if let Some(par) = exe_dir().parent().map(|p| p.to_path_buf()) {
        cands.push(par);
    }
    // No hard-coded machine paths here: if none of the portable candidates matches, the UI asks
    // the user to pick the MAME folder on first start (设置 → 路径, or the boot prompt).
    // PATH search
    if let Ok(path) = std::env::var("PATH") {
        for seg in path.split(';') {
            let p = PathBuf::from(seg.trim());
            if p.join("mame.exe").is_file() {
                cands.push(p);
            }
        }
    }
    for c in cands {
        if looks_like_mame_dir(&c) {
            if let Ok(abs) = std::fs::canonicalize(&c) {
                let s = abs.to_string_lossy().to_string();
                // strip \\?\ prefix
                let s = s.strip_prefix(r"\\?\").unwrap_or(&s).to_string();
                return Some(s);
            }
        }
    }
    None
}

impl Config {
    pub fn mame_exe_path(&self) -> PathBuf {
        let exe = if self.mame_exe.trim().is_empty() {
            "mame.exe"
        } else {
            self.mame_exe.trim()
        };
        let p = PathBuf::from(exe);
        if p.is_absolute() {
            p
        } else {
            Path::new(&self.mame_dir).join(p)
        }
    }
    pub fn dir(&self) -> PathBuf {
        PathBuf::from(&self.mame_dir)
    }
}
