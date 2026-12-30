//! IPS patch support (decoupled from process launching): list the patches shipped in
//! `<mame_dir>/ips`, apply them to ROMs read from the rompath zips and write the patched
//! set to `<mame_dir>/ipscache/roms/<machine>.zip` (which is put first in `-rompath`).
use crate::error::AppResult;

use serde_json::{json, Value};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, serde::Serialize)]
pub struct IpsInfo {
    pub title: String,
    pub file: String,
    pub crc: String,
}

fn parse_ips_dat(path: &Path) -> Vec<IpsInfo> {
    let mut out = Vec::new();
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return out,
    };
    let mut title = String::new();
    for raw in text.lines() {
        let t = raw.trim();
        if t.is_empty() || t.starts_with(';') || t.starts_with('#') {
            continue;
        }
        if t.starts_with('[') && t.ends_with(']') {
            title = t[1..t.len() - 1].trim().to_string();
            continue;
        }
        let parts: Vec<&str> = t.split_whitespace().collect();
        if parts.len() >= 2 {
            // keep only the file name: a .dat entry must never point outside the ips folder
            let file = parts[0].rsplit(['/', '\\']).next().unwrap_or("").to_string();
            if file.is_empty() || file == "." || file == ".." {
                continue;
            }
            let crc = parts[1].trim_start_matches("0x").to_lowercase();
            out.push(IpsInfo { title: title.clone(), file, crc });
        }
    }
    out
}

/// Machine names reach the filesystem as `ips/<machine>/` and `ipscache/roms/<machine>.zip`:
/// reject anything that could step outside those folders (path separators, drive / wildcard chars).
fn valid_machine_name(machine: &str) -> bool {
    !machine.is_empty()
        && !machine.contains("..")
        && !machine.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
        && !machine.chars().any(|c| c.is_control())
}

pub fn list_ips(mame_dir: &Path, machine: &str) -> Vec<IpsInfo> {
    let mut out = Vec::new();
    if !valid_machine_name(machine) {
        return out;
    }
    let ips = mame_dir.join("ips");
    let dat = ips.join(format!("{}.dat", machine));
    if dat.is_file() {
        out.extend(parse_ips_dat(&dat));
    }
    let dir = ips.join(machine);
    if let Ok(rd) = std::fs::read_dir(&dir) {
        let mut files: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().map(|x| x.eq_ignore_ascii_case("ips")).unwrap_or(false))
            .collect();
        files.sort();
        for f in files {
            let name = f.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            out.push(IpsInfo { title: name.clone(), file: name, crc: String::new() });
        }
    }
    out
}

fn read_ips_file(p: &Path) -> AppResult<Vec<u8>> {
    let mut d = Vec::new();
    File::open(p).map_err(|e| e.to_string())?.read_to_end(&mut d).map_err(|e| e.to_string())?;
    if d.len() < 8 || &d[0..5] != b"PATCH" {
        return Err(crate::tr!("不是有效的 IPS 补丁文件").into());
    }
    Ok(d)
}

/// Find the game's ROM zip in the rompath dirs: own set first, then clone / parent set.
pub fn find_game_zip(rom_dirs: &[PathBuf], names: &[&str]) -> Option<PathBuf> {
    for n in names {
        if n.is_empty() {
            continue;
        }
        if let Some(p) = find_zip_path(rom_dirs, n) {
            return Some(p);
        }
    }
    None
}

/// Store a user-picked `.ips` file under `<mame_dir>/ips/<machine>/`; returns the saved file name.
/// The raw upload is validated (IPS magic) and its name is reduced to a safe `<stem>.ips`.
pub fn save_ips_file(mame_dir: &Path, machine: &str, filename: &str, data: &[u8]) -> AppResult<String> {
    let machine = machine.trim();
    if !valid_machine_name(machine) {
        return Err(crate::tr!("机台名不合法").into());
    }
    let raw = filename.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let stem = raw.rsplit_once('.').map(|(s, _)| s).unwrap_or(raw).trim();
    if stem.is_empty() || stem == "." || stem == ".." {
        return Err(crate::tr!("补丁文件名不合法").into());
    }
    if !raw.to_ascii_lowercase().ends_with(".ips") {
        return Err(crate::tr!("只能选择 .ips 补丁文件").into());
    }
    if data.len() < 8 || &data[0..5] != b"PATCH" {
        return Err(crate::tr!("这不是有效的 IPS 补丁文件（缺少 PATCH 文件头）").into());
    }
    let clean: String = stem
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let file = format!("{}.ips", clean);
    let dir = mame_dir.join("ips").join(machine);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(&file), data).map_err(|e| e.to_string())?;
    Ok(file)
}

