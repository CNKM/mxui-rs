//! Self-update endpoints, the i18n dictionary script and the "open in browser" helper.

use axum::body::Body;
use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

use super::{blocking, ApiError};
use crate::AppState;

#[derive(Deserialize)]
pub(super) struct OpenBody {
    u: String,
}

/// Only plain web URLs leave the app: http(s) with a non-empty host, printable ASCII without
/// quotes / backslashes / angle brackets / backticks, at most 500 chars. The browser is opened
/// with ShellExecuteW (never a shell), so cmd metacharacters are not interpreted either way.
fn validate_open_url(raw: &str) -> Option<String> {
    let u = raw.trim();
    if u.is_empty() || u.len() > 500 {
        return None;
    }
    let rest = u.strip_prefix("https://").or_else(|| u.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() || host.starts_with(':') {
        return None;
    }
    if !u.bytes().all(|b| (0x21..=0x7e).contains(&b)) {
        return None;
    }
    if u.chars().any(|c| matches!(c, '"' | '\\' | '<' | '>' | '`' | '^' | '|')) {
        return None;
    }
    Some(u.to_string())
}

#[cfg(windows)]
fn open_external(url: &str) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    let file: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
    let r = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if r.0 as isize > 32 {
        Ok(())
    } else {
        Err(format!("ShellExecuteW failed: {}", r.0 as isize))
    }
}

#[cfg(not(windows))]
fn open_external(url: &str) -> Result<(), String> {
    let cmd = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    std::process::Command::new(cmd).arg(url).spawn().map(|_| ()).map_err(|e| e.to_string())
}

pub(super) async fn api_open_url(Json(body): Json<OpenBody>) -> Result<Json<Value>, ApiError> {
    let u = validate_open_url(&body.u).ok_or_else(|| ApiError::bad("bad url"))?;
    open_external(&u).map_err(ApiError::internal)?;
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::validate_open_url;

    #[test]
    fn open_url_accepts_only_plain_web_urls() {
        assert_eq!(validate_open_url(" https://github.com/CNKM/mxui-rs/releases ").as_deref(), Some("https://github.com/CNKM/mxui-rs/releases"));
        assert!(validate_open_url("http://127.0.0.1:17890/x?a=1&b=2").is_some());
        // shell / cmd metacharacters, quotes, spaces, other schemes and a missing host are refused
        for bad in [
            "https://example.com/|whoami",
            "https://example.com/^x",
            "https://example.com/a b",
            "https://example.com/\"x\"",
            "https://example.com/<x>",
            "javascript:alert(1)",
            "file:///C:/Windows/win.ini",
            "http://",
            "https:///path",
            "https://example.com/中文",
            "",
        ] {
            assert!(validate_open_url(bad).is_none(), "should reject {:?}", bad);
        }
        assert!(validate_open_url(&format!("https://example.com/{}", "a".repeat(500))).is_none());
    }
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
