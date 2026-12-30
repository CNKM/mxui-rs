//! Launching MAME, stopping it, ROM audit / retry triggers and IPS patches.

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use super::{blocking, ApiError};
use crate::config;
use crate::ips;
use crate::mameini::MameIni;
use crate::run::{self, RunOpts};
use crate::AppState;

#[derive(Deserialize)]
pub(super) struct RunBody {
    name: String,
    #[serde(default)]
    opts: RunOpts,
}

pub(super) async fn api_run(State(st): State<Arc<AppState>>, Json(body): Json<RunBody>) -> Result<Json<Value>, ApiError> {
    let name = body.name.clone();
    let st2 = st.clone();
    // mame.ini lookup and argument building read files: keep them off the async worker
    let (exe, mame_dir, hide_console, args) = blocking(move || -> Result<(PathBuf, PathBuf, bool, Vec<String>), ApiError> {
        let cfg = crate::lock::rd(&st2.cfg).clone();
        let mame_dir = cfg.dir();
        let exe = cfg.mame_exe_path();
        if !exe.is_file() {
            return Err(ApiError::bad(format!("MAME executable not found: {}", exe.to_string_lossy())));
        }
        let ini = MameIni::load(&mame_dir.join("mame.ini"));
        let ini_rompath = ini.get("rompath").unwrap_or_default();
        let ips_zip = mame_dir.join("ipscache").join("roms").join(format!("{}.zip", body.name));
        let (ips_rom, ips_cfg) = if ips_zip.is_file() {
            (
                Some(mame_dir.join("ipscache").join("roms")),
                Some(mame_dir.join("ipscache").join("cfg")),
            )
        } else {
            (None, None)
        };
        let args = run::build_args(
            &body.name,
            &body.opts,
            &cfg.extra_args,
            &ini_rompath,
            ips_rom.as_deref(),
            ips_cfg.as_deref(),
        );
        Ok((exe, mame_dir, cfg.hide_console, args))
    })
    .await??;
    match run::spawn_mame(st.run.clone(), exe, mame_dir, hide_console, name.clone(), args).await {
        Ok(v) => {
            let st3 = st.clone();
            let name3 = name.clone();
            // play count + last-machine marker are DB / file writes: blocking pool
            let _ = blocking(move || {
                st3.db.record_play(&name3);
                let _save = crate::lock::lk(&st3.save_lock);
                let mut c = crate::lock::wr(&st3.cfg);
                c.last_machine = name3.clone();
                let _ = config::save(&c);
            })
            .await;
            Ok(Json(v))
        }
        Err(e) => Err(ApiError::bad(e)),
    }
}

pub(super) async fn api_stop(State(st): State<Arc<AppState>>) -> Result<Json<Value>, ApiError> {
    blocking(move || run::kill_running(&st.run)).await?.map(Json).map_err(ApiError::internal)
}

pub(super) async fn api_audit(State(st): State<Arc<AppState>>) -> Result<Json<Value>, ApiError> {
    let exe = crate::lock::rd(&st.cfg).mame_exe_path();
    if !exe.is_file() {
        return Err(ApiError::bad(crate::tr!(
            "未找到 MAME 可执行文件：{}。请先在「设置 → 路径」里指定 MAME 目录。",
            exe.to_string_lossy()
        )));
    }
    if st.busy.load(Ordering::Relaxed) {
        return Err(ApiError::conflict(crate::i18n::t("正在准备游戏库，请等建库完成后再校验 ROM。")));
    }
    if st.auditing.load(Ordering::Relaxed) {
        return Err(ApiError::conflict(crate::i18n::t("正在校验 ROM，请稍候。")));
    }
    // clear a previous failure right away so the audit dialog does not flash the old error
    crate::set_progress(&st, "roms-index", 0, 0);
    if !crate::spawn_audit(st.clone()) {
        return Err(ApiError::conflict(crate::i18n::t("正在校验 ROM，请稍候。")));
    }
    Ok(Json(json!({ "ok": true })))
}

/// Retry the background build after a failure (the UI's 「重试」 button).
pub(super) async fn api_retry(State(st): State<Arc<AppState>>) -> Result<Json<Value>, ApiError> {
    let exe = crate::lock::rd(&st.cfg).mame_exe_path();
    if !exe.is_file() {
        return Err(ApiError::bad(crate::tr!(
            "未找到 MAME 可执行文件：{}。请选择包含 mame.exe 的目录。",
            exe.to_string_lossy()
        )));
    }
    crate::set_progress(&st, "init", 0, 0);
    crate::ensure_data(st.clone(), false);
    Ok(Json(json!({ "ok": true })))
}

