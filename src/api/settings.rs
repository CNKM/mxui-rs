//! Settings: config read/write, mame.ini editing, favorites and the last-folder marker.

use axum::extract::State;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use super::{blocking, spawn_art_warmer, ApiError};
use crate::config::{self, Config};
use crate::mameini::MameIni;
use crate::AppState;

/// The fields the settings page may change. Everything else in `config.json` (window geometry,
/// last folder / machine, port, open_browser) is owned by other writers and stays untouched.
/// Unknown JSON fields are ignored, so posting the whole config still works.
#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct SettingsPatch {
    lang: Option<String>,
    theme: Option<String>,
    view: Option<String>,
    /// 列表排序方式（顶栏下拉），写入 config.json 的 `sort`
    sort: Option<String>,
    /// 排序方向："asc" / "desc" / ""（跟随字段自然方向）
    sort_dir: Option<String>,
    icon_size: Option<u32>,
    hide_console: Option<bool>,
    extra_args: Option<String>,
    names_list: Option<String>,
    auto_audit: Option<bool>,
    mame_dir: Option<String>,
    mame_exe: Option<String>,
    rail_collapsed: Option<bool>,
    run_defaults: Option<config::RunDefaults>,
    art_dirs: Option<HashMap<String, String>>,
    /// 全局排除的筛选分类 id（左侧栏 ⊘），列表与随机都不再出现这些分类
    excluded: Option<Vec<String>>,
}

impl SettingsPatch {
    fn apply_to(self, c: &mut Config) {
        if let Some(v) = self.lang {
            c.lang = v;
        }
        if let Some(v) = self.theme {
            c.theme = v;
        }
        if let Some(v) = self.view {
            c.view = v;
        }
        if let Some(v) = self.sort {
            c.sort = v;
        }
        if let Some(v) = self.sort_dir {
            c.sort_dir = v;
        }
        if let Some(v) = self.icon_size {
            c.icon_size = v;
        }
        if let Some(v) = self.hide_console {
            c.hide_console = v;
        }
        if let Some(v) = self.extra_args {
            c.extra_args = v;
        }
        if let Some(v) = self.names_list {
            c.names_list = v;
        }
        if let Some(v) = self.auto_audit {
            c.auto_audit = v;
        }
        if let Some(v) = self.mame_dir {
            c.mame_dir = v;
        }
        if let Some(v) = self.mame_exe {
            c.mame_exe = v;
        }
        if let Some(v) = self.rail_collapsed {
            c.rail_collapsed = v;
        }
        if let Some(v) = self.run_defaults {
            c.run_defaults = v;
        }
        if let Some(v) = self.art_dirs {
            c.art_dirs = v;
        }
        if let Some(v) = self.excluded {
            c.excluded = v;
        }
    }
}

pub(super) async fn api_settings_get(State(st): State<Arc<AppState>>) -> Json<Value> {
    let cfg = crate::lock::rd(&st.cfg).clone();
    Json(json!(cfg))
}

pub(super) async fn api_settings_set(
    State(st): State<Arc<AppState>>,
    Json(patch): Json<SettingsPatch>,
) -> Result<Json<Value>, ApiError> {
    let st2 = st.clone();
    // validation, file copies and the config write are blocking IO: keep them off the async worker
    let (path_changed, cn_changed, warning) = blocking(move || apply_settings(&st2, patch)).await??;
    if path_changed {
        st.reset_mame_context();
        crate::ensure_data(st.clone(), false);
        spawn_art_warmer(st.clone());
    } else if cn_changed {
        crate::ensure_data(st.clone(), false);
    }
    Ok(Json(json!({ "ok": true, "warning": warning })))
}

