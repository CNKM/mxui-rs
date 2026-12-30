use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use zip::ZipArchive;

use crate::mameini;

/// An art index that has not been touched for this long is dropped (its zip handles and entry
/// map are released); the next request for that kind simply builds it again.
const IDLE_EVICT: Duration = Duration::from_secs(600);
/// At most this many indexes are built at the same time (startup warm + first requests).
const MAX_BUILDS: usize = 2;

pub const KINDS: &[&str] = &[
    "snap", "title", "icon", "flyer", "cabinet", "marquee", "cpanel", "pcb", "cover", "end", "boss",
    "logo", "score", "versus", "gameover", "select", "artpreview", "howto", "video",
];

fn kind_dirs(kind: &str) -> &'static [&'static str] {
    match kind {
        "snap" => &["snap", "snaps"],
        "title" => &["titles", "title"],
        "icon" => &["icons", "icon"],
        "video" => &["video", "videos"],
        "end" => &["ends", "end"],
        "boss" => &["bosses", "boss"],
        "logo" => &["logos", "logo"],
        "score" => &["scores", "score"],
        "versus" => &["versus", "versu"],
        "gameover" => &["gameovers", "gameover"],
        "select" => &["selects", "select"],
        "artpreview" => &["artpreview", "artpreviews", "artwork", "artworks"],
        "flyer" => &["flyers", "flyer"],
        "cabinet" => &["cabinets", "cabinet", "cabdevs", "cabdev"],
        "marquee" => &["marquees", "marquee", "marguees", "marguee"],
        "cpanel" => &["cpanels", "cpanel"],
        "pcb" => &["pcbs", "pcb"],
        "cover" => &["covers", "cover"],
        "howto" => &["howto"],
        _ => &[],
    }
}

/// ui.ini option holding the image directory list of an art kind (MAME UI search path options,
/// added in newer MAME releases). `snap` uses the core option `snapshot_directory` instead.
fn kind_ui_option(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "title" => "titles_directory",
        "icon" => "icons_directory",
        "flyer" => "flyers_directory",
        "cabinet" => "cabinets_directory",
        "marquee" => "marquees_directory",
        "cpanel" => "cpanels_directory",
        "pcb" => "pcbs_directory",
        "cover" => "covers_directory",
        "end" => "ends_directory",
        "boss" => "bosses_directory",
        "logo" => "logos_directory",
        "score" => "scores_directory",
        "versus" => "versus_directory",
        "gameover" => "gameover_directory",
        "select" => "select_directory",
        "artpreview" => "artwork_preview_directory",
        "howto" => "howto_directory",
        _ => return None,
    })
}

/// Default directory names MAME appends to every configured path entry for this kind (the
/// default values of the ui.ini options above): `<entry>/<name>` and `<entry>/<name>.zip` are
/// probed for each of them, so a folder holding `snap.zip`, `cabinets.zip`, ... works directly.
fn mame_dir_names(kind: &str) -> &'static [&'static str] {
    match kind {
        "snap" => &["snap"],
        "title" => &["titles"],
        "icon" => &["icons"],
        "flyer" => &["flyers"],
        "cabinet" => &["cabinets", "cabdevs"],
        "marquee" => &["marquees"],
        "cpanel" => &["cpanel"],
        "pcb" => &["pcb"],
        "cover" => &["covers"],
        "end" => &["ends"],
        "boss" => &["bosses"],
        "logo" => &["logo"],
        "score" => &["scores"],
        "versus" => &["versus"],
        "gameover" => &["gameover"],
        "select" => &["select"],
        "artpreview" => &["artwork preview", "artpreview"],
        "howto" => &["howto"],
        "video" => &["video"],
        _ => &[],
    }
}

fn push_unique(v: &mut Vec<PathBuf>, p: PathBuf) {
    if !v.iter().any(|x| x == &p) {
        v.push(p);
    }
}

/// Zip files directly inside `dir` (sorted; `<dirname>.zip` first).
fn zips_in_dir(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = match std::fs::read_dir(dir) {
        Ok(rd) => rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().map(|x| x.eq_ignore_ascii_case("zip")).unwrap_or(false))
            .collect(),
        Err(_) => return Vec::new(),
    };
    all.sort();
    let dname = dir.file_name().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    all.sort_by_key(|p| {
        let stem = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        if stem == dname { 0 } else { 1 }
    });
    all
}

const EXTS: &[&str] = &["png", "ico", "jpg", "jpeg", "gif", "webp", "bmp"];

fn mime_of(name: &str) -> &'static str {
    let l = name.to_ascii_lowercase();
    if l.ends_with(".png") {
        "image/png"
    } else if l.ends_with(".ico") {
        "image/x-icon"
    } else if l.ends_with(".jpg") || l.ends_with(".jpeg") {
        "image/jpeg"
    } else if l.ends_with(".gif") {
        "image/gif"
    } else if l.ends_with(".webp") {
        "image/webp"
    } else if l.ends_with(".bmp") {
        "image/bmp"
    } else if l.ends_with(".mp4") {
        "video/mp4"
    } else if l.ends_with(".avi") {
        "video/x-msvideo"
    } else {
        "application/octet-stream"
    }
}

