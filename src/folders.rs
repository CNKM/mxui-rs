//! Folder tree for the left rail (folder counts + custom folders), built from a single
//! sequential scan over `machines` and cached behind a cheap signature. Kept apart from the
//! HTTP layer in `api.rs`.

use crate::db::list_custom_folders;
use crate::AppState;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

fn node(id: &str, zh: &str, en: &str, count: i64) -> Value {
    json!({ "id": id, "zh": zh, "en": en, "count": count })
}

/// Group node whose count is the number of distinct machines in the group (not the sum of the
/// children, which double-counts a machine that appears under several children).
fn node_kids_count(id: &str, zh: &str, en: &str, kids: Vec<Value>, count: i64) -> Value {
    json!({ "id": id, "zh": zh, "en": en, "count": count, "children": kids })
}

/// One rail group row: the stable key (folder id `group:<key>`), its labels, and the SQL
/// predicate selecting every machine of the group (the union of its children). `None` means
/// the children already partition the whole library, i.e. the group is "all machines".
/// The same definition drives the rail (id, labels, count) and the list filter
/// (`build_where`), so a group can never be listed with one meaning and filtered with another.
pub struct GroupDef {
    pub key: &'static str,
    pub zh: &'static str,
    pub en: &'static str,
    pub pred: Option<&'static str>,
}

pub const GROUPS: &[GroupDef] = &[
    GroupDef { key: "type", zh: "机台类型", en: "Machine Type", pred: None },
    GroupDef { key: "dump", zh: "模拟状态", en: "Driver Status", pred: None },
    GroupDef {
        key: "flags",
        zh: "特性",
        en: "Features",
        pred: Some("(isbios<>0 OR has_chd<>0 OR has_sw<>0 OR savestate>=1 OR ismechanical<>0 OR has_sample<>0 OR isdevice<>0)"),
    },
    GroupDef { key: "clone", zh: "原版 / 克隆", en: "Original / Clone", pred: None },
    GroupDef { key: "manufacturer", zh: "厂商", en: "Manufacturer", pred: Some("manufacturer <> ''") },
    GroupDef { key: "source", zh: "驱动来源", en: "Source", pred: Some("sourcefile <> ''") },
    GroupDef { key: "year", zh: "年份", en: "Year", pred: Some("year <> ''") },
    GroupDef { key: "player", zh: "玩家人数", en: "Players", pred: Some("players > 0") },
    GroupDef { key: "display", zh: "显示类型", en: "Display", pred: Some("(disp_type <> '' OR disp_rotate > 0)") },
    GroupDef { key: "resolution", zh: "分辨率", en: "Resolution", pred: Some("disp_w > 0") },
    GroupDef { key: "refresh", zh: "刷新率", en: "Refresh rate", pred: Some("refresh >= 0.5") },
    GroupDef { key: "channel", zh: "声道数", en: "Channels", pred: Some("channels > 0") },
    GroupDef { key: "ctrl", zh: "控制器", en: "Controller", pred: Some("ctrl <> ''") },
    GroupDef { key: "cpu", zh: "CPU", en: "CPU", pred: Some("cpus <> ''") },
];

/// Resolve a `group:<key>` folder id to its definition.
pub fn group_def(id: &str) -> Option<&'static GroupDef> {
    let key = id.strip_prefix("group:")?;
    GROUPS.iter().find(|g| g.key == key)
}

/// Build a group node: id and labels come from the definition, the count is computed with the
/// very same predicate the list filter uses, so it always equals the list total.
fn group_node(key: &str, kids: Vec<Value>, c: &rusqlite::Connection, total: i64) -> Value {
    let g = match GROUPS.iter().find(|g| g.key == key) {
        Some(g) => g,
        None => return node(&format!("group:{}", key), key, key, 0),
    };
    let count = match g.pred {
        Some(p) => c
            .query_row(&format!("SELECT COUNT(*) FROM machines WHERE {}", p), [], |r| r.get::<_, i64>(0))
            .unwrap_or(0),
        None => total,
    };
    node_kids_count(&format!("group:{}", g.key), g.zh, g.en, kids, count)
}