fn apply_settings(st: &Arc<AppState>, patch: SettingsPatch) -> Result<(bool, bool, Option<String>), ApiError> {
    // serialize config writes: a last-folder / last-machine save must not be overwritten by the
    // snapshot this request carries (and vice versa)
    let _save = crate::lock::lk(&st.save_lock);
    let (mut newcfg, old_dir, old_exe, old_cn) = {
        let c = crate::lock::rd(&st.cfg);
        (c.clone(), c.mame_dir.clone(), c.mame_exe.clone(), c.names_list.clone())
    };
    patch.apply_to(&mut newcfg);
    // bounds the UI relies on: icon size range, the two supported views, zh / en
    newcfg.normalize();
    let path_changed = old_dir != newcfg.mame_dir || old_exe != newcfg.mame_exe;
    if path_changed {
        // never accept a MAME folder without the executable: the user would just sit in front of
        // an empty library without knowing why
        let exe = newcfg.mame_exe_path();
        if !exe.is_file() {
            return Err(ApiError::bad(crate::tr!(
                "未找到 MAME 可执行文件：{}。请选择包含 mame.exe 的目录。",
                exe.to_string_lossy()
            )));
        }
    }
    // 游戏名称列表：用户选的是任意路径 → 复制到 MAME 目录（ui.ini 同级），配置只存文件名；
    // 已经是文件名（MAME 目录里存在）就直接用；空 = 清除（默认）
    let mdir = newcfg.dir();
    let mut cn = newcfg.names_list.trim().to_string();
    let mut cn_copied = false;
    if !cn.is_empty() {
        let p = PathBuf::from(&cn);
        let is_path = p.is_absolute() || cn.contains('/') || cn.contains('\\');
        if is_path {
            if !p.is_file() {
                return Err(ApiError::bad(crate::tr!("未找到游戏名称列表文件：{}", cn)));
            }
            let fname = match p.file_name() {
                Some(f) => f.to_string_lossy().to_string(),
                None => return Err(ApiError::bad(crate::tr!("未找到游戏名称列表文件：{}", cn))),
            };
            let target = mdir.join(&fname);
            let same = std::fs::canonicalize(&p).ok() == std::fs::canonicalize(&target).ok();
            if !same {
                if let Err(e) = std::fs::copy(&p, &target) {
                    return Err(ApiError::bad(crate::tr!("复制游戏名称列表失败：{}", e)));
                }
                cn_copied = true;
            }
            cn = fname;
        } else if !mdir.join(&cn).is_file() {
            // 换了 MAME 目录：旧目录里有这个文件就带过来，否则当作清除
            let old_file = PathBuf::from(&old_dir).join(&cn);
            if path_changed && old_file.is_file() {
                let _ = std::fs::copy(&old_file, mdir.join(&cn));
            }
            if !mdir.join(&cn).is_file() {
                if path_changed {
                    cn.clear();
                } else {
                    return Err(ApiError::bad(crate::tr!("未找到游戏名称列表文件：{}", cn)));
                }
            }
        }
    }
    newcfg.names_list = cn;
    let cn_changed = old_cn != newcfg.names_list || path_changed || cn_copied;
    // persist first: a failed write must leave the running config untouched
    if let Err(e) = config::save(&newcfg) {
        crate::logging::log(format!("config save failed: {}", e));
        return Err(ApiError::internal(e.to_string()));
    }
    {
        let mut c = crate::lock::wr(&st.cfg);
        *c = newcfg.clone();
    }
    crate::i18n::set_lang(&newcfg.lang);
    let mut warning = None;
    if cn_changed {
        // 同步到 MAME 自己的 ui.ini（system_names）；清除时写回默认（空）。写失败时配置仍然
        // 保存成功，但把原因带回去让界面提示用户（而不是静默失败）
        if let Err(e) = crate::library::write_system_names(&newcfg.dir(), &newcfg.names_list) {
            crate::logging::log(format!("ui.ini system_names write failed: {}", e));
            warning = Some(crate::tr!("配置已保存，但写入 MAME ui.ini 失败：{}", e));
        }
    }
    Ok((path_changed, cn_changed, warning))
}

#[derive(Deserialize)]
pub(super) struct FavBody {
    name: String,
    add: bool,
}

