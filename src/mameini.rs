use serde_json::{json, Value};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct IniLine {
    pub raw: String,
    pub key: Option<String>,
    pub value: Option<String>,
    pub section: Option<String>,
}

pub struct MameIni {
    pub path: PathBuf,
    pub lines: Vec<IniLine>,
}

fn strip_quotes(v: &str) -> String {
    let t = v.trim();
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        t[1..t.len() - 1].to_string()
    } else {
        t.to_string()
    }
}

fn format_value(key: &str, val: &str) -> String {
    let need_quote = val.is_empty()
        || val.contains(' ')
        || val.contains(';')
        || val.contains('#')
        || val.starts_with('"');
    let v = if need_quote { format!("\"{}\"", val.replace('"', "")) } else { val.to_string() };
    // MAME's own style: key padded to column 26
    let mut s = key.to_string();
    if s.len() < 26 {
        s.push_str(&" ".repeat(26 - s.len()));
    } else {
        s.push(' ');
    }
    s.push_str(&v);
    s
}

impl MameIni {
    pub fn load(path: &Path) -> Self {
        let mut lines = Vec::new();
        let mut cur_section: Option<String> = None;
        if let Ok(text) = std::fs::read_to_string(path) {
            let text = text.trim_start_matches('\u{feff}');
            for raw in text.lines() {
                let trimmed = raw.trim();
                let mut key = None;
                let mut value = None;
                let mut section = None;
                if trimmed.starts_with('#') {
                    let h = trimmed.trim_start_matches('#').trim();
                    let has_alpha = h.chars().any(|c| c.is_ascii_alphabetic());
                    let all_upper = h.chars().filter(|c| c.is_ascii_alphabetic()).all(|c| c.is_ascii_uppercase());
                    if h.len() > 3 && has_alpha && all_upper {
                        cur_section = Some(h.to_string());
                    }
                } else if !trimmed.is_empty() {
                    let mut it = trimmed.splitn(2, char::is_whitespace);
                    if let Some(k) = it.next() {
                        if !k.is_empty() && !k.starts_with('#') && !k.starts_with('[') {
                            let v = it.next().unwrap_or("").trim();
                            key = Some(k.to_string());
                            value = Some(strip_quotes(v));
                            section = cur_section.clone();
                        }
                    }
                }
                lines.push(IniLine { raw: raw.to_string(), key, value, section });
            }
        }
        MameIni { path: path.to_path_buf(), lines }
    }

    pub fn get(&self, key: &str) -> Option<String> {
        self.lines
            .iter()
            .find(|l| l.key.as_deref() == Some(key))
            .and_then(|l| l.value.clone())
    }

    pub fn set(&mut self, key: &str, value: &str) -> bool {
        for l in self.lines.iter_mut() {
            if l.key.as_deref() == Some(key) {
                l.value = Some(value.to_string());
                l.raw = format_value(key, value);
                return true;
            }
        }
        false
    }

    /// Update an existing option, or append a new line when the key is not in the file yet.
    pub fn set_or_add(&mut self, key: &str, value: &str) {
        if self.set(key, value) {
            return;
        }
        self.lines.push(IniLine {
            raw: format_value(key, value),
            key: Some(key.to_string()),
            value: Some(value.to_string()),
            section: None,
        });
    }

    pub fn save(&self) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let mut out = String::new();
        for l in &self.lines {
            out.push_str(&l.raw);
            out.push_str("\r\n");
        }
        std::fs::write(&self.path, out)
    }

    pub fn to_json(&self) -> Value {
        let mut sections: Vec<Value> = Vec::new();
        let mut cur_name = String::new();
        let mut cur_opts: Vec<Value> = Vec::new();
        for l in &self.lines {
            if let Some(k) = &l.key {
                if let Some(sec) = &l.section {
                    if *sec != cur_name {
                        if !cur_name.is_empty() || !cur_opts.is_empty() {
                            sections.push(json!({ "name": cur_name, "options": std::mem::take(&mut cur_opts) }));
                        }
                        cur_name = sec.clone();
                    }
                }
                let v = l.value.clone().unwrap_or_default();
                cur_opts.push(json!({ "key": k, "value": v }));
            }
        }
        if !cur_name.is_empty() || !cur_opts.is_empty() {
            sections.push(json!({ "name": cur_name, "options": cur_opts }));
        }
        json!({ "path": self.path.to_string_lossy(), "exists": self.path.is_file(), "sections": sections })
    }

    pub fn resolve_list(&self, key: &str, mame_dir: &Path) -> Vec<PathBuf> {
        resolve_paths(&self.get(key).unwrap_or_default(), mame_dir)
    }
}