/// Remove the patched ROM overlay (`ipscache/roms/<machine>.zip`) so the next launch runs the original set.
pub fn clear_ips_cache(mame_dir: &Path, machine: &str) -> AppResult<bool> {
    let machine = machine.trim();
    if !valid_machine_name(machine) {
        return Err(crate::tr!("机台名不合法").into());
    }
    let p = mame_dir.join("ipscache").join("roms").join(format!("{}.zip", machine));
    if p.is_file() {
        std::fs::remove_file(&p).map_err(|e| e.to_string())?;
        Ok(true)
    } else {
        Ok(false)
    }
}

/// Apply an IPS patch to a rom buffer.
fn apply_ips_bytes(rom: &mut Vec<u8>, ips: &[u8]) -> AppResult<()> {
    let mut i = 5usize;
    while i + 3 <= ips.len() {
        let off = ((ips[i] as usize) << 16) | ((ips[i + 1] as usize) << 8) | (ips[i + 2] as usize);
        i += 3;
        if off == 0x454F46 {
            // EOF
            if i + 3 <= ips.len() {
                let tsize = ((ips[i] as usize) << 16) | ((ips[i + 1] as usize) << 8) | (ips[i + 2] as usize);
                if tsize < rom.len() {
                    rom.truncate(tsize);
                }
            }
            break;
        }
        if i + 2 > ips.len() {
            return Err("truncated ips".into());
        }
        let size = ((ips[i] as usize) << 8) | (ips[i + 1] as usize);
        i += 2;
        if size == 0 {
            if i + 3 > ips.len() {
                return Err("truncated ips rle".into());
            }
            let rle = ((ips[i] as usize) << 8) | (ips[i + 1] as usize);
            let val = ips[i + 2];
            i += 3;
            if off + rle > rom.len() {
                rom.resize(off + rle, 0);
            }
            for k in 0..rle {
                rom[off + k] = val;
            }
        } else {
            if i + size > ips.len() {
                return Err("truncated ips data".into());
            }
            if off + size > rom.len() {
                rom.resize(off + size, 0);
            }
            rom[off..off + size].copy_from_slice(&ips[i..i + size]);
            i += size;
        }
    }
    Ok(())
}

