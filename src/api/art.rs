//! Artwork endpoints and the background art-index warmer.

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::header;
use axum::response::Response;
use axum::Json;
use serde_json::{json, Value};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use super::{blocking, ApiError};
use crate::art;
use crate::AppState;

pub(super) async fn api_game_art(State(st): State<Arc<AppState>>, Path(name): Path<String>) -> Json<Value> {
    let kinds: Vec<Value> = blocking(move || {
        let art = crate::lock::rd(&st.art);
        art.available(&name)
            .into_iter()
            .map(|k| json!({ "kind": k, "count": art.count(k, &name) }))
            .collect()
    })
    .await
    .unwrap_or_default();
    Json(json!({ "kinds": kinds }))
}

pub(super) async fn api_art(State(st): State<Arc<AppState>>, Path((kind, name)): Path<(String, String)>) -> Result<Response, ApiError> {
    art_response(st, kind, name, 0).await
}

pub(super) async fn api_art_idx(
    State(st): State<Arc<AppState>>,
    Path((kind, name, idx)): Path<(String, String, u32)>,
) -> Result<Response, ApiError> {
    art_response(st, kind, name, idx).await
}

async fn art_response(st: Arc<AppState>, kind: String, name: String, idx: u32) -> Result<Response, ApiError> {
    if !art::is_kind(&kind) {
        return Err(ApiError::not_found("bad kind"));
    }
    // `ArtStore::get` may build the kind index on first use: keep it off the async workers
    let got = blocking(move || {
        let art = crate::lock::rd(&st.art);
        art.get(&kind, &name, idx)
    })
    .await?;
    match got {
        Some((bytes, mime)) => Response::builder()
            .header(header::CONTENT_TYPE, mime)
            .header(header::CACHE_CONTROL, "public, max-age=86400")
            .body(Body::from(bytes))
            .map_err(|e| ApiError::internal(e.to_string())),
        None => Err(ApiError::not_found("no art")),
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
                let art = crate::lock::rd(&st.art);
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
            let art = crate::lock::rd(&st.art);
            art.evict_idle(None);
        }
    });
}
