//! Library browsing: paged list, machine details, folder tree, random pick and rating.

use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

use super::{blocking, ApiError};
use crate::db::{read_folder_file, GamesQuery};
use crate::folders;
use crate::AppState;

#[derive(Deserialize, Default)]
pub(super) struct GamesParams {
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
    /// JSON array of globally excluded rail-node ids (config.json `excluded`)
    ex: Option<String>,
}

/// Global exclusions arrive as one JSON array (`ex=["type:1","dump:2"]`); malformed input is
/// ignored instead of failing the request. Bounded to 64 ids of at most 200 chars each.
fn parse_excluded(raw: &Option<String>) -> Vec<String> {
    let Some(s) = raw.as_deref() else { return Vec::new() };
    let Ok(list) = serde_json::from_str::<Vec<String>>(s) else { return Vec::new() };
    let mut out: Vec<String> = Vec::new();
    for x in list {
        let t = x.trim().to_string();
        if t.is_empty() || t.len() > 200 || out.iter().any(|o| o == &t) {
            continue;
        }
        out.push(t);
        if out.len() >= 64 {
            break;
        }
    }
    out
}

/// Resolve a folder id for queries: `custom:<name>` becomes folder "all" plus the explicit
/// name list from `folders/<name>.ini`; `group:custom` is the union of every custom folder;
/// every other id is passed through unchanged.
fn resolve_folder(st: &Arc<AppState>, folder: &str) -> (String, Option<Vec<String>>) {
    if let Some(cf) = folder.strip_prefix("custom:") {
        // a folder id is a plain file stem: never let it point outside `<mame>/folders`
        if cf.is_empty() || cf.contains("..") || cf.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
            return ("all".to_string(), Some(Vec::new()));
        }
        let mame_dir = crate::lock::rd(&st.cfg).dir();
        let path = mame_dir.join("folders").join(format!("{}.ini", cf));
        ("all".to_string(), Some(read_folder_file(&path)))
    } else if folder == "group:custom" {
        let mame_dir = crate::lock::rd(&st.cfg).dir();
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

pub(super) async fn api_games(State(st): State<Arc<AppState>>, Query(p): Query<GamesParams>) -> Result<Json<Value>, ApiError> {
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
        excluded: parse_excluded(&p.ex),
    };
    // list queries are full-table scans / sorts: run them on the blocking pool, not on a tokio worker
    let st_db = st.clone();
    let (total, rows) = blocking(move || st_db.db.query_games(&q)).await?.map_err(ApiError::internal)?;
    Ok(Json(json!({ "total": total, "rows": rows })))
}

pub(super) async fn api_game(State(st): State<Arc<AppState>>, Path(name): Path<String>) -> Result<Json<Value>, ApiError> {
    let st_db = st.clone();
    let (detail, fav) = blocking(move || {
        let detail = st_db.db.machine_detail(&name);
        let fav = st_db.db.is_favorite(&name);
        (detail, fav)
    })
    .await?;
    match detail {
        Ok(Some(mut v)) => {
            if let Some(o) = v.as_object_mut() {
                o.insert("favorite".into(), json!(fav));
            }
            Ok(Json(v))
        }
        Ok(None) => Err(ApiError::not_found("machine not found")),
        Err(e) => Err(ApiError::internal(e)),
    }
}

pub(super) async fn api_game_info(State(st): State<Arc<AppState>>, Path(name): Path<String>) -> Result<Json<Value>, ApiError> {
    let v = blocking(move || st.db.machine_info(&name)).await?.map_err(ApiError::internal)?;
    Ok(Json(v))
}

pub(super) async fn api_folders(State(st): State<Arc<AppState>>) -> Result<Json<Value>, ApiError> {
    // the folder tree is a full scan of `machines` on a cache miss: keep it off the async workers
    let v = blocking(move || -> Result<Value, String> {
        let mame_dir = crate::lock::rd(&st.cfg).dir();
        let key = folders::folders_key(&st, &mame_dir);
        if let Some((k, v)) = crate::lock::lk(&st.folders_cache).as_ref() {
            if *k == key {
                return Ok(v.clone());
            }
        }
        let v = folders::build_folders(&st, &mame_dir)?;
        *crate::lock::lk(&st.folders_cache) = Some((key, v.clone()));
        Ok(v)
    })
    .await??;
    Ok(Json(v))
}

pub(super) async fn api_random(State(st): State<Arc<AppState>>, Query(p): Query<GamesParams>) -> Result<Json<Value>, ApiError> {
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
    let excluded = parse_excluded(&p.ex);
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
        excluded: excluded.clone(),
    };
    // Search / filters / every folder except the plain library ones follow the list (same WHERE
    // as /api/games); the plain hero mode keeps the curated playable-machine pick. Exclusions
    // apply to both paths.
    let plain = q.names.is_none() && matches!(folder.as_str(), "all" | "available" | "favorite");
    let st_db = st.clone();
    let (name, score) = blocking(move || -> Result<(Option<String>, i64), String> {
        let name = if plain && text.trim().is_empty() && !has_filters {
            st_db.db.random_machine(&folder, &excluded)?
        } else {
            st_db.db.random_machine_in(&q)?
        };
        let score = name.as_deref().map(|n| st_db.db.rating(n)).unwrap_or(0);
        Ok((name, score))
    })
    .await?
    .map_err(ApiError::internal)?;
    Ok(Json(json!({ "name": name, "score": score })))
}

#[derive(Deserialize)]
pub(super) struct RateBody {
    name: String,
    delta: i64,
}

/// Raise/lower the 好玩度 (-10..=10, default 0, may go negative) of a machine: delta = +1 (thumb up) / -1 (thumb down). Higher score = more
/// likely to be picked by 随机精选, lower = less likely.
pub(super) async fn api_random_rate(State(st): State<Arc<AppState>>, Json(b): Json<RateBody>) -> Result<Json<Value>, ApiError> {
    // one thumb click = +-1; anything else is a client bug and could overflow the score
    if b.delta != 1 && b.delta != -1 {
        return Err(ApiError::bad("delta must be -1 or 1"));
    }
    let (name, delta) = (b.name, b.delta);
    let score = blocking(move || st.db.adjust_rating(&name, delta)).await?.map_err(ApiError::internal)?;
    Ok(Json(json!({ "ok": true, "score": score })))
}
