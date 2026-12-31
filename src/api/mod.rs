//! HTTP API: route table, embedded web assets and the shared `ApiError` response type.
//!
//! Handlers are grouped by domain in the submodules; anything that touches SQLite, the file
//! system or an art index runs on the blocking pool via [`blocking`], never on a tokio worker.

use axum::body::Body;
use axum::extract::Path;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use rust_embed::RustEmbed;
use serde_json::json;
use std::sync::Arc;

use crate::AppState;

mod art;
mod dbadmin;
mod fs;
mod games;
mod run;
mod settings;
mod state;
mod update;

pub use art::spawn_art_warmer;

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

/// Error response shared by every handler: `{ "ok": false, "error": msg }` with a status code.
pub struct ApiError {
    pub code: StatusCode,
    pub msg: String,
}

impl ApiError {
    pub fn new(code: StatusCode, msg: impl Into<String>) -> Self {
        Self { code, msg: msg.into() }
    }
    pub fn bad(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, msg)
    }
    pub fn not_found(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, msg)
    }
    pub fn conflict(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, msg)
    }
    pub fn internal(msg: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, msg)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.code, Json(json!({ "ok": false, "error": self.msg }))).into_response()
    }
}

impl From<String> for ApiError {
    fn from(s: String) -> Self {
        Self::internal(s)
    }
}

impl From<&str> for ApiError {
    fn from(s: &str) -> Self {
        Self::internal(s)
    }
}

impl From<std::io::Error> for ApiError {
    fn from(e: std::io::Error) -> Self {
        Self::internal(e.to_string())
    }
}

/// Run a blocking closure (file IO / SQLite / art index) on the blocking pool instead of a tokio
/// worker; a panicked task becomes a plain 500 error.
pub(crate) async fn blocking<T, F>(f: F) -> Result<T, ApiError>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(f).await.map_err(|e| ApiError::internal(e.to_string()))
}

fn asset_response(p: &str) -> Result<Response, ApiError> {
    match Assets::get(p) {
        Some(f) => Response::builder()
            .header(header::CONTENT_TYPE, mime_by_path(p))
            .header(header::CACHE_CONTROL, "no-cache")
            .body(Body::from(f.data.into_owned()))
            .map_err(|e| ApiError::internal(e.to_string())),
        None => Err(ApiError::not_found(format!("{} not found", p))),
    }
}

async fn index() -> Result<Response, ApiError> {
    asset_response("index.html")
}

async fn static_file(Path(path): Path<String>) -> Result<Response, ApiError> {
    asset_response(path.trim_start_matches('/'))
}

/// Local-only guard. The server has no authentication and can launch programs / read files, so
/// refuse requests whose Host is not loopback (DNS rebinding) or that carry a foreign Origin
/// (a web page trying to reach the local server from another site).
async fn local_only(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    // exact host match (port stripped): `127.0.0.1.evil.example` must not pass as loopback
    let loopback = |s: &str| {
        let s = s.trim().to_ascii_lowercase();
        let host = if let Some(rest) = s.strip_prefix('[') {
            match rest.split_once(']') {
                Some((h, _)) => format!("[{}]", h),
                None => return false,
            }
        } else {
            s.split(':').next().unwrap_or("").to_string()
        };
        matches!(host.as_str(), "127.0.0.1" | "localhost" | "[::1]")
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
        return ApiError::new(StatusCode::FORBIDDEN, "local access only").into_response();
    }
    next.run(req).await
}

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/static/{*path}", get(static_file))
        .route("/api/lang.js", get(update::api_lang_js))
        .route("/api/state", get(state::api_state))
        .route("/api/games", get(games::api_games))
        .route("/api/game/{name}", get(games::api_game))
        .route("/api/game/{name}/info", get(games::api_game_info))
        .route("/api/game/{name}/art", get(art::api_game_art))
        .route("/api/art/{kind}/{name}", get(art::api_art))
        .route("/api/art/{kind}/{name}/{idx}", get(art::api_art_idx))
        .route("/api/folders", get(games::api_folders))
        .route("/api/run", post(run::api_run))
        .route("/api/stop", post(run::api_stop))
        .route("/api/audit", post(run::api_audit))
        .route("/api/retry", post(run::api_retry))
        .route("/api/ini", get(settings::api_ini_get).post(settings::api_ini_set))
        .route("/api/fs", get(fs::api_fs))
        .route("/api/settings", get(settings::api_settings_get).post(settings::api_settings_set))
        .route("/api/log", get(settings::api_log_get))
        .route("/api/log/clear", post(settings::api_log_clear))
        .route("/api/db", get(dbadmin::api_db_info))
        .route("/api/db/optimize", post(dbadmin::api_db_optimize))
        .route("/api/db/integrity", post(dbadmin::api_db_integrity))
        .route("/api/favorite", post(settings::api_favorite))
        .route("/api/last-folder", post(settings::api_last_folder))
        .route("/api/update", get(update::api_update))
        .route("/api/update/check", post(update::api_update_check))
        .route("/api/update/apply", post(update::api_update_apply))
        .route("/api/open-url", post(update::api_open_url))
        .route("/api/random", get(games::api_random))
        .route("/api/random/rate", post(games::api_random_rate))
        .route("/api/ips/{name}", get(run::api_ips_list))
        .route("/api/ips/apply", post(run::api_ips_apply))
        .route(
            "/api/ips/import",
            post(run::api_ips_import).layer(axum::extract::DefaultBodyLimit::max(16 * 1024 * 1024)),
        )
        .route("/api/ips/clear", post(run::api_ips_clear))
        .route("/api/game/{name}/launch", get(run::api_game_launch))
        .route("/api/reveal-rom", post(run::api_reveal_rom))
        .layer(axum::middleware::from_fn(local_only))
        .with_state(state)
}
