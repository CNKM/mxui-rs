use rusqlite::params;
use serde::Deserialize;
use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use zip::ZipArchive;

#[derive(Deserialize)]
struct DRom {
    name: String,
    #[serde(default)]
    crc: u32,
    #[serde(default)]
    status: u8,
    #[serde(default)]
    optional: bool,
    #[serde(default)]
    merge: String,
}

#[derive(Deserialize)]
struct DDisk {
    name: String,
    #[serde(default)]
    optional: bool,
    #[serde(default)]
    status: u8,
}

#[derive(Deserialize)]
struct DDetail {
    #[serde(default)]
    roms: Vec<DRom>,
    #[serde(default)]
    disks: Vec<DDisk>,
    #[serde(default)]
    samples: Vec<String>,
}

pub struct ZipIndex {
    /// zip stem (lowercase) -> entry name (lowercase) -> (crc, size)
    pub zips: HashMap<String, HashMap<String, (u32, u64)>>,
}

fn worker_count(items: usize) -> usize {
    let n = std::thread::available_parallelism().map(|v| v.get()).unwrap_or(4);
    n.clamp(1, 16).min(items.max(1))
}

fn index_zip(p: &Path) -> Option<(String, HashMap<String, (u32, u64)>)> {
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let f = File::open(p).ok()?;
    let mut ar = ZipArchive::new(f).ok()?;
    let n = ar.len();
    let mut map: HashMap<String, (u32, u64)> = HashMap::with_capacity(n);
    for k in 0..n {
        if let Ok(zf) = ar.by_index_raw(k) {
            let name = zf.name().replace('\\', "/").to_ascii_lowercase();
            if name.ends_with('/') {
                continue;
            }
            map.entry(name).or_insert((zf.crc32(), zf.size()));
        }
    }
    Some((stem, map))
}

/// Build an index of every `*.zip` in the given rom directories (central directory only, fast).
/// Zips are spread over worker threads; the calling thread reports progress while they run.
pub fn build_zip_index(rom_dirs: &[PathBuf], progress: &dyn Fn(usize, usize)) -> ZipIndex {
    let mut files: Vec<PathBuf> = Vec::new();
    for d in rom_dirs {
        if let Ok(rd) = std::fs::read_dir(d) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_file() && p.extension().map(|x| x.eq_ignore_ascii_case("zip")).unwrap_or(false) {
                    files.push(p);
                }
            }
        }
    }
    let total = files.len();
    if total == 0 {
        progress(0, 0);
        return ZipIndex { zips: HashMap::new() };
    }
    let threads = worker_count(total);
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let parts: Mutex<Vec<HashMap<String, HashMap<String, (u32, u64)>>>> = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                let mut local: HashMap<String, HashMap<String, (u32, u64)>> = HashMap::new();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= total {
                        break;
                    }
                    if let Some((stem, map)) = index_zip(&files[i]) {
                        local.entry(stem).or_insert(map);
                    }
                    done.fetch_add(1, Ordering::Relaxed);
                }
                parts.lock().unwrap().push(local);
            });
        }
        loop {
            let d = done.load(Ordering::Relaxed);
            progress(d.min(total), total);
            if d >= total {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(120));
        }
    });
    let mut zips: HashMap<String, HashMap<String, (u32, u64)>> = HashMap::new();
    for part in parts.into_inner().unwrap() {
        for (k, v) in part {
            zips.entry(k).or_insert(v);
        }
    }
    ZipIndex { zips }
}

fn find_rom<'a>(
    idx: &'a ZipIndex,
    cands: &[String],
    lookup: &str,
) -> Option<(u32, u64)> {
    let l = lookup.to_ascii_lowercase();
    for c in cands {
        if let Some(entries) = idx.zips.get(c) {
            if let Some(v) = entries.get(&l) {
                return Some(*v);
            }
        }
    }
    None
}

fn chd_exists(rom_dirs: &[PathBuf], names: &[String], disk: &str) -> bool {
    let dl = disk.to_ascii_lowercase();
    for d in rom_dirs {
        for n in names {
            let p = d.join(n).join(format!("{}.chd", dl));
            if p.is_file() {
                return true;
            }
        }
    }
    false
}

fn samples_ok(sample_dirs: &[PathBuf], target: &str) -> bool {
    for d in sample_dirs {
        if d.join(format!("{}.zip", target)).is_file() {
            return true;
        }
        if d.join(target).is_dir() {
            return true;
        }
    }
    false
}

pub struct AuditRow {
    pub id: i64,
    pub roms_good: i64,
    pub roms_bad: i64,
    pub chds_good: i64,
    pub samples_ok: i64,
    pub available: i64,
}

