//! Library build pipeline: `mame -listxml` import, DAT import, ROM audit scheduling and the
//! background "ensure data" task. Everything here is independent from the window shell.
use crate::error::AppResult;

use crate::audit;
use crate::dats;
use crate::db;
use crate::listxml;
use crate::mameini::MameIni;
use crate::state::{set_progress, AppState};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::UNIX_EPOCH;

pub fn file_sig(p: &Path) -> String {
    match std::fs::metadata(p) {
        Ok(m) => {
            let mt = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            format!("{}:{}:{}", p.to_string_lossy(), m.len(), mt)
        }
        Err(_) => format!("{}:missing", p.to_string_lossy()),
    }
}

/// 配置的游戏名称列表文件：`names_list` 是 MAME 目录（ui.ini 同级）里的文件名（也兼容绝对路径）；
/// 空 = 未配置（MAME 内置名称）。
pub fn cn_file_path(mame_dir: &Path, names_list: &str) -> Option<PathBuf> {
    let name = names_list.trim();
    if name.is_empty() {
        return None;
    }
    let p = PathBuf::from(name);
    let p = if p.is_absolute() { p } else { mame_dir.join(p) };
    if p.is_file() {
        Some(p)
    } else {
        None
    }
}

fn load_cn(mame_dir: &Path, names_list: &str) -> HashMap<String, String> {
    if let Some(p) = cn_file_path(mame_dir, names_list) {
        if let Some(t) = dats::read_text_file(&p) {
            return dats::parse_cn_lst(&t);
        }
    }
    HashMap::new()
}

/// 把游戏名称列表的选择写进 MAME 自己的 `ui.ini`：`system_names = name`（空 = 默认，英文）。
/// 只改 `system_names` 这一行（没有就追加），写前备份 `ui.ini.mxui-rs.bak`；不动其它选项。
/// 返回写入失败的原因（调用方决定是日志还是提示用户）。
pub fn write_system_names(mame_dir: &Path, name: &str) -> Result<(), String> {
    let name = name.trim();
    let ui = mame_dir.join("ui.ini");
    let mut ini = MameIni::load(&ui);
    let cur = ini.get("system_names").unwrap_or_default();
    if cur == name {
        return Ok(());
    }
    if name.is_empty() {
        // 清除：写回默认（空）。ui.ini 里本来就没有这一行时已经是默认，不必动文件
        if ini.get("system_names").is_none() {
            return Ok(());
        }
        ini.set("system_names", "");
    } else {
        ini.set_or_add("system_names", name);
    }
    if ui.is_file() {
        let _ = std::fs::copy(&ui, mame_dir.join("ui.ini.mxui-rs.bak"));
    }
    ini.save().map_err(|e| format!("{}: {}", ui.to_string_lossy(), e))
}

