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
    /// 列表排序方式（顶栏下拉的 value）：下次启动沿用上一次的选择
    pub sort: String,
    /// 排序方向："asc" / "desc"；空 = 跟随排序字段的自然方向（下次启动恢复用户上次的选择）
    pub sort_dir: String,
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
    /// 全局排除的筛选分类 id（左侧栏的 ⊘）：这些分类永远不会出现在列表 / 随机里
    pub excluded: Vec<String>,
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
            sort: "desc".to_string(),
            sort_dir: String::new(),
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
            excluded: Vec::new(),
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
        // 排序方式：只接受界面提供的排序键，其余（旧配置缺失 / 手改错值）回退到默认「按名称排序」
        if !matches!(
            self.sort.as_str(),
            "desc"
                | "localized"
                | "name"
                | "year"
                | "manufacturer"
                | "driver"
                | "roms"
                | "chd"
                | "players"
                | "source"
                | "plays"
                | "rating"
        ) {
            self.sort = "desc".to_string();
        }
        // 排序方向：只接受 asc / desc；空或其它值 = 跟随排序字段的自然方向
        if !matches!(self.sort_dir.as_str(), "asc" | "desc") {
            self.sort_dir.clear();
        }
        if self.lang != "en" {
            self.lang = "zh".to_string();
        }
        // 排除分类：去空白、去重、丢弃过长/空项，最多 64 个
        let mut ex: Vec<String> = Vec::new();
        for raw in self.excluded.drain(..) {
            let s = raw.trim().to_string();
            if s.is_empty() || s.len() > 200 || ex.iter().any(|x| x == &s) {
                continue;
            }
            ex.push(s);
            if ex.len() >= 64 {
                break;
            }
        }
        self.excluded = ex;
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

/// A startup problem with config.json: `kind` = "parse" (invalid JSON) or "read" (I/O error),
/// `detail` = backup file name / error text (shown by the UI once).
#[derive(Clone, serde::Serialize)]
pub struct ConfigWarning {
    pub kind: String,
    pub detail: String,
}

pub fn load() -> (Config, Option<ConfigWarning>) {
    load_from(&config_path())
}