/// Run the audit over all machines in DB.
pub fn run_audit(
    db: &crate::db::Db,
    rom_dirs: &[PathBuf],
    sample_dirs: &[PathBuf],
    progress: &dyn Fn(&str, usize, usize),
) -> Result<(), String> {
    progress("roms-index", 0, 0);
    let idx = build_zip_index(rom_dirs, &|c, t| progress("roms-index", c, t));

    let c = db.conn().map_err(|e| e.to_string())?;
    let _ = c.execute("UPDATE machines SET audited=0", []);

    // Read machines
    let mut st = c
        .prepare("SELECT id, name, cloneof, romof, sampleof, runnable, detail FROM machines")
        .map_err(|e| e.to_string())?;
    let rows: Vec<(i64, String, String, String, String, i64, String)> = st
        .query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, String>(6)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .flatten()
        .collect();
    let total = rows.len();
    let threads = worker_count(total);
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let out_mu: Mutex<Vec<AuditRow>> = Mutex::new(Vec::with_capacity(total));
    // Every machine is matched against the read-only zip index in parallel; the calling thread
    // reports progress until all workers are done.
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                let mut local: Vec<AuditRow> = Vec::new();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= total {
                        break;
                    }
                    let (id, name, cloneof, romof, sampleof, runnable, detail) = &rows[i];
                    let d: DDetail = serde_json::from_str(detail).unwrap_or(DDetail { roms: vec![], disks: vec![], samples: vec![] });
                    let mut cands: Vec<String> = Vec::new();
                    let nl = name.to_lowercase();
                    cands.push(nl.clone());
                    if !cloneof.is_empty() && !cands.contains(&cloneof.to_lowercase()) {
                        cands.push(cloneof.to_lowercase());
                    }
                    if !romof.is_empty() && !cands.contains(&romof.to_lowercase()) {
                        cands.push(romof.to_lowercase());
                    }
                    let mut good = 0i64;
                    let mut bad = 0i64;
                    let mut missing = 0i64;
                    for rom in &d.roms {
                        let lookup = if !rom.merge.is_empty() { rom.merge.as_str() } else { rom.name.as_str() };
                        // if merged into parent, parents first; otherwise own first
                        let ordered: Vec<String> = if !rom.merge.is_empty() {
                            let mut v: Vec<String> = cands.iter().skip(1).cloned().collect();
                            v.push(cands[0].clone());
                            v
                        } else {
                            cands.clone()
                        };
                        match find_rom(&idx, &ordered, lookup) {
                            Some((crc, _size)) => {
                                if rom.crc == 0 || crc == rom.crc {
                                    good += 1;
                                } else {
                                    bad += 1;
                                }
                            }
                            None => {
                                if rom.status == 2 || rom.optional {
                                    // nodump / optional: not a failure
                                } else {
                                    missing += 1;
                                }
                            }
                        }
                    }
                    let mut chd_good = 0i64;
                    for dk in &d.disks {
                        if chd_exists(rom_dirs, &cands, &dk.name) {
                            chd_good += 1;
                        } else if dk.optional || dk.status == 2 {
                            chd_good += 1;
                        }
                    }
                    let chd_total = d.disks.len() as i64;
                    let smp = if d.samples.is_empty() && sampleof.is_empty() {
                        1
                    } else {
                        let target = if !sampleof.is_empty() { sampleof.as_str() } else { name.as_str() };
                        if samples_ok(sample_dirs, target) { 1 } else { 0 }
                    };
                    let available = if *runnable != 0 && missing == 0 && bad == 0 && chd_good == chd_total { 1 } else { 0 };
                    local.push(AuditRow {
                        id: *id,
                        roms_good: good,
                        roms_bad: bad,
                        chds_good: chd_good,
                        samples_ok: smp,
                        available,
                    });
                    done.fetch_add(1, Ordering::Relaxed);
                }
                out_mu.lock().unwrap().extend(local);
            });
        }
        loop {
            let d = done.load(Ordering::Relaxed);
            progress("audit", d.min(total), total);
            if d >= total {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(120));
        }
    });
    let out = out_mu.into_inner().unwrap();
    progress("audit", total, total);

    // Batch update
    let mut c2 = db.conn().map_err(|e| e.to_string())?;
    let tx = c2.transaction().map_err(|e| e.to_string())?;
    {
        let mut ust = tx
            .prepare("UPDATE machines SET roms_good=?1, roms_bad=?2, chds_good=?3, samples_ok=?4, available=?5, audited=1 WHERE id=?6")
            .map_err(|e| e.to_string())?;
        for r in &out {
            ust.execute(params![r.roms_good, r.roms_bad, r.chds_good, r.samples_ok, r.available, r.id])
                .map_err(|e| e.to_string())?;
        }
    }
    tx.commit().map_err(|e| e.to_string())?;
    db.set_meta("audit_at", &crate::db::now_secs().to_string());
    db.refresh_audit_summary();
    Ok(())
}

pub fn rom_dirs_from_ini(ini: &crate::mameini::MameIni, mame_dir: &Path) -> Vec<PathBuf> {
    let mut dirs = ini.resolve_list("rompath", mame_dir);
    if dirs.is_empty() {
        dirs.push(mame_dir.join("roms"));
    }
    dirs
}

pub fn sample_dirs_from_ini(ini: &crate::mameini::MameIni, mame_dir: &Path) -> Vec<PathBuf> {
    let mut dirs = ini.resolve_list("samplepath", mame_dir);
    if dirs.is_empty() {
        dirs.push(mame_dir.join("samples"));
    }
    dirs
}
