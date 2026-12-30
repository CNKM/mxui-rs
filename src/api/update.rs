//! Self-update endpoints, the i18n dictionary script and the "open in browser" helper.

use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

use super::{blocking, ApiError};
use crate::AppState;

#[derive(Deserialize)]
pub(super) struct OpenQuery {
    u: String,
}

pub(super) async fn api_open_url(Query(q): Query<OpenQuery>) -> Result<Json<Value>, ApiError> {
    let u = q.u.trim().to_string();
    if !(u.starts_with("https://") || u.starts_with("http://")) || u.contains(' ') || u.len() > 500 {
        return Err(ApiError::bad("bad url"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", "", &u]).creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let _ = c.spawn();
    }
    Ok(Json(json!({ "ok": true })))
}

pub(super) async fn api_lang_js() -> Response {
    Response::builder()
        .header(header::CONTENT_TYPE, "text/javascript; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-cache")
        .body(Body::from(crate::i18n::lang_js()))
        .unwrap_or_else(|_| (StatusCode::INTERNAL_SERVER_ERROR, "lang.js unavailable").into_response())
}

pub(super) async fn api_update(State(st): State<Arc<AppState>>) -> Result<Json<Value>, ApiError> {
    let u = crate::lock::lk(&st.update).clone();
    serde_json::to_value(&u)
        .map(Json)
        .map_err(|_| ApiError::internal("serialize failed"))
}

pub(super) async fn api_update_check(State(st): State<Arc<AppState>>) -> Result<Json<Value>, ApiError> {
    let st2 = st.clone();
    let _ = blocking(move || crate::update::check_now(&st2)).await;
    api_update(State(st)).await
}

pub(super) async fn api_update_apply(State(st): State<Arc<AppState>>) -> Result<Json<Value>, ApiError> {
    crate::update::spawn_apply(st).map_err(ApiError::bad)?;
    Ok(Json(json!({ "ok": true })))
}
