use crate::error::AppResult;
use rusqlite::params;
use serde::Deserialize;
use std::borrow::Cow;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use zip::ZipArchive;

// The audit only reads a few fields of the stored `detail` JSON; borrowing strings straight
// from that JSON avoids ~1M small allocations across the 50k machines.
#[derive(Deserialize)]
struct DRom<'a> {
    #[serde(borrow)]
    name: Cow<'a, str>,
    #[serde(default)]
    crc: u32,
    #[serde(default)]
    status: u8,
    #[serde(default)]
    optional: bool,
    #[serde(default, borrow)]
    merge: Cow<'a, str>,
}

#[derive(Deserialize)]
struct DDisk<'a> {
    #[serde(borrow)]
    name: Cow<'a, str>,
    #[serde(default)]
    optional: bool,
    #[serde(default)]
    status: u8,
}

#[derive(Deserialize)]
struct DDetail<'a> {
    #[serde(default, borrow)]
    roms: Vec<DRom<'a>>,
    #[serde(default, borrow)]
    disks: Vec<DDisk<'a>>,
    #[serde(default, borrow)]
    samples: Vec<Cow<'a, str>>,
}

pub struct ZipIndex {
    /// zip stem (lowercase) -> entry name (lowercase) -> (crc, size)
    pub zips: HashMap<String, HashMap<String, (u32, u64)>>,
}

fn worker_count(items: usize) -> usize {
    let n = std::thread::available_parallelism().map(|v| v.get()).unwrap_or(4);
    n.clamp(1, 16).min(items.max(1))
}

/// Zip central-directory parsing is dominated by I/O latency (one open + a couple of reads per
/// archive), so run more threads than cores to keep the disk queue busy.
fn io_worker_count(items: usize) -> usize {
    let n = std::thread::available_parallelism().map(|v| v.get()).unwrap_or(4);
    (n * 2).clamp(4, 24).min(items.max(1))
}

