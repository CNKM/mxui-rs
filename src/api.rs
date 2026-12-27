use crate::art;
use crate::config::{self, Config};
use crate::db::{list_custom_folders, read_folder_file, GamesQuery};
use crate::mameini::MameIni;
use crate::run::{self, RunOpts};
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use rust_embed::RustEmbed;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use crate::AppState;

#[derive(RustEmbed)]
#[folder = "web/"]
struct Assets;

fn mime_by_path(p: &str) -> &'static str {
    let l = p.to_ascii_lowercase();
    if l.ends_with(".html") {
        "text/html; charset=utf-8"
    } else if l.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if l.ends_with(".js") {
        "text/javascript; charset=utf-8"
    } else if l.ends_with(".svg") {
        "image/svg+xml"
    } else if l.ends_with(".png") {
        "image/png"
    } else if l.ends_with(".ico") {
        "image/x-icon"
    } else if l.ends_with(".json") {
        "application/json"
    } else {
        "application/octet-stream"
    }
}

fn err_json(code: StatusCode, msg: impl Into<String>) -> Response {
    (code, Json(json!({ "ok": false, "error": msg.into() }))).into_response()
}

async fn index() -> Response {
    match Assets::get("index.html") {
        Some(f) => Response::builder()
            .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
            .header(header::CACHE_CONTROL, "no-cache")
            .body(Body::from(f.data.into_owned()))
            .unwrap(),
        None => err_json(StatusCode::NOT_FOUND, "index.html missing"),
    }
}

async fn static_file(Path(path): Path<String>) -> Response {
    let p = path.trim_start_matches('/');
    match Assets::get(p) {
        Some(f) => Response::builder()
            .header(header::CONTENT_TYPE, mime_by_path(p))
            .header(header::CACHE_CONTROL, "no-cache")
            .body(Body::from(f.data.into_owned()))
            .unwrap(),
        None => err_json(StatusCode::NOT_FOUND, "not found"),
    }
}

async fn api_state(State(st): State<Arc<AppState>>) -> Json<Value> {
    let cfg = st.cfg.read().unwrap().clone();
    let prog = st.progress.lock().unwrap().clone();
    let running = st.run.current.lock().unwrap().as_ref().map(|r| {
        json!({ "name": r.name, "pid": r.pid, "started": r.started, "args": r.args })
    });
    let last_exit = st.run.last_exit.lock().unwrap().clone();
    let db = &st.db;
    let list_stats = db.list_stats();
    Json(json!({
        "version": config::VERSION,
        "config_dir": config::config_dir().to_string_lossy(),
        "config": cfg,
        "mame_dir": cfg.mame_dir,
        "mame_ini": PathBuf::from(&cfg.mame_dir).join("mame.ini").is_file(),
        "mame_exe": cfg.mame_exe_path().to_string_lossy(),
        "mame_exe_exists": cfg.mame_exe_path().is_file(),
        "build": db.get_meta("build").unwrap_or_default(),
        "machine_count": db.machine_count(),
        "machines_at": db.get_meta("machines_at").unwrap_or_default(),
        "audit_at": db.get_meta("audit_at").unwrap_or_default(),
        "audit_summary": db.get_meta("audit_summary").and_then(|s| serde_json::from_str::<Value>(&s).ok()),
        "dats": {
            "mameinfo": db.dat_count("mameinfo"),
            "command": db.dat_count("command"),
            "gameinit": db.dat_count("gameinit"),
            "history": db.dat_count("history"),
            "scores": db.dat_count("scores"),
            "story": db.dat_count("story"),
            "sysinfo": db.dat_count("sysinfo"),
        },
        "progress": prog,
        "busy": st.busy.load(Ordering::Relaxed),
        "running": running,
        "last_exit": last_exit,
        "favorites": db.favorites().len(),
        "plays": list_stats.0,
        "played": list_stats.1,
        "rating": {
            "rated": list_stats.2,
            "avg": if list_stats.2 > 0 { (list_stats.3 as f64 / list_stats.2 as f64 * 10.0).round() / 10.0 } else { 0.0 },
        },
    }))
}