/// Run `mame -listxml`, parse it as a stream and write the machines into a staging table chunk
/// by chunk (the live table is swapped in atomically at the end). Returns a user-facing error.
fn import_listxml_blocking(st: &AppState) -> AppResult<()> {
    let cfg = crate::lock::rd(&st.cfg).clone();
    let exe = cfg.mame_exe_path();
    let mame_dir = cfg.dir();
    if !exe.is_file() {
        return Err((crate::tr!("未找到 MAME 可执行文件：{}。请选择包含 mame.exe 的目录。", exe.to_string_lossy())).into());
    }
    set_progress(st, "listxml", 0, 0);
    let mut cmd = std::process::Command::new(&exe);
    cmd.arg("-listxml");
    cmd.current_dir(&mame_dir);
    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| crate::tr!("无法启动 MAME（{}）：{}", exe.to_string_lossy(), e))?;
    let stdout = match child.stdout.take() {
        Some(s) => s,
        None => {
            let _ = child.kill();
            return Err((crate::i18n::t("无法读取 mame.exe -listxml 的输出")).into());
        }
    };
    let cn = load_cn(&mame_dir, &cfg.names_list);
    let mut conn = st.db.conn().map_err(|e| crate::tr!("打开数据库失败：{}", e))?;
    if let Err(e) = st.db.begin_replace(&conn) {
        let _ = child.kill();
        return Err((crate::tr!("准备机台表失败：{}", e)).into());
    }
    const CHUNK: usize = 2000;
    let br = std::io::BufReader::with_capacity(1 << 20, stdout);
    let mut chunk: Vec<listxml::Machine> = Vec::with_capacity(CHUNK);
    let written = std::cell::Cell::new(0usize);
    let mut write_err: Option<String> = None;
    let parsed = listxml::parse_listxml_stream(
        br,
        |n| {
            // before the first chunk is flushed show the parsed count; afterwards the
            // "db-import" progress (machines written) takes over
            if written.get() == 0 {
                set_progress(st, "listxml", n as u64, 0);
            }
        },
        |m| {
            if write_err.is_some() {
                return;
            }
            chunk.push(m);
            if chunk.len() >= CHUNK {
                match st.db.insert_machines_chunk(&mut conn, &chunk, &cn) {
                    Ok(_) => {
                        written.set(written.get() + chunk.len());
                        chunk.clear();
                        set_progress(st, "db-import", written.get() as u64, 0);
                    }
                    Err(e) => {
                        write_err = Some(e.to_string());
                        chunk.clear();
                    }
                }
            }
        },
    );
    let status = child.wait();
    if let Some(e) = write_err {
        st.db.abort_replace(&conn);
        return Err((crate::tr!("写入机台数据库失败：{}", e)).into());
    }
    let build = match parsed {
        Ok(b) => b,
        Err(e) => {
            st.db.abort_replace(&conn);
            let code = status.ok().and_then(|s| s.code()).map(|c| crate::tr!("，退出码 {}", c)).unwrap_or_default();
            return Err((crate::tr!("读取 MAME 机台列表失败（mame.exe -listxml{}）：{}", code, e)).into());
        }
    };
    // a clean XML stream is not enough: a non-zero exit code means MAME gave up mid-way, so
    // never swap a possibly incomplete list into the live table
    if let Ok(s) = &status {
        if !s.success() {
            st.db.abort_replace(&conn);
            let code = s.code().map(|c| c.to_string()).unwrap_or_else(|| crate::i18n::t("未知"));
            return Err((crate::tr!("mame.exe -listxml 异常退出（退出码 {}），已放弃本次机台导入。", code)).into());
        }
    }
    if !chunk.is_empty() {
        if let Err(e) = st.db.insert_machines_chunk(&mut conn, &chunk, &cn) {
            st.db.abort_replace(&conn);
            return Err((crate::tr!("写入机台数据库失败：{}", e)).into());
        }
        written.set(written.get() + chunk.len());
        chunk.clear();
    }
    let total = written.get();
    if total == 0 {
        st.db.abort_replace(&conn);
        return Err((crate::i18n::t("mame.exe -listxml 没有返回任何机台；请确认选择的是 MAME 目录。")).into());
    }
    let sig = file_sig(&exe);
    if let Err(e) = st.db.finish_replace(&mut conn, &build, &sig, total) {
        st.db.abort_replace(&conn);
        return Err((crate::tr!("写入机台数据库失败：{}", e)).into());
    }
    set_progress(st, "idle", 0, 0);
    Ok(())
}

/// Import every DAT kind: present files replace their rows, missing files clear the old rows,
/// import errors are collected (and the signature of a failed group is not saved so the next
/// start retries it).
///
/// Each DAT file keeps its own signature (`dat_sig:<name>`): updating one file only re-imports
/// that file (and its group), the untouched ones are skipped.
fn note_fail(failed: &mut Option<String>, name: &str, r: AppResult<()>) {
    if let Err(e) = r {
        if failed.is_none() {
            *failed = Some(crate::tr!("{} 导入失败：{}", name, e));
        }
    }
}

/// Signature of one DAT entry: `file_sig(path)` when the file exists, `<name>:missing` otherwise.
fn dat_entry_sig(name: &str, p: Option<&Path>) -> String {
    match p {
        Some(p) => file_sig(p),
        None => format!("{}:missing", name),
    }
}

