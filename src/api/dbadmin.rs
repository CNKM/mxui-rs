//! Database maintenance for Settings → Database: size / row counts, an "optimize" pass
//! (WAL checkpoint → VACUUM → ANALYZE → checkpoint) and an integrity check. Everything here
//! touches SQLite, so it runs on the blocking pool and never on a tokio worker.

use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use super::{blocking, ApiError};
use crate::AppState;

fn file_len(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

fn wal_path(db: &Path) -> PathBuf {
    PathBuf::from(format!("{}-wal", db.display()))
}

fn busy_err() -> ApiError {
    ApiError::conflict(crate::tr!("正在建库或校验 ROM，请稍后再试"))
}

/// GET /api/db — database file path / size, free pages (how much VACUUM could give back),
/// library counters and whether a build or audit is currently running (the UI disables the
/// maintenance buttons during those).
pub(super) async fn api_db_info(State(st): State<Arc<AppState>>) -> Result<Json<Value>, ApiError> {
    let v = blocking(move || -> Result<Value, ApiError> {
        let c = st.db.conn().map_err(|e| ApiError::internal(e.to_string()))?;
        let count = |sql: &str| -> i64 { c.query_row(sql, [], |r| r.get(0)).unwrap_or(0) };
        let machines = count("SELECT COUNT(*) FROM machines");
        let audited = count("SELECT COUNT(*) FROM machines WHERE audited = 1");
        let favorites = count("SELECT COUNT(*) FROM favorites");
        let ratings = count("SELECT COUNT(*) FROM rating WHERE score <> 0");
        let plays_rows = count("SELECT COUNT(*) FROM plays WHERE count > 0");
        let plays_total = count("SELECT COALESCE(SUM(count), 0) FROM plays");
        let dats = count("SELECT COUNT(*) FROM dats");
        // free pages are what VACUUM can actually give back to the file system
        let free_pages = count("PRAGMA freelist_count");
        let page_size = count("PRAGMA page_size");
        let reclaimable = (free_pages.max(0) as u64).saturating_mul(page_size.max(0) as u64);
        drop(c);
        let size = file_len(&st.db.path);
        let wal_size = file_len(&wal_path(&st.db.path));
        Ok(json!({
            "ok": true,
            "path": st.db.path.display().to_string(),
            "size": size,
            "wal_size": wal_size,
            "free_pages": free_pages,
            "page_size": page_size,
            "reclaimable": reclaimable,
            "machines": machines,
            "audited": audited,
            "favorites": favorites,
            "ratings": ratings,
            "plays_rows": plays_rows,
            "plays_total": plays_total,
            "dats": dats,
            "busy": st.busy(),
            "auditing": st.auditing(),
        }))
    })
    .await??;
    Ok(Json(v))
}

/// POST /api/db/optimize — maintain the database without changing its data:
/// 1. checkpoint the WAL into the main file,
/// 2. VACUUM (rebuild the file: reclaims free pages left by deletions, defragments, rebuilds indexes),
/// 3. ANALYZE (refresh the query-planner statistics),
/// 4. checkpoint + truncate the WAL again.
/// The file only shrinks when there are free pages to reclaim; on an already compact database the
/// size stays the same. Refused while a library rebuild or ROM audit is running.
pub(super) async fn api_db_optimize(State(st): State<Arc<AppState>>) -> Result<Json<Value>, ApiError> {
    if st.busy() || st.auditing() {
        return Err(busy_err());
    }
    let v = blocking(move || -> Result<Value, ApiError> {
        if st.busy() || st.auditing() {
            return Err(busy_err());
        }
        let t0 = Instant::now();
        let wal = wal_path(&st.db.path);
        let before = file_len(&st.db.path) + file_len(&wal);
        let c = st.db.conn().map_err(|e| ApiError::internal(e.to_string()))?;
        let free_pages: i64 = c.query_row("PRAGMA freelist_count", [], |r| r.get(0)).unwrap_or(0);
        // fold the WAL back first so VACUUM rewrites the current data, then checkpoint again so
        // the -wal file shrinks after the rewrite
        let _ = c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get::<_, i64>(0));
        c.execute_batch("VACUUM;").map_err(|e| ApiError::internal(crate::tr!("整理数据库失败：{}", e)))?;
        c.execute_batch("ANALYZE;").map_err(|e| ApiError::internal(crate::tr!("整理数据库失败：{}", e)))?;
        let _ = c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get::<_, i64>(0));
        drop(c);
        let after = file_len(&st.db.path) + file_len(&wal);
        let elapsed_ms = t0.elapsed().as_millis() as u64;
        crate::logging::log(format!(
            "database optimize: {} -> {} bytes, free pages {}, {} ms",
            before, after, free_pages, elapsed_ms
        ));
        Ok(json!({
            "ok": true,
            "before": before,
            "after": after,
            "freed": before.saturating_sub(after),
            "free_pages": free_pages,
            "elapsed_ms": elapsed_ms,
        }))
    })
    .await??;
    Ok(Json(v))
}

/// POST /api/db/integrity — read-only `PRAGMA integrity_check` over the whole database.
/// `healthy` is true only when SQLite answers with the single row "ok".
pub(super) async fn api_db_integrity(State(st): State<Arc<AppState>>) -> Result<Json<Value>, ApiError> {
    if st.busy() || st.auditing() {
        return Err(busy_err());
    }
    let v = blocking(move || -> Result<Value, ApiError> {
        if st.busy() || st.auditing() {
            return Err(busy_err());
        }
        let t0 = Instant::now();
        let c = st.db.conn().map_err(|e| ApiError::internal(e.to_string()))?;
        let mut stmt = c.prepare("PRAGMA integrity_check").map_err(|e| ApiError::internal(e.to_string()))?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(|e| ApiError::internal(e.to_string()))?;
        let mut messages: Vec<String> = Vec::new();
        for r in rows {
            messages.push(r.map_err(|e| ApiError::internal(e.to_string()))?);
            if messages.len() >= 20 {
                break; // enough to show what is wrong; keep the response bounded
            }
        }
        let healthy = messages.len() == 1 && messages[0].eq_ignore_ascii_case("ok");
        let elapsed_ms = t0.elapsed().as_millis() as u64;
        if healthy {
            crate::logging::log(format!("database integrity check: ok ({} ms)", elapsed_ms));
        } else {
            crate::logging::log(format!("database integrity check: {} problem(s), {} ms", messages.len(), elapsed_ms));
        }
        Ok(json!({
            "ok": true,
            "healthy": healthy,
            "messages": messages,
            "elapsed_ms": elapsed_ms,
        }))
    })
    .await??;
    Ok(Json(v))
}
