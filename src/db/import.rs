//! Write paths: full library rebuild (staging table swap) and the DAT / name imports.
use crate::error::AppResult;

use super::{now_secs, Db, INDEXES};
use crate::listxml::{Chip, Control, Disk, Display, Machine, Rom, SwList};
use rusqlite::{params, Connection};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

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
                let mut g = crate::lock::lk(&slots);
                for (i, v) in local {
                    g[i] = Some(v);
                }
            });
        }
    });
    let mut g = crate::lock::lk(&slots);
    g.drain(..).map(|x| x.unwrap_or_default()).collect()
}

impl Db {
    /// Bulk replace, step 1: create an empty staging table `machines_new` with the same schema.
    /// The live `machines` table stays readable until `finish_replace` swaps the staging table in.
    pub fn begin_replace(&self, c: &Connection) -> AppResult<()> {
        let sql: String = c
            .query_row("SELECT sql FROM sqlite_master WHERE type='table' AND name='machines'", [], |r| r.get(0))
            .map_err(|e| crate::tr!("读取机台表结构失败：{}", e))?;
        let staging = sql.replacen("machines", "machines_new", 1);
        c.execute_batch(&format!("DROP TABLE IF EXISTS machines_new; {};", staging)).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Bulk replace, step 2: insert one chunk of machines into `machines_new` (own transaction;
    /// the detail JSON / control summaries are generated for this chunk only).
    pub fn insert_machines_chunk(&self, c: &mut Connection, machines: &[Machine], cn: &HashMap<String, String>) -> AppResult<()> {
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
    pub fn finish_replace(&self, c: &mut Connection, build: &str, sig: &str, _count: usize) -> AppResult<()> {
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

    pub fn import_cn(&self, cn: &HashMap<String, String>) -> AppResult<()> {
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
        // 清除中文名（列表为空）时，拼音首字母也一并清掉，避免残留匹配
        tx.execute("UPDATE machines SET py = '' WHERE localized = ''", []).map_err(|e| e.to_string())?;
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

    pub fn clear_dats(&self, kind: &str) -> AppResult<()> {
        let c = self.conn().map_err(|e| e.to_string())?;
        c.execute("DELETE FROM dats WHERE kind=?1", params![kind]).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn import_dat_map(&self, kind: &str, map: &HashMap<String, String>) -> AppResult<usize> {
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

    pub fn import_sw_history(&self, map: &HashMap<(String, String), String>) -> AppResult<usize> {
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
}
