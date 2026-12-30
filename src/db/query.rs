//! Read queries: paged list, machine details, random pick, ratings, favorites, state snapshot.
use crate::error::AppResult;

use super::{now_secs, Db};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

impl Db {
    pub fn machine_info(&self, name: &str) -> AppResult<Value> {
        let mut out = serde_json::Map::new();
        let c = self.conn().map_err(|e| e.to_string())?;
        let mut st = c.prepare("SELECT kind, body FROM dats WHERE romset=?1").map_err(|e| e.to_string())?;
        let rows = st
            .query_map(params![name], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;
        for r in rows {
            let (k, v) = r.map_err(|e| e.to_string())?;
            out.insert(k, Value::String(v));
        }
        Ok(Value::Object(out))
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

    pub fn set_favorite(&self, name: &str, add: bool) -> AppResult<()> {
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

    pub fn query_games(&self, q: &GamesQuery) -> AppResult<(i64, Vec<Value>)> {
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

    pub fn machine_detail(&self, name: &str) -> AppResult<Option<Value>> {
        let c = self.conn().map_err(|e| e.to_string())?;
        let mut row = c
            .query_row(
                "SELECT name,description,localized,year,manufacturer,sourcefile,cloneof,romof,sampleof,mtype,isbios,isdevice,ismechanical,runnable,drv_status,drv_emu,savestate,players,coins,channels,disp_type,disp_rotate,disp_w,disp_h,refresh,roms_total,roms_good,roms_bad,chds_total,chds_good,samples_ok,has_chd,has_sample,has_sw,has_slot,has_dip,audited,available,detail,ctrl,cpus FROM machines WHERE name=?1",
                params![name],
                |r| {
                    let detail: String = r.get(38)?;
                    let mut v: Value = serde_json::from_str(&detail).unwrap_or_else(|_| json!({}));
                    if !v.is_object() {
                        v = json!({});
                    }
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

    /// Weighted random pick for the plain hero mode (no search / filters). `excluded` holds the
    /// globally excluded rail-node ids (config.json `excluded`): their predicates are negated and
    /// ANDed into both the primary and the fallback query, so an excluded category is never picked.
    pub fn random_machine(&self, folder: &str, excluded: &[String]) -> AppResult<Option<String>> {
        let c = self.conn().map_err(|e| e.to_string())?;
        let mut ex_sql = String::new();
        let mut ex_args: Vec<String> = Vec::new();
        for id in excluded {
            if let Some(pred) = folder_pred(id.as_str(), &mut ex_args) {
                ex_sql.push_str(&format!(" AND COALESCE(({}), 0) = 0", pred));
            }
        }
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
        let params_ref: Vec<&dyn rusqlite::ToSql> = ex_args.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
        let count = |base: &str| -> Result<i64, String> {
            c.query_row(&format!("SELECT COUNT(*) {} {}", base, ex_sql), params_ref.as_slice(), |r| r.get(0))
                .map_err(|e| e.to_string())
        };
        let mut base = primary;
        let mut n = count(base)?;
        if n <= 0 {
            match fallback {
                Some(fb) => {
                    base = fb;
                    n = count(base)?;
                }
                None => return Ok(None),
            }
        }
        if n <= 0 {
            return Ok(None);
        }
        // Weighted random pick by 好玩度 (-10..10, default 0, may be negative): weight = 2^(score/2),
        // so 0 has weight 1, every +2 points doubles the chance and every -2 halves it.
        let ratings = load_ratings(&c);
        let mut st = c.prepare(&format!("SELECT name {} {}", base, ex_sql)).map_err(|e| e.to_string())?;
        let it = st.query_map(params_ref.as_slice(), |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
        let mut names = Vec::new();
        for row in it {
            names.push(row.map_err(|e| e.to_string())?);
        }
        Ok(weighted_pick_stream(names.into_iter(), &ratings))
    }

    /// Weighted random pick among the machines matching the list query (folder + search text +
    /// filters + exclusions) — the hero card and the toolbar 随机 button follow what's on screen.
    pub fn random_machine_in(&self, q: &GamesQuery) -> AppResult<Option<String>> {
        let c = self.conn().map_err(|e| e.to_string())?;
        let (where_sql, args) = build_where(q);
        let where_clause = if where_sql.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", where_sql.join(" AND "))
        };
        let ratings = load_ratings(&c);
        let mut st = c.prepare(&format!("SELECT name FROM machines{}", where_clause)).map_err(|e| e.to_string())?;
        let params_ref: Vec<&dyn rusqlite::ToSql> = args.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
        let it = st.query_map(params_ref.as_slice(), |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
        let mut names = Vec::new();
        for row in it {
            names.push(row.map_err(|e| e.to_string())?);
        }
        Ok(weighted_pick_stream(names.into_iter(), &ratings))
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
    pub fn adjust_rating(&self, name: &str, delta: i64) -> AppResult<i64> {
        let c = self.conn().map_err(|e| e.to_string())?;
        let cur: i64 = c
            .query_row("SELECT score FROM rating WHERE name=?1", params![name], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?
            .unwrap_or(0);
        let ns = cur.saturating_add(delta).clamp(-10, 10);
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
    pub fn state_snapshot(&self) -> AppResult<StateSnapshot> {
        let mut s = StateSnapshot::default();
        let c = self.conn().map_err(|e| e.to_string())?;
        {
            let mut st = c.prepare("SELECT v FROM meta WHERE k=?1").map_err(|e| e.to_string())?;
            let mut get = |k: &str| -> String {
                st.query_row(params![k], |r| r.get::<_, String>(0)).optional().ok().flatten().unwrap_or_default()
            };
            s.build = get("build");
            s.machines_at = get("machines_at");
            s.audit_at = get("audit_at");
            let summary = get("audit_summary");
            s.audit_summary = serde_json::from_str::<Value>(&summary).ok();
        }
        s.machine_count = c.query_row("SELECT COUNT(*) FROM machines", [], |r| r.get(0)).map_err(|e| e.to_string())?;
        {
            let mut st = c.prepare("SELECT kind, COUNT(*) FROM dats GROUP BY kind").map_err(|e| e.to_string())?;
            let rows = st
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
                .map_err(|e| e.to_string())?;
            for row in rows {
                let (kind, n) = row.map_err(|e| e.to_string())?;
                s.dat_counts.insert(kind, n);
            }
        }
        s.names_count = c.query_row("SELECT COUNT(*) FROM cn", [], |r| r.get(0)).map_err(|e| e.to_string())?;
        s.favorites = c.query_row("SELECT COUNT(*) FROM favorites", [], |r| r.get(0)).map_err(|e| e.to_string())?;
        s.plays = c.query_row("SELECT COALESCE(SUM(count),0) FROM plays", [], |r| r.get(0)).map_err(|e| e.to_string())?;
        s.played = c.query_row("SELECT COUNT(*) FROM plays", [], |r| r.get(0)).map_err(|e| e.to_string())?;
        let (rated, sum) = c
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM(score),0) FROM rating WHERE score <> 0",
                [],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
            )
            .map_err(|e| e.to_string())?;
        s.rated = rated;
        s.rating_sum = sum;
        Ok(s)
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
    /// 游戏名称列表（cn 表）当前条数
    pub names_count: i64,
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
    /// 全局排除的筛选分类 id（config.json `excluded`）：这些分类永远不出现在列表 / 随机里
    pub excluded: Vec<String>,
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
                // a folder file is a hand-written name list: cap runaway / generated files
                if out.len() >= 50_000 {
                    break;
                }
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


/// SQL predicate for one folder / rail-node id (`?` args pushed to `args` in order).
/// Shared by the selected folder and by the global exclusions, so a node can never be listed
/// with one meaning and excluded with another. `None` = selects everything / unknown id.
fn folder_pred(folder: &str, args: &mut Vec<String>) -> Option<String> {
    if let Some(rest) = folder.strip_prefix("manufacturer:") {
        args.push(rest.to_string());
        return Some("manufacturer = ?".into());
    }
    if let Some(rest) = folder.strip_prefix("source:") {
        args.push(format!("{}/%", rest.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")));
        return Some("sourcefile LIKE ? ESCAPE '\\'".into());
    }
    if let Some(rest) = folder.strip_prefix("year:") {
        args.push(rest.to_string());
        return Some("year = ?".into());
    }
    if let Some(rest) = folder.strip_prefix("player:") {
        args.push(rest.to_string());
        return Some("players = ?".into());
    }
    if let Some(rest) = folder.strip_prefix("display:") {
        args.push(rest.to_string());
        return Some("disp_type = ?".into());
    }
    if let Some(rest) = folder.strip_prefix("rotate:") {
        args.push(rest.to_string());
        return Some("disp_rotate = ?".into());
    }
    if let Some(rest) = folder.strip_prefix("res:") {
        let (w, h) = rest.split_once('x')?;
        args.push(w.to_string());
        args.push(h.to_string());
        return Some("(disp_w = ? AND disp_h = ?)".into());
    }
    if let Some(rest) = folder.strip_prefix("refresh:") {
        args.push(rest.to_string());
        return Some("CAST(refresh + 0.5 AS INTEGER) = ?".into());
    }
    if let Some(rest) = folder.strip_prefix("channel:") {
        args.push(rest.to_string());
        return Some("channels = ?".into());
    }
    if let Some(rest) = folder.strip_prefix("ctrl:") {
        args.push(format!("%,{},%", rest));
        return Some("ctrl LIKE ?".into());
    }
    if let Some(rest) = folder.strip_prefix("cpu:") {
        args.push(format!("%;{};%", rest));
        return Some("cpus LIKE ?".into());
    }
    if let Some(rest) = folder.strip_prefix("type:") {
        args.push(rest.to_string());
        return Some("mtype = ?".into());
    }
    if let Some(rest) = folder.strip_prefix("dump:") {
        args.push(rest.to_string());
        return Some("drv_status = ?".into());
    }
    if let Some(rest) = folder.strip_prefix("clone:") {
        return Some(if rest == "original" { "cloneof = ''".into() } else { "cloneof <> ''".into() });
    }
    if let Some(g) = crate::folders::group_def(folder) {
        // a group row picked on the rail: the predicate defined next to the group itself
        return g.pred.map(|p| p.to_string());
    }
    Some(match folder {
        "all" | "" => return None,
        "favorite" => "name IN (SELECT name FROM favorites)".into(),
        "available" => "available = 1".into(),
        "unavailable" => "available = 0".into(),
        "bios" => "isbios = 1".into(),
        "chd" => "has_chd = 1".into(),
        "software" => "has_sw = 1".into(),
        "savestate" => "savestate >= 1".into(),
        "mechanical" => "ismechanical = 1".into(),
        "sample" => "has_sample = 1".into(),
        "device" => "isdevice = 1".into(),
        "original" => "cloneof = ''".into(),
        "clone" => "cloneof <> ''".into(),
        _ => return None,
    })
}

/// WHERE clauses + bound string args for a list query (shared by the game list and 随机).
fn build_where(q: &GamesQuery) -> (Vec<String>, Vec<String>) {
    let mut where_sql: Vec<String> = Vec::new();
    let mut args: Vec<String> = Vec::new();

    // folder
    if let Some(pred) = folder_pred(q.folder.as_str(), &mut args) {
        where_sql.push(pred);
    }
    // global exclusions (saved in config.json): every excluded node's predicate is negated and
    // ANDed in, so excluded categories never appear in the list, the random pick or the hero —
    // whichever folder is selected. COALESCE keeps rows whose predicate is NULL (not matched).
    for id in &q.excluded {
        let before = args.len();
        match folder_pred(id.as_str(), &mut args) {
            Some(pred) => where_sql.push(format!("COALESCE(({}), 0) = 0", pred)),
            None => args.truncate(before),
        }
    }
    if let Some(names) = &q.names {
        if names.is_empty() {
            where_sql.push("0".into());
        } else {
            // one JSON parameter instead of one placeholder per name: no SQLite variable limit
            where_sql.push("name IN (SELECT value FROM json_each(?))".into());
            args.push(serde_json::to_string(names).unwrap_or_else(|_| "[]".into()));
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

    #[test]
    fn names_use_one_json_parameter_instead_of_one_per_name() {
        let names: Vec<String> = (0..40_000).map(|i| format!("m{}", i)).collect();
        let q = GamesQuery { names: Some(names), ..Default::default() };
        let (sql, args) = build_where(&q);
        assert!(sql.iter().any(|s| s.contains("json_each(?)")));
        assert_eq!(args.len(), 1, "a single JSON parameter for the whole name list");
        assert!(args[0].starts_with('['));
    }

    #[test]
    fn exclusions_negate_the_node_predicate_and_skip_unknown_ids() {
        let q = GamesQuery {
            excluded: vec!["type:1".into(), "manufacturer:Sega".into(), "nope".into(), "group:type".into()],
            ..Default::default()
        };
        let (sql, args) = build_where(&q);
        let joined = sql.join(" AND ");
        assert!(joined.contains("COALESCE((mtype = ?), 0) = 0"), "{}", joined);
        assert!(joined.contains("COALESCE((manufacturer = ?), 0) = 0"), "{}", joined);
        assert!(!joined.contains("nope"));
        assert_eq!(args, vec!["1".to_string(), "Sega".to_string()]);
    }

    #[test]
    fn adjust_rating_saturates_and_clamps_instead_of_overflowing() {
        let p = std::env::temp_dir().join(format!("mxui-rs-rate-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let db = Db::new(p.clone());
        db.init().unwrap();
        assert_eq!(db.adjust_rating("a", i64::MAX).unwrap(), 10);
        assert_eq!(db.adjust_rating("a", i64::MIN).unwrap(), -10);
        assert_eq!(db.adjust_rating("a", 1).unwrap(), -9);
        let _ = std::fs::remove_file(&p);
    }
}