fn top_counts(m: HashMap<String, i64>, limit: usize) -> Vec<(String, i64)> {
    let mut v: Vec<(String, i64)> = m.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v.truncate(limit);
    v
}

fn num_counts(m: HashMap<i64, i64>) -> Vec<(i64, i64)> {
    let mut v: Vec<(i64, i64)> = m.into_iter().collect();
    v.sort_by_key(|x| x.0);
    v
}

/// Signature of the `folders/*.ini` files (name + mtime) in the MAME folder.
pub fn folder_dir_sig(mame_dir: &std::path::Path) -> String {
    let dir = mame_dir.join("folders");
    let mut parts: Vec<String> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let p = e.path();
            let mt = std::fs::metadata(&p)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            parts.push(format!("{}:{}", p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), mt));
        }
    }
    parts.sort();
    parts.join(",")
}

/// Cache key of the folder tree: library build time, last audit time, favorites and the folder
/// ini files. Everything comes from one DB connection (see `Db::folders_fingerprint`).
pub fn folders_key(st: &Arc<AppState>, mame_dir: &std::path::Path) -> String {
    let (machines_at, audit_at, favorites) = st.db.folders_fingerprint();
    format!("{}|{}|{}|{}", machines_at, audit_at, favorites, folder_dir_sig(mame_dir))
}

/// Bump when the shape of the folder tree changes, so an old on-disk cache is ignored.
const CACHE_VERSION: &str = "v1";

fn disk_cache_path() -> std::path::PathBuf {
    crate::config::config_dir().join("folders_cache.json")
}

/// The persisted folder tree, only when it was written for the same fingerprint key.
fn load_disk_cache(key: &str) -> Option<Value> {
    let body = std::fs::read_to_string(disk_cache_path()).ok()?;
    let v: Value = serde_json::from_str(&body).ok()?;
    if v.get("version")?.as_str()? != CACHE_VERSION || v.get("key")?.as_str()? != key {
        return None;
    }
    Some(v.get("tree")?.clone())
}

/// Persist the folder tree so the next start does not have to scan `machines` again.
fn save_disk_cache(key: &str, tree: &Value) {
    let body = serde_json::json!({ "version": CACHE_VERSION, "key": key, "tree": tree });
    if let Ok(s) = serde_json::to_string(&body) {
        let _ = std::fs::write(disk_cache_path(), s);
    }
}

/// The folder tree for `key`: memory cache → on-disk cache (same fingerprint) → full scan.
/// The memory lock is held while building so the warm thread and the first `/api/folders`
/// request never run the same full-table scan twice in parallel.
pub fn get_folders(st: &Arc<AppState>, mame_dir: &std::path::Path, key: &str) -> Result<Value, String> {
    let mut g = crate::lock::lk(&st.folders_cache);
    if let Some((k, v)) = g.as_ref() {
        if k == key {
            return Ok(v.clone());
        }
    }
    if let Some(v) = load_disk_cache(key) {
        *g = Some((key.to_string(), v.clone()));
        return Ok(v);
    }
    let v = build_folders(st, mame_dir)?;
    save_disk_cache(key, &v);
    *g = Some((key.to_string(), v.clone()));
    Ok(v)
}

/// Warm the folder counts right after the server starts (the art indexes are warmed by
/// `spawn_art_warmer` once the library build is done, so they do not compete with it).
pub fn warm_caches(st: Arc<AppState>) {
    let mame_dir = crate::lock::rd(&st.cfg).dir();
    let key = folders_key(&st, &mame_dir);
    let _ = get_folders(&st, &mame_dir, &key);
}