fn find_zip_path(rom_dirs: &[PathBuf], stem: &str) -> Option<PathBuf> {
    for d in rom_dirs {
        let p = d.join(format!("{}.zip", stem));
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn read_rom_from_zips(rom_dirs: &[PathBuf], cands: &[String], lookup: &str) -> Option<Vec<u8>> {
    let l = lookup.to_lowercase();
    for c in cands {
        if let Some(zp) = find_zip_path(rom_dirs, c) {
            if let Ok(f) = File::open(&zp) {
                if let Ok(mut ar) = zip::ZipArchive::new(f) {
                    if let Some(idx) = ar.index_for_name(&l) {
                        if let Ok(mut zf) = ar.by_index(idx) {
                            let mut buf = Vec::new();
                            if zf.read_to_end(&mut buf).is_ok() {
                                return Some(buf);
                            }
                        }
                    }
                    // fallback: case-insensitive scan
                    for i in 0..ar.len() {
                        let nm = ar.name_for_index(i).unwrap_or("").to_lowercase();
                        if nm == l {
                            if let Ok(mut zf) = ar.by_index(i) {
                                let mut buf = Vec::new();
                                if zf.read_to_end(&mut buf).is_ok() {
                                    return Some(buf);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

/// Apply IPS patches for a machine; writes `ipscache/roms/<machine>.zip`.
pub fn apply_ips(
    mame_dir: &Path,
    machine: &str,
    rom_dirs: &[PathBuf],
    detail_roms: &[(String, u32, String, String)], // (name, crc, merge, region)
    cloneof: &str,
    romof: &str,
) -> AppResult<Value> {
    if !valid_machine_name(machine) {
        return Err(crate::tr!("机台名不合法").into());
    }
    let infos = list_ips(mame_dir, machine);
    if infos.is_empty() {
        return Err(crate::tr!("没有找到补丁文件").into());
    }
    let ips_root = mame_dir.join("ips");
    let mut cands: Vec<String> = vec![machine.to_lowercase()];
    if !cloneof.is_empty() {
        cands.push(cloneof.to_lowercase());
    }
    if !romof.is_empty() && !cands.contains(&romof.to_lowercase()) {
        cands.push(romof.to_lowercase());
    }

    // map rom crc -> rom index
    let mut by_crc: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (i, r) in detail_roms.iter().enumerate() {
        by_crc.insert(format!("{:08x}", r.1), i);
    }
    let mut patched: std::collections::HashMap<usize, Vec<u8>> = std::collections::HashMap::new();
    let mut applied = 0usize;

    for info in &infos {
        let p = if ips_root.join(machine).join(&info.file).is_file() {
            ips_root.join(machine).join(&info.file)
        } else {
            ips_root.join(&info.file)
        };
        if !p.is_file() {
            continue;
        }
        let ips_bytes = match read_ips_file(&p) {
            Ok(b) => b,
            Err(_) => continue,
        };
        // pick targets
        let mut targets: Vec<usize> = Vec::new();
        if !info.crc.is_empty() {
            if let Some(&idx) = by_crc.get(&info.crc) {
                targets.push(idx);
            }
        }
        if targets.is_empty() {
            // fallback: match ips file stem against rom names
            let stem = info.file.trim_end_matches(".ips").trim_end_matches(".IPS").to_lowercase();
            for (i, r) in detail_roms.iter().enumerate() {
                let rn = r.0.to_lowercase();
                if rn.contains(&stem) || stem.contains(&rn) {
                    targets.push(i);
                }
            }
        }
        for ti in targets {
            let r = &detail_roms[ti];
            let base = patched.get(&ti).cloned().or_else(|| {
                let lookup = if !r.2.is_empty() { r.2.as_str() } else { r.0.as_str() };
                read_rom_from_zips(rom_dirs, &cands, lookup)
            });
            if let Some(mut data) = base {
                if apply_ips_bytes(&mut data, &ips_bytes).is_ok() {
                    patched.insert(ti, data);
                    applied += 1;
                }
            }
        }
    }
    if applied == 0 {
        return Err(crate::tr!("补丁没有应用到任何 ROM：可能缺少 ROM 文件，或补丁与 ROM 的 CRC 不匹配").into());
    }

    // Write ipscache/roms/<machine>.zip with all roms (patched ones replaced)
    let out_dir = mame_dir.join("ipscache").join("roms");
    std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;
    let cfg_dir = mame_dir.join("ipscache").join("cfg");
    let _ = std::fs::create_dir_all(&cfg_dir);
    let out_path = out_dir.join(format!("{}.zip", machine));
    let f = File::create(&out_path).map_err(|e| e.to_string())?;
    let mut zw = zip::ZipWriter::new(f);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut written = 0usize;
    for (i, r) in detail_roms.iter().enumerate() {
        let data = if let Some(d) = patched.get(&i) {
            Some(d.clone())
        } else {
            let lookup = if !r.2.is_empty() { r.2.as_str() } else { r.0.as_str() };
            read_rom_from_zips(rom_dirs, &cands, lookup)
        };
        if let Some(d) = data {
            zw.start_file(r.0.clone(), opts).map_err(|e| e.to_string())?;
            zw.write_all(&d).map_err(|e| e.to_string())?;
            written += 1;
        }
    }
    zw.finish().map_err(|e| e.to_string())?;
    Ok(json!({ "ok": true, "applied": applied, "written": written, "zip": out_path.to_string_lossy() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_ips_file_sanitizes_and_validates() {
        let dir = std::env::temp_dir().join(format!("mxui-ips-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let good = b"PATCH\x00\x00\x00\x00\x02\xAA\xBB\x45\x4F\x46";
        // path components and odd characters in the picked file name are dropped
        let file = save_ips_file(&dir, "demo", "..\\bad/My Patch.ips", good).expect("saved");
        assert_eq!(file, "My Patch.ips");
        assert!(dir.join("ips").join("demo").join(&file).is_file());
        assert!(save_ips_file(&dir, "demo", "x.txt", good).is_err());
        assert!(save_ips_file(&dir, "demo", "x.ips", b"nope").is_err());
        assert!(save_ips_file(&dir, "../x", "x.ips", good).is_err());
        // clear_ips_cache removes the patched ROM overlay
        let out = dir.join("ipscache").join("roms");
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("demo.zip"), b"zip").unwrap();
        assert!(clear_ips_cache(&dir, "demo").unwrap());
        assert!(!out.join("demo.zip").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ips_bytes_patch_rle_and_eof() {
        let mut rom = vec![0u8; 16];
        // PATCH + (offset 2, size 3, data 1 2 3) + (offset 8, size 0 (RLE), len 2, val 0xAA) + EOF(0x454F46)
        let ips = [
            b'P', b'A', b'T', b'C', b'H', 0, 0, 2, 0, 3, 1, 2, 3, 0, 0, 8, 0, 0, 0, 2, 0xAA, 0x45, 0x4F, 0x46,
        ];
        apply_ips_bytes(&mut rom, &ips).expect("patch ok");
        assert_eq!(&rom[2..5], &[1, 2, 3]);
        assert_eq!(&rom[8..10], &[0xAA, 0xAA]);
    }
}