fn import_dats_blocking(st: &AppState) -> AppResult<()> {
    let cfg = crate::lock::rd(&st.cfg).clone();
    let mame_dir = cfg.dir();
    // DAT / history files are searched along ui.ini's `historypath` (MAME's default is
    // `history;dats;.`; e.g. `dats;G:\...\MameEXT\dats`), not only in `<mame_dir>\dats`.
    let hdirs = crate::mameini::history_dirs(&mame_dir);
    let find = |name: &str| -> Option<PathBuf> { crate::mameini::find_file(&hdirs, name) };
    let files: Vec<(&str, Option<PathBuf>)> = vec![
        ("mameinfo", find("mameinfo.dat")),
        ("messinfo", find("messinfo.dat")),
        ("command", find("command.dat")),
        ("gameinit", find("gameinit.dat")),
        ("story", find("story.dat")),
        ("sysinfo", find("sysinfo.dat")),
        ("history", find("history.xml")),
        ("scores", find("scores3.htm")),
    ];
    let path_of = |name: &str| files.iter().find(|(n, _)| *n == name).and_then(|(_, p)| p.clone());
    let sigs: Vec<(&str, String)> = files.iter().map(|(n, p)| (*n, dat_entry_sig(n, p.as_deref()))).collect();
    let sig_of = |name: &str| sigs.iter().find(|(n, _)| *n == name).map(|(_, s)| s.clone()).unwrap_or_default();
    let meta_key = |name: &str| format!("dat_sig:{}", name);
    let changed = |name: &str| st.db.get_meta(&meta_key(name)).as_deref() != Some(sig_of(name).as_str());
    // mameinfo + messinfo feed one table and are imported together
    let info_changed = changed("mameinfo") || changed("messinfo");
    let small_changed: Vec<&str> = ["command", "gameinit", "story", "sysinfo"].into_iter().filter(|n| changed(n)).collect();
    let hist_changed = changed("history");
    let scores_changed = changed("scores");
    if !info_changed && small_changed.is_empty() && !hist_changed && !scores_changed {
        return Ok(());
    }
    // one progress step per group that actually needs re-importing
    let total_steps = u64::from(info_changed) + small_changed.len() as u64 + u64::from(hist_changed) + u64::from(scores_changed);
    set_progress(st, "dats", 0, total_steps);
    // Parse the changed files concurrently (they are independent), then import the results
    // sequentially — SQLite is single-writer.
    let parse_info = |name: &str| -> Vec<(Vec<String>, String)> {
        match path_of(name).and_then(|p| dats::read_text_file(&p)) {
            Some(t) => dats::parse_info_dat(&t),
            None => Vec::new(),
        }
    };
    let (info_map, small_maps, hist, scores) = std::thread::scope(|s| {
        let h_info = s.spawn(|| {
            let mut map: HashMap<String, String> = HashMap::new();
            if info_changed {
                for name in ["mameinfo", "messinfo"] {
                    for (names, body) in parse_info(name) {
                        for n in names {
                            map.entry(n).or_insert_with(|| body.clone());
                        }
                    }
                }
            }
            map
        });
        let h_small = s.spawn(|| {
            let mut out: Vec<(&str, HashMap<String, String>)> = Vec::new();
            for &name in &small_changed {
                let mut map: HashMap<String, String> = HashMap::new();
                for (names, body) in parse_info(name) {
                    for n in names {
                        map.entry(n).or_insert_with(|| body.clone());
                    }
                }
                if !map.is_empty() {
                    out.push((name, map));
                }
            }
            out
        });
        let h_hist = s.spawn(|| if hist_changed { path_of("history").as_deref().map(dats::parse_history_xml) } else { None });
        let h_scores = s.spawn(|| {
            if scores_changed {
                path_of("scores").as_deref().and_then(dats::read_text_file).map(|t| dats::parse_scores_html(&t))
            } else {
                None
            }
        });
        (
            h_info.join().unwrap_or_default(),
            h_small.join().unwrap_or_default(),
            h_hist.join().ok().flatten(),
            h_scores.join().ok().flatten(),
        )
    });
    let mut i = 0u64;
    let mut failed: Option<String> = None;
    // signatures are saved only for the groups that imported cleanly, so a failed one retries next start
    let mut save_sigs: Vec<&str> = Vec::new();
    if info_changed {
        let r = if info_map.is_empty() {
            st.db.clear_dats("mameinfo")
        } else {
            st.db.import_dat_map("mameinfo", &info_map).map(|_| ())
        };
        if r.is_ok() {
            save_sigs.push("mameinfo");
            save_sigs.push("messinfo");
        }
        note_fail(&mut failed, "mameinfo", r);
        i += 1;
        set_progress(st, "dats", i, total_steps);
    }
    for &name in &small_changed {
        let map = small_maps.iter().find(|(n, _)| *n == name).map(|(_, m)| m);
        let r = match map {
            Some(m) if !m.is_empty() => st.db.import_dat_map(name, m).map(|_| ()),
            _ => st.db.clear_dats(name),
        };
        if r.is_ok() {
            save_sigs.push(name);
        }
        note_fail(&mut failed, name, r);
        i += 1;
        set_progress(st, "dats", i, total_steps);
    }
    if hist_changed {
        let r = match &hist {
            Some(h) => {
                let a = st.db.import_dat_map("history", &h.machines).map(|_| ());
                let b = st.db.import_sw_history(&h.software).map(|_| ());
                a.and(b)
            }
            None => {
                let a = st.db.clear_dats("history");
                let b = st.db.import_sw_history(&HashMap::new()).map(|_| ());
                a.and(b)
            }
        };
        if r.is_ok() {
            save_sigs.push("history");
        }
        note_fail(&mut failed, "history", r);
        i += 1;
        set_progress(st, "dats", i, total_steps);
    }
    if scores_changed {
        let r = match &scores {
            Some(map) => st.db.import_dat_map("scores", map).map(|_| ()),
            None => st.db.clear_dats("scores"),
        };
        if r.is_ok() {
            save_sigs.push("scores");
        }
        note_fail(&mut failed, "scores", r);
        i += 1;
        set_progress(st, "dats", i, total_steps);
    }
    for n in save_sigs {
        st.db.set_meta(&meta_key(n), &sig_of(n));
    }
    set_progress(st, "idle", 0, 0);
    match failed {
        None => Ok(()),
        Some(e) => Err((crate::tr!("DAT 资料导入失败：{}", e)).into()),
    }
}

