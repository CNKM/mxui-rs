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
    pub started: i64,
    pub folders_cache: Mutex<Option<(String, serde_json::Value)>>,
    pub update: Mutex<crate::update::UpdateState>,
}

impl AppState {
    pub fn reset_mame_context(&self) {
        let cfg = self.cfg.read().unwrap().clone();
        *self.art.write().unwrap() = art::ArtStore::new(cfg.dir(), cfg.art_dirs.clone());
    }
}

pub fn set_progress(st: &AppState, stage: &str, cur: u64, total: u64) {
    if let Ok(mut p) = st.progress.lock() {
        p.stage = stage.to_string();
        p.cur = cur;
        p.total = total;
    }
}
