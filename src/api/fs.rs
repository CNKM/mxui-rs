//! Folder / file browser used by the path pickers (`GET /api/fs?path=<dir>&files=<ext>`).

use axum::extract::{Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

use super::blocking;
use crate::AppState;

#[derive(Deserialize, Default)]
pub(super) struct FsParams {
    path: Option<String>,
    /// 逗号分隔的扩展名过滤（如 `lst`；`*` = 全部文件）；给出时响应里附带 `files` 列表
    files: Option<String>,
}

fn fs_roots() -> Vec<Value> {
    let mut v = Vec::new();
    #[cfg(windows)]
    {
        for c in b'A'..=b'Z' {
            let p = format!("{}:\\", c as char);
            if std::path::Path::new(&p).is_dir() {
                v.push(json!({ "name": format!("{}:", c as char), "path": p }));
            }
        }
    }
    #[cfg(not(windows))]
    {
        v.push(json!({ "name": "/", "path": "/" }));
    }
    v
}

/// Folder browser for the path options in mame.ini and the MAME directory setting:
/// `GET /api/fs?path=<dir>` -> { path, parent, dirs:[{name,path}], roots:[{name,path}] }
/// With `files=<ext,ext>` the response also carries `files:[{name,path,size}]` for that folder.
pub(super) async fn api_fs(State(st): State<Arc<AppState>>, Query(q): Query<FsParams>) -> Json<Value> {
    Json(
        blocking(move || fs_json(&st, q))
            .await
            .unwrap_or_else(|_| json!({ "path": "", "parent": null, "dirs": [], "roots": [], "mame": false, "files": [] })),
    )
}

fn fs_json(st: &Arc<AppState>, q: FsParams) -> Value {
    let roots = fs_roots();
    let raw = q.path.unwrap_or_default().trim().to_string();
    let mut dir = PathBuf::from(&raw);
    if raw.is_empty() || !dir.is_dir() {
        let mame = crate::lock::rd(&st.cfg).dir();
        dir = if mame.is_dir() {
            mame
        } else {
            PathBuf::from(roots.first().and_then(|r| r["path"].as_str()).unwrap_or("."))
        };
    }
    let parent = dir
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .filter(|s| !s.is_empty() && PathBuf::from(s).is_dir());
    let mut names: Vec<(String, String)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with('.') {
                    continue;
                }
                names.push((name, p.to_string_lossy().to_string()));
            }
        }
    }
    names.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    let dirs: Vec<Value> = names
        .into_iter()
        .map(|(name, path)| {
            let p = std::path::Path::new(&path);
            let mame = p.join("mame.exe").is_file() || p.join("mame.ini").is_file();
            json!({ "name": name, "path": path, "mame": mame })
        })
        .collect();
    let mut files: Vec<Value> = Vec::new();
    if let Some(spec) = q.files.as_deref() {
        let exts: Vec<String> = spec
            .split(',')
            .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        let all = exts.iter().any(|e| e == "*");
        if let Ok(rd) = std::fs::read_dir(&dir) {
            let mut v: Vec<(String, String, u64)> = Vec::new();
            for e in rd.flatten() {
                let p = e.path();
                if !p.is_file() {
                    continue;
                }
                let name = e.file_name().to_string_lossy().to_string();
                let ok = all
                    || p.extension()
                        .map(|x| exts.contains(&x.to_string_lossy().to_ascii_lowercase()))
                        .unwrap_or(false);
                if !ok {
                    continue;
                }
                let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                v.push((name, p.to_string_lossy().to_string(), size));
            }
            v.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
            files = v.into_iter().map(|(name, path, size)| json!({ "name": name, "path": path, "size": size })).collect();
        }
    }
    json!({
        "path": dir.to_string_lossy().to_string(),
        "parent": parent,
        "dirs": dirs,
        "roots": roots,
        "mame": dir.join("mame.exe").is_file() || dir.join("mame.ini").is_file(),
        "files": files,
    })
}