/// 游戏名称列表导入：独立于 DAT 签名，改名称列表只重导它本身（读文件 → cn 表 → localized + 拼音）。
/// names_list 为空 = 清除已存名字（恢复 MAME 内置名称）；配置了但文件缺失/为空 = 保留已存名字。
fn import_names_blocking(st: &AppState) -> AppResult<()> {
    let cfg = crate::lock::rd(&st.cfg).clone();
    let mame_dir = cfg.dir();
    let name = cfg.names_list.trim().to_string();
    let path = cn_file_path(&mame_dir, &name);
    let sig = if name.is_empty() {
        "none".to_string()
    } else {
        match &path {
            Some(p) => format!("{}:{}", name, file_sig(p)),
            None => format!("{}:missing", name),
        }
    };
    if st.db.get_meta("names_sig").as_deref() == Some(sig.as_str()) {
        return Ok(());
    }
    set_progress(st, "names", 0, 2);
    let map = load_cn(&mame_dir, &name);
    set_progress(st, "names", 1, 2);
    if name.is_empty() {
        st.db.import_cn(&HashMap::new()).map_err(|e| crate::tr!("游戏名称列表导入失败：{}", e))?;
    } else if !map.is_empty() {
        st.db.import_cn(&map).map_err(|e| crate::tr!("游戏名称列表导入失败：{}", e))?;
    }
    st.db.set_meta("names_sig", &sig);
    set_progress(st, "names", 2, 2);
    Ok(())
}

/// Cheap signature of the rom directories (zip count + total size + newest mtime).
pub fn audit_sig(mame_dir: &Path, ini: &MameIni) -> String {
    let rom_dirs = audit::rom_dirs_from_ini(ini, mame_dir);
    let mut parts: Vec<String> = Vec::new();
    for d in &rom_dirs {
        let mut count = 0usize;
        let mut sum = 0u64;
        let mut maxmt = 0u64;
        if let Ok(rd) = std::fs::read_dir(d) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().map(|x| x.eq_ignore_ascii_case("zip")).unwrap_or(false) {
                    count += 1;
                    if let Ok(m) = p.metadata() {
                        sum = sum.wrapping_add(m.len());
                        if let Ok(t) = m.modified() {
                            if let Ok(dd) = t.duration_since(UNIX_EPOCH) {
                                maxmt = maxmt.max(dd.as_secs());
                            }
                        }
                    }
                }
            }
        }
        parts.push(format!("{}:{}:{}:{}", d.to_string_lossy(), count, sum, maxmt));
    }
    parts.join("|")
}

