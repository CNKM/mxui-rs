//! Library build pipeline: `mame -listxml` import, DAT import, ROM audit scheduling and the
//! background "ensure data" task. Everything here is independent from the window shell.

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
pub fn write_system_names(mame_dir: &Path, name: &str) {
    let name = name.trim();
    let ui = mame_dir.join("ui.ini");
    let mut ini = MameIni::load(&ui);
    let cur = ini.get("system_names").unwrap_or_default();
    if cur == name {
        return;
    }
    if name.is_empty() {
        // 清除：写回默认（空）。ui.ini 里本来就没有这一行时已经是默认，不必动文件
        if ini.get("system_names").is_none() {
            return;
        }
        ini.set("system_names", "");
    } else {
        ini.set_or_add("system_names", name);
    }
    if ui.is_file() {
        let _ = std::fs::copy(&ui, mame_dir.join("ui.ini.mxui-rs.bak"));
    }
    let _ = ini.save();
}

/// Run `mame -listxml`, parse it as a stream and write the machines into a staging table chunk
/// by chunk (the live table is swapped in atomically at the end). Returns a user-facing error.
fn import_listxml_blocking(st: &AppState) -> Result<(), String> {
    let cfg = st.cfg.read().unwrap().clone();
    let exe = cfg.mame_exe_path();
    let mame_dir = cfg.dir();
    if !exe.is_file() {
        return Err(crate::tr!("未找到 MAME 可执行文件：{}。请选择包含 mame.exe 的目录。", exe.to_string_lossy()));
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
            return Err(crate::i18n::t("无法读取 mame.exe -listxml 的输出"));
        }
    };
    let cn = load_cn(&mame_dir, &cfg.names_list);
    let mut conn = st.db.conn().map_err(|e| crate::tr!("打开数据库失败：{}", e))?;
    if let Err(e) = st.db.begin_replace(&conn) {
        let _ = child.kill();
        return Err(crate::tr!("准备机台表失败：{}", e));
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
                        write_err = Some(e);
                        chunk.clear();
                    }
                }
            }
        },
    );
    let status = child.wait();
    if let Some(e) = write_err {
        st.db.abort_replace(&conn);
        return Err(crate::tr!("写入机台数据库失败：{}", e));
    }
    let build = match parsed {
        Ok(b) => b,
        Err(e) => {
            st.db.abort_replace(&conn);
            let code = status.ok().and_then(|s| s.code()).map(|c| crate::tr!("，退出码 {}", c)).unwrap_or_default();
            return Err(crate::tr!("读取 MAME 机台列表失败（mame.exe -listxml{}）：{}", code, e));
        }
    };
    // a clean XML stream is not enough: a non-zero exit code means MAME gave up mid-way, so
    // never swap a possibly incomplete list into the live table
    if let Ok(s) = &status {
        if !s.success() {
            st.db.abort_replace(&conn);
            let code = s.code().map(|c| c.to_string()).unwrap_or_else(|| crate::i18n::t("未知"));
            return Err(crate::tr!("mame.exe -listxml 异常退出（退出码 {}），已放弃本次机台导入。", code));
        }
    }
    if !chunk.is_empty() {
        if let Err(e) = st.db.insert_machines_chunk(&mut conn, &chunk, &cn) {
            st.db.abort_replace(&conn);
            return Err(crate::tr!("写入机台数据库失败：{}", e));
        }
        written.set(written.get() + chunk.len());
        chunk.clear();
    }
    let total = written.get();
    if total == 0 {
        st.db.abort_replace(&conn);
        return Err(crate::i18n::t("mame.exe -listxml 没有返回任何机台；请确认选择的是 MAME 目录。"));
    }
    let sig = file_sig(&exe);
    if let Err(e) = st.db.finish_replace(&mut conn, &build, &sig, total) {
        st.db.abort_replace(&conn);
        return Err(crate::tr!("写入机台数据库失败：{}", e));
    }
    set_progress(st, "idle", 0, 0);
    Ok(())
}