/// Everything the IPS dialog shows: the patches found in `<mame>/ips`, the machine's ROM zip
/// (for the copy-path row), the ips folder and whether a patched ROM overlay is already active.
pub(super) async fn api_ips_list(State(st): State<Arc<AppState>>, Path(name): Path<String>) -> Json<Value> {
    let v = blocking(move || {
        let mame_dir = crate::lock::rd(&st.cfg).dir();
        let patches = ips::list_ips(&mame_dir, &name);
        let (cloneof, romof) = st
            .db
            .machine_detail(&name)
            .ok()
            .flatten()
            .map(|d| {
                (
                    d["cloneof"].as_str().unwrap_or("").to_string(),
                    d["romof"].as_str().unwrap_or("").to_string(),
                )
            })
            .unwrap_or_default();
        let ini = MameIni::load(&mame_dir.join("mame.ini"));
        let rom_dirs = crate::audit::rom_dirs_from_ini(&ini, &mame_dir);
        let game_file = ips::find_game_zip(&rom_dirs, &[name.as_str(), cloneof.as_str(), romof.as_str()]);
        let ips_dir = mame_dir.join("ips").join(&name);
        let cache_zip = mame_dir.join("ipscache").join("roms").join(format!("{}.zip", name));
        json!({
            "patches": patches,
            "game_file": game_file.map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
            "ips_dir": ips_dir.to_string_lossy().to_string(),
            "cache_zip": if cache_zip.is_file() { cache_zip.to_string_lossy().to_string() } else { String::new() },
        })
    })
    .await
    .unwrap_or_else(|_| json!({ "patches": [], "game_file": "", "ips_dir": "", "cache_zip": "" }));
    Json(v)
}

#[derive(Deserialize)]
pub(super) struct IpsImportQuery {
    name: String,
    filename: String,
}

/// Save a user-picked `.ips` patch into `<mame_dir>/ips/<machine>/`; the request body is the raw file.
pub(super) async fn api_ips_import(
    State(st): State<Arc<AppState>>,
    Query(q): Query<IpsImportQuery>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let file = blocking(move || -> Result<String, ApiError> {
        let mame_dir = crate::lock::rd(&st.cfg).dir();
        ips::save_ips_file(&mame_dir, &q.name, &q.filename, &body).map_err(ApiError::bad)
    })
    .await??;
    Ok(Json(json!({ "ok": true, "file": file })))
}

#[derive(Deserialize)]
pub(super) struct IpsClearBody {
    name: String,
}

/// Remove the patched ROM overlay so the game runs its original set again.
pub(super) async fn api_ips_clear(State(st): State<Arc<AppState>>, Json(b): Json<IpsClearBody>) -> Result<Json<Value>, ApiError> {
    let name = b.name.clone();
    let removed = blocking(move || -> Result<bool, ApiError> {
        let mame_dir = crate::lock::rd(&st.cfg).dir();
        ips::clear_ips_cache(&mame_dir, &name).map_err(ApiError::bad)
    })
    .await??;
    Ok(Json(json!({ "ok": true, "removed": removed })))
}

#[derive(Deserialize)]
pub(super) struct IpsApplyBody {
    name: String,
}

/// Apply the IPS patches of a machine: unzips the needed ROMs, patches them and writes the
/// `ipscache/roms/<machine>.zip` overlay. All of that is blocking I/O, so it runs on the blocking
/// pool instead of a tokio worker.
pub(super) async fn api_ips_apply(State(st): State<Arc<AppState>>, Json(b): Json<IpsApplyBody>) -> Result<Json<Value>, ApiError> {
    let st_db = st.clone();
    let name = b.name.clone();
    let res = blocking(move || -> Result<Value, ApiError> {
        let mame_dir = crate::lock::rd(&st_db.cfg).dir();
        let ini = MameIni::load(&mame_dir.join("mame.ini"));
        let rom_dirs = crate::audit::rom_dirs_from_ini(&ini, &mame_dir);
        let detail = match st_db.db.machine_detail(&name) {
            Ok(Some(v)) => v,
            _ => return Err(ApiError::new(StatusCode::NOT_FOUND, "machine not found")),
        };
        let roms: Vec<(String, u32, String, String)> = detail["roms"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|r| {
                        (
                            r["name"].as_str().unwrap_or("").to_string(),
                            u32::from_str_radix(r["crc"].as_str().unwrap_or("0"), 16).unwrap_or(0),
                            r["merge"].as_str().unwrap_or("").to_string(),
                            r["region"].as_str().unwrap_or("").to_string(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let cloneof = detail["cloneof"].as_str().unwrap_or("").to_string();
        let romof = detail["romof"].as_str().unwrap_or("").to_string();
        ips::apply_ips(&mame_dir, &name, &rom_dirs, &roms, &cloneof, &romof).map_err(ApiError::bad)
    })
    .await?;
    res.map(Json)
}