/// Kick off a ROM audit in the background (progress goes through `set_progress`).
/// Returns false when another audit is already running.
pub fn spawn_audit(st: Arc<AppState>) -> bool {
    if !st.try_begin_work(crate::state::WORK_AUDITING) {
        return false;
    }
    let st2 = st.clone();
    tokio::task::spawn_blocking(move || {
        let cfg = crate::lock::rd(&st2.cfg).clone();
        let mame_dir = cfg.dir();
        let ini = MameIni::load(&mame_dir.join("mame.ini"));
        let rom_dirs = audit::rom_dirs_from_ini(&ini, &mame_dir);
        let sample_dirs = audit::sample_dirs_from_ini(&ini, &mame_dir);
        let r = audit::run_audit(&st2.db, &rom_dirs, &sample_dirs, None, &|stage, cur, total| {
            set_progress(&st2, stage, cur as u64, total as u64);
        });
        match r {
            Ok(_) => {
                let sig = audit_sig(&mame_dir, &ini);
                st2.db.set_meta("audit_sig", &sig);
                set_progress(&st2, "idle", 0, 0);
            }
            Err(e) => crate::state::set_audit_error(&st2, crate::tr!("校验 ROM 失败：{}", e)),
        }
        st2.end_work();
        // a rebuild requested while the audit held the slot runs now
        if st2.pending_rebuild.swap(false, Ordering::SeqCst) {
            ensure_data(st2.clone(), false);
        }
    });
    true
}

/// Ensure DB is populated; runs in background. Failures go through the progress channel
/// (stage "error" + message) so the UI can show the reason and offer a retry.
pub fn ensure_data(st: Arc<AppState>, force: bool) {
    if !st.try_begin_work(crate::state::WORK_BUILDING) {
        // a build or a manual ROM audit holds the slot: run again afterwards
        st.pending_rebuild.store(true, Ordering::SeqCst);
        return;
    }
    tokio::spawn(async move {
        let st2 = st.clone();
        let res = tokio::task::spawn_blocking(move || -> AppResult<()> {
            let t0 = std::time::Instant::now();
            set_progress(&st2, "init", 0, 0);
            crate::logging::log(format!("ensure_data start (force={})", force));
            // (a manual ROM audit cannot be running here: both jobs take the same work slot)
            let cfg = crate::lock::rd(&st2.cfg).clone();
            // 启动时同步：已配置的游戏名称列表 → MAME 的 ui.ini `system_names`
            if !cfg.names_list.trim().is_empty() {
                if let Err(e) = write_system_names(&cfg.dir(), &cfg.names_list) {
                    crate::logging::log(format!("ui.ini system_names write failed: {}", e));
                }
            }
            let exe = cfg.mame_exe_path();
            if !exe.is_file() {
                return Err((crate::tr!("未找到 MAME 可执行文件：{}。请选择包含 mame.exe 的目录。", exe.to_string_lossy())).into());
            }
            let sig = file_sig(&exe);
            let have = st2.db.machine_count();
            let need_import = force || have == 0 || st2.db.get_meta("mame_sig").as_deref() != Some(sig.as_str());
            let mame_dir = cfg.dir();
            let ini = MameIni::load(&mame_dir.join("mame.ini"));
            let asig = audit_sig(&mame_dir, &ini);
            let audit_stale = st2.db.get_meta("audit_at").is_none()
                || st2.db.get_meta("audit_sig").as_deref() != Some(asig.as_str())
                || need_import;
            let will_audit = (cfg.auto_audit && audit_stale) || force;
            let rom_dirs = audit::rom_dirs_from_ini(&ini, &mame_dir);
            let sample_dirs = audit::sample_dirs_from_ini(&ini, &mame_dir);
            if need_import {
                // Full rebuild: skip WAL/fsync while writing the whole library.
                st2.db.bulk_mode(true);
                if let Err(e) = import_listxml_blocking(&st2) {
                    st2.db.bulk_mode(false);
                    return Err(e);
                }
            }
            // Indexing the ROM zips only reads their central directories and does not touch the
            // database. It starts after the listxml import so it does not overlap the largest
            // memory peak of the build, and runs in parallel with the DAT import. The counts
            // live in shared atomics and are reported live once the audit waits for it.
            let idx_handle = if will_audit {
                let rd = rom_dirs.clone();
                let cur = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
                let total = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
                let (c2, t2) = (cur.clone(), total.clone());
                let handle = std::thread::spawn(move || {
                    audit::build_zip_index(&rd, &|c, t| {
                        c2.store(c, Ordering::Relaxed);
                        t2.store(t, Ordering::Relaxed);
                    })
                });
                Some(audit::PrebuiltIndex { handle, cur, total })
            } else {
                None
            };
            if let Err(e) = import_dats_blocking(&st2) {
                if need_import {
                    st2.db.bulk_mode(false);
                }
                return Err(e);
            }
            if let Err(e) = import_names_blocking(&st2) {
                if need_import {
                    st2.db.bulk_mode(false);
                }
                return Err(e);
            }
            if will_audit {
                set_progress(&st2, "audit", 0, 0);
                let r = audit::run_audit(&st2.db, &rom_dirs, &sample_dirs, idx_handle, &|stage, cur, total| {
                    set_progress(&st2, stage, cur as u64, total as u64);
                });
                match r {
                    Ok(_) => {
                        st2.db.set_meta("audit_sig", &asig);
                    }
                    Err(e) => {
                        if need_import {
                            st2.db.bulk_mode(false);
                        }
                        return Err((crate::tr!("校验 ROM 失败：{}", e)).into());
                    }
                }
            }
            if need_import {
                st2.db.bulk_mode(false);
            }
            set_progress(&st2, "idle", 0, 0);
            crate::logging::log(format!("ensure_data done in {:.1}s (need_import={})", t0.elapsed().as_secs_f32(), need_import));
            if need_import {
                // planner statistics are not needed for the first screen: refresh them in the background
                let db_path = st2.db.path.clone();
                std::thread::spawn(move || db::Db::new(db_path).optimize());
            }
            Ok(())
        })
        .await;
        match res {
            Ok(Ok(())) => {}
            Ok(Err(e)) => crate::state::set_error(&st, e),
            Err(e) => crate::state::set_error(&st, crate::tr!("后台任务异常：{}", e)),
        }
        st.end_work();
        if st.pending_rebuild.swap(false, Ordering::SeqCst) {
            ensure_data(st.clone(), false);
        } else {
            // warm the art indexes now that the library build is done (and reset the idle janitor)
            crate::api::spawn_art_warmer(st.clone());
        }
    });
}