/// Import all DAT files into SQLite if they changed.
fn note_fail(failed: &mut Option<String>, name: &str, r: Result<(), String>) {
    if let Err(e) = r {
        if failed.is_none() {
            *failed = Some(crate::tr!("{} 导入失败：{}", name, e));
        }
    }
}

/// Import every DAT kind: present files replace their rows, missing files clear the old rows,
/// import errors are collected (and the signature is not saved so the next start retries).
fn import_dats_blocking(st: &AppState) -> Result<(), String> {
    let cfg = st.cfg.read().unwrap().clone();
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
    let mut sig_parts: Vec<String> = Vec::new();
    for (name, p) in &files {
        sig_parts.push(match p {
            Some(p) => file_sig(p),
            None => format!("{}:missing", name),
        });
    }
    let sig = sig_parts.join("|");
    if st.db.get_meta("dats_sig").as_deref() == Some(sig.as_str()) {
        return Ok(());
    }
    // 7 steps: mameinfo(+messinfo), command, gameinit, story, sysinfo, history, scores
    // (游戏名称列表单独走 import_names_blocking，改它不会重导这些 DAT)
    let total_steps = 7u64;
    set_progress(st, "dats", 0, total_steps);
    // Parse every DAT concurrently (they are independent files), then import the results
    // sequentially — SQLite is single-writer.
    let hist_path = find("history.xml");
    let sc_path = find("scores3.htm");
    let (info_map, small_maps, hist, scores) = std::thread::scope(|s| {
        let h_info = s.spawn(|| {
            let mut map: HashMap<String, String> = HashMap::new();
            for (name, p) in &files {
                if *name == "mameinfo" || *name == "messinfo" {
                    if let Some(t) = p.as_deref().and_then(dats::read_text_file) {
                        for (names, body) in dats::parse_info_dat(&t) {
                            for n in names {
                                map.entry(n).or_insert_with(|| body.clone());
                            }
                        }
                    }
                }
            }
            map
        });
        let h_small = s.spawn(|| {
            let mut out: Vec<(&str, HashMap<String, String>)> = Vec::new();
            for (name, p) in &files {
                if matches!(*name, "command" | "gameinit" | "story" | "sysinfo") {
                    if let Some(t) = p.as_deref().and_then(dats::read_text_file) {
                        let mut map: HashMap<String, String> = HashMap::new();
                        for (names, body) in dats::parse_info_dat(&t) {
                            for n in names {
                                map.entry(n).or_insert_with(|| body.clone());
                            }
                        }
                        if !map.is_empty() {
                            out.push((name, map));
                        }
                    }
                }
            }
            out
        });
        let h_hist = s.spawn(|| hist_path.as_deref().map(dats::parse_history_xml));
        let h_scores = s.spawn(|| sc_path.as_deref().and_then(dats::read_text_file).map(|t| dats::parse_scores_html(&t)));
        (
            h_info.join().unwrap_or_default(),
            h_small.join().unwrap_or_default(),
            h_hist.join().ok().flatten(),
            h_scores.join().ok().flatten(),
        )
    });
    let mut i = 0u64;
    let mut failed: Option<String> = None;
    // mameinfo (+ messinfo): replace when present, clear the old rows when the files are gone
    note_fail(
        &mut failed,
        "mameinfo",
        if info_map.is_empty() { st.db.clear_dats("mameinfo") } else { st.db.import_dat_map("mameinfo", &info_map).map(|_| ()) },
    );
    i += 1;
    set_progress(st, "dats", i, total_steps);
    for name in ["command", "gameinit", "story", "sysinfo"] {
        let map = small_maps.iter().find(|(n, _)| *n == name).map(|(_, m)| m);
        let r = match map {
            Some(m) if !m.is_empty() => st.db.import_dat_map(name, m).map(|_| ()),
            _ => st.db.clear_dats(name),
        };
        note_fail(&mut failed, name, r);
        i += 1;
        set_progress(st, "dats", i, total_steps);
    }
    match &hist {
        Some(h) => {
            note_fail(&mut failed, "history", st.db.import_dat_map("history", &h.machines).map(|_| ()));
            note_fail(&mut failed, "software history", st.db.import_sw_history(&h.software).map(|_| ()));
        }
        None => {
            note_fail(&mut failed, "history", st.db.clear_dats("history"));
            note_fail(&mut failed, "software history", st.db.import_sw_history(&HashMap::new()).map(|_| ()));
        }
    }
    i += 1;
    set_progress(st, "dats", i, total_steps);
    match &scores {
        Some(map) => note_fail(&mut failed, "scores", st.db.import_dat_map("scores", map).map(|_| ())),
        None => note_fail(&mut failed, "scores", st.db.clear_dats("scores")),
    }
    i += 1;
    set_progress(st, "dats", i, total_steps);
    match failed {
        None => {
            st.db.set_meta("dats_sig", &sig);
            set_progress(st, "idle", 0, 0);
            Ok(())
        }
        Some(e) => {
            set_progress(st, "idle", 0, 0);
            Err(crate::tr!("DAT 资料导入失败：{}", e))
        }
    }
}

