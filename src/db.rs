use crate::listxml::{Chip, Control, Disk, Display, Machine, Rom, SwList};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub struct Db {
    pub path: PathBuf,
    /// True while a full rebuild is running: connections skip the WAL/fsync overhead.
    bulk: AtomicBool,
}

#[derive(Serialize)]
struct DetailJson<'a> {
    roms: &'a [Rom],
    disks: &'a [Disk],
    chips: &'a [Chip],
    displays: &'a [Display],
    devices: &'a [String],
    samples: &'a [String],
    controls: &'a [Control],
    features: &'a [(String, String)],
    softwarelists: &'a [SwList],
    slots: &'a [String],
    dev_types: &'a [String],
    dips: i32,
    coins: i32,
    channels: i32,
    driver_emu: u8,
    color: u8,
    sound: u8,
    graphic: u8,
    cocktail: u8,
}

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS meta(k TEXT PRIMARY KEY, v TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS machines(
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  description TEXT NOT NULL DEFAULT '',
  localized TEXT NOT NULL DEFAULT '',
  py TEXT NOT NULL DEFAULT '',
  year TEXT NOT NULL DEFAULT '',
  manufacturer TEXT NOT NULL DEFAULT '',
  sourcefile TEXT NOT NULL DEFAULT '',
  cloneof TEXT NOT NULL DEFAULT '',
  romof TEXT NOT NULL DEFAULT '',
  sampleof TEXT NOT NULL DEFAULT '',
  mtype INTEGER NOT NULL DEFAULT 0,
  isbios INTEGER NOT NULL DEFAULT 0,
  isdevice INTEGER NOT NULL DEFAULT 0,
  ismechanical INTEGER NOT NULL DEFAULT 0,
  runnable INTEGER NOT NULL DEFAULT 1,
  drv_status INTEGER NOT NULL DEFAULT 0,
  drv_emu INTEGER NOT NULL DEFAULT 0,
  savestate INTEGER NOT NULL DEFAULT 0,
  players INTEGER NOT NULL DEFAULT 0,
  coins INTEGER NOT NULL DEFAULT 0,
  channels INTEGER NOT NULL DEFAULT 0,
  disp_type TEXT NOT NULL DEFAULT '',
  disp_rotate INTEGER NOT NULL DEFAULT 0,
  disp_w INTEGER NOT NULL DEFAULT 0,
  disp_h INTEGER NOT NULL DEFAULT 0,
  refresh REAL NOT NULL DEFAULT 0,
  roms_total INTEGER NOT NULL DEFAULT 0,
  roms_good INTEGER NOT NULL DEFAULT 0,
  roms_bad INTEGER NOT NULL DEFAULT 0,
  chds_total INTEGER NOT NULL DEFAULT 0,
  chds_good INTEGER NOT NULL DEFAULT 0,
  samples_ok INTEGER NOT NULL DEFAULT 0,
  has_chd INTEGER NOT NULL DEFAULT 0,
  has_sample INTEGER NOT NULL DEFAULT 0,
  has_sw INTEGER NOT NULL DEFAULT 0,
  has_slot INTEGER NOT NULL DEFAULT 0,
  has_dip INTEGER NOT NULL DEFAULT 0,
  audited INTEGER NOT NULL DEFAULT 0,
  available INTEGER NOT NULL DEFAULT 0,
  ctrl TEXT NOT NULL DEFAULT '',
  cpus TEXT NOT NULL DEFAULT '',
  detail TEXT NOT NULL DEFAULT ''
);
CREATE TABLE IF NOT EXISTS dats(
  romset TEXT NOT NULL,
  kind TEXT NOT NULL,
  body TEXT NOT NULL,
  PRIMARY KEY(romset, kind)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS sw_history(
  list TEXT NOT NULL,
  name TEXT NOT NULL,
  body TEXT NOT NULL,
  PRIMARY KEY(list, name)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS favorites(
  name TEXT PRIMARY KEY,
  added_at INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS cn(
  name TEXT PRIMARY KEY,
  loc TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS rating(
  name TEXT PRIMARY KEY,
  score INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS plays(
  name TEXT PRIMARY KEY,
  count INTEGER NOT NULL DEFAULT 0,
  last_at INTEGER NOT NULL DEFAULT 0
);
"#;

const INDEXES: &str = r#"
CREATE INDEX IF NOT EXISTS idx_m_desc ON machines(description COLLATE NOCASE);
CREATE INDEX IF NOT EXISTS idx_m_loc ON machines(localized);
CREATE INDEX IF NOT EXISTS idx_m_mfr ON machines(manufacturer COLLATE NOCASE);
CREATE INDEX IF NOT EXISTS idx_m_year ON machines(year);
CREATE INDEX IF NOT EXISTS idx_m_type ON machines(mtype);
CREATE INDEX IF NOT EXISTS idx_m_drv ON machines(drv_status);
CREATE INDEX IF NOT EXISTS idx_m_avail ON machines(available);
CREATE INDEX IF NOT EXISTS idx_m_roms ON machines(roms_total);
CREATE INDEX IF NOT EXISTS idx_m_src ON machines(sourcefile);
CREATE INDEX IF NOT EXISTS idx_m_players ON machines(players);
CREATE INDEX IF NOT EXISTS idx_dats_kind ON dats(kind);
"#;

/// Per-machine values that need real work (localized name, detail JSON, pinyin initials),
/// computed on all cores so the SQLite insert loop can stay a cheap sequential write.
fn prepare_machine_rows(machines: &[Machine], cn: &HashMap<String, String>) -> Vec<(String, String, String, String, String)> {
    let n = machines.len();
    let threads = std::thread::available_parallelism().map(|v| v.get()).unwrap_or(4).clamp(1, 16).min(n.max(1));
    let next = AtomicUsize::new(0);
    let slots: Mutex<Vec<Option<(String, String, String, String, String)>>> = Mutex::new((0..n).map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                let mut local: Vec<(usize, (String, String, String, String, String))> = Vec::new();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= n {
                        break;
                    }
                    let m = &machines[i];
                    let loc = cn.get(&m.name).cloned().unwrap_or_default();
                    let mut ctrl_set: Vec<String> = Vec::new();
                    for ctl in &m.controls {
                        if !ctl.ctype.is_empty() && !ctrl_set.contains(&ctl.ctype) {
                            ctrl_set.push(ctl.ctype.clone());
                        }
                    }
                    let ctrl = if ctrl_set.is_empty() {
                        String::new()
                    } else {
                        format!(",{},", ctrl_set.join(","))
                    };
                    let mut cpu_set: Vec<String> = Vec::new();
                    for ch in &m.chips {
                        if ch.kind == 0 && !cpu_set.contains(&ch.name) {
                            cpu_set.push(ch.name.clone());
                        }
                    }
                    let cpus = if cpu_set.is_empty() {
                        String::new()
                    } else {
                        format!(";{};", cpu_set.join(";"))
                    };
                    let detail = DetailJson {
                        roms: &m.roms,
                        disks: &m.disks,
                        chips: &m.chips,
                        displays: &m.displays,
                        devices: &m.devices,
                        samples: &m.samples,
                        controls: &m.controls,
                        features: &m.features,
                        softwarelists: &m.softwarelists,
                        slots: &m.slots,
                        dev_types: &m.devices_types,
                        dips: m.dips,
                        coins: m.coins,
                        channels: m.sound_channels,
                        driver_emu: m.driver_emu,
                        color: m.color,
                        sound: m.sound,
                        graphic: m.graphic,
                        cocktail: m.cocktail,
                    };
                    let detail_s = serde_json::to_string(&detail).unwrap_or_else(|_| "{}".into());
                    let py = crate::pinyin::initials(&loc);
                    local.push((i, (loc, ctrl, cpus, detail_s, py)));
                }
                let mut g = slots.lock().unwrap();
                for (i, v) in local {
                    g[i] = Some(v);
                }
            });
        }
    });
    slots.into_inner().unwrap().into_iter().map(|x| x.unwrap_or_default()).collect()
}

impl Db {
    pub fn new(path: PathBuf) -> Self {
        Db { path, bulk: AtomicBool::new(false) }
    }

    pub fn conn(&self) -> rusqlite::Result<Connection> {
        let c = Connection::open(&self.path)?;
        c.busy_timeout(Duration::from_secs(20))?;
        // Per-connection tuning: memory-mapped reads + a larger page cache make full-table
        // scans (list sorting, LIKE search, random pick) roughly 10-20x faster than the
        // default 2 MB cache + read() syscalls.
        // cache_size is a per-connection page-cache cap: keep the normal connections small
        // (several can be open at once) and give the bulk import a moderate one.
        if self.bulk.load(Ordering::Relaxed) {
            let _ = c.execute_batch("PRAGMA mmap_size=268435456; PRAGMA cache_size=-65536; PRAGMA temp_store=MEMORY; PRAGMA synchronous=OFF;");
        } else {
            let _ = c.execute_batch("PRAGMA mmap_size=268435456; PRAGMA cache_size=-16000; PRAGMA temp_store=MEMORY;");
        }
        Ok(c)
    }

    /// Bulk rebuild mode: rollback journal in memory instead of the WAL file, no fsync and a
    /// large page cache — importing the whole 300 MB library is several times faster. A crash
    /// in this mode can leave the file half written; `init` discards a corrupt file and the
    /// library is rebuilt from MAME's data on the next start.
    pub fn bulk_mode(&self, on: bool) {
        self.bulk.store(on, Ordering::SeqCst);
        if let Ok(c) = self.conn() {
            if on {
                let _ = c.execute_batch("PRAGMA journal_mode=MEMORY; PRAGMA synchronous=OFF;");
            } else {
                let _ = c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;");
                let _ = c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get::<_, i64>(0));
            }
        }
    }

    pub fn init(&self) -> Result<(), String> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        match self.init_schema() {
            Ok(()) => Ok(()),
            Err(e) => {
                let low = e.to_lowercase();
                if low.contains("malformed") || low.contains("not a database") || low.contains("encrypted") || low.contains("corrupt") {
                    for suffix in ["", "-wal", "-shm"] {
                        let _ = std::fs::remove_file(format!("{}{}", self.path.display(), suffix));
                    }
                    return self.init_schema();
                }
                Err(e)
            }
        }
    }

    fn init_schema(&self) -> Result<(), String> {
        let c = self.conn().map_err(|e| e.to_string())?;
        let _: String = c
            .query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        c.execute_batch("PRAGMA synchronous=NORMAL;").map_err(|e| e.to_string())?;
        c.execute_batch(SCHEMA).map_err(|e| e.to_string())?;
        // migrate the old 还可以/不好玩 vote table into the 好玩度 score (还可以 -> 7, 不好玩 -> 3)
        let has_old: i64 = c
            .query_row("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='pick_votes'", [], |r| r.get(0))
            .unwrap_or(0);
        if has_old > 0 {
            let _ = c.execute_batch(
                "INSERT OR REPLACE INTO rating(name, score)
                 SELECT name, CASE WHEN up > 0 THEN 7 ELSE 3 END FROM pick_votes WHERE up > 0 OR down > 0;
                 DROP TABLE pick_votes;",
            );
        }
        // 好玩度 now counts from 0 and may go negative: shift the old 0..10 scores (default 5) down by 5
        let rating_v2: Option<String> = c
            .query_row("SELECT v FROM meta WHERE k='rating_v2'", [], |r| r.get(0))
            .optional()
            .ok()
            .flatten();
        if rating_v2.as_deref() != Some("1") {
            let _ = c.execute_batch("UPDATE rating SET score = score - 5;");
            let _ = c.execute("INSERT INTO meta(k,v) VALUES('rating_v2','1') ON CONFLICT(k) DO UPDATE SET v=excluded.v", []);
        }
        // migration: older databases lack the pinyin-initials column
        let mut has_py = false;
        {
            let mut st = c.prepare("PRAGMA table_info(machines)").map_err(|e| e.to_string())?;
            let mut rows = st.query([]).map_err(|e| e.to_string())?;
            while let Some(r) = rows.next().map_err(|e| e.to_string())? {
                let nm: String = r.get(1).map_err(|e| e.to_string())?;
                if nm == "py" {
                    has_py = true;
                }
            }
        }
        if !has_py {
            c.execute("ALTER TABLE machines ADD COLUMN py TEXT NOT NULL DEFAULT ''", [])
                .map_err(|e| e.to_string())?;
            let _ = self.backfill_py();
        }
        c.execute_batch(INDEXES).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Recompute pinyin initials for every machine that has a localized (Chinese) name.
    pub fn backfill_py(&self) -> Result<usize, String> {
        let mut c = self.conn().map_err(|e| e.to_string())?;
        let tx = c.transaction().map_err(|e| e.to_string())?;
        let rows: Vec<(i64, String)> = {
            let mut st = tx
                .prepare("SELECT id, localized FROM machines WHERE localized <> '' AND py = ''")
                .map_err(|e| e.to_string())?;
            let it = st
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
                .map_err(|e| e.to_string())?;
            let mut v = Vec::new();
            for x in it {
                v.push(x.map_err(|e| e.to_string())?);
            }
            v
        };
        let n = rows.len();
        if n > 0 {
            let mut up = tx.prepare("UPDATE machines SET py = ?1 WHERE id = ?2").map_err(|e| e.to_string())?;
            for (id, loc) in rows {
                up.execute(params![crate::pinyin::initials(&loc), id]).map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(n)
    }

    /// Refresh planner statistics and fold the WAL back (cheap, run off the UI path).
    pub fn optimize(&self) {
        if let Ok(c) = self.conn() {
            let _ = c.execute_batch("PRAGMA optimize;");
            let _ = c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get::<_, i64>(0));
        }
    }

    pub fn get_meta(&self, k: &str) -> Option<String> {
        let c = self.conn().ok()?;
        c.query_row("SELECT v FROM meta WHERE k=?1", params![k], |r| r.get::<_, String>(0))
            .optional()
            .ok()
            .flatten()
    }

    pub fn set_meta(&self, k: &str, v: &str) {
        if let Ok(c) = self.conn() {
            let _ = c.execute(
                "INSERT INTO meta(k,v) VALUES(?1,?2) ON CONFLICT(k) DO UPDATE SET v=excluded.v",
                params![k, v],
            );
        }
    }

    /// Aggregate result of the last ROM audit, stored as JSON in meta["audit_summary"] so the UI
    /// can show a summary ("可运行 N 台 · ROM 完整 x/y · 缺 ROM a 台 · 坏 ROM b 台") when it finishes.
    pub fn refresh_audit_summary(&self) {
        let c = match self.conn() {
            Ok(c) => c,
            Err(_) => return,
        };
        let row: rusqlite::Result<(i64, i64, i64, i64, i64, i64, i64, i64, i64)> = c.query_row(
            "SELECT COUNT(*), COALESCE(SUM(available),0), COALESCE(SUM(roms_good),0), COALESCE(SUM(roms_total),0), \
                    COALESCE(SUM(roms_bad),0), \
                    COALESCE(SUM(CASE WHEN roms_bad > 0 THEN 1 ELSE 0 END),0), \
                    COALESCE(SUM(CASE WHEN roms_good + roms_bad < roms_total THEN 1 ELSE 0 END),0), \
                    COALESCE(SUM(chds_good),0), COALESCE(SUM(chds_total),0) \
             FROM machines WHERE audited = 1",
            [],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                ))
            },
        );
        if let Ok((machines, available, roms_good, roms_total, roms_bad, bad, missing, chds_good, chds_total)) = row {
            let v = serde_json::json!({
                "machines": machines, "available": available,
                "roms_good": roms_good, "roms_total": roms_total, "roms_bad": roms_bad,
                "bad": bad, "missing": missing,
                "chds_good": chds_good, "chds_total": chds_total,
            });
            self.set_meta("audit_summary", &v.to_string());
        }
    }

    pub fn machine_count(&self) -> i64 {
        let c = match self.conn() {
            Ok(c) => c,
            Err(_) => return 0,
        };
        c.query_row("SELECT COUNT(*) FROM machines", [], |r| r.get(0)).unwrap_or(0)
    }

    /// Bulk replace, step 1: create an empty staging table `machines_new` with the same schema.
    /// The live `machines` table stays readable until `finish_replace` swaps the staging table in.
    pub fn begin_replace(&self, c: &Connection) -> Result<(), String> {
        let sql: String = c
            .query_row("SELECT sql FROM sqlite_master WHERE type='table' AND name='machines'", [], |r| r.get(0))
            .map_err(|e| format!("读取机台表结构失败：{}", e))?;
        let staging = sql.replacen("machines", "machines_new", 1);
        c.execute_batch(&format!("DROP TABLE IF EXISTS machines_new; {};", staging)).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Bulk replace, step 2: insert one chunk of machines into `machines_new` (own transaction;
    /// the detail JSON / control summaries are generated for this chunk only).
    pub fn insert_machines_chunk(&self, c: &mut Connection, machines: &[Machine], cn: &HashMap<String, String>) -> Result<(), String> {
        let prepared = prepare_machine_rows(machines, cn);
        let tx = c.transaction().map_err(|e| e.to_string())?;
        {
            let mut st = tx
                .prepare(
                    "INSERT INTO machines_new(name,description,localized,year,manufacturer,sourcefile,cloneof,romof,sampleof,
                     mtype,isbios,isdevice,ismechanical,runnable,drv_status,drv_emu,savestate,players,coins,channels,
                     disp_type,disp_rotate,disp_w,disp_h,refresh,roms_total,chds_total,has_chd,has_sample,has_sw,has_slot,has_dip,
                     ctrl,cpus,detail,py)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,?27,?28,?29,?30,?31,?32,?33,?34,?35,?36)",
                )
                .map_err(|e| e.to_string())?;
            for (m, (loc, ctrl, cpus, detail_s, py)) in machines.iter().zip(prepared.into_iter()) {
                let disp = m
                    .displays
                    .iter()
                    .find(|d| d.dtype == "raster")
                    .or_else(|| m.displays.first());
                st.execute(params![
                    m.name,
                    m.description,
                    loc,
                    m.year,
                    m.manufacturer,
                    m.sourcefile,
                    m.cloneof,
                    m.romof,
                    m.sampleof,
                    m.mtype,
                    m.isbios as i64,
                    m.isdevice as i64,
                    m.ismechanical as i64,
                    m.runnable as i64,
                    m.driver_status,
                    m.driver_emu,
                    m.savestate,
                    m.players,
                    m.coins,
                    m.sound_channels,
                    disp.map(|d| d.dtype.clone()).unwrap_or_default(),
                    disp.map(|d| d.rotate).unwrap_or(0),
                    disp.map(|d| d.width).unwrap_or(0),
                    disp.map(|d| d.height).unwrap_or(0),
                    disp.map(|d| d.refresh).unwrap_or(0.0),
                    m.roms.len() as i64,
                    m.disks.len() as i64,
                    (!m.disks.is_empty()) as i64,
                    (!m.samples.is_empty()) as i64,
                    (!m.softwarelists.is_empty()) as i64,
                    (!m.slots.is_empty()) as i64,
                    (m.dips > 0) as i64,
                    ctrl,
                    cpus,
                    detail_s,
                    py,
                ])
                .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Bulk replace, step 3: swap the staging table in, rebuild the indexes and store the
    /// build/sig metadata — one transaction, so readers keep seeing the old library until it commits.
    pub fn finish_replace(&self, c: &mut Connection, build: &str, sig: &str, _count: usize) -> Result<(), String> {
        let tx = c.transaction().map_err(|e| e.to_string())?;
        tx.execute("DROP TABLE machines", []).map_err(|e| e.to_string())?;
        tx.execute("ALTER TABLE machines_new RENAME TO machines", []).map_err(|e| e.to_string())?;
        tx.execute_batch(INDEXES).map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO meta(k,v) VALUES('build',?1) ON CONFLICT(k) DO UPDATE SET v=excluded.v",
            params![build],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO meta(k,v) VALUES('mame_sig',?1) ON CONFLICT(k) DO UPDATE SET v=excluded.v",
            params![sig],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO meta(k,v) VALUES('machines_at',?1) ON CONFLICT(k) DO UPDATE SET v=excluded.v",
            params![now_secs().to_string()],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Drop the staging table after a failed import (the live table is untouched).
    pub fn abort_replace(&self, c: &Connection) {
        let _ = c.execute("DROP TABLE IF EXISTS machines_new", []);
    }

    pub fn import_cn(&self, cn: &HashMap<String, String>) -> Result<(), String> {
        let mut c = self.conn().map_err(|e| e.to_string())?;
        let tx = c.transaction().map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM cn", []).map_err(|e| e.to_string())?;
        {
            let mut st = tx.prepare("INSERT INTO cn(name,loc) VALUES(?1,?2)").map_err(|e| e.to_string())?;
            let mut items: Vec<(&String, &String)> = cn.iter().collect();
            items.sort_unstable_by(|a, b| a.0.cmp(b.0));
            for (k, v) in items {
                st.execute(params![k, v]).map_err(|e| e.to_string())?;
            }
        }
        tx.execute(
            "UPDATE machines SET localized = COALESCE((SELECT loc FROM cn WHERE cn.name = machines.name), '')",
            [],
        )
        .map_err(|e| e.to_string())?;
        // refresh pinyin initials for the localized names
        {
            let rows: Vec<(i64, String)> = {
                let mut st = tx
                    .prepare("SELECT id, localized FROM machines WHERE localized <> ''")
                    .map_err(|e| e.to_string())?;
                let it = st
                    .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
                    .map_err(|e| e.to_string())?;
                let mut v = Vec::new();
                for x in it {
                    v.push(x.map_err(|e| e.to_string())?);
                }
                v
            };
            let mut up = tx.prepare("UPDATE machines SET py = ?1 WHERE id = ?2").map_err(|e| e.to_string())?;
            for (id, loc) in rows {
                up.execute(params![crate::pinyin::initials(&loc), id]).map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn clear_dats(&self, kind: &str) -> Result<(), String> {
        let c = self.conn().map_err(|e| e.to_string())?;
        c.execute("DELETE FROM dats WHERE kind=?1", params![kind]).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn import_dat_map(&self, kind: &str, map: &HashMap<String, String>) -> Result<usize, String> {
        let mut c = self.conn().map_err(|e| e.to_string())?;
        let tx = c.transaction().map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM dats WHERE kind=?1", params![kind]).map_err(|e| e.to_string())?;
        let mut n = 0usize;
        {
            let mut st = tx
                .prepare("INSERT OR REPLACE INTO dats(romset,kind,body) VALUES(?1,?2,?3)")
                .map_err(|e| e.to_string())?;
            // Insert in key order: the table is a WITHOUT ROWID B-tree keyed by romset, so
            // sorted inserts append at the right edge instead of splitting pages at random.
            let mut items: Vec<(&String, &String)> = map.iter().filter(|(_, v)| !v.trim().is_empty()).collect();
            items.sort_unstable_by(|a, b| a.0.cmp(b.0));
            for (k, v) in items {
                st.execute(params![k, kind, v]).map_err(|e| e.to_string())?;
                n += 1;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(n)
    }

    pub fn import_sw_history(&self, map: &HashMap<(String, String), String>) -> Result<usize, String> {
        let mut c = self.conn().map_err(|e| e.to_string())?;
        let tx = c.transaction().map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM sw_history", []).map_err(|e| e.to_string())?;
        let mut n = 0usize;
        {
            let mut st = tx
                .prepare("INSERT OR REPLACE INTO sw_history(list,name,body) VALUES(?1,?2,?3)")
                .map_err(|e| e.to_string())?;
            let mut items: Vec<(&(String, String), &String)> = map.iter().collect();
            items.sort_unstable_by(|a, b| a.0.cmp(b.0));
            for ((l, name), v) in items {
                st.execute(params![l, name, v]).map_err(|e| e.to_string())?;
                n += 1;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(n)
    }

    pub fn machine_info(&self, name: &str) -> Value {
        let mut out = serde_json::Map::new();
        if let Ok(c) = self.conn() {
            if let Ok(mut st) = c.prepare("SELECT kind, body FROM dats WHERE romset=?1") {
                if let Ok(rows) = st.query_map(params![name], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                }) {
                    for r in rows.flatten() {
                        out.insert(r.0, Value::String(r.1));
                    }
                }
            }
        }
        Value::Object(out)
    }

    pub fn favorites(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Ok(c) = self.conn() {
            if let Ok(mut st) = c.prepare("SELECT name FROM favorites ORDER BY added_at, name") {
                if let Ok(rows) = st.query_map([], |r| r.get::<_, String>(0)) {
                    for r in rows.flatten() {
                        out.push(r);
                    }
                }
            }
        }
        out
    }

    pub fn set_favorite(&self, name: &str, add: bool) -> Result<(), String> {
        let c = self.conn().map_err(|e| e.to_string())?;
        if add {
            c.execute(
                "INSERT OR IGNORE INTO favorites(name,added_at) VALUES(?1,?2)",
                params![name, now_secs()],
            )
            .map_err(|e| e.to_string())?;
        } else {
            c.execute("DELETE FROM favorites WHERE name=?1", params![name])
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn query_games(&self, q: &GamesQuery) -> Result<(i64, Vec<Value>), String> {
        let c = self.conn().map_err(|e| e.to_string())?;
        let (where_sql, args) = build_where(q);

        let where_clause = if where_sql.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", where_sql.join(" AND "))
        };

        let total: i64 = match q.total {
            Some(t) if q.offset > 0 => t,
            _ => {
                let sql = format!("SELECT COUNT(*) FROM machines{}", where_clause);
                let mut st = c.prepare(&sql).map_err(|e| e.to_string())?;
                let params_ref: Vec<&dyn rusqlite::ToSql> = args.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
                st.query_row(params_ref.as_slice(), |r| r.get(0)).map_err(|e| e.to_string())?
            }
        };

        let sort_col = match q.sort.as_str() {
            "name" => "name",
            "desc" => "description COLLATE NOCASE",
            "year" => "year",
            "manufacturer" => "manufacturer COLLATE NOCASE",
            "driver" => "drv_status",
            "roms" => "roms_total",
            "chd" => "chds_total",
            "sample" => "has_sample",
            "source" => "sourcefile COLLATE NOCASE",
            "players" => "players",
            "refresh" => "refresh",
            "localized" => "CASE WHEN localized='' THEN description ELSE localized END COLLATE NOCASE",
            "plays" => "COALESCE((SELECT count FROM plays WHERE plays.name = machines.name), 0)",
            "rating" => "COALESCE((SELECT score FROM rating WHERE rating.name = machines.name), 0)",
            _ => "description COLLATE NOCASE",
        };
        let order = if q.sort == "random" {
            "RANDOM()".to_string()
        } else if q.asc {
            format!("{} ASC, name ASC", sort_col)
        } else {
            format!("{} DESC, name ASC", sort_col)
        };
        let limit = q.limit.clamp(1, 1000);
        let offset = q.offset.max(0);
        let sql = format!(
            "SELECT name,description,localized,year,manufacturer,drv_status,mtype,runnable,available,roms_total,roms_good,roms_bad,chds_total,chds_good,samples_ok,has_sample,cloneof,players,disp_w,disp_h,refresh,savestate,audited,sourcefile FROM machines{}{} LIMIT {} OFFSET {}",
            where_clause, format!(" ORDER BY {}", order), limit, offset
        );
        let mut st = c.prepare(&sql).map_err(|e| e.to_string())?;
        let params_ref: Vec<&dyn rusqlite::ToSql> = args.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
        let rows = st
            .query_map(params_ref.as_slice(), |r| {
                Ok(json!({
                    "n": r.get::<_, String>(0)?,
                    "d": r.get::<_, String>(1)?,
                    "l": r.get::<_, String>(2)?,
                    "y": r.get::<_, String>(3)?,
                    "m": r.get::<_, String>(4)?,
                    "ds": r.get::<_, i64>(5)?,
                    "mt": r.get::<_, i64>(6)?,
                    "run": r.get::<_, i64>(7)?,
                    "av": r.get::<_, i64>(8)?,
                    "r0": r.get::<_, i64>(9)?,
                    "rg": r.get::<_, i64>(10)?,
                    "rb": r.get::<_, i64>(11)?,
                    "c0": r.get::<_, i64>(12)?,
                    "cg": r.get::<_, i64>(13)?,
                    "sm": r.get::<_, i64>(14)?,
                    "hs": r.get::<_, i64>(15)?,
                    "c": r.get::<_, String>(16)?,
                    "p": r.get::<_, i64>(17)?,
                    "w": r.get::<_, i64>(18)?,
                    "h": r.get::<_, i64>(19)?,
                    "f": r.get::<_, f64>(20)?,
                    "sv": r.get::<_, i64>(21)?,
                    "au": r.get::<_, i64>(22)?,
                    "s": r.get::<_, String>(23)?,
                }))
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| e.to_string())?);
        }
        // attach per-machine play count + vote so list rows can show them as badges; only the
        // names on this page are looked up (no full-table reads per page)
        let page_names: Vec<String> =
            out.iter().filter_map(|v| v.get("n").and_then(|x| x.as_str()).map(|s| s.to_string())).collect();
        let plays = load_name_i64(&c, "plays", "count", &page_names);
        let ratings = load_name_i64(&c, "rating", "score", &page_names);
        for v in out.iter_mut() {
            if let (Some(n), Some(o)) = (v.get("n").and_then(|x| x.as_str()).map(|s| s.to_string()), v.as_object_mut()) {
                o.insert("pc".into(), json!(plays.get(&n).copied().unwrap_or(0)));
                match ratings.get(&n) {
                    Some(s) => {
                        o.insert("rt".into(), json!(s));
                        o.insert("rv".into(), json!(1));
                    }
                    None => {
                        o.insert("rt".into(), json!(0));
                        o.insert("rv".into(), json!(0));
                    }
                }
            }
        }
        Ok((total, out))
    }

    pub fn machine_detail(&self, name: &str) -> Result<Option<Value>, String> {
        let c = self.conn().map_err(|e| e.to_string())?;
        let mut row = c
            .query_row(
                "SELECT name,description,localized,year,manufacturer,sourcefile,cloneof,romof,sampleof,mtype,isbios,isdevice,ismechanical,runnable,drv_status,drv_emu,savestate,players,coins,channels,disp_type,disp_rotate,disp_w,disp_h,refresh,roms_total,roms_good,roms_bad,chds_total,chds_good,samples_ok,has_chd,has_sample,has_sw,has_slot,has_dip,audited,available,detail,ctrl,cpus FROM machines WHERE name=?1",
                params![name],
                |r| {
                    let detail: String = r.get(38)?;
                    let mut v: Value = serde_json::from_str(&detail).unwrap_or_else(|_| json!({}));
                    let obj = v.as_object_mut().unwrap();
                    obj.insert("name".into(), json!(r.get::<_, String>(0)?));
                    obj.insert("description".into(), json!(r.get::<_, String>(1)?));
                    obj.insert("localized".into(), json!(r.get::<_, String>(2)?));
                    obj.insert("year".into(), json!(r.get::<_, String>(3)?));
                    obj.insert("manufacturer".into(), json!(r.get::<_, String>(4)?));
                    obj.insert("sourcefile".into(), json!(r.get::<_, String>(5)?));
                    obj.insert("cloneof".into(), json!(r.get::<_, String>(6)?));
                    obj.insert("romof".into(), json!(r.get::<_, String>(7)?));
                    obj.insert("sampleof".into(), json!(r.get::<_, String>(8)?));
                    obj.insert("mtype".into(), json!(r.get::<_, i64>(9)?));
                    obj.insert("isbios".into(), json!(r.get::<_, i64>(10)? != 0));
                    obj.insert("isdevice".into(), json!(r.get::<_, i64>(11)? != 0));
                    obj.insert("ismechanical".into(), json!(r.get::<_, i64>(12)? != 0));
                    obj.insert("runnable".into(), json!(r.get::<_, i64>(13)? != 0));
                    obj.insert("drv_status".into(), json!(r.get::<_, i64>(14)?));
                    obj.insert("savestate".into(), json!(r.get::<_, i64>(16)?));
                    obj.insert("players".into(), json!(r.get::<_, i64>(17)?));
                    obj.insert("coins".into(), json!(r.get::<_, i64>(18)?));
                    obj.insert("disp_type".into(), json!(r.get::<_, String>(20)?));
                    obj.insert("disp_rotate".into(), json!(r.get::<_, i64>(21)?));
                    obj.insert("disp_w".into(), json!(r.get::<_, i64>(22)?));
                    obj.insert("disp_h".into(), json!(r.get::<_, i64>(23)?));
                    obj.insert("refresh".into(), json!(r.get::<_, f64>(24)?));
                    obj.insert("audit".into(), json!({
                        "roms_total": r.get::<_, i64>(25)?,
                        "roms_good": r.get::<_, i64>(26)?,
                        "roms_bad": r.get::<_, i64>(27)?,
                        "chds_total": r.get::<_, i64>(28)?,
                        "chds_good": r.get::<_, i64>(29)?,
                        "samples_ok": r.get::<_, i64>(30)? != 0,
                        "audited": r.get::<_, i64>(36)? != 0,
                        "available": r.get::<_, i64>(37)? != 0,
                    }));
                    obj.insert("ctrl".into(), json!(r.get::<_, String>(39)?));
                    obj.insert("cpus".into(), json!(r.get::<_, String>(40)?));
                    Ok(v)
                },
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some(v) = row.as_mut() {
            let score: i64 = c
                .query_row(
                    "SELECT COALESCE((SELECT score FROM rating WHERE name=?1), 0)",
                    params![name],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            if let Some(obj) = v.as_object_mut() {
                obj.insert("score".into(), json!(score));
            }
        }
        Ok(row)
    }

    pub fn random_machine(&self, folder: &str) -> Option<String> {
        let c = self.conn().ok()?;
        let primary = match folder {
            "favorite" => "FROM machines WHERE name IN (SELECT name FROM favorites)",
            "available" => "FROM machines WHERE available=1 AND runnable=1 AND has_sw=0 AND mtype=0",
            _ => "FROM machines WHERE runnable=1 AND isdevice=0 AND available=1 AND mtype=0",
        };
        let fallback = match folder {
            "favorite" => None,
            "available" => Some("FROM machines WHERE available=1 AND runnable=1 AND has_sw=0"),
            _ => Some("FROM machines WHERE runnable=1 AND isdevice=0 AND mtype<>3 AND mtype<>2"),
        };
        let mut base = primary;
        let mut n: i64 = c.query_row(&format!("SELECT COUNT(*) {}", base), [], |r| r.get(0)).unwrap_or(0);
        if n <= 0 {
            match fallback {
                Some(fb) => {
                    base = fb;
                    n = c.query_row(&format!("SELECT COUNT(*) {}", base), [], |r| r.get(0)).unwrap_or(0);
                }
                None => return None,
            }
        }
        if n <= 0 {
            return None;
        }
        // Weighted random pick by 好玩度 (-10..10, default 0, may be negative): weight = 2^(score/2),
        // so 0 has weight 1, every +2 points doubles the chance and every -2 halves it.
        let ratings = load_ratings(&c);
        let mut st = c.prepare(&format!("SELECT name {}", base)).ok()?;
        let it = st.query_map([], |r| r.get::<_, String>(0)).ok()?;
        weighted_pick_stream(it.flatten(), &ratings)
    }

    /// Weighted random pick among the machines matching the list query (folder + search text +
    /// filters) — the hero card and the toolbar 随机 button follow what's on screen.
    pub fn random_machine_in(&self, q: &GamesQuery) -> Option<String> {
        let c = self.conn().ok()?;
        let (where_sql, args) = build_where(q);
        let where_clause = if where_sql.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", where_sql.join(" AND "))
        };
        let ratings = load_ratings(&c);
        let mut st = c.prepare(&format!("SELECT name FROM machines{}", where_clause)).ok()?;
        let params_ref: Vec<&dyn rusqlite::ToSql> = args.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
        let it = st.query_map(params_ref.as_slice(), |r| r.get::<_, String>(0)).ok()?;
        weighted_pick_stream(it.flatten(), &ratings)
    }

    pub fn rating(&self, name: &str) -> i64 {
        let c = match self.conn() {
            Ok(c) => c,
            Err(_) => return 0,
        };
        c.query_row("SELECT score FROM rating WHERE name=?1", params![name], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
            .unwrap_or(0)
    }

    /// Raise/lower the 好玩度 of a machine by `delta` (+1 thumb up / -1 thumb down), clamped to -10..=10; returns the new score.
    pub fn adjust_rating(&self, name: &str, delta: i64) -> Result<i64, String> {
        let c = self.conn().map_err(|e| e.to_string())?;
        let cur: i64 = c
            .query_row("SELECT score FROM rating WHERE name=?1", params![name], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?
            .unwrap_or(0);
        let ns = (cur + delta).clamp(-10, 10);
        c.execute(
            "INSERT INTO rating(name, score) VALUES(?1, ?2) ON CONFLICT(name) DO UPDATE SET score=?2",
            params![name, ns],
        )
        .map_err(|e| e.to_string())?;
        Ok(ns)
    }

    /// Record one launch of a machine (play count + last played time).
    pub fn record_play(&self, name: &str) {
        if let Ok(c) = self.conn() {
            let _ = c.execute(
                "INSERT INTO plays(name, count, last_at) VALUES(?1, 1, ?2) ON CONFLICT(name) DO UPDATE SET count = count + 1, last_at = ?2",
                params![name, now_secs()],
            );
        }
    }

    /// Is this machine a favorite? (one indexed lookup instead of loading the whole list)
    pub fn is_favorite(&self, name: &str) -> bool {
        match self.conn() {
            Ok(c) => c.query_row("SELECT 1 FROM favorites WHERE name=?1", params![name], |_| Ok(())).is_ok(),
            Err(_) => false,
        }
    }

    /// Cache key of the folder tree, in one connection: (machines_at, audit_at, favorites joined).
    pub fn folders_fingerprint(&self) -> (String, String, String) {
        let c = match self.conn() {
            Ok(c) => c,
            Err(_) => return (String::new(), String::new(), String::new()),
        };
        let meta = |k: &str| -> String {
            c.query_row("SELECT v FROM meta WHERE k=?1", params![k], |r| r.get::<_, String>(0))
                .optional()
                .ok()
                .flatten()
                .unwrap_or_default()
        };
        let mut favs: Vec<String> = Vec::new();
        if let Ok(mut st) = c.prepare("SELECT name FROM favorites ORDER BY added_at, name") {
            if let Ok(rows) = st.query_map([], |r| r.get::<_, String>(0)) {
                for r in rows.flatten() {
                    favs.push(r);
                }
            }
        }
        (meta("machines_at"), meta("audit_at"), favs.join(","))
    }

    /// Everything `/api/state` reports, from a single connection: the UI polls it every few
    /// seconds and opening ~15 connections (each with its own PRAGMAs) per poll was wasteful.
    pub fn state_snapshot(&self) -> StateSnapshot {
        let mut s = StateSnapshot::default();
        let c = match self.conn() {
            Ok(c) => c,
            Err(_) => return s,
        };
        if let Ok(mut st) = c.prepare("SELECT v FROM meta WHERE k=?1") {
            let mut get = |k: &str| -> String {
                st.query_row(params![k], |r| r.get::<_, String>(0)).optional().ok().flatten().unwrap_or_default()
            };
            s.build = get("build");
            s.machines_at = get("machines_at");
            s.audit_at = get("audit_at");
            let summary = get("audit_summary");
            s.audit_summary = serde_json::from_str::<Value>(&summary).ok();
        }
        s.machine_count = c.query_row("SELECT COUNT(*) FROM machines", [], |r| r.get(0)).unwrap_or(0);
        if let Ok(mut st) = c.prepare("SELECT kind, COUNT(*) FROM dats GROUP BY kind") {
            if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))) {
                for (kind, n) in rows.flatten() {
                    s.dat_counts.insert(kind, n);
                }
            }
        }
        s.favorites = c.query_row("SELECT COUNT(*) FROM favorites", [], |r| r.get(0)).unwrap_or(0);
        s.plays = c.query_row("SELECT COALESCE(SUM(count),0) FROM plays", [], |r| r.get(0)).unwrap_or(0);
        s.played = c.query_row("SELECT COUNT(*) FROM plays", [], |r| r.get(0)).unwrap_or(0);
        if let Ok((rated, sum)) = c.query_row(
            "SELECT COUNT(*), COALESCE(SUM(score),0) FROM rating WHERE score <> 0",
            [],
            |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
        ) {
            s.rated = rated;
            s.rating_sum = sum;
        }
        s
    }
}

/// One-connection snapshot of every counter `/api/state` reports (see `Db::state_snapshot`).
#[derive(Default)]
pub struct StateSnapshot {
    pub machine_count: i64,
    pub build: String,
    pub machines_at: String,
    pub audit_at: String,
    pub audit_summary: Option<Value>,
    pub dat_counts: HashMap<String, i64>,
    pub favorites: i64,
    pub plays: i64,
    pub played: i64,
    pub rated: i64,
    pub rating_sum: i64,
}

#[derive(Clone, Default)]
pub struct GamesQuery {
    pub folder: String,
    pub q: String,
    pub mt: Option<i64>,
    pub rt: Option<i64>,
    pub ds: Option<i64>,
    pub ct: Option<i64>,
    pub me: Option<i64>,
    pub st: Option<i64>,
    pub chd: Option<i64>,
    pub sort: String,
    pub asc: bool,
    pub offset: i64,
    pub limit: i64,
    /// Known total from an earlier request: skip the (full-scan) COUNT(*) on follow-up pages.
    pub total: Option<i64>,
    pub names: Option<Vec<String>>,
}

/// Parse a MAME folder file ([ROOT_FOLDER] section).
pub fn read_folder_file(path: &Path) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(text) = std::fs::read_to_string(path) {
        let mut in_root = false;
        for raw in text.lines() {
            let t = raw.trim();
            if t.starts_with('[') && t.ends_with(']') {
                in_root = t.eq_ignore_ascii_case("[ROOT_FOLDER]");
                continue;
            }
            if in_root && !t.is_empty() && !t.starts_with(';') {
                out.push(t.to_string());
            }
        }
    }
    out
}

pub fn list_custom_folders(mame_dir: &Path) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    let dir = mame_dir.join("folders");
    if let Ok(rd) = std::fs::read_dir(&dir) {
        let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().map(|x| x.eq_ignore_ascii_case("ini")).unwrap_or(false)).collect();
        files.sort();
        for f in files {
            let stem = f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let names = read_folder_file(&f);
            out.push((stem, names));
        }
    }
    out
}


/// WHERE clauses + bound string args for a list query (shared by the game list and 随机).
fn build_where(q: &GamesQuery) -> (Vec<String>, Vec<String>) {
    let mut where_sql: Vec<String> = Vec::new();
    let mut args: Vec<String> = Vec::new();

        // folder
        let folder = q.folder.as_str();
        if let Some(rest) = folder.strip_prefix("manufacturer:") {
            where_sql.push("manufacturer = ?".into());
            args.push(rest.to_string());
        } else if let Some(rest) = folder.strip_prefix("source:") {
            where_sql.push("sourcefile LIKE ? ESCAPE '\\'".into());
            args.push(format!("{}/%", rest.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")));
        } else if let Some(rest) = folder.strip_prefix("year:") {
            where_sql.push("year = ?".into());
            args.push(rest.to_string());
        } else if let Some(rest) = folder.strip_prefix("player:") {
            where_sql.push("players = ?".into());
            args.push(rest.to_string());
        } else if let Some(rest) = folder.strip_prefix("display:") {
            where_sql.push("disp_type = ?".into());
            args.push(rest.to_string());
        } else if let Some(rest) = folder.strip_prefix("rotate:") {
            where_sql.push("disp_rotate = ?".into());
            args.push(rest.to_string());
        } else if let Some(rest) = folder.strip_prefix("res:") {
            if let Some((w, h)) = rest.split_once('x') {
                where_sql.push("disp_w = ? AND disp_h = ?".into());
                args.push(w.to_string());
                args.push(h.to_string());
            }
        } else if let Some(rest) = folder.strip_prefix("refresh:") {
            where_sql.push("CAST(refresh + 0.5 AS INTEGER) = ?".into());
            args.push(rest.to_string());
        } else if let Some(rest) = folder.strip_prefix("channel:") {
            where_sql.push("channels = ?".into());
            args.push(rest.to_string());
        } else if let Some(rest) = folder.strip_prefix("ctrl:") {
            where_sql.push("ctrl LIKE ?".into());
            args.push(format!("%,{},%", rest));
        } else if let Some(rest) = folder.strip_prefix("cpu:") {
            where_sql.push("cpus LIKE ?".into());
            args.push(format!("%;{};%", rest));
        } else if let Some(rest) = folder.strip_prefix("type:") {
            where_sql.push("mtype = ?".into());
            args.push(rest.to_string());
        } else if let Some(rest) = folder.strip_prefix("dump:") {
            where_sql.push("drv_status = ?".into());
            args.push(rest.to_string());
        } else if let Some(rest) = folder.strip_prefix("clone:") {
            if rest == "original" {
                where_sql.push("cloneof = ''".into());
            } else {
                where_sql.push("cloneof <> ''".into());
            }
        } else if let Some(rest) = folder.strip_prefix("group:") {
            // a group row picked on the rail: every machine that appears under any of its children
            match rest {
                // every machine has a type / driver status / clone state
                "type" | "dump" | "clone" => {}
                "flags" => where_sql.push(
                    "(isbios<>0 OR has_chd<>0 OR has_sw<>0 OR savestate>=1 OR ismechanical<>0 OR has_sample<>0 OR isdevice<>0)".into(),
                ),
                "manufacturer" => where_sql.push("manufacturer <> ''".into()),
                "source" => where_sql.push("sourcefile <> ''".into()),
                "year" => where_sql.push("year <> ''".into()),
                "player" => where_sql.push("players > 0".into()),
                "display" => where_sql.push("(disp_type <> '' OR disp_rotate > 0)".into()),
                "resolution" => where_sql.push("disp_w > 0".into()),
                "refresh" => where_sql.push("refresh >= 0.5".into()),
                "channel" => where_sql.push("channels > 0".into()),
                "ctrl" => where_sql.push("ctrl <> ''".into()),
                "cpu" => where_sql.push("cpus <> ''".into()),
                _ => {}
            }
        } else {
            match folder {
                "all" | "" => {}
                "favorite" => where_sql.push("name IN (SELECT name FROM favorites)".into()),
                "available" => where_sql.push("available = 1".into()),
                "unavailable" => where_sql.push("available = 0".into()),
                "bios" => where_sql.push("isbios = 1".into()),
                "chd" => where_sql.push("has_chd = 1".into()),
                "software" => where_sql.push("has_sw = 1".into()),
                "savestate" => where_sql.push("savestate >= 1".into()),
                "mechanical" => where_sql.push("ismechanical = 1".into()),
                "sample" => where_sql.push("has_sample = 1".into()),
                "device" => where_sql.push("isdevice = 1".into()),
                "original" => where_sql.push("cloneof = ''".into()),
                "clone" => where_sql.push("cloneof <> ''".into()),
                _ => {}
            }
        }
        if let Some(names) = &q.names {
            if names.is_empty() {
                where_sql.push("0".into());
            } else {
                let ph: Vec<&str> = names.iter().map(|_| "?").collect();
                where_sql.push(format!("name IN ({})", ph.join(",")));
                for n in names {
                    args.push(n.clone());
                }
            }
        }

        // filters
        let mt = q.mt.unwrap_or(15);
        if mt != 15 {
            let mut v: Vec<String> = Vec::new();
            for i in 0..4 {
                if mt & (1 << i) != 0 {
                    v.push(i.to_string());
                }
            }
            if v.is_empty() {
                where_sql.push("0".into());
            } else {
                where_sql.push(format!("mtype IN ({})", v.join(",")));
            }
        }
        let rt = q.rt.unwrap_or(3);
        if rt == 1 {
            where_sql.push("runnable = 1".into());
        } else if rt == 2 {
            where_sql.push("runnable = 0".into());
        }
        let ds = q.ds.unwrap_or(7);
        if ds != 7 {
            let mut v: Vec<String> = Vec::new();
            for i in 0..3 {
                if ds & (1 << i) != 0 {
                    v.push(i.to_string());
                }
            }
            if v.is_empty() {
                where_sql.push("0".into());
            } else {
                where_sql.push(format!("drv_status IN ({})", v.join(",")));
            }
        }
        let ct = q.ct.unwrap_or(3);
        if ct == 1 {
            where_sql.push("cloneof = ''".into());
        } else if ct == 2 {
            where_sql.push("cloneof <> ''".into());
        }
        let me = q.me.unwrap_or(3);
        if me == 1 {
            where_sql.push("ismechanical = 1".into());
        } else if me == 2 {
            where_sql.push("ismechanical = 0".into());
        }
        let st = q.st.unwrap_or(3);
        if st == 1 {
            where_sql.push("has_sample = 1".into());
        } else if st == 2 {
            where_sql.push("has_sample = 0".into());
        }
        let chd = q.chd.unwrap_or(3);
        if chd == 1 {
            where_sql.push("has_chd = 1".into());
        } else if chd == 2 {
            where_sql.push("has_chd = 0".into());
        }

        let text = q.q.trim();
        if !text.is_empty() {
            let like = format!("%{}%", text.replace('%', "").replace('_', ""));
            where_sql.push(
                "(name LIKE ? OR description LIKE ? OR localized LIKE ? OR py LIKE ? OR manufacturer LIKE ?)".into(),
            );
            for _ in 0..3 {
                args.push(like.clone());
            }
            let py_like = format!("%{}%", text.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase());
            args.push(py_like);
            args.push(like);
        }

    (where_sql, args)
}

/// Small deterministic PRNG seeded from the clock (xorshift-free splitmix64).
struct SplitMix64(u64);
impl SplitMix64 {
    #[cfg(test)]
    fn from_seed(seed: u64) -> Self {
        SplitMix64(seed)
    }
    fn from_time() -> Self {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
        SplitMix64(nanos ^ (now_secs() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// uniform in (0, 1)
    fn next_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    }
}

/// Weighted random pick over a stream of names (single pass, no name vector): weight =
/// 2^(score/2) (0 -> 1, every +2 doubles, every -2 halves). Exponential race: with
/// E_i = -ln(u_i) ~ Exp(1), the index minimizing E_i / w_i is exactly the weighted pick
/// (P(i) = w_i / sum(w)) — a higher score means a smaller key, i.e. a higher chance.
fn weighted_pick_stream<I: Iterator<Item = String>>(names: I, ratings: &HashMap<String, i64>) -> Option<String> {
    let mut rng = SplitMix64::from_time();
    weighted_pick_stream_with(names, ratings, &mut rng)
}

fn weighted_pick_stream_with<I: Iterator<Item = String>>(names: I, ratings: &HashMap<String, i64>, rng: &mut SplitMix64) -> Option<String> {
    let mut best: Option<(String, f64)> = None;
    for name in names {
        let score = ratings.get(&name).copied().unwrap_or(0);
        let w = 2f64.powf(score as f64 / 2.0);
        let key = -rng.next_f64().ln() / w;
        if best.as_ref().map_or(true, |(_, k)| key < *k) {
            best = Some((name, key));
        }
    }
    best.map(|(n, _)| n)
}

/// Ratings table (only machines the user actually rated — small), loaded once per pick.
fn load_ratings(c: &rusqlite::Connection) -> HashMap<String, i64> {
    let mut ratings: HashMap<String, i64> = HashMap::new();
    if let Ok(mut vs) = c.prepare("SELECT name, score FROM rating") {
        if let Ok(it) = vs.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))) {
            for row in it.flatten() {
                ratings.insert(row.0, row.1);
            }
        }
    }
    ratings
}

/// `SELECT name, <col> FROM <table> WHERE name IN (…)` for one page of names (chunked to stay
/// under SQLite's variable limit); avoids reading the whole plays / rating tables per page.
fn load_name_i64(c: &rusqlite::Connection, table: &str, col: &str, names: &[String]) -> HashMap<String, i64> {
    let mut out: HashMap<String, i64> = HashMap::new();
    for chunk in names.chunks(400) {
        let ph = vec!["?"; chunk.len()].join(",");
        let sql = format!("SELECT name, {} FROM {} WHERE name IN ({})", col, table, ph);
        let Ok(mut st) = c.prepare(&sql) else { continue };
        let params: Vec<&dyn rusqlite::ToSql> = chunk.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
        if let Ok(it) = st.query_map(params.as_slice(), |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))) {
            for (n, v) in it.flatten() {
                out.insert(n, v);
            }
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ratings(pairs: &[(&str, i64)]) -> HashMap<String, i64> {
        pairs.iter().map(|(n, s)| (n.to_string(), *s)).collect()
    }

    /// Share of draws that picked the first entry of `pairs`, with a fixed seed.
    fn share_first(pairs: &[(&str, i64)], draws: usize) -> f64 {
        let r = ratings(pairs);
        let names: Vec<String> = pairs.iter().map(|(n, _)| n.to_string()).collect();
        let mut rng = SplitMix64::from_seed(0x5EED_1234_ABCD_9876);
        let mut hits = 0usize;
        for _ in 0..draws {
            if weighted_pick_stream_with(names.clone().into_iter(), &r, &mut rng).as_deref() == Some(pairs[0].0) {
                hits += 1;
            }
        }
        hits as f64 / draws as f64
    }

    #[test]
    fn weighted_pick_prefers_higher_rating() {
        // score 4 -> weight 2^2 = 4 vs score 0 -> weight 1: P(hi) = 4/5 = 0.8
        let p = share_first(&[("hi", 4), ("lo", 0)], 20_000);
        assert!((p - 0.8).abs() < 0.02, "P(hi) = {}", p);
    }

    #[test]
    fn weighted_pick_penalizes_negative_rating() {
        // score -4 -> weight 0.25 vs score 0 -> weight 1: P(first) = 1/1.25 = 0.8
        let p = share_first(&[("zero", 0), ("bad", -4)], 20_000);
        assert!((p - 0.8).abs() < 0.02, "P(zero) = {}", p);
    }

    #[test]
    fn weighted_pick_three_way_and_edges() {
        let r = ratings(&[("a", 2), ("b", 0), ("c", 0)]); // weights 2 : 1 : 1
        let names = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        let mut rng = SplitMix64::from_seed(42);
        let (mut a, mut b, mut c) = (0usize, 0usize, 0usize);
        let n = 30_000;
        for _ in 0..n {
            match weighted_pick_stream_with(names.clone().into_iter(), &r, &mut rng).as_deref() {
                Some("a") => a += 1,
                Some("b") => b += 1,
                Some("c") => c += 1,
                _ => {}
            }
        }
        assert!((a as f64 / n as f64 - 0.5).abs() < 0.02, "P(a) = {}", a as f64 / n as f64);
        assert!((b as f64 / n as f64 - 0.25).abs() < 0.02, "P(b) = {}", b as f64 / n as f64);
        assert!((c as f64 / n as f64 - 0.25).abs() < 0.02, "P(c) = {}", c as f64 / n as f64);
        let empty: Vec<String> = Vec::new();
        assert!(weighted_pick_stream_with(empty.into_iter(), &r, &mut rng).is_none());
        assert_eq!(
            weighted_pick_stream_with(vec!["x".to_string()].into_iter(), &r, &mut rng).as_deref(),
            Some("x")
        );
    }
}
