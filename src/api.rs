use crate::art;
use crate::config::{self, Config};
use crate::db::{read_folder_file, GamesQuery};
use crate::folders;
use crate::ips;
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
    // The UI polls this every few seconds: collect every DB counter in one blocking call (one
    // connection) instead of ~15 connection opens, and keep the SQLite work off the async worker.
    let snap = {
        let st_db = st.clone();
        tokio::task::spawn_blocking(move || st_db.db.state_snapshot()).await.unwrap_or_default()
    };
    let cfg = st.cfg.read().unwrap().clone();
    let prog = st.progress.lock().unwrap().clone();
    let running = st.run.current.lock().unwrap().as_ref().map(|r| {
        json!({ "name": r.name, "pid": r.pid, "started": r.started, "args": r.args })
    });
    let last_exit = st.run.last_exit.lock().unwrap().clone();
    let dat = |k: &str| snap.dat_counts.get(k).copied().unwrap_or(0);
    Json(json!({
        "version": config::VERSION,
        "config_dir": config::config_dir().to_string_lossy(),
        "config": cfg,
        "mame_dir": cfg.mame_dir,
        "mame_ini": PathBuf::from(&cfg.mame_dir).join("mame.ini").is_file(),
        "mame_exe": cfg.mame_exe_path().to_string_lossy(),
        "mame_exe_exists": cfg.mame_exe_path().is_file(),
        "build": snap.build,
        "machine_count": snap.machine_count,
        "machines_at": snap.machines_at,
        "audit_at": snap.audit_at,
        "audit_summary": snap.audit_summary,
        "dats": {
            "mameinfo": dat("mameinfo"),
            "command": dat("command"),
            "gameinit": dat("gameinit"),
            "history": dat("history"),
            "scores": dat("scores"),
            "story": dat("story"),
            "sysinfo": dat("sysinfo"),
        },
        "progress": prog,
        "names_count": snap.names_count,
        "busy": st.busy.load(Ordering::Relaxed),
        "running": running,
        "last_exit": last_exit,
        "favorites": snap.favorites,
        "plays": snap.plays,
        "played": snap.played,
        "rating": {
            "rated": snap.rated,
            "avg": if snap.rated > 0 { (snap.rating_sum as f64 / snap.rated as f64 * 10.0).round() / 10.0 } else { 0.0 },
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
/// name list from `folders/<name>.ini`; `group:custom` is the union of every custom folder;
/// every other id is passed through unchanged.
fn resolve_folder(st: &Arc<AppState>, folder: &str) -> (String, Option<Vec<String>>) {
    if let Some(cf) = folder.strip_prefix("custom:") {
        let mame_dir = st.cfg.read().unwrap().dir();
        let path = mame_dir.join("folders").join(format!("{}.ini", cf));
        ("all".to_string(), Some(read_folder_file(&path)))
    } else if folder == "group:custom" {
        let mame_dir = st.cfg.read().unwrap().dir();
        let mut names: Vec<String> = Vec::new();
        for (_, list) in crate::db::list_custom_folders(&mame_dir) {
            names.extend(list.into_iter().take(2000));
        }
        names.sort();
        names.dedup();
        ("all".to_string(), Some(names))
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
    // list queries are full-table scans / sorts: run them on the blocking pool, not on a tokio worker
    let st_db = st.clone();
    match tokio::task::spawn_blocking(move || st_db.db.query_games(&q)).await {
        Ok(Ok((total, rows))) => Json(json!({ "total": total, "rows": rows })).into_response(),
        Ok(Err(e)) => err_json(StatusCode::INTERNAL_SERVER_ERROR, e),
        Err(e) => err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn api_game(State(st): State<Arc<AppState>>, Path(name): Path<String>) -> Response {
    let st_db = st.clone();
    let res = tokio::task::spawn_blocking(move || {
        let detail = st_db.db.machine_detail(&name);
        let fav = st_db.db.is_favorite(&name);
        (detail, fav)
    })
    .await;
    match res {
        Ok((Ok(Some(mut v)), fav)) => {
            if let Some(o) = v.as_object_mut() {
                o.insert("favorite".into(), json!(fav));
            }
            Json(v).into_response()
        }
        Ok((Ok(None), _)) => err_json(StatusCode::NOT_FOUND, "machine not found"),
        Ok((Err(e), _)) => err_json(StatusCode::INTERNAL_SERVER_ERROR, e),
        Err(e) => err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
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

async fn api_folders(State(st): State<Arc<AppState>>) -> Json<Value> {
    // the folder tree is a full scan of `machines` on a cache miss: keep it off the async workers
    let st_db = st.clone();
    let v = tokio::task::spawn_blocking(move || {
        let mame_dir = st_db.cfg.read().unwrap().dir();
        let key = folders::folders_key(&st_db, &mame_dir);
        if let Some((k, v)) = st_db.folders_cache.lock().unwrap().as_ref() {
            if *k == key {
                return v.clone();
            }
        }
        let v = folders::build_folders(&st_db, &mame_dir);
        *st_db.folders_cache.lock().unwrap() = Some((key, v.clone()));
        v
    })
    .await
    .unwrap_or_else(|_| json!({ "folders": [] }));
    Json(v)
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
            crate::tr!("未找到 MAME 可执行文件：{}。请先在「设置 → 路径」里指定 MAME 目录。", exe.to_string_lossy()),
        );
    }
    if st.busy.load(Ordering::Relaxed) {
        return err_json(StatusCode::CONFLICT, crate::i18n::t("正在准备游戏库，请等建库完成后再校验 ROM。"));
    }
    if st.auditing.load(Ordering::Relaxed) {
        return err_json(StatusCode::CONFLICT, crate::i18n::t("正在校验 ROM，请稍候。"));
    }
    // clear a previous failure right away so the audit dialog does not flash the old error
    crate::set_progress(&st, "roms-index", 0, 0);
    if !crate::spawn_audit(st.clone()) {
        return err_json(StatusCode::CONFLICT, crate::i18n::t("正在校验 ROM，请稍候。"));
    }
    Json(json!({ "ok": true })).into_response()
}

/// Retry the background build after a failure (the UI's 「重试」 button).
async fn api_retry(State(st): State<Arc<AppState>>) -> Response {
    let exe = st.cfg.read().unwrap().mame_exe_path();
    if !exe.is_file() {
        return err_json(
            StatusCode::BAD_REQUEST,
            crate::tr!("未找到 MAME 可执行文件：{}。请选择包含 mame.exe 的目录。", exe.to_string_lossy()),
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
    let (old_dir, old_exe, old_cn) = {
        let c = st.cfg.read().unwrap();
        (c.mame_dir.clone(), c.mame_exe.clone(), c.names_list.clone())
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
                crate::tr!("未找到 MAME 可执行文件：{}。请选择包含 mame.exe 的目录。", exe.to_string_lossy()),
            );
        }
    }
    // 游戏名称列表：用户选的是任意路径 → 复制到 MAME 目录（ui.ini 同级），配置只存文件名；
    // 已经是文件名（MAME 目录里存在）就直接用；空 = 清除（默认英文）
    let mdir = newcfg.dir();
    let mut cn = newcfg.names_list.trim().to_string();
    let mut cn_copied = false;
    if !cn.is_empty() {
        let p = PathBuf::from(&cn);
        let is_path = p.is_absolute() || cn.contains('/') || cn.contains('\\');
        if is_path {
            if !p.is_file() {
                return err_json(StatusCode::BAD_REQUEST, crate::tr!("未找到游戏名称列表文件：{}", cn));
            }
            let fname = match p.file_name() {
                Some(f) => f.to_string_lossy().to_string(),
                None => return err_json(StatusCode::BAD_REQUEST, crate::tr!("未找到游戏名称列表文件：{}", cn)),
            };
            let target = mdir.join(&fname);
            let same = std::fs::canonicalize(&p).ok() == std::fs::canonicalize(&target).ok();
            if !same {
                if let Err(e) = std::fs::copy(&p, &target) {
                    return err_json(StatusCode::BAD_REQUEST, crate::tr!("复制游戏名称列表失败：{}", e));
                }
                cn_copied = true;
            }
            cn = fname;
        } else if !mdir.join(&cn).is_file() {
            // 换了 MAME 目录：旧目录里有这个文件就带过来，否则当作清除
            let old_file = PathBuf::from(&old_dir).join(&cn);
            if path_changed && old_file.is_file() {
                let _ = std::fs::copy(&old_file, mdir.join(&cn));
            }
            if !mdir.join(&cn).is_file() {
                if path_changed {
                    cn.clear();
                } else {
                    return err_json(StatusCode::BAD_REQUEST, crate::tr!("未找到游戏名称列表文件：{}", cn));
                }
            }
        }
    }
    newcfg.names_list = cn;
    let cn_changed = old_cn != newcfg.names_list || path_changed || cn_copied;
    // persist first: a failed write must leave the running config untouched
    if let Err(e) = config::save(&newcfg) {
        return err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    {
        let mut c = st.cfg.write().unwrap();
        *c = newcfg.clone();
    }
    crate::i18n::set_lang(&newcfg.lang);
    if cn_changed {
        // 同步到 MAME 自己的 ui.ini（system_names）；清除时写回默认（空 = 英文）
        crate::library::write_system_names(&newcfg.dir(), &newcfg.names_list);
    }
    if path_changed {
        st.reset_mame_context();
        crate::ensure_data(st.clone(), false);
        spawn_art_warmer(st.clone());
    } else if cn_changed {
        crate::ensure_data(st.clone(), false);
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
    let st_db = st.clone();
    let (name, score) = tokio::task::spawn_blocking(move || {
        let name = if plain && text.trim().is_empty() && !has_filters {
            st_db.db.random_machine(&folder)
        } else {
            st_db.db.random_machine_in(&q)
        };
        let score = name.as_deref().map(|n| st_db.db.rating(n)).unwrap_or(0);
        (name, score)
    })
    .await
    .unwrap_or((None, 0));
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
    let list = ips::list_ips(&mame_dir, &name);
    Json(json!({ "patches": list }))
}

#[derive(Deserialize)]
struct IpsApplyBody {
    name: String,
}

/// Apply the IPS patches of a machine: unzips the needed ROMs, patches them and writes the
/// `ipscache/roms/<machine>.zip` overlay. All of that is blocking I/O, so it runs on the blocking
/// pool instead of a tokio worker.
async fn api_ips_apply(State(st): State<Arc<AppState>>, Json(b): Json<IpsApplyBody>) -> Response {
    let cfg = st.cfg.read().unwrap().clone();
    let st_db = st.clone();
    let name = b.name.clone();
    let res = tokio::task::spawn_blocking(move || -> Result<Value, (StatusCode, String)> {
        let mame_dir = cfg.dir();
        let ini = MameIni::load(&mame_dir.join("mame.ini"));
        let rom_dirs = crate::audit::rom_dirs_from_ini(&ini, &mame_dir);
        let detail = match st_db.db.machine_detail(&name) {
            Ok(Some(v)) => v,
            _ => return Err((StatusCode::NOT_FOUND, "machine not found".to_string())),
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
        ips::apply_ips(&mame_dir, &name, &rom_dirs, &roms, &cloneof, &romof)
            .map_err(|e| (StatusCode::BAD_REQUEST, e))
    })
    .await;
    match res {
        Ok(Ok(v)) => Json(v).into_response(),
        Ok(Err((code, e))) => err_json(code, e),
        Err(e) => err_json(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize, Default)]
struct FsParams {
    path: Option<String>,
    /// 逗号分隔的扩展名过滤（如 `lst`；`*` = 全部文件）；给出时响应里附带 `files` 列表
    files: Option<String>,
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
    let mut files: Vec<Value> = Vec::new();
    if let Some(spec) = q.files.as_deref() {
        let exts: Vec<String> = spec
            .split(',')
            .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        let all = exts.iter().any(|e| e == "*");
        if let Ok(rd) = std::fs::read_dir(&dir) {
            let mut v: Vec<(String, String, u64)> = Vec::new();
            for e in rd.flatten() {
                let p = e.path();
                if !p.is_file() {
                    continue;
                }
                let name = e.file_name().to_string_lossy().to_string();
                let ok = all
                    || p.extension()
                        .map(|x| exts.contains(&x.to_string_lossy().to_ascii_lowercase()))
                        .unwrap_or(false);
                if !ok {
                    continue;
                }
                let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                v.push((name, p.to_string_lossy().to_string(), size));
            }
            v.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
            files = v.into_iter().map(|(name, path, size)| json!({ "name": name, "path": path, "size": size })).collect();
        }
    }
    Json(json!({
        "path": dir.to_string_lossy().to_string(),
        "parent": parent,
        "dirs": dirs,
        "roots": roots,
        "mame": dir.join("mame.exe").is_file() || dir.join("mame.ini").is_file(),
        "files": files,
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


async fn api_lang_js() -> Response {
    Response::builder()
        .header(header::CONTENT_TYPE, "text/javascript; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-cache")
        .body(Body::from(crate::i18n::lang_js()))
        .unwrap()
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
        .route("/api/lang.js", get(api_lang_js))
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
