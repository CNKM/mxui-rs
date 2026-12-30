//! `GET /api/state`: everything the UI polls (config, counters, progress, running process).

use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

use super::{blocking, ApiError};
use crate::config;
use crate::AppState;

pub(super) async fn api_state(State(st): State<Arc<AppState>>) -> Result<Json<Value>, ApiError> {
    // The UI polls this every few seconds: collect every DB counter in one blocking call (one
    // connection) instead of ~15 connection opens, and keep the SQLite work off the async worker.
    // A DB failure is a 500 (the UI shows 无法连接后端) instead of a fake "empty library" state.
    let snap = {
        let st_db = st.clone();
        blocking(move || st_db.db.state_snapshot()).await?.map_err(ApiError::internal)?
    };
    let cfg = crate::lock::rd(&st.cfg).clone();
    let prog = crate::lock::lk(&st.progress).clone();
    let running = crate::lock::lk(&st.run.current).as_ref().map(|r| {
        json!({ "name": r.name, "pid": r.pid, "started": r.started, "args": r.args })
    });
    let last_exit = crate::lock::lk(&st.run.last_exit).clone();
    let dat = |k: &str| snap.dat_counts.get(k).copied().unwrap_or(0);
    Ok(Json(json!({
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
        "busy": st.busy(),
        "config_warning": st.config_warning,
        "running": running,
        "last_exit": last_exit,
        "favorites": snap.favorites,
        "plays": snap.plays,
        "played": snap.played,
        "rating": {
            "rated": snap.rated,
            "avg": if snap.rated > 0 { (snap.rating_sum as f64 / snap.rated as f64 * 10.0).round() / 10.0 } else { 0.0 },
        },
    })))
}