pub(super) async fn api_favorite(State(st): State<Arc<AppState>>, Json(b): Json<FavBody>) -> Result<Json<Value>, ApiError> {
    let (name, add) = (b.name, b.add);
    blocking(move || st.db.set_favorite(&name, add)).await?.map_err(ApiError::internal)?;
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub(super) struct LastFolderBody {
    folder: String,
}

/// Remember the folder the user is browsing so the next start restores it.
pub(super) async fn api_last_folder(State(st): State<Arc<AppState>>, Json(b): Json<LastFolderBody>) -> Result<Json<Value>, ApiError> {
    let folder = b.folder.trim().to_string();
    blocking(move || -> Result<(), ApiError> {
        // serialized with the other config writers (settings save, last-machine save)
        let _save = crate::lock::lk(&st.save_lock);
        let prev = {
            let c = crate::lock::rd(&st.cfg);
            if c.last_folder == folder {
                return Ok(());
            }
            c.last_folder.clone()
        };
        let snapshot = {
            let mut c = crate::lock::wr(&st.cfg);
            c.last_folder = folder;
            c.clone()
        };
        if let Err(e) = config::save(&snapshot) {
            // roll back so the running config keeps matching what is on disk
            crate::lock::wr(&st.cfg).last_folder = prev;
            return Err(ApiError::internal(e.to_string()));
        }
        Ok(())
    })
    .await??;
    Ok(Json(json!({ "ok": true })))
}

pub(super) async fn api_ini_get(State(st): State<Arc<AppState>>) -> Result<Json<Value>, ApiError> {
    let v = blocking(move || -> Result<Value, ApiError> {
        let mame_dir = crate::lock::rd(&st.cfg).dir();
        let path = mame_dir.join("mame.ini");
        // a file that exists but cannot be read is an error, not an empty option list: report
        // it so the UI does not show "no options" for a permission / lock problem
        if path.is_file() {
            std::fs::read_to_string(&path).map_err(|e| ApiError::internal(crate::tr!("读取 mame.ini 失败：{}", e)))?;
        }
        Ok(MameIni::load(&path).to_json())
    })
    .await??;
    Ok(Json(v))
}

#[derive(Deserialize)]
pub(super) struct IniSetBody {
    updates: Map<String, Value>,
}

pub(super) async fn api_ini_set(State(st): State<Arc<AppState>>, Json(body): Json<IniSetBody>) -> Result<Json<Value>, ApiError> {
    blocking(move || -> Result<Json<Value>, ApiError> {
        let mame_dir = crate::lock::rd(&st.cfg).dir();
        let path = mame_dir.join("mame.ini");
        if !path.is_file() {
            return Err(ApiError::bad("mame.ini not found"));
        }
        let mut ini = MameIni::load(&path);
        let mut changed = 0;
        for (k, v) in &body.updates {
            let sv = match v {
                Value::String(s) => s.clone(),
                Value::Bool(b) => {
                    if *b { "1".to_string() } else { "0".to_string() }
                }
                Value::Number(n) => n.to_string(),
                _ => continue,
            };
            if ini.set(k, &sv) {
                changed += 1;
            }
        }
        let _ = std::fs::copy(&path, mame_dir.join("mame.ini.mxui-rs.bak"));
        ini.save().map_err(|e| ApiError::internal(e.to_string()))?;
        Ok(Json(json!({ "ok": true, "changed": changed })))
    })
    .await?
}

/* ---------------- log viewer ---------------- */

/// GET /api/log — current `mxui.log` (tail only when large) + its total size.
pub(super) async fn api_log_get() -> Result<Json<Value>, ApiError> {
    let (content, size, truncated) = blocking(|| crate::logging::read_tail(crate::logging::TAIL_MAX)).await??;
    Ok(Json(json!({
        "ok": true,
        "path": crate::logging::log_path().display().to_string(),
        "size": size,
        "content": content,
        "truncated": truncated,
        "limit": crate::logging::TAIL_MAX,
    })))
}

/// POST /api/log/clear — delete mxui.log (and mxui.log.1); returns the freed byte count.
pub(super) async fn api_log_clear() -> Result<Json<Value>, ApiError> {
    let freed = blocking(crate::logging::clear).await??;
    crate::logging::log(crate::tr!("日志已清空（释放 {} 字节）", freed));
    Ok(Json(json!({ "ok": true, "freed": freed })))
}
