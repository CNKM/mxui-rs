//! SQLite storage: connection setup, schema, meta helpers and shared types.
//! Write paths (bulk rebuild, DAT / name imports) live in `import.rs`, the read queries in `query.rs`.
use crate::error::AppResult;

use rusqlite::{params, Connection, OptionalExtension};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub struct Db {
    pub path: PathBuf,
    /// True while a full rebuild is running: connections skip the WAL/fsync overhead.
    bulk: AtomicBool,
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

    pub fn init(&self) -> AppResult<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        match self.init_schema() {
            Ok(()) => Ok(()),
            Err(e) => {
                let low = e.0.to_lowercase();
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

    fn init_schema(&self) -> AppResult<()> {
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
    pub fn backfill_py(&self) -> AppResult<usize> {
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
}

mod import;
mod query;

pub use query::{read_folder_file, list_custom_folders, GamesQuery};