struct KindIndex {
    zips: Vec<Mutex<ZipArchive<File>>>,
    entries: HashMap<String, (usize, usize)>,
    dirs: Vec<PathBuf>,
}

struct CachedKind {
    index: Arc<KindIndex>,
    last_used: Instant,
}

pub struct ArtStore {
    mame_dir: PathBuf,
    overrides: HashMap<String, String>,
    kinds: Mutex<HashMap<String, CachedKind>>,
    building: Mutex<usize>,
    /// kinds that a thread is building right now: a second request for the same kind waits for
    /// that build instead of scanning the same zips again
    building_kinds: Mutex<std::collections::HashSet<String>>,
    build_cv: Condvar,
}

impl ArtStore {
    pub fn new(mame_dir: PathBuf, overrides: HashMap<String, String>) -> Self {
        ArtStore {
            mame_dir,
            overrides,
            kinds: Mutex::new(HashMap::new()),
            building: Mutex::new(0),
            building_kinds: Mutex::new(std::collections::HashSet::new()),
            build_cv: Condvar::new(),
        }
    }

    fn build(&self, kind: &str) -> Arc<KindIndex> {
        let mut dirs: Vec<PathBuf> = Vec::new();
        let mut zip_files: Vec<PathBuf> = Vec::new();

        if let Some(ov) = self.overrides.get(kind) {
            // explicit per-kind override from config.json (`art_dirs`): `;` separated paths,
            // each may be a directory (every zip inside belongs to this kind) or a zip file
            for p in mameini::resolve_paths(ov, &self.mame_dir) {
                if p.is_file() {
                    push_unique(&mut zip_files, p);
                } else if p.is_dir() {
                    push_unique(&mut dirs, p.clone());
                    for zp in zips_in_dir(&p) {
                        push_unique(&mut zip_files, zp);
                    }
                }
            }
        } else {
            // MAME's own configuration: the per-kind image directories are ui.ini options in
            // newer MAME releases (titles_directory, cabinets_directory, ...), snapshots are
            // the core option snapshot_directory in mame.ini. Values are `;` separated path
            // lists. For every path entry MAME also probes `<entry>/<default dir name>` and,
            // when no plain file is found, `<path>.zip` (emu_file::attempt_zipped) — so a folder
            // holding snap.zip / cabinets.zip / ... is used directly without unpacking.
            let ui = mameini::load_ui(&self.mame_dir);
            let value = match kind_ui_option(kind) {
                Some(opt) => ui.get(opt).unwrap_or_default(),
                None if kind == "snap" => mameini::MameIni::load(&self.mame_dir.join("mame.ini"))
                    .get("snapshot_directory")
                    .unwrap_or_default(),
                None => String::new(),
            };
            for e in mameini::resolve_paths(&value, &self.mame_dir) {
                if e.is_file() {
                    push_unique(&mut zip_files, e);
                    continue;
                }
                if e.is_dir() {
                    push_unique(&mut dirs, e.clone());
                }
                for n in mame_dir_names(kind) {
                    let z = e.join(format!("{}.zip", n));
                    if z.is_file() {
                        push_unique(&mut zip_files, z);
                    }
                    let d = e.join(n);
                    if d.is_dir() {
                        push_unique(&mut dirs, d);
                    }
                }
                // emu_file also tries the path entry itself with a .zip suffix
                let z2 = PathBuf::from(format!("{}.zip", e.to_string_lossy()));
                if z2.is_file() {
                    push_unique(&mut zip_files, z2);
                }
            }
        }

        // no usable MAME configuration (no ui.ini, empty option or paths that do not exist):
        // fall back to the classic folders directly under the MAME directory (snap/, titles/,
        // ...) and index every zip inside them, like earlier versions did
        if dirs.is_empty() && zip_files.is_empty() {
            for d in kind_dirs(kind) {
                let p = self.mame_dir.join(d);
                if p.is_dir() {
                    push_unique(&mut dirs, p.clone());
                    for zp in zips_in_dir(&p) {
                        push_unique(&mut zip_files, zp);
                    }
                }
            }
        }

        let mut zips: Vec<Mutex<ZipArchive<File>>> = Vec::new();
        let mut entries: HashMap<String, (usize, usize)> = HashMap::new();
        for zp in zip_files {
            if let Ok(f) = File::open(&zp) {
                if let Ok(ar) = ZipArchive::new(f) {
                    let zi = zips.len();
                    let n = ar.len();
                    for i in 0..n {
                        if let Some(name) = ar.name_for_index(i) {
                            let key = name.replace('\\', "/").to_ascii_lowercase();
                            if key.ends_with('/') {
                                continue;
                            }
                            entries.entry(key).or_insert((zi, i));
                        }
                    }
                    zips.push(Mutex::new(ar));
                }
            }
        }
        Arc::new(KindIndex { zips, entries, dirs })
    }

