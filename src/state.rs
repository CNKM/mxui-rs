//! Shared application state and progress reporting (used by the server, the importer and the shell).

use crate::art;
use crate::config::Config;
use crate::db::Db;
use crate::run;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};

#[derive(Clone, Default, serde::Serialize)]
pub struct Progress {
    pub stage: String,
    pub cur: u64,
    pub total: u64,
    pub msg: String,
}

pub struct AppState {
    pub cfg: RwLock<Config>,
    pub db: Db,
    pub art: RwLock<art::ArtStore>,
    pub run: Arc<run::RunState>,
    pub progress: Mutex<Progress>,
    pub busy: AtomicBool,
    pub pending_rebuild: AtomicBool,
    /// true while a manual ROM audit (spawn_audit) is running
    pub auditing: AtomicBool,
    pub started: i64,
    pub folders_cache: Mutex<Option<(String, serde_json::Value)>>,
    pub update: Mutex<crate::update::UpdateState>,
    /// bumped whenever a new art warm thread is started (older ones exit)
    pub art_warm_gen: std::sync::atomic::AtomicU64,
    /// serializes config-file writes (settings save, last-folder, last-machine, window geometry)
    pub save_lock: Mutex<()>,
}

impl AppState {
    pub fn reset_mame_context(&self) {
        let cfg = crate::lock::rd(&self.cfg).clone();
        *crate::lock::wr(&self.art) = art::ArtStore::new(cfg.dir(), cfg.art_dirs.clone());
    }
}

pub fn set_progress(st: &AppState, stage: &str, cur: u64, total: u64) {
    if let Ok(mut p) = st.progress.lock() {
        p.stage = stage.to_string();
        p.cur = cur;
        p.total = total;
        p.msg.clear();
    }
}

/// Record a failed manual ROM audit (stage "audit-error" + message). Kept apart from the build
/// failure stage so the startup overlay never reports an audit failure as "初始化失败" or offers
/// a build retry for it.
pub fn set_audit_error(st: &AppState, msg: impl Into<String>) {
    if let Ok(mut p) = st.progress.lock() {
        p.stage = "audit-error".to_string();
        p.cur = 0;
        p.total = 0;
        p.msg = msg.into();
        crate::logging::log(format!("audit error: {}", p.msg));
    }
}

/// Record a background failure (stage "error" + message) so the UI can show the reason and
/// offer a retry instead of waiting forever.
pub fn set_error(st: &AppState, msg: impl Into<String>) {
    if let Ok(mut p) = st.progress.lock() {
        p.stage = "error".to_string();
        p.cur = 0;
        p.total = 0;
        p.msg = msg.into();
        crate::logging::log(format!("background error: {}", p.msg));
    }
}
