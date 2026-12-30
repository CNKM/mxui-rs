//! Tiny rolling file log (`<data>\mxui.log`).
//!
//! The GUI build has no console, so a failure only shows up as a toast or a progress message.
//! Everything important (start-up, background build / audit failures, panics) is appended here
//! so a user can send the file in when something goes wrong. Rolls over at 2 MiB (`mxui.log.1`).

use std::fs::OpenOptions;
use std::io::Write;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_BYTES: u64 = 2 * 1024 * 1024;
static WRITE_LOCK: Mutex<()> = Mutex::new(());

pub fn log_path() -> std::path::PathBuf {
    crate::config::config_dir().join("mxui.log")
}

/// Days since 1970-01-01 -> (year, month, day). Howard Hinnant's civil_from_days algorithm.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (y + if m <= 2 { 1 } else { 0 }, m, d)
}

/// UTC timestamp `YYYY-MM-DD HH:MM:SS`.
pub fn timestamp() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, mo, d) = civil_from_days(days);
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", y, mo, d, rem / 3600, (rem % 3600) / 60, rem % 60)
}

/// Append one line to `<data>\mxui.log`. Never fails the caller: any IO error is ignored.
pub fn log(msg: impl AsRef<str>) {
    let _g = crate::lock::lk(&WRITE_LOCK);
    let p = log_path();
    if let Ok(m) = std::fs::metadata(&p) {
        if m.len() > MAX_BYTES {
            let _ = std::fs::rename(&p, p.with_extension("log.1"));
        }
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&p) {
        let _ = writeln!(f, "[{}] {}", timestamp(), msg.as_ref());
    }
}

/// Largest tail returned to the settings page (the file itself rolls over at 2 MiB).
pub const TAIL_MAX: u64 = 512 * 1024;

/// Read the log for the settings page: returns (content, total size in bytes, truncated).
/// When the file is larger than `max_bytes` only its tail is returned.
pub fn read_tail(max_bytes: u64) -> Result<(String, u64, bool), String> {
    use std::io::{Read, Seek, SeekFrom};
    let _g = crate::lock::lk(&WRITE_LOCK);
    let p = log_path();
    let meta = match std::fs::metadata(&p) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((String::new(), 0, false)),
        Err(e) => return Err(crate::tr!("读取日志信息失败：{}", e)),
    };
    let size = meta.len();
    let truncated = size > max_bytes;
    let start = if truncated { size - max_bytes } else { 0 };
    let mut f = std::fs::File::open(&p).map_err(|e| crate::tr!("打开日志失败：{}", e))?;
    if start > 0 {
        f.seek(SeekFrom::Start(start)).map_err(|e| crate::tr!("读取日志失败：{}", e))?;
    }
    let mut buf = Vec::new();
    f.take(max_bytes).read_to_end(&mut buf).map_err(|e| crate::tr!("读取日志失败：{}", e))?;
    let mut content = String::from_utf8_lossy(&buf).into_owned();
    if truncated {
        // the tail may start in the middle of a line (or a UTF-8 sequence): drop up to the first newline
        if let Some(i) = content.find('\n') {
            if i < 4096 {
                content.drain(..=i);
            }
        }
    }
    Ok((content, size, truncated))
}

/// Delete the log (and the rolled-over `mxui.log.1`). Returns the freed byte count.
pub fn clear() -> Result<u64, String> {
    let _g = crate::lock::lk(&WRITE_LOCK);
    let p = log_path();
    let mut freed = 0;
    for path in [p.clone(), p.with_extension("log.1")] {
        if let Ok(m) = std::fs::metadata(&path) {
            std::fs::remove_file(&path).map_err(|e| crate::tr!("清理日志失败：{}", e))?;
            freed += m.len();
        }
    }
    Ok(freed)
}

/// Record panics in the log (the GUI build has no console to print them to).
pub fn install_panic_hook() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let loc = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_default();
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        log(format!("PANIC {} @ {}", msg, loc));
        prev(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1)); // 2024-01-01
        assert_eq!(civil_from_days(20_454), (2026, 1, 1)); // 2026-01-01
    }

    #[test]
    fn timestamp_shape() {
        let t = timestamp();
        assert_eq!(t.len(), 19, "{}", t);
        assert!(t.as_bytes()[4] == b'-' && t.as_bytes()[10] == b' ');
    }
}
