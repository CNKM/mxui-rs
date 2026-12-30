//! Shared application state and progress reporting (used by the server, the importer and the shell).

use crate::art;
use crate::config::{Config, ConfigWarning};
use crate::db::Db;
use crate::run;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, RwLock};

/// The single background-work slot (`AppState::work`): a library rebuild and a manual ROM
/// audit are mutually exclusive, and taking the slot is one atomic compare-and-swap so two
/// concurrent requests can never both start.
pub const WORK_IDLE: u8 = 0;
pub const WORK_BUILDING: u8 = 1;
pub const WORK_AUDITING: u8 = 2;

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
    /// current holder of the background-work slot: WORK_IDLE / WORK_BUILDING / WORK_AUDITING
    pub work: AtomicU8,
    pub pending_rebuild: AtomicBool,
    pub started: i64,
    pub folders_cache: Mutex<Option<(String, serde_json::Value)>>,
    pub update: Mutex<crate::update::UpdateState>,
    /// bumped whenever a new art warm thread is started (older ones exit)
    pub art_warm_gen: std::sync::atomic::AtomicU64,
    /// serializes config-file writes (settings save, last-folder, last-machine, window geometry)
    pub save_lock: Mutex<()>,
    /// set when config.json existed but could not be read/parsed at startup (the broken file was
    /// kept as a backup and defaults are in use); reported through /api/state
    pub config_warning: Option<ConfigWarning>,
}

impl AppState {
    pub fn reset_mame_context(&self) {
        let cfg = crate::lock::rd(&self.cfg).clone();
        *crate::lock::wr(&self.art) = art::ArtStore::new(cfg.dir(), cfg.art_dirs.clone());
    }
    /// A library (re)build is running.
    pub fn busy(&self) -> bool {
        self.work.load(Ordering::SeqCst) == WORK_BUILDING
    }
    /// A manual ROM audit is running.
    pub fn auditing(&self) -> bool {
        self.work.load(Ordering::SeqCst) == WORK_AUDITING
    }
    /// Atomically take the background-work slot for `kind`; false when another job holds it.
    pub fn try_begin_work(&self, kind: u8) -> bool {
        self.work
            .compare_exchange(WORK_IDLE, kind, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }
    /// Release the background-work slot.
    pub fn end_work(&self) {
        self.work.store(WORK_IDLE, Ordering::SeqCst);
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
