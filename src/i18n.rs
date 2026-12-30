//! Interface language. The language files live in `<data dir>/lang/zh.json` and `en.json`
//! (flat JSON: Chinese source text -> translated text). The defaults are embedded in the
//! executable and written to data/lang on first start; a file on disk overrides the embedded
//! defaults key by key, so the files can be edited and keys added by an update still resolve.

use serde_json::Value;
use std::collections::HashMap;
use std::sync::RwLock;

const ZH_DEFAULT: &str = include_str!("../lang/zh.json");
const EN_DEFAULT: &str = include_str!("../lang/en.json");

struct Lang {
    code: &'static str,
    map: HashMap<String, String>,
    /// prebuilt `/api/lang.js` body (the dictionary is large; build it once per language change)
    js: String,
}

static CUR: RwLock<Option<Lang>> = RwLock::new(None);

pub fn norm(code: &str) -> &'static str {
    if code == "en" {
        "en"
    } else {
        "zh"
    }
}

fn parse(s: &str) -> HashMap<String, String> {
    serde_json::from_str::<HashMap<String, String>>(s).unwrap_or_default()
}

fn dict_for(code: &str) -> HashMap<String, String> {
    let mut m = parse(if code == "en" { EN_DEFAULT } else { ZH_DEFAULT });
    let p = crate::config::config_dir().join("lang").join(format!("{}.json", code));
    if let Ok(s) = std::fs::read_to_string(&p) {
        for (k, v) in parse(&s) {
            m.insert(k, v);
        }
    }
    m
}

/// Write the default language files to `<data dir>/lang` when missing (an existing file is
/// left alone so user edits survive).
pub fn ensure_files() {
    let dir = crate::config::config_dir().join("lang");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    for (name, body) in [("zh.json", ZH_DEFAULT), ("en.json", EN_DEFAULT)] {
        let p = dir.join(name);
        if !p.is_file() {
            let _ = std::fs::write(&p, body);
        }
    }
}

pub fn set_lang(cfg_code: &str) {
    let code = norm(cfg_code);
    let map = dict_for(code);
    let mut d = serde_json::Map::new();
    for (k, v) in &map {
        d.insert(k.clone(), Value::String(v.clone()));
    }
    let body = Value::Object(serde_json::Map::from_iter([
        ("code".to_string(), Value::String(code.to_string())),
        ("dict".to_string(), Value::Object(d)),
    ]));
    let js = format!("window.__LANG = {};", body);
    if let Ok(mut g) = CUR.write() {
        *g = Some(Lang { code, map, js });
    }
}

fn ensure() {
    let loaded = CUR.read().map(|g| g.is_some()).unwrap_or(false);
    if !loaded {
        let cfg = crate::config::load().0;
        set_lang(&cfg.lang);
    }
}

/// Translate a Chinese source text into the current interface language.
pub fn t(key: &str) -> String {
    ensure();
    if let Ok(g) = CUR.read() {
        if let Some(l) = g.as_ref() {
            if l.code == "zh" {
                return key.to_string();
            }
            if let Some(v) = l.map.get(key) {
                return v.clone();
            }
        }
    }
    key.to_string()
}

/// The script served at `/api/lang.js`: `window.__LANG = { code, dict }`.
pub fn lang_js() -> String {
    ensure();
    if let Ok(g) = CUR.read() {
        if let Some(l) = g.as_ref() {
            return l.js.clone();
        }
    }
    String::from("window.__LANG = { code: \"zh\", dict: {} };")
}

/// `tr!("中文源文", args...)`: translate and fill the `{}` placeholders in order.
#[macro_export]
macro_rules! tr {
    ($key:expr) => {
        $crate::i18n::t($key)
    };
    ($key:expr, $($arg:expr),+ $(,)?) => {{
        let mut s = $crate::i18n::t($key);
        $( if let Some(i) = s.find("{}") { s.replace_range(i..i + 2, &format!("{}", $arg)); } )+
        s
    }};
}