    fn index(&self, kind: &str) -> Option<Arc<KindIndex>> {
        loop {
            if let Ok(mut g) = self.kinds.lock() {
                if let Some(c) = g.get_mut(kind) {
                    c.last_used = Instant::now();
                    return Some(c.index.clone());
                }
            }
            // one builder per kind: a second request for the same kind waits for that build and
            // then finds it in the cache instead of scanning the zips a second time
            {
                let mut bk = self.building_kinds.lock().ok()?;
                if bk.contains(kind) {
                    let _ = self.build_cv.wait_timeout(bk, std::time::Duration::from_millis(50));
                    continue;
                }
                bk.insert(kind.to_string());
            }
            // Build without holding the registry lock so other kinds stay usable, but never more
            // than MAX_BUILDS at once (the warm thread and first requests share the same slots).
            {
                let mut n = self.building.lock().ok()?;
                while *n >= MAX_BUILDS {
                    n = self.build_cv.wait(n).ok()?;
                }
                *n += 1;
            }
            let built = self.build(kind);
            if let Ok(mut n) = self.building.lock() {
                *n = n.saturating_sub(1);
            }
            if let Ok(mut bk) = self.building_kinds.lock() {
                bk.remove(kind);
            }
            self.build_cv.notify_all();
            if let Ok(mut g) = self.kinds.lock() {
                let now = Instant::now();
                g.retain(|_, c| now.duration_since(c.last_used) < IDLE_EVICT);
                let e = g.entry(kind.to_string()).or_insert_with(|| CachedKind { index: built.clone(), last_used: now });
                e.last_used = now;
                return Some(e.index.clone());
            }
            return Some(built);
        }
    }

    /// Build one art index ahead of time (used by the background warm thread after the library
    /// build has finished; harmless when the index is already cached).
    pub fn warm(&self, kind: &str) {
        if is_kind(kind) {
            let _ = self.index(kind);
        }
    }

    /// Drop indexes that have not been touched for IDLE_EVICT (keeps zip handles / entry maps
    /// from staying around for the whole session).
    pub fn evict_idle(&self, keep: Option<&str>) {
        if let Ok(mut g) = self.kinds.lock() {
            let now = Instant::now();
            g.retain(|k, c| Some(k.as_str()) == keep || now.duration_since(c.last_used) < IDLE_EVICT);
        }
    }

    fn candidates(machine: &str, idx: u32) -> Vec<String> {
        // a machine name is a plain identifier: never let it step outside the art folders
        if machine.is_empty()
            || machine.contains("..")
            || machine.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        {
            return Vec::new();
        }
        let m = machine.to_ascii_lowercase();
        let mut v = Vec::new();
        if idx == 0 {
            for e in EXTS {
                v.push(format!("{}.{}", m, e));
            }
            for e in EXTS {
                v.push(format!("{}/0000.{}", m, e));
            }
        } else {
            for e in EXTS {
                v.push(format!("{}/{:04}.{}", m, idx, e));
            }
            for e in EXTS {
                v.push(format!("{}/{}.{}", m, idx, e));
            }
        }
        v
    }

    pub fn has(&self, kind: &str, machine: &str, idx: u32) -> bool {
        let ki = match self.index(kind) {
            Some(k) => k,
            None => return false,
        };
        for cand in Self::candidates(machine, idx) {
            if ki.entries.contains_key(&cand) {
                return true;
            }
            for d in &ki.dirs {
                if d.join(&cand).is_file() {
                    return true;
                }
            }
        }
        false
    }

    pub fn get(&self, kind: &str, machine: &str, idx: u32) -> Option<(Vec<u8>, &'static str)> {
        let ki = self.index(kind)?;
        for cand in Self::candidates(machine, idx) {
            if let Some(&(zi, ei)) = ki.entries.get(&cand) {
                if let Some(zm) = ki.zips.get(zi) {
                    if let Ok(mut ar) = zm.lock() {
                        if let Ok(mut f) = ar.by_index(ei) {
                            // don't trust a declared size blindly (a corrupt zip could claim gigabytes)
                            let mut buf = Vec::with_capacity(f.size().min(64 << 20) as usize);
                            if f.read_to_end(&mut buf).is_ok() {
                                let mime = mime_of(&cand);
                                return Some((buf, mime));
                            }
                        }
                    }
                }
            }
            for d in &ki.dirs {
                let p = d.join(&cand);
                if p.is_file() {
                    if let Ok(buf) = std::fs::read(&p) {
                        let mime = mime_of(&cand);
                        return Some((buf, mime));
                    }
                }
            }
        }
        None
    }

    /// Which art kinds exist for a machine.
    pub fn available(&self, machine: &str) -> Vec<&'static str> {
        let mut out = Vec::new();
        for k in KINDS {
            if *k == "video" {
                continue;
            }
            if self.has(k, machine, 0) {
                out.push(*k);
            }
        }
        out
    }

    /// Count how many images (pages) exist for a kind (max 12).
    pub fn count(&self, kind: &str, machine: &str) -> u32 {
        let mut n = 0;
        for i in 0..12 {
            if self.has(kind, machine, i) {
                n = i + 1;
            } else if i == 0 {
                break;
            }
        }
        n
    }
}

pub fn is_kind(k: &str) -> bool {
    KINDS.contains(&k)
}