/// Resolve a `;` separated MAME path list (multipath option) against the MAME folder.
pub fn resolve_paths(value: &str, mame_dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for seg in value.split(';') {
        let s = seg.trim();
        if s.is_empty() {
            continue;
        }
        let p = PathBuf::from(s);
        out.push(if p.is_absolute() { p } else { mame_dir.join(p) });
    }
    out
}

/// Load MAME's UI options file (`ui.ini`); it uses the same `key value` format as `mame.ini`.
/// Newer MAME releases keep the image directory options there (`titles_directory`,
/// `cabinets_directory`, ...) and the search path list (`historypath`).
pub fn load_ui(mame_dir: &Path) -> MameIni {
    MameIni::load(&mame_dir.join("ui.ini"))
}

/// First existing `name` inside one of `dirs`.
pub fn find_file(dirs: &[PathBuf], name: &str) -> Option<PathBuf> {
    dirs.iter().map(|d| d.join(name)).find(|p| p.is_file())
}

/// Directories searched for DAT / history files (`mameinfo.dat`, `history.xml`, ...):
/// `ui.ini` `historypath` (MAME's default `history;dats;.`), or the classic `history`, `dats`
/// and the MAME folder itself when the option is missing.
pub fn history_dirs(mame_dir: &Path) -> Vec<PathBuf> {
    let mut dirs = resolve_paths(&load_ui(mame_dir).get("historypath").unwrap_or_default(), mame_dir);
    if dirs.is_empty() {
        dirs.push(mame_dir.join("history"));
        dirs.push(mame_dir.join("dats"));
        dirs.push(mame_dir.to_path_buf());
    }
    dirs
}



#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mxui-rs-ini-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.join("ui.ini")
    }

    #[test]
    fn set_or_add_appends_a_missing_key_and_keeps_other_lines() {
        let p = temp_file("add");
        std::fs::write(&p, "# UI MISC OPTIONS\nhistorypath              G:\\roms\\history\n").unwrap();
        let mut ini = MameIni::load(&p);
        assert_eq!(ini.get("system_names"), None);
        ini.set_or_add("system_names", "mame_cn.lst");
        ini.save().unwrap();
        let back = MameIni::load(&p);
        assert_eq!(back.get("system_names").as_deref(), Some("mame_cn.lst"));
        assert_eq!(back.get("historypath").as_deref(), Some("G:\\roms\\history"));
        assert!(std::fs::read_to_string(&p).unwrap().contains("# UI MISC OPTIONS"));
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn set_or_add_updates_an_existing_key_in_place() {
        let p = temp_file("upd");
        std::fs::write(&p, "system_names              old.lst\nhistorypath              dats\n").unwrap();
        let mut ini = MameIni::load(&p);
        ini.set_or_add("system_names", "new.lst");
        ini.save().unwrap();
        let back = MameIni::load(&p);
        assert_eq!(back.get("system_names").as_deref(), Some("new.lst"));
        assert_eq!(back.get("historypath").as_deref(), Some("dats"));
        let text = std::fs::read_to_string(&p).unwrap();
        assert_eq!(text.matches("system_names").count(), 1);
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn empty_value_is_written_quoted_and_reads_back_empty() {
        let p = temp_file("empty");
        std::fs::write(&p, "system_names              mame_cn.lst\n").unwrap();
        let mut ini = MameIni::load(&p);
        ini.set_or_add("system_names", "");
        ini.save().unwrap();
        assert_eq!(MameIni::load(&p).get("system_names").as_deref(), Some(""));
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }
}