#[derive(Deserialize, Default)]
struct GamesParams {
    folder: Option<String>,
    q: Option<String>,
    mt: Option<i64>,
    rt: Option<i64>,
    ds: Option<i64>,
    ct: Option<i64>,
    me: Option<i64>,
    st: Option<i64>,
    chd: Option<i64>,
    sort: Option<String>,
    asc: Option<String>,
    offset: Option<i64>,
    limit: Option<i64>,
    total: Option<i64>,
}

/// Resolve a folder id for queries: `custom:<name>` becomes folder "all" plus the explicit
/// name list from `folders/<name>.ini`; every other id is passed through unchanged.
fn resolve_folder(st: &Arc<AppState>, folder: &str) -> (String, Option<Vec<String>>) {
    if let Some(cf) = folder.strip_prefix("custom:") {
        let mame_dir = st.cfg.read().unwrap().dir();
        let path = mame_dir.join("folders").join(format!("{}.ini", cf));
        ("all".to_string(), Some(read_folder_file(&path)))
    } else {
        (folder.to_string(), None)
    }
}

async fn api_games(State(st): State<Arc<AppState>>, Query(p): Query<GamesParams>) -> Response {
    let raw_folder = p.folder.unwrap_or_else(|| "all".into());
    let (folder, names) = resolve_folder(&st, &raw_folder);
    let q = GamesQuery {
        folder,
        q: p.q.unwrap_or_default(),
        mt: p.mt,
        rt: p.rt,
        ds: p.ds,
        ct: p.ct,
        me: p.me,
        st: p.st,
        chd: p.chd,
        sort: p.sort.unwrap_or_else(|| "desc".into()),
        asc: p.asc.map(|v| v == "1" || v == "true").unwrap_or(true),
        offset: p.offset.unwrap_or(0),
        limit: p.limit.unwrap_or(100),
        total: p.total,
        names,
    };
    match st.db.query_games(&q) {
        Ok((total, rows)) => Json(json!({ "total": total, "rows": rows })).into_response(),
        Err(e) => err_json(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn api_game(State(st): State<Arc<AppState>>, Path(name): Path<String>) -> Response {
    match st.db.machine_detail(&name) {
        Ok(Some(mut v)) => {
            let fav = st.db.favorites().contains(&name);
            if let Some(o) = v.as_object_mut() {
                o.insert("favorite".into(), json!(fav));
            }
            Json(v).into_response()
        }
        Ok(None) => err_json(StatusCode::NOT_FOUND, "machine not found"),
        Err(e) => err_json(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn api_game_info(State(st): State<Arc<AppState>>, Path(name): Path<String>) -> Json<Value> {
    Json(st.db.machine_info(&name))
}

async fn api_game_art(State(st): State<Arc<AppState>>, Path(name): Path<String>) -> Json<Value> {
    let art = st.art.read().unwrap();
    let kinds: Vec<Value> = art
        .available(&name)
        .into_iter()
        .map(|k| json!({ "kind": k, "count": art.count(k, &name) }))
        .collect();
    Json(json!({ "kinds": kinds }))
}

async fn api_art(
    State(st): State<Arc<AppState>>,
    Path((kind, name)): Path<(String, String)>,
) -> Response {
    art_response(&st, &kind, &name, 0)
}

async fn api_art_idx(
    State(st): State<Arc<AppState>>,
    Path((kind, name, idx)): Path<(String, String, u32)>,
) -> Response {
    art_response(&st, &kind, &name, idx)
}

fn art_response(st: &Arc<AppState>, kind: &str, name: &str, idx: u32) -> Response {
    if !art::is_kind(kind) {
        return err_json(StatusCode::NOT_FOUND, "bad kind");
    }
    let got = {
        let art = st.art.read().unwrap();
        art.get(kind, name, idx)
    };
    match got {
        Some((bytes, mime)) => Response::builder()
            .header(header::CONTENT_TYPE, mime)
            .header(header::CACHE_CONTROL, "public, max-age=86400")
            .body(Body::from(bytes))
            .unwrap(),
        None => err_json(StatusCode::NOT_FOUND, "no art"),
    }
}

fn node(id: &str, zh: &str, en: &str, count: i64) -> Value {
    json!({ "id": id, "zh": zh, "en": en, "count": count })
}

fn node_kids(id: &str, zh: &str, en: &str, kids: Vec<Value>) -> Value {
    let count: i64 = kids.iter().filter_map(|k| k.get("count").and_then(|c| c.as_i64())).sum();
    json!({ "id": id, "zh": zh, "en": en, "count": count, "children": kids })
}

fn folder_dir_sig(mame_dir: &std::path::Path) -> String {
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

fn folders_key(st: &Arc<AppState>, mame_dir: &std::path::Path) -> String {
    format!(
        "{}|{}|{}|{}",
        st.db.get_meta("machines_at").unwrap_or_default(),
        st.db.get_meta("audit_at").unwrap_or_default(),
        st.db.favorites().join(","),
        folder_dir_sig(mame_dir)
    )
}

async fn api_folders(State(st): State<Arc<AppState>>) -> Json<Value> {
    let mame_dir = st.cfg.read().unwrap().dir();
    let key = folders_key(&st, &mame_dir);
    if let Some((k, v)) = st.folders_cache.lock().unwrap().as_ref() {
        if *k == key {
            return Json(v.clone());
        }
    }
    let v = build_folders(&st, &mame_dir);
    *st.folders_cache.lock().unwrap() = Some((key, v.clone()));
    Json(v)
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

/// Warm the art indexes one at a time on a background thread, but only after the library build
/// has finished (a running build is not disturbed; a rebuild stops the warm loop and the
/// completion handler starts a fresh one). The thread then stays as a janitor that drops
/// indexes idle for `IDLE_EVICT`.
pub fn spawn_art_warmer(st: Arc<AppState>) {
    let gen = st.art_warm_gen.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        // wait for the initial build (listxml import / audit) to finish first
        loop {
            if st.art_warm_gen.load(Ordering::SeqCst) != gen {
                return;
            }
            if !st.busy.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        const ORDER: &[&str] = &[
            "icon", "snap", "title", "flyer", "cabinet", "marquee", "cpanel", "cover", "pcb", "logo", "score", "versus",
            "gameover", "select", "artpreview", "howto", "end", "boss",
        ];
        for k in ORDER {
            if st.art_warm_gen.load(Ordering::SeqCst) != gen || st.busy.load(Ordering::Relaxed) {
                break;
            }
            {
                let art = st.art.read().unwrap();
                art.warm(k);
            }
            std::thread::sleep(std::time::Duration::from_millis(80));
        }
        // janitor: drop art indexes that have been idle for a while
        loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
            if st.art_warm_gen.load(Ordering::SeqCst) != gen {
                return;
            }
            let art = st.art.read().unwrap();
            art.evict_idle(None);
        }
    });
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

/// Builds the whole folder tree from a single sequential pass over `machines`
/// (one table scan + Rust-side aggregation instead of ~25 SQL GROUP BY queries).
fn build_folders(st: &Arc<AppState>, mame_dir: &std::path::Path) -> Value {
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
                    *disp_c.entry(dt).or_insert(0) += 1;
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
    top.push(node_kids("group:flags", "特性", "Features", flags_kids));

    let clone_kids = vec![
        node("clone:original", "原版", "Original", n_orig),
        node("clone:clone", "克隆版", "Clone", n_clone),
    ];
    top.push(node_kids("group:clone", "原版 / 克隆", "Original / Clone", clone_kids));

    let mfr_kids: Vec<Value> = top_counts(mfr_c, 400)
        .iter()
        .map(|(m, cnt)| node(&format!("manufacturer:{}", m), m, m, *cnt))
        .collect();
    top.push(node_kids("group:manufacturer", "厂商", "Manufacturer", mfr_kids));

    let src_kids: Vec<Value> = top_counts(src_c, 200)
        .iter()
        .map(|(m, cnt)| node(&format!("source:{}", m), m, m, *cnt))
        .collect();
    top.push(node_kids("group:source", "驱动来源", "Source", src_kids));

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
    top.push(node_kids("group:display", "显示类型", "Display", disp_kids));

    let res_kids: Vec<Value> = top_counts(res_c, 80)
        .iter()
        .map(|(r, cnt)| node(&format!("res:{}", r), r, r, *cnt))
        .collect();
    top.push(node_kids("group:resolution", "分辨率", "Resolution", res_kids));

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
    top.push(node_kids("group:ctrl", "控制器", "Controller", ctrl_kids));

    let cpu_kids: Vec<Value> = top_counts(cpu_c, 60)
        .iter()
        .map(|(t, cnt)| node(&format!("cpu:{}", t), t, t, *cnt))
        .collect();
    top.push(node_kids("group:cpu", "CPU", "CPU", cpu_kids));

    // custom folders
    let customs = list_custom_folders(&mame_dir);
    if !customs.is_empty() {
        let mut kids = Vec::new();
        for (stem, names) in customs {
            let mut cnt = 0i64;
            for n in names.iter().take(2000) {
                if c.query_row("SELECT 1 FROM machines WHERE name=?1", rusqlite::params![n], |_| Ok(())).is_ok() {
                    cnt += 1;
                }
            }
            kids.push(node(&format!("custom:{}", stem), &stem, &stem, cnt));
        }
        top.push(node_kids("group:custom", "自定义文件夹", "Custom folders", kids));
    }

    json!({ "folders": top, "total": total, "favorites": st.db.favorites() })
}

#[derive(Deserialize)]
struct RunBody {
    name: String,
    #[serde(default)]
    opts: RunOpts,
}

async fn api_run(State(st): State<Arc<AppState>>, Json(body): Json<RunBody>) -> Response {
    let cfg = st.cfg.read().unwrap().clone();
    let mame_dir = cfg.dir();
    let exe = cfg.mame_exe_path();
    if !exe.is_file() {
        return err_json(StatusCode::BAD_REQUEST, format!("MAME executable not found: {}", exe.to_string_lossy()));
    }
    let ini = MameIni::load(&mame_dir.join("mame.ini"));
    let ini_rompath = ini.get("rompath").unwrap_or_default();
    let ips_zip = mame_dir.join("ipscache").join("roms").join(format!("{}.zip", body.name));
    let (ips_rom, ips_cfg) = if ips_zip.is_file() {
        (
            Some(mame_dir.join("ipscache").join("roms")),
            Some(mame_dir.join("ipscache").join("cfg")),
        )
    } else {
        (None, None)
    };
    let args = run::build_args(
        &body.name,
        &body.opts,
        &cfg.extra_args,
        &ini_rompath,
        ips_rom.as_deref(),
        ips_cfg.as_deref(),
    );
    match run::spawn_mame(st.run.clone(), exe, mame_dir, cfg.hide_console, body.name.clone(), args).await {
            Ok(v) => {
                st.db.record_play(&body.name);
                let _save = st.save_lock.lock();
                if let Ok(mut c) = st.cfg.write() {
                    c.last_machine = body.name.clone();
                    let _ = config::save(&c);
                }
                Json(v).into_response()
            }
        Err(e) => err_json(StatusCode::BAD_REQUEST, e),
    }
}

async fn api_stop(State(st): State<Arc<AppState>>) -> Response {
    match run::kill_running(&st.run) {
        Ok(v) => Json(v).into_response(),
        Err(e) => err_json(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn api_audit(State(st): State<Arc<AppState>>) -> Response {
    let exe = st.cfg.read().unwrap().mame_exe_path();
    if !exe.is_file() {
        return err_json(
            StatusCode::BAD_REQUEST,
            format!("未找到 MAME 可执行文件：{}。请先在「设置 → 路径」里指定 MAME 目录。", exe.to_string_lossy()),
        );
    }
    if st.busy.load(Ordering::Relaxed) {
        return err_json(StatusCode::CONFLICT, "正在准备游戏库，请等建库完成后再校验 ROM。");
    }
    if st.auditing.load(Ordering::Relaxed) {
        return err_json(StatusCode::CONFLICT, "正在校验 ROM，请稍候。");
    }
    // clear a previous failure right away so the audit dialog does not flash the old error
    crate::set_progress(&st, "roms-index", 0, 0);
    if !crate::spawn_audit(st.clone()) {
        return err_json(StatusCode::CONFLICT, "正在校验 ROM，请稍候。");
    }
    Json(json!({ "ok": true })).into_response()
}

/// Retry the background build after a failure (the UI's 「重试」 button).
async fn api_retry(State(st): State<Arc<AppState>>) -> Response {
    let exe = st.cfg.read().unwrap().mame_exe_path();
    if !exe.is_file() {
        return err_json(
            StatusCode::BAD_REQUEST,
            format!("未找到 MAME 可执行文件：{}。请选择包含 mame.exe 的目录。", exe.to_string_lossy()),
        );
    }
    crate::set_progress(&st, "init", 0, 0);
    crate::ensure_data(st.clone(), false);
    Json(json!({ "ok": true })).into_response()
}

async fn api_ini_get(State(st): State<Arc<AppState>>) -> Json<Value> {
    let mame_dir = st.cfg.read().unwrap().dir();
    let ini = MameIni::load(&mame_dir.join("mame.ini"));
    Json(ini.to_json())
}

#[derive(Deserialize)]
struct IniSetBody {
    updates: Map<String, Value>,
}

async fn api_ini_set(State(st): State<Arc<AppState>>, Json(body): Json<IniSetBody>) -> Response {
    let mame_dir = st.cfg.read().unwrap().dir();
    let path = mame_dir.join("mame.ini");
    if !path.is_file() {
        return err_json(StatusCode::BAD_REQUEST, "mame.ini not found");
    }
    let mut ini = MameIni::load(&path);
    let mut changed = 0;
    for (k, v) in &body.updates {
        let sv = match v {
            Value::String(s) => s.clone(),
            Value::Bool(b) => {
                if *b { "1".to_string() } else { "0".to_string() }
            }
            Value::Number(n) => n.to_string(),
            _ => continue,
        };
        if ini.set(k, &sv) {
            changed += 1;
        }
    }
    let _ = std::fs::copy(&path, mame_dir.join("mame.ini.mxui-rs.bak"));
    match ini.save() {
        Ok(_) => Json(json!({ "ok": true, "changed": changed })).into_response(),
        Err(e) => err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_settings_get(State(st): State<Arc<AppState>>) -> Json<Value> {
    let cfg = st.cfg.read().unwrap().clone();
    Json(json!(cfg))
}

async fn api_settings_set(State(st): State<Arc<AppState>>, Json(mut newcfg): Json<Config>) -> Response {
    // serialize config writes: a last-folder / last-machine save must not be overwritten by the
    // snapshot this request carries (and vice versa)
    let _save = st.save_lock.lock().unwrap();
    let (old_dir, old_exe) = {
        let c = st.cfg.read().unwrap();
        (c.mame_dir.clone(), c.mame_exe.clone())
    };
    // window geometry is owned by the shell (written when the app window closes) — keep it
    {
        let c = st.cfg.read().unwrap();
        newcfg.win_x = c.win_x;
        newcfg.win_y = c.win_y;
        newcfg.win_w = c.win_w;
        newcfg.win_h = c.win_h;
        newcfg.win_max = c.win_max;
        // fields owned by other writers: keep the running values, not the request snapshot
        newcfg.last_folder = c.last_folder.clone();
        newcfg.last_machine = c.last_machine.clone();
    }
    // bounds the UI relies on: the icon size range and the two supported views
    newcfg.icon_size = newcfg.icon_size.clamp(config::ICON_MIN, config::ICON_MAX);
    if newcfg.view != "grid" {
        newcfg.view = "list".to_string();
    }
    let path_changed = old_dir != newcfg.mame_dir || old_exe != newcfg.mame_exe;
    if path_changed {
        // never accept a MAME folder without the executable: the user would just sit in front of
        // an empty library without knowing why
        let exe = newcfg.mame_exe_path();
        if !exe.is_file() {
            return err_json(
                StatusCode::BAD_REQUEST,
                format!("未找到 MAME 可执行文件：{}。请选择包含 mame.exe 的目录。", exe.to_string_lossy()),
            );
        }
    }
    // persist first: a failed write must leave the running config untouched
    if let Err(e) = config::save(&newcfg) {
        return err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    {
        let mut c = st.cfg.write().unwrap();
        *c = newcfg.clone();
    }
    if path_changed {
        st.reset_mame_context();
        crate::ensure_data(st.clone(), false);
        spawn_art_warmer(st.clone());
    }
    Json(json!({ "ok": true })).into_response()
}

#[derive(Deserialize)]
struct FavBody {
    name: String,
    add: bool,
}

#[derive(Deserialize)]
struct LastFolderBody {
    folder: String,
}

/// Remember the folder the user is browsing so the next start restores it.
async fn api_last_folder(State(st): State<Arc<AppState>>, Json(b): Json<LastFolderBody>) -> Response {
    let folder = b.folder.trim().to_string();
    // serialized with the other config writers (settings save, last-machine save)
    let _save = st.save_lock.lock().unwrap();
    let prev = {
        let c = st.cfg.read().unwrap();
        if c.last_folder == folder {
            return Json(json!({ "ok": true })).into_response();
        }
        c.last_folder.clone()
    };
    let snapshot = {
        let mut c = st.cfg.write().unwrap();
        c.last_folder = folder;
        c.clone()
    };
    if let Err(e) = config::save(&snapshot) {
        // roll back so the running config keeps matching what is on disk
        if let Ok(mut c) = st.cfg.write() {
            c.last_folder = prev;
        }
        return err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    Json(json!({ "ok": true })).into_response()
}

async fn api_favorite(State(st): State<Arc<AppState>>, Json(b): Json<FavBody>) -> Response {
    match st.db.set_favorite(&b.name, b.add) {
        Ok(_) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_json(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn api_random(State(st): State<Arc<AppState>>, Query(p): Query<GamesParams>) -> Json<Value> {
    let raw_folder = p.folder.clone().unwrap_or_else(|| "all".into());
    let (folder, names) = resolve_folder(&st, &raw_folder);
    let text = p.q.clone().unwrap_or_default();
    let has_filters = p.mt.is_some()
        || p.rt.is_some()
        || p.ds.is_some()
        || p.ct.is_some()
        || p.me.is_some()
        || p.st.is_some()
        || p.chd.is_some();
    let q = GamesQuery {
        folder: folder.clone(),
        q: text.clone(),
        mt: p.mt,
        rt: p.rt,
        ds: p.ds,
        ct: p.ct,
        me: p.me,
        st: p.st,
        chd: p.chd,
        sort: String::new(),
        asc: true,
        offset: 0,
        limit: 1,
        total: None,
        names,
    };
    // Search / filters / every folder except the plain library ones follow the list (same WHERE
    // as /api/games); the plain hero mode keeps the curated playable-machine pick.
    let plain = q.names.is_none() && matches!(folder.as_str(), "all" | "available" | "favorite");
    let name = if plain && text.trim().is_empty() && !has_filters {
        st.db.random_machine(&folder)
    } else {
        st.db.random_machine_in(&q)
    };
    let score = name.as_deref().map(|n| st.db.rating(n)).unwrap_or(0);
    Json(json!({ "name": name, "score": score }))
}

#[derive(Deserialize)]
struct RateBody {
    name: String,
    delta: i64,
}

/// Raise/lower the 好玩度 (-10..=10, default 0, may go negative) of a machine: delta = +1 (thumb up) / -1 (thumb down). Higher score = more
/// likely to be picked by 随机精选, lower = less likely.
async fn api_random_rate(State(st): State<Arc<AppState>>, Json(b): Json<RateBody>) -> Response {
    match st.db.adjust_rating(&b.name, b.delta) {
        Ok(score) => Json(json!({ "ok": true, "score": score })).into_response(),
        Err(e) => err_json(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

async fn api_ips_list(State(st): State<Arc<AppState>>, Path(name): Path<String>) -> Json<Value> {
    let mame_dir = st.cfg.read().unwrap().dir();
    let list = run::list_ips(&mame_dir, &name);
    Json(json!({ "patches": list }))
}

#[derive(Deserialize)]
struct IpsApplyBody {
    name: String,
}

async fn api_ips_apply(State(st): State<Arc<AppState>>, Json(b): Json<IpsApplyBody>) -> Response {
    let cfg = st.cfg.read().unwrap().clone();
    let mame_dir = cfg.dir();
    let ini = MameIni::load(&mame_dir.join("mame.ini"));
    let rom_dirs = crate::audit::rom_dirs_from_ini(&ini, &mame_dir);
    let detail = match st.db.machine_detail(&b.name) {
        Ok(Some(v)) => v,
        _ => return err_json(StatusCode::NOT_FOUND, "machine not found"),
    };
    let roms: Vec<(String, u32, String, String)> = detail["roms"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|r| {
                    (
                        r["name"].as_str().unwrap_or("").to_string(),
                        u32::from_str_radix(r["crc"].as_str().unwrap_or("0"), 16).unwrap_or(0),
                        r["merge"].as_str().unwrap_or("").to_string(),
                        r["region"].as_str().unwrap_or("").to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let cloneof = detail["cloneof"].as_str().unwrap_or("").to_string();
    let romof = detail["romof"].as_str().unwrap_or("").to_string();
    match run::apply_ips(&mame_dir, &b.name, &rom_dirs, &roms, &cloneof, &romof) {
        Ok(v) => Json(v).into_response(),
        Err(e) => err_json(StatusCode::BAD_REQUEST, e),
    }
}

#[derive(Deserialize, Default)]
struct FsParams {
    path: Option<String>,
}

fn fs_roots() -> Vec<Value> {
    let mut v = Vec::new();
    #[cfg(windows)]
    {
        for c in b'A'..=b'Z' {
            let p = format!("{}:\\", c as char);
            if std::path::Path::new(&p).is_dir() {
                v.push(json!({ "name": format!("{}:", c as char), "path": p }));
            }
        }
    }
    #[cfg(not(windows))]
    {
        v.push(json!({ "name": "/", "path": "/" }));
    }
    v
}

/// Folder browser for the path options in mame.ini and the MAME directory setting:
/// `GET /api/fs?path=<dir>` -> { path, parent, dirs:[{name,path}], roots:[{name,path}] }
async fn api_fs(State(st): State<Arc<AppState>>, Query(q): Query<FsParams>) -> Json<Value> {
    let roots = fs_roots();
    let raw = q.path.unwrap_or_default().trim().to_string();
    let mut dir = PathBuf::from(&raw);
    if raw.is_empty() || !dir.is_dir() {
        let mame = st.cfg.read().unwrap().dir();
        dir = if mame.is_dir() {
            mame
        } else {
            PathBuf::from(roots.first().and_then(|r| r["path"].as_str()).unwrap_or("."))
        };
    }
    let parent = dir
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .filter(|s| !s.is_empty() && PathBuf::from(s).is_dir());
    let mut names: Vec<(String, String)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with('.') {
                    continue;
                }
                names.push((name, p.to_string_lossy().to_string()));
            }
        }
    }
    names.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    let dirs: Vec<Value> = names
        .into_iter()
        .map(|(name, path)| {
            let p = std::path::Path::new(&path);
            let mame = p.join("mame.exe").is_file() || p.join("mame.ini").is_file();
            json!({ "name": name, "path": path, "mame": mame })
        })
        .collect();
    Json(json!({
        "path": dir.to_string_lossy().to_string(),
        "parent": parent,
        "dirs": dirs,
        "roots": roots,
        "mame": dir.join("mame.exe").is_file() || dir.join("mame.ini").is_file(),
    }))
}

/// Local-only guard. The server has no authentication and can launch programs / read files, so
/// refuse requests whose Host is not loopback (DNS rebinding) or that carry a foreign Origin
/// (a web page trying to reach the local server from another site).
async fn local_only(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let loopback = |s: &str| {
        let s = s.to_ascii_lowercase();
        s.starts_with("127.0.0.1") || s.starts_with("localhost") || s.starts_with("[::1]")
    };
    let host_ok = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .map(loopback)
        .unwrap_or(true);
    let origin_ok = match req.headers().get(header::ORIGIN).and_then(|h| h.to_str().ok()) {
        Some(o) => loopback(o.strip_prefix("http://").or_else(|| o.strip_prefix("https://")).unwrap_or(o)),
        None => true,
    };
    if !host_ok || !origin_ok {
        return err_json(StatusCode::FORBIDDEN, "local access only");
    }
    next.run(req).await
}

/* ---------------- self-update ---------------- */

#[derive(Deserialize)]
struct OpenQuery {
    u: String,
}

async fn api_open_url(Query(q): Query<OpenQuery>) -> Response {
    let u = q.u.trim().to_string();
    if !(u.starts_with("https://") || u.starts_with("http://")) || u.contains(' ') || u.len() > 500 {
        return err_json(StatusCode::BAD_REQUEST, "bad url");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", "", &u]).creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let _ = c.spawn();
    }
    Json(json!({ "ok": true })).into_response()
}


async fn api_update(State(st): State<Arc<AppState>>) -> Response {
    let u = st.update.lock().unwrap().clone();
    match serde_json::to_value(&u) {
        Ok(v) => Json(v).into_response(),
        Err(_) => err_json(StatusCode::INTERNAL_SERVER_ERROR, "serialize failed"),
    }
}

async fn api_update_check(State(st): State<Arc<AppState>>) -> Response {
    let st2 = st.clone();
    let _ = tokio::task::spawn_blocking(move || crate::update::check_now(&st2)).await;
    api_update(State(st)).await
}

async fn api_update_apply(State(st): State<Arc<AppState>>) -> Response {
    match crate::update::spawn_apply(st) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => err_json(StatusCode::BAD_REQUEST, e),
    }
}

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/static/{*path}", get(static_file))
        .route("/api/state", get(api_state))
        .route("/api/games", get(api_games))
        .route("/api/game/{name}", get(api_game))
        .route("/api/game/{name}/info", get(api_game_info))
        .route("/api/game/{name}/art", get(api_game_art))
        .route("/api/art/{kind}/{name}", get(api_art))
        .route("/api/art/{kind}/{name}/{idx}", get(api_art_idx))
        .route("/api/folders", get(api_folders))
        .route("/api/run", post(api_run))
        .route("/api/stop", post(api_stop))
        .route("/api/audit", post(api_audit))
        .route("/api/retry", post(api_retry))
        .route("/api/ini", get(api_ini_get).post(api_ini_set))
        .route("/api/fs", get(api_fs))
        .route("/api/settings", get(api_settings_get).post(api_settings_set))
        .route("/api/favorite", post(api_favorite))
        .route("/api/last-folder", post(api_last_folder))
        .route("/api/update", get(api_update))
        .route("/api/update/check", post(api_update_check))
        .route("/api/update/apply", post(api_update_apply))
        .route("/api/open-url", get(api_open_url))
        .route("/api/random", get(api_random))
        .route("/api/random/rate", post(api_random_rate))
        .route("/api/ips/{name}", get(api_ips_list))
        .route("/api/ips/apply", post(api_ips_apply))
        .layer(axum::middleware::from_fn(local_only))
        .with_state(state)
}