#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mxui-rs-lib-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn cn_file_path_only_resolves_configured_existing_files() {
        let d = temp_dir("cn");
        assert_eq!(cn_file_path(&d, ""), None);
        assert_eq!(cn_file_path(&d, "   "), None);
        assert_eq!(cn_file_path(&d, "mame_cn.lst"), None);
        std::fs::write(d.join("mame_cn.lst"), "x").unwrap();
        assert_eq!(cn_file_path(&d, "mame_cn.lst"), Some(d.join("mame_cn.lst")));
        let abs = d.join("mame_cn.lst");
        assert_eq!(cn_file_path(&d, &abs.to_string_lossy()), Some(abs));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn write_system_names_only_touches_that_line_and_keeps_a_backup() {
        let d = temp_dir("sysnames");
        let ui = d.join("ui.ini");
        std::fs::write(&ui, "historypath              G:\\ext\\history\nsystem_names              old.lst\n").unwrap();
        write_system_names(&d, "mame_cn.lst").unwrap();
        let text = std::fs::read_to_string(&ui).unwrap();
        assert!(text.contains("system_names              mame_cn.lst"));
        assert!(text.contains("historypath              G:\\ext\\history"));
        assert!(d.join("ui.ini.mxui-rs.bak").is_file());
        // clearing writes the default (empty) value back
        write_system_names(&d, "").unwrap();
        assert_eq!(MameIni::load(&ui).get("system_names").as_deref(), Some(""));
        // no line at all + empty value: the file must not be touched
        let d2 = temp_dir("sysnames2");
        let ui2 = d2.join("ui.ini");
        std::fs::write(&ui2, "historypath              dats\n").unwrap();
        let before = std::fs::read_to_string(&ui2).unwrap();
        write_system_names(&d2, "").unwrap();
        assert_eq!(std::fs::read_to_string(&ui2).unwrap(), before);
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&d2);
    }

    #[test]
    fn dat_entry_sig_marks_missing_files_and_tracks_changes() {
        let d = temp_dir("sig");
        let f = d.join("command.dat");
        assert!(dat_entry_sig("command", None).ends_with(":missing"));
        assert!(dat_entry_sig("command", Some(&f)).ends_with(":missing"));
        std::fs::write(&f, "abc").unwrap();
        let s1 = dat_entry_sig("command", Some(&f));
        assert!(s1.contains(":3:"));
        std::fs::write(&f, "abcdef").unwrap();
        let s2 = dat_entry_sig("command", Some(&f));
        assert_ne!(s1, s2);
        let _ = std::fs::remove_dir_all(&d);
    }
}