/// 游戏名称列表导入：独立于 DAT 签名，改名称列表只重导它本身（读文件 → cn 表 → localized + 拼音）。
/// names_list 为空 = 清除已存名字（恢复 MAME 内置名称）；配置了但文件缺失/为空 = 保留已存名字。
fn import_names_blocking(st: &AppState) -> Result<(), String> {
    let cfg = st.cfg.read().unwrap().clone();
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
    if st.auditing.swap(true, Ordering::SeqCst) {
        return false;
    }
    let st2 = st.clone();
    tokio::task::spawn_blocking(move || {
        let cfg = st2.cfg.read().unwrap().clone();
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
        st2.auditing.store(false, Ordering::SeqCst);
    });
    true
}

/// Ensure DB is populated; runs in background. Failures go through the progress channel
/// (stage "error" + message) so the UI can show the reason and offer a retry.
pub fn ensure_data(st: Arc<AppState>, force: bool) {
    if st.busy.swap(true, Ordering::SeqCst) {
        // a build is already running (e.g. the MAME folder was changed mid-build): run again afterwards
        st.pending_rebuild.store(true, Ordering::SeqCst);
        return;
    }
    tokio::spawn(async move {
        let st2 = st.clone();
        let res = tokio::task::spawn_blocking(move || -> Result<(), String> {
            set_progress(&st2, "init", 0, 0);
            // never build while a manual ROM audit is running: the audit updates the machines
            // rows while a rebuild swaps the machines table
            while st2.auditing.load(Ordering::SeqCst) {
                std::thread::sleep(std::time::Duration::from_millis(120));
            }
            let cfg = st2.cfg.read().unwrap().clone();
            // 启动时同步：已配置的游戏名称列表 → MAME 的 ui.ini `system_names`
            if !cfg.names_list.trim().is_empty() {
                write_system_names(&cfg.dir(), &cfg.names_list);
            }
            let exe = cfg.mame_exe_path();
            if !exe.is_file() {
                return Err(crate::tr!("未找到 MAME 可执行文件：{}。请选择包含 mame.exe 的目录。", exe.to_string_lossy()));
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
                        return Err(crate::tr!("校验 ROM 失败：{}", e));
                    }
                }
            }
            if need_import {
                st2.db.bulk_mode(false);
            }
            set_progress(&st2, "idle", 0, 0);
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
        st.busy.store(false, Ordering::SeqCst);
        if st.pending_rebuild.swap(false, Ordering::SeqCst) {
            ensure_data(st.clone(), false);
        } else {
            // warm the art indexes now that the library build is done (and reset the idle janitor)
            crate::api::spawn_art_warmer(st.clone());
        }
    });
}