fn zip_stem(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Read the zip central directory with two plain reads (tail + directory) and parse the
/// entries straight from that buffer. The zip crate seeks to every entry's local header to
/// build a ZipFile, which turns one archive into dozens of random reads; none of that data is
/// needed here (name, CRC-32 and size all live in the central directory).
/// Returns None for archives it does not handle (ZIP64, odd layouts) so the caller can fall
/// back to the zip crate.
fn index_zip_cd(p: &Path) -> Option<HashMap<String, (u32, u64)>> {
    let mut f = File::open(p).ok()?;
    let len = f.metadata().ok()?.len();
    if len < 22 {
        return None;
    }
    let le16 = |b: &[u8], o: usize| u16::from_le_bytes([b[o], b[o + 1]]) as usize;
    let le32 = |b: &[u8], o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    // End of central directory record: PK\x05\x06 (must end exactly at the end of the file).
    // Read a small tail first — almost every zip has no archive comment, so a 4 KB read
    // finds the record without pulling in the whole 64 KB comment window.
    let mut tail_len = len.min(4096) as usize;
    let mut tail = vec![0u8; tail_len];
    let mut e = None;
    loop {
        f.seek(SeekFrom::Start(len - tail_len as u64)).ok()?;
        f.read_exact(&mut tail).ok()?;
        let mut i = tail.len() - 22;
        loop {
            if tail[i] == 0x50 && tail[i + 1] == 0x4b && tail[i + 2] == 0x05 && tail[i + 3] == 0x06
                && i + 22 + le16(&tail, i + 20) == tail.len()
            {
                e = Some(i);
                break;
            }
            if i == 0 {
                break;
            }
            i -= 1;
        }
        if e.is_some() || tail_len as u64 >= len {
            break;
        }
        // long archive comment: retry with the full 64 KB window
        tail_len = len.min(66_000) as usize;
        tail = vec![0u8; tail_len];
    }
    let e = e?;
    let count = le16(&tail, e + 10);
    let cd_size = le32(&tail, e + 12) as u64;
    let cd_off = le32(&tail, e + 16) as u64;
    if count == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_off == 0xFFFF_FFFF || cd_off + cd_size > len {
        return None;
    }
    let mut cd = vec![0u8; cd_size as usize];
    f.seek(SeekFrom::Start(cd_off)).ok()?;
    f.read_exact(&mut cd).ok()?;
    let mut map: HashMap<String, (u32, u64)> = HashMap::with_capacity(count);
    let mut pos = 0usize;
    for _ in 0..count {
        if pos + 46 > cd.len() || &cd[pos..pos + 4] != b"PK\x01\x02" {
            return None;
        }
        let crc = le32(&cd, pos + 16);
        let usize_ = le32(&cd, pos + 24);
        let nlen = le16(&cd, pos + 28);
        let elen = le16(&cd, pos + 30);
        let clen = le16(&cd, pos + 32);
        if pos + 46 + nlen > cd.len() || usize_ == 0xFFFF_FFFF {
            return None;
        }
        let raw = &cd[pos + 46..pos + 46 + nlen];
        let name = if raw.iter().any(|b| b.is_ascii_uppercase() || *b == b'\\') {
            String::from_utf8_lossy(raw).replace('\\', "/").to_ascii_lowercase()
        } else {
            String::from_utf8_lossy(raw).into_owned()
        };
        if !name.ends_with('/') {
            map.entry(name).or_insert((crc, usize_ as u64));
        }
        pos += 46 + nlen + elen + clen;
    }
    Some(map)
}

/// Fallback: the zip crate (handles ZIP64 and unusual archives).
fn index_zip_slow(p: &Path) -> Option<HashMap<String, (u32, u64)>> {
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
    Some(map)
}

fn index_zip(p: &Path) -> Option<(String, HashMap<String, (u32, u64)>)> {
    let stem = zip_stem(p);
    let map = index_zip_cd(p).or_else(|| index_zip_slow(p))?;
    Some((stem, map))
}

/// Build an index of every `*.zip` in the given rom directories (central directory only, fast).
/// Zips are spread over worker threads; the calling thread reports progress while they run.
/// Precedence is deterministic: rompath order first, then the file name inside one directory,
/// so the same archive name in several rom dirs always resolves to the earliest one no matter
/// how the workers are scheduled.
pub fn build_zip_index(rom_dirs: &[PathBuf], progress: &dyn Fn(usize, usize)) -> ZipIndex {
    let mut files: Vec<(u32, PathBuf)> = Vec::new();
    let mut prio = 0u32;
    for d in rom_dirs {
        let mut here: Vec<PathBuf> = match std::fs::read_dir(d) {
            Ok(rd) => rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file() && p.extension().map(|x| x.eq_ignore_ascii_case("zip")).unwrap_or(false))
                .collect(),
            Err(_) => Vec::new(),
        };
        here.sort();
        for p in here {
            files.push((prio, p));
            prio = prio.saturating_add(1);
        }
    }
    let total = files.len();
    if total == 0 {
        progress(0, 0);
        return ZipIndex { zips: HashMap::new() };
    }
    let threads = io_worker_count(total);
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    // stem -> (priority of the archive that won, entries)
    let parts: Mutex<Vec<HashMap<String, (u32, HashMap<String, (u32, u64)>)>>> = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                let mut local: HashMap<String, (u32, HashMap<String, (u32, u64)>)> = HashMap::new();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= total {
                        break;
                    }
                    let (p, path) = &files[i];
                    if let Some((stem, map)) = index_zip(path) {
                        let keep = match local.get(&stem) {
                            Some((old, _)) => *old > *p,
                            None => true,
                        };
                        if keep {
                            local.insert(stem, (*p, map));
                        }
                    }
                    done.fetch_add(1, Ordering::Relaxed);
                }
                crate::lock::lk(&parts).push(local);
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
    let mut best: HashMap<String, (u32, HashMap<String, (u32, u64)>)> = HashMap::new();
    for part in crate::lock::lk(&parts).iter() {
        for (k, (p, v)) in part {
            let keep = match best.get(k) {
                Some((old, _)) => *old > *p,
                None => true,
            };
            if keep {
                best.insert(k.clone(), (*p, v.clone()));
            }
        }
    }
    let zips: HashMap<String, HashMap<String, (u32, u64)>> = best.into_iter().map(|(k, (_, v))| (k, v)).collect();
    ZipIndex { zips }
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
/// Zip index built on its own thread (started while listxml / DAT import is still running).
/// The atomics carry live counts so `run_audit` can report progress while it waits for the index.
pub struct PrebuiltIndex {
    pub handle: std::thread::JoinHandle<ZipIndex>,
    pub cur: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    pub total: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

pub fn run_audit(
    db: &crate::db::Db,
    rom_dirs: &[PathBuf],
    sample_dirs: &[PathBuf],
    prebuilt: Option<PrebuiltIndex>,
    progress: &dyn Fn(&str, usize, usize),
) -> AppResult<()> {
    let idx = match prebuilt {
        Some(p) => {
            // Built in the background while listxml / DAT import was running: keep reporting
            // the real index progress until that thread is done.
            loop {
                let t = p.total.load(Ordering::Relaxed);
                let c = p.cur.load(Ordering::Relaxed).min(t);
                progress("roms-index", if t == 0 { 0 } else { c }, t);
                if p.handle.is_finished() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(120));
            }
            p.handle.join().unwrap_or_else(|_| build_zip_index(rom_dirs, &|c, t| progress("roms-index", c, t)))
        }
        None => {
            progress("roms-index", 0, 0);
            build_zip_index(rom_dirs, &|c, t| progress("roms-index", c, t))
        }
    };