/// Load a config file. A file that exists but cannot be parsed is renamed to
/// `config.json.bak-<unix time>` first, so the default config written at startup never
/// overwrites the user's original settings.
fn load_from(path: &Path) -> (Config, Option<ConfigWarning>) {
    match std::fs::read_to_string(path) {
        Ok(s) => match parse_config(&s) {
            Some(c) => (c, None),
            None => {
                let bak = path.with_file_name(format!("config.json.bak-{}", crate::db::now_secs()));
                let detail = match std::fs::rename(path, &bak) {
                    Ok(_) => bak.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
                    Err(e) => {
                        crate::logging::log(format!("config backup failed: {}", e));
                        format!("{}: {}", path.to_string_lossy(), e)
                    }
                };
                crate::logging::log(format!("config.json is not valid JSON; original kept as {}", detail));
                (Config::default(), Some(ConfigWarning { kind: "parse".into(), detail }))
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Config::default(), None),
        Err(e) => {
            crate::logging::log(format!("config.json read failed: {}", e));
            (Config::default(), Some(ConfigWarning { kind: "read".into(), detail: e.to_string() }))
        }
    }
}

/// Parse a config.json string: fill defaults for missing fields, normalize out-of-range values
/// and migrate old configs (no `names_list` key -> reuse the name list already in the MAME dir).
fn parse_config(s: &str) -> Option<Config> {
    let v = serde_json::from_str::<serde_json::Value>(s).ok()?;
    let mut c = serde_json::from_value::<Config>(v.clone()).ok()?;
    c.normalize();
    if v.get("names_list").is_none() && c.names_list.is_empty() {
        c.names_list = detect_names_list(&c.mame_dir);
    }
    Some(c)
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


#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mxui-rs-cfg-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn missing_fields_use_defaults_and_values_normalize() {
        let c = parse_config(r#"{"lang":"fr","view":"weird","icon_size":9999}"#).unwrap();
        assert_eq!(c.lang, "zh");
        assert_eq!(c.view, "list");
        assert_eq!(c.icon_size, ICON_MAX);
        assert_eq!(c.mame_exe, "mame.exe");
        assert_eq!(c.port, 17890);
    }

    #[test]
    fn sort_is_kept_and_unknown_values_fall_back() {
        let c = parse_config(r#"{"sort":"year"}"#).unwrap();
        assert_eq!(c.sort, "year");
        let c = parse_config(r#"{"sort":"rating"}"#).unwrap();
        assert_eq!(c.sort, "rating");
        let c = parse_config(r#"{"sort":"year","sort_dir":"asc"}"#).unwrap();
        assert_eq!(c.sort_dir, "asc");
        let c = parse_config(r#"{"sort_dir":"desc"}"#).unwrap();
        assert_eq!(c.sort_dir, "desc");
        let c = parse_config(r#"{"sort_dir":"sideways"}"#).unwrap();
        assert_eq!(c.sort_dir, "");
        // missing in an old config -> default; garbage -> default
        let c = parse_config(r#"{}"#).unwrap();
        assert_eq!(c.sort, "desc");
        let c = parse_config(r#"{"sort":"evil; DROP TABLE"}"#).unwrap();
        assert_eq!(c.sort, "desc");
    }

    #[test]
    fn invalid_json_falls_back_to_default() {
        assert!(parse_config("{not json").is_none());
        assert!(parse_config("[1,2]").is_none()); // an array is not a Config
    }

    #[test]
    fn old_config_without_names_list_detects_the_file_in_the_mame_dir() {
        let d = temp_dir("mig");
        std::fs::write(d.join("mame_cn.lst"), "x").unwrap();
        let json = format!(r#"{{"mame_dir":{:?}}}"#, d.to_string_lossy().replace('\\', "\\\\"));
        let c = parse_config(&json).unwrap();
        assert_eq!(c.names_list, "mame_cn.lst");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn corrupt_config_is_backed_up_before_defaults_are_used() {
        let d = temp_dir("corrupt");
        let p = d.join("config.json");
        std::fs::write(&p, "{not json").unwrap();
        let (c, w) = load_from(&p);
        assert_eq!(c.port, 17890);
        let w = w.expect("warning");
        assert_eq!(w.kind, "parse");
        assert!(w.detail.starts_with("config.json.bak-"));
        assert!(d.join(&w.detail).is_file(), "backup keeps the original bytes");
        assert_eq!(std::fs::read_to_string(d.join(&w.detail)).unwrap(), "{not json");
        // a missing file is the normal first start: no warning, no backup
        let (c2, w2) = load_from(&d.join("missing.json"));
        assert_eq!(c2.port, 17890);
        assert!(w2.is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn excluded_list_is_trimmed_deduped_and_capped() {
        let mut raw: Vec<String> = vec![" type:1 ".into(), "".into(), "type:1".into(), "x".repeat(300)];
        raw.extend((0..80).map(|i| format!("dump:{}", i)));
        let json = serde_json::to_string(&serde_json::json!({ "excluded": raw })).unwrap();
        let c = parse_config(&json).unwrap();
        assert_eq!(c.excluded[0], "type:1");
        assert!(!c.excluded.iter().any(|s| s.is_empty() || s.len() > 200));
        assert_eq!(c.excluded.len(), 64);
    }

    #[test]
    fn names_list_in_config_is_never_overwritten_by_migration() {
        let d = temp_dir("keep");
        std::fs::write(d.join("mame_cn.lst"), "x").unwrap();
        let json = format!(
            r#"{{"mame_dir":{:?},"names_list":""}}"#,
            d.to_string_lossy().replace('\\', "\\\\")
        );
        let c = parse_config(&json).unwrap();
        assert_eq!(c.names_list, "");
        let _ = std::fs::remove_dir_all(&d);
    }
}
