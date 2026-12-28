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

fn node_kids(id: &str, zh: &str, en: &str, kids: Vec<Value>) -> Value {
    let count: i64 = kids.iter().filter_map(|k| k.get("count").and_then(|c| c.as_i64())).sum();
    json!({ "id": id, "zh": zh, "en": en, "count": count, "children": kids })
}

/// Group node whose count is the number of distinct machines in the group (not the sum of the
/// children, which double-counts a machine that appears under several children).
fn node_kids_count(id: &str, zh: &str, en: &str, kids: Vec<Value>, count: i64) -> Value {
    json!({ "id": id, "zh": zh, "en": en, "count": count, "children": kids })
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

/// Warm the folder counts right after the server starts (the art indexes are warmed by
/// `spawn_art_warmer` once the library build is done, so they do not compete with it).
pub fn warm_caches(st: Arc<AppState>) {
    let mame_dir = st.cfg.read().unwrap().dir();
    let key = folders_key(&st, &mame_dir);
    let cached = st.folders_cache.lock().unwrap().as_ref().map(|(k, _)| k.clone());
    if cached.as_deref() != Some(key.as_str()) {
        let v = build_folders(&st, &mame_dir);
        *st.folders_cache.lock().unwrap() = Some((key, v));
    }
}

/// Builds the whole folder tree from a single sequential pass over `machines`
/// (one table scan + Rust-side aggregation instead of ~25 SQL GROUP BY queries).
pub fn build_folders(st: &Arc<AppState>, mame_dir: &std::path::Path) -> Value {
    let c = match st.db.conn() {
        Ok(c) => c,
        Err(_) => return json!({ "folders": [] }),
    };
    let mut total = 0i64;
    let mut available = 0i64;
    let mut mtype_c: HashMap<i64, i64> = HashMap::new();
    let mut drv_c: HashMap<i64, i64> = HashMap::new();
    let (mut n_bios, mut n_chd, mut n_sw, mut n_ss, mut n_mech, mut n_sample, mut n_dev) =
        (0i64, 0i64, 0i64, 0i64, 0i64, 0i64, 0i64);
    // distinct-machine counts of the groups whose children can overlap (one machine may have
    // several features / controllers / CPUs, and a display type plus a rotation)
    let (mut n_any_flag, mut n_any_disp, mut n_any_ctrl, mut n_any_cpu) = (0i64, 0i64, 0i64, 0i64);
    // distinct counts of the groups whose child list is truncated (top N) on the rail
    let (mut n_any_mfr, mut n_any_src, mut n_any_res) = (0i64, 0i64, 0i64);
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
    if let Ok(mut stmt) = c.prepare(sql) {
        if let Ok(mut rows) = stmt.query([]) {
            loop {
                let r = match rows.next() {
                    Ok(Some(r)) => r,
                    _ => break,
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
                if gi(2) != 0 || gi(3) != 0 || gi(4) != 0 || gi(5) >= 1 || gi(6) != 0 || gi(7) != 0 || gi(8) != 0 {
                    n_any_flag += 1;
                }
                if gs(9).is_empty() {
                    n_orig += 1;
                } else {
                    n_clone += 1;
                }
                let mfr = gs(10);
                if !mfr.is_empty() {
                    n_any_mfr += 1;
                    *mfr_c.entry(mfr).or_insert(0) += 1;
                }
                let src = gs(11);
                if !src.is_empty() {
                    n_any_src += 1;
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
                if !dt.is_empty() || rot > 0 {
                    n_any_disp += 1;
                }
                let (dw, dh) = (gi(16), gi(17));
                if dw > 0 {
                    n_any_res += 1;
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
                if gs(20).split(',').any(|s| !s.is_empty()) {
                    n_any_ctrl += 1;
                }
                if gs(21).split(';').any(|s| !s.is_empty()) {
                    n_any_cpu += 1;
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
    }
    let unavailable = total - available;
    let fav: i64 = c
        .query_row("SELECT COUNT(*) FROM machines WHERE name IN (SELECT name FROM favorites)", [], |r| r.get(0))
        .unwrap_or(0);

    let mut top: Vec<Value> = Vec::new();
    top.push(node("all", "全部游戏", "All games", total));
    top.push(node("favorite", "收藏夹", "Favorites", fav));
    top.push(node("available", "可运行 (ROM 完整)", "Available", available));
    top.push(node("unavailable", "缺少 ROM", "Unavailable", unavailable));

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
    top.push(node_kids("group:type", "机台类型", "Machine Type", type_kids));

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
    top.push(node_kids("group:dump", "模拟状态", "Driver Status", dump_kids));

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
    top.push(node_kids_count("group:flags", "特性", "Features", flags_kids, n_any_flag));

    let clone_kids = vec![
        node("clone:original", "原版", "Original", n_orig),
        node("clone:clone", "克隆版", "Clone", n_clone),
    ];
    top.push(node_kids("group:clone", "原版 / 克隆", "Original / Clone", clone_kids));

    let mfr_kids: Vec<Value> = top_counts(mfr_c, 400)
        .iter()
        .map(|(m, cnt)| node(&format!("manufacturer:{}", m), m, m, *cnt))
        .collect();
    top.push(node_kids_count("group:manufacturer", "厂商", "Manufacturer", mfr_kids, n_any_mfr));

    let src_kids: Vec<Value> = top_counts(src_c, 200)
        .iter()
        .map(|(m, cnt)| node(&format!("source:{}", m), m, m, *cnt))
        .collect();
    top.push(node_kids_count("group:source", "驱动来源", "Source", src_kids, n_any_src));

    let mut years: Vec<(String, i64)> = year_c.into_iter().collect();
    years.sort_by(|a, b| a.0.cmp(&b.0));
    let year_kids: Vec<Value> = years.iter().map(|(y, cnt)| node(&format!("year:{}", y), y, y, *cnt)).collect();
    top.push(node_kids("group:year", "年份", "Year", year_kids));

    let pl_kids: Vec<Value> = num_counts(pl_c)
        .iter()
        .filter(|(p, _)| *p > 0)
        .map(|(p, cnt)| node(&format!("player:{}", p), &format!("{} 人", p), &format!("{} player(s)", p), *cnt))
        .collect();
    top.push(node_kids("group:player", "玩家人数", "Players", pl_kids));

    let mut disp_kids = Vec::new();
    for (t, cnt) in top_counts(disp_c, usize::MAX) {
        disp_kids.push(node(&format!("display:{}", t), &t, &t, cnt));
    }
    for (r, cnt) in num_counts(rot_c) {
        disp_kids.push(node(&format!("rotate:{}", r), &format!("旋转 {}", r), &format!("Rotate {}", r), cnt));
    }
    top.push(node_kids_count("group:display", "显示类型", "Display", disp_kids, n_any_disp));

    let res_kids: Vec<Value> = top_counts(res_c, 80)
        .iter()
        .map(|(r, cnt)| node(&format!("res:{}", r), r, r, *cnt))
        .collect();
    top.push(node_kids_count("group:resolution", "分辨率", "Resolution", res_kids, n_any_res));

    let refr_kids: Vec<Value> = num_counts(refr_c)
        .iter()
        .filter(|(r, _)| *r > 0)
        .map(|(r, cnt)| node(&format!("refresh:{}", r), &format!("{} Hz", r), &format!("{} Hz", r), *cnt))
        .collect();
    top.push(node_kids("group:refresh", "刷新率", "Refresh rate", refr_kids));

    let ch_kids: Vec<Value> = num_counts(ch_c)
        .iter()
        .map(|(n, cnt)| node(&format!("channel:{}", n), &format!("{} 声道", n), &format!("{} ch", n), *cnt))
        .collect();
    top.push(node_kids("group:channel", "声道数", "Channels", ch_kids));

    let ctrl_kids: Vec<Value> = top_counts(ctrl_c, 60)
        .iter()
        .map(|(t, cnt)| node(&format!("ctrl:{}", t), t, t, *cnt))
        .collect();
    top.push(node_kids_count("group:ctrl", "控制器", "Controller", ctrl_kids, n_any_ctrl));

    let cpu_kids: Vec<Value> = top_counts(cpu_c, 60)
        .iter()
        .map(|(t, cnt)| node(&format!("cpu:{}", t), t, t, *cnt))
        .collect();
    top.push(node_kids_count("group:cpu", "CPU", "CPU", cpu_kids, n_any_cpu));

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
        for (stem, names) in customs {
            let cnt = names.iter().take(2000).filter(|n| all_names.contains(n.as_str())).count() as i64;
            kids.push(node(&format!("custom:{}", stem), &stem, &stem, cnt));
        }
        top.push(node_kids("group:custom", "自定义文件夹", "Custom folders", kids));
    }

    json!({ "folders": top, "total": total, "favorites": st.db.favorites() })
}