/// Builds the whole folder tree from a single sequential pass over `machines`
/// (one table scan + Rust-side aggregation instead of ~25 SQL GROUP BY queries).
pub fn build_folders(st: &Arc<AppState>, mame_dir: &std::path::Path) -> Result<Value, String> {
    let c = st.db.conn().map_err(|e| e.to_string())?;
    let mut total = 0i64;
    let mut available = 0i64;
    let mut mtype_c: HashMap<i64, i64> = HashMap::new();
    let mut drv_c: HashMap<i64, i64> = HashMap::new();
    let (mut n_bios, mut n_chd, mut n_sw, mut n_ss, mut n_mech, mut n_sample, mut n_dev) =
        (0i64, 0i64, 0i64, 0i64, 0i64, 0i64, 0i64);
    let (mut n_orig, mut n_clone) = (0i64, 0i64);
    let mut mfr_c: HashMap<String, i64> = HashMap::new();
    let mut src_c: HashMap<String, i64> = HashMap::new();
    let mut year_c: HashMap<String, i64> = HashMap::new();
    let mut pl_c: HashMap<i64, i64> = HashMap::new();
    let mut disp_c: HashMap<String, i64> = HashMap::new();
    let mut rot_c: HashMap<i64, i64> = HashMap::new();
    let mut res_c: HashMap<String, i64> = HashMap::new();
    let mut refr_c: HashMap<i64, i64> = HashMap::new();
    let mut ch_c: HashMap<i64, i64> = HashMap::new();
    let mut ctrl_c: HashMap<String, i64> = HashMap::new();
    let mut cpu_c: HashMap<String, i64> = HashMap::new();
    let sql = "SELECT mtype,drv_status,isbios,has_chd,has_sw,savestate,ismechanical,has_sample,isdevice,cloneof,\
               manufacturer,sourcefile,year,players,disp_type,disp_rotate,disp_w,disp_h,refresh,channels,ctrl,cpus,available \
               FROM machines";
    {
        let mut stmt = c.prepare(sql).map_err(|e| e.to_string())?;
        let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
        loop {
            let r = match rows.next() {
                Ok(Some(r)) => r,
                Ok(None) => break,
                Err(e) => return Err(e.to_string()),
            };
                total += 1;
                let gi = |i: usize| -> i64 { r.get::<_, i64>(i).unwrap_or(0) };
                let gs = |i: usize| -> String { r.get::<_, String>(i).unwrap_or_default() };
                *mtype_c.entry(gi(0)).or_insert(0) += 1;
                *drv_c.entry(gi(1)).or_insert(0) += 1;
                if gi(2) != 0 {
                    n_bios += 1;
                }
                if gi(3) != 0 {
                    n_chd += 1;
                }
                if gi(4) != 0 {
                    n_sw += 1;
                }
                if gi(5) >= 1 {
                    n_ss += 1;
                }
                if gi(6) != 0 {
                    n_mech += 1;
                }
                if gi(7) != 0 {
                    n_sample += 1;
                }
                if gi(8) != 0 {
                    n_dev += 1;
                }
                if gs(9).is_empty() {
                    n_orig += 1;
                } else {
                    n_clone += 1;
                }
                let mfr = gs(10);
                if !mfr.is_empty() {
                    *mfr_c.entry(mfr).or_insert(0) += 1;
                }
                let src = gs(11);
                if !src.is_empty() {
                    let key = match src.find('/') {
                        Some(i) => src[..i].to_string(),
                        None => src,
                    };
                    *src_c.entry(key).or_insert(0) += 1;
                }
                let year = gs(12);
                if !year.is_empty() {
                    *year_c.entry(year).or_insert(0) += 1;
                }
                let pl = gi(13);
                if pl > 0 {
                    *pl_c.entry(pl).or_insert(0) += 1;
                }
                let dt = gs(14);
                if !dt.is_empty() {
                    *disp_c.entry(dt.clone()).or_insert(0) += 1;
                }
                let rot = gi(15);
                if rot > 0 {
                    *rot_c.entry(rot).or_insert(0) += 1;
                }
                let (dw, dh) = (gi(16), gi(17));
                if dw > 0 {
                    *res_c.entry(format!("{}x{}", dw, dh)).or_insert(0) += 1;
                }
                let rf: f64 = r.get::<_, f64>(18).unwrap_or(0.0);
                if rf > 0.0 {
                    let k = (rf + 0.5).floor() as i64;
                    if k > 0 {
                        *refr_c.entry(k).or_insert(0) += 1;
                    }
                }
                let ch = gi(19);
                if ch > 0 {
                    *ch_c.entry(ch).or_insert(0) += 1;
                }
                for t in gs(20).split(',').filter(|s| !s.is_empty()) {
                    *ctrl_c.entry(t.to_string()).or_insert(0) += 1;
                }
                for t in gs(21).split(';').filter(|s| !s.is_empty()) {
                    *cpu_c.entry(t.to_string()).or_insert(0) += 1;
                }
                if gi(22) != 0 {
                    available += 1;
                }
        }
    }
    let unavailable = total - available;
    let fav: i64 = c
        .query_row("SELECT COUNT(*) FROM machines WHERE name IN (SELECT name FROM favorites)", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;

    let mut top: Vec<Value> = Vec::new();
    top.push(node("all", "全部游戏", "All games", total));
    top.push(node("favorite", "收藏夹", "Favorites", fav));
    top.push(node("available", "ROM 完整", "ROM OK", available));
    top.push(node("unavailable", "ROM 不完整", "ROM incomplete", unavailable));

    let type_kids: Vec<Value> = num_counts(mtype_c)
        .into_iter()
        .map(|(mt, cnt)| {
            let (zh, en) = match mt {
                0 => ("街机", "Arcade"),
                1 => ("家用机", "Console"),
                2 => ("电脑/系统", "System"),
                _ => ("设备", "Device"),
            };
            node(&format!("type:{}", mt), zh, en, cnt)
        })
        .collect();
    top.push(group_node("type", type_kids, &c, total));

    let dump_kids: Vec<Value> = num_counts(drv_c)
        .into_iter()
        .map(|(ds, cnt)| {
            let (zh, en) = match ds {
                0 => ("完全可玩 (Good)", "Good"),
                1 => ("不完全 (Imperfect)", "Imperfect"),
                _ => ("初步模拟 (Preliminary)", "Preliminary"),
            };
            node(&format!("dump:{}", ds), zh, en, cnt)
        })
        .collect();
    top.push(group_node("dump", dump_kids, &c, total));

    let mut flags_kids = vec![
        node("bios", "BIOS", "BIOS", n_bios),
        node("chd", "含 CHD 硬盘", "Has CHD", n_chd),
        node("software", "软件列表", "Software list", n_sw),
        node("savestate", "支持存档", "Save state", n_ss),
        node("mechanical", "机械机台", "Mechanical", n_mech),
        node("sample", "含采样音效", "Samples", n_sample),
        node("device", "设备", "Devices", n_dev),
    ];
    flags_kids.sort_by(|a, b| b["count"].as_i64().unwrap_or(0).cmp(&a["count"].as_i64().unwrap_or(0)));
    top.push(group_node("flags", flags_kids, &c, total));

    let clone_kids = vec![
        node("clone:original", "原版", "Original", n_orig),
        node("clone:clone", "克隆版", "Clone", n_clone),
    ];
    top.push(group_node("clone", clone_kids, &c, total));

    let mfr_kids: Vec<Value> = top_counts(mfr_c, 400)
        .iter()
        .map(|(m, cnt)| node(&format!("manufacturer:{}", m), m, m, *cnt))
        .collect();
    top.push(group_node("manufacturer", mfr_kids, &c, total));

    let src_kids: Vec<Value> = top_counts(src_c, 200)
        .iter()
        .map(|(m, cnt)| node(&format!("source:{}", m), m, m, *cnt))
        .collect();
    top.push(group_node("source", src_kids, &c, total));

    let mut years: Vec<(String, i64)> = year_c.into_iter().collect();
    years.sort_by(|a, b| a.0.cmp(&b.0));
    let year_kids: Vec<Value> = years.iter().map(|(y, cnt)| node(&format!("year:{}", y), y, y, *cnt)).collect();
    top.push(group_node("year", year_kids, &c, total));

    let pl_kids: Vec<Value> = num_counts(pl_c)
        .iter()
        .filter(|(p, _)| *p > 0)
        .map(|(p, cnt)| node(&format!("player:{}", p), &format!("{} 人", p), &format!("{} player(s)", p), *cnt))
        .collect();
    top.push(group_node("player", pl_kids, &c, total));

    let mut disp_kids = Vec::new();
    for (t, cnt) in top_counts(disp_c, usize::MAX) {
        disp_kids.push(node(&format!("display:{}", t), &t, &t, cnt));
    }
    for (r, cnt) in num_counts(rot_c) {
        disp_kids.push(node(&format!("rotate:{}", r), &format!("旋转 {}", r), &format!("Rotate {}", r), cnt));
    }
    top.push(group_node("display", disp_kids, &c, total));

    let res_kids: Vec<Value> = top_counts(res_c, 80)
        .iter()
        .map(|(r, cnt)| node(&format!("res:{}", r), r, r, *cnt))
        .collect();
    top.push(group_node("resolution", res_kids, &c, total));

    let refr_kids: Vec<Value> = num_counts(refr_c)
        .iter()
        .filter(|(r, _)| *r > 0)
        .map(|(r, cnt)| node(&format!("refresh:{}", r), &format!("{} Hz", r), &format!("{} Hz", r), *cnt))
        .collect();
    top.push(group_node("refresh", refr_kids, &c, total));

    let ch_kids: Vec<Value> = num_counts(ch_c)
        .iter()
        .map(|(n, cnt)| node(&format!("channel:{}", n), &format!("{} 声道", n), &format!("{} ch", n), *cnt))
        .collect();
    top.push(group_node("channel", ch_kids, &c, total));

    let ctrl_kids: Vec<Value> = top_counts(ctrl_c, 60)
        .iter()
        .map(|(t, cnt)| node(&format!("ctrl:{}", t), t, t, *cnt))
        .collect();
    top.push(group_node("ctrl", ctrl_kids, &c, total));

    let cpu_kids: Vec<Value> = top_counts(cpu_c, 60)
        .iter()
        .map(|(t, cnt)| node(&format!("cpu:{}", t), t, t, *cnt))
        .collect();
    top.push(group_node("cpu", cpu_kids, &c, total));

    // custom folders: count the names against one in-memory name set (a single scan) instead of
    // running one lookup query per name (hundreds of folders x up to 2000 names)
    let customs = list_custom_folders(mame_dir);
    if !customs.is_empty() {
        let mut all_names: HashSet<String> = HashSet::new();
        if let Ok(mut stmt) = c.prepare("SELECT name FROM machines") {
            if let Ok(mut rows) = stmt.query([]) {
                while let Ok(Some(r)) = rows.next() {
                    if let Ok(n) = r.get::<_, String>(0) {
                        all_names.insert(n);
                    }
                }
            }
        }
        let mut kids = Vec::new();
        let mut union: HashSet<&str> = HashSet::new();
        for (stem, names) in &customs {
            let listed: Vec<&str> = names.iter().take(2000).map(|s| s.as_str()).filter(|n| all_names.contains(*n)).collect();
            union.extend(listed.iter().copied());
            kids.push(node(&format!("custom:{}", stem), stem, stem, listed.len() as i64));
        }
        // the group count is the union of every folder's names (a name may sit in several folders)
        top.push(node_kids_count("group:custom", "自定义文件夹", "Custom folders", kids, union.len() as i64));
    }

    Ok(json!({ "folders": top, "total": total, "favorites": st.db.favorites() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every group row on the rail must be resolvable from its folder id and carry both labels;
    /// this is the single definition the rail and the list filter share.
    #[test]
    fn group_defs_are_consistent() {
        let mut keys = std::collections::HashSet::new();
        for g in GROUPS {
            assert!(keys.insert(g.key), "duplicate group key: {}", g.key);
            assert!(!g.zh.is_empty() && !g.en.is_empty(), "group {} needs both labels", g.key);
            let id = format!("group:{}", g.key);
            let found = group_def(&id).expect("group id resolves");
            assert_eq!(found.key, g.key);
        }
        assert!(group_def("group:nope").is_none());
        assert!(group_def("all").is_none());
    }
}