    let mut c = db.conn().map_err(|e| e.to_string())?;
    let _ = c.execute("UPDATE machines SET audited=0", []);
    let total: usize = c
        .query_row("SELECT COUNT(*) FROM machines", [], |r| r.get::<_, i64>(0))
        .map_err(|e| e.to_string())? as usize;
    let threads = worker_count(total.max(1));
    // Machines are audited in id-ordered batches: only one batch of detail JSON is in memory at
    // a time, and every batch is written back in its own transaction.
    const BATCH: i64 = 4000;
    let mut last_id: i64 = 0;
    let mut done_total: usize = 0;
    loop {
        let rows: Vec<(i64, String, String, String, String, i64, String)> = {
            let mut st = c
                .prepare(
                    "SELECT id, name, cloneof, romof, sampleof, runnable, detail FROM machines WHERE id > ?1 ORDER BY id LIMIT ?2",
                )
                .map_err(|e| e.to_string())?;
            let it = st
                .query_map(params![last_id, BATCH], |r| {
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
                .map_err(|e| e.to_string())?;
            it.flatten().collect()
        };
        if rows.is_empty() {
            break;
        }
        let batch = rows.len();
        if let Some(last) = rows.last() {
            last_id = last.0;
        }
        let next = AtomicUsize::new(0);
        let out_mu: Mutex<Vec<AuditRow>> = Mutex::new(Vec::with_capacity(batch));
        std::thread::scope(|s| {
            for _ in 0..threads.min(batch).max(1) {
                s.spawn(|| {
                    let mut local: Vec<AuditRow> = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= batch {
                            break;
                        }
                        let (id, name, cloneof, romof, sampleof, runnable, detail) = &rows[i];
                        let d: DDetail = serde_json::from_str(detail).unwrap_or(DDetail { roms: vec![], disks: vec![], samples: vec![] });
                        // Candidate zip stems in lookup order: own romset first, then cloneof/romof.
                        let mut cands: Vec<String> = Vec::with_capacity(3);
                        cands.push(name.to_ascii_lowercase());
                        if !cloneof.is_empty() {
                            let c = cloneof.to_ascii_lowercase();
                            if !cands.contains(&c) {
                                cands.push(c);
                            }
                        }
                        if !romof.is_empty() {
                            let c = romof.to_ascii_lowercase();
                            if !cands.contains(&c) {
                                cands.push(c);
                            }
                        }
                        let mut good = 0i64;
                        let mut bad = 0i64;
                        let mut missing = 0i64;
                        for rom in &d.roms {
                            let lookup: &str = if !rom.merge.is_empty() { &rom.merge } else { &rom.name };
                            // listxml ROM names are lowercase; only pay for lowercasing when they are not
                            let lowered: Cow<str> = if lookup.bytes().any(|b| b.is_ascii_uppercase()) {
                                Cow::Owned(lookup.to_ascii_lowercase())
                            } else {
                                Cow::Borrowed(lookup)
                            };
                            // a ROM merged into the parent is looked up in the parents first
                            let hit = if !rom.merge.is_empty() {
                                cands.iter().skip(1).chain(cands.iter().take(1)).find_map(|c| {
                                    idx.zips.get(c.as_str()).and_then(|e| e.get(lowered.as_ref()))
                                })
                            } else {
                                cands.iter().find_map(|c| idx.zips.get(c.as_str()).and_then(|e| e.get(lowered.as_ref())))
                            };
                            match hit {
                                Some((crc, _size)) => {
                                    if rom.crc == 0 || *crc == rom.crc {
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
                            if chd_exists(rom_dirs, &cands, dk.name.as_ref()) {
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
                    }
                    crate::lock::lk(&out_mu).extend(local);
                });
            }
        });
        let out = crate::lock::lk(&out_mu);
        {
            let tx = c.transaction().map_err(|e| e.to_string())?;
            {
                let mut ust = tx
                    .prepare("UPDATE machines SET roms_good=?1, roms_bad=?2, chds_good=?3, samples_ok=?4, available=?5, audited=1 WHERE id=?6")
                    .map_err(|e| e.to_string())?;
                for r in out.iter() {
                    ust.execute(params![r.roms_good, r.roms_bad, r.chds_good, r.samples_ok, r.available, r.id])
                        .map_err(|e| e.to_string())?;
                }
            }
            tx.commit().map_err(|e| e.to_string())?;
        }
        done_total += batch;
        progress("audit", done_total.min(total), total);
    }
    progress("audit", total, total);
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_zip(dir: &Path, name: &str, entry: &str, bytes: &[u8]) {
        std::fs::create_dir_all(dir).unwrap();
        let f = File::create(dir.join(name)).unwrap();
        let mut zw = zip::ZipWriter::new(f);
        let opts: zip::write::SimpleFileOptions =
            zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        zw.start_file(entry, opts).unwrap();
        zw.write_all(bytes).unwrap();
        zw.finish().unwrap();
    }

    #[test]
    fn duplicate_zip_names_follow_rompath_order_not_worker_scheduling() {
        let base = std::env::temp_dir().join(format!("mxui-rs-audit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (d1, d2) = (base.join("roms1"), base.join("roms2"));
        write_zip(&d1, "game.zip", "rom.bin", b"AAAA");
        write_zip(&d2, "game.zip", "rom.bin", b"BBBBBB");
        let dirs = vec![d1.clone(), d2.clone()];
        for _ in 0..5 {
            let idx = build_zip_index(&dirs, &|_, _| {});
            let e = idx.zips.get("game").and_then(|m| m.get("rom.bin")).copied().expect("entry");
            assert_eq!(e.1, 4, "the first rompath directory must win");
        }
        let rev = vec![d2.clone(), d1.clone()];
        let idx = build_zip_index(&rev, &|_, _| {});
        assert_eq!(idx.zips.get("game").and_then(|m| m.get("rom.bin")).copied().unwrap().1, 6);
        let _ = std::fs::remove_dir_all(&base);
    }
}
