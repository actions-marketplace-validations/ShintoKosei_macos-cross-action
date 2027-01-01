// SPDX-License-Identifier: Apache-2.0
//! Versioned Apple `.framework` Symlink Manifest & Pure-Rust ZIP Packer
//! (`apple-cross-core framework-symlinks` & `apple-cross-core zip-pack`).
//!
//! Designed for Windows NTFS zero-`ReparsePoint` workflows (e.g. Electron,
//! Chromium/CEF, Qt, Sparkle, and nested macOS frameworks):
//! - Detects flattened/missing symlinks inside `*.framework/Versions/<ver>`
//!   directories and emits a deterministic JSON restoration manifest.
//! - Packs bundles into standard PKZIP / ZIP64 archives in parallel using
//!   `rayon` + `flate2` (`zlib-rs` SIMD) + `crc32fast`, preserving Mach-O
//!   `0o100755` executable bits (`create_system=3`) and injecting POSIX
//!   `0o120777 << 16` framework symlinks directly in memory with zero on-disk
//!   symlinks or NTFS reparse points.

#[cfg(not(target_arch = "wasm32"))]
use crate::constants::build_rayon_pool;
use flate2::write::DeflateEncoder;
use flate2::Compression;
#[cfg(not(target_arch = "wasm32"))]
use rayon::prelude::*;
use serde::Serialize;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use walkdir::WalkDir;

const STANDARD_FRAMEWORK_TOP_ENTRIES: &[&str] = &[
    "Resources",
    "Helpers",
    "Libraries",
    "Headers",
    "PrivateHeaders",
    "Modules",
    "Frameworks",
    "XPCServices",
    "PlugIns",
];

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SymlinkSpec {
    pub rel_path: String,
    pub target: String,
}

#[derive(Debug, Serialize)]
pub struct FrameworkSymlinksReport {
    pub ok: bool,
    pub root: String,
    pub frameworks: Vec<String>,
    pub symlinks: Vec<SymlinkSpec>,
    pub suppressed_paths: Vec<String>,
    pub elapsed_ms: f64,
}

#[derive(Debug, Clone)]
pub struct ZipPackConfig {
    pub input: PathBuf,
    pub output: PathBuf,
    pub prefix: Option<String>,
    pub restore_framework_symlinks: bool,
    pub deterministic: bool,
    pub compression_level: u32,
}

#[derive(Debug, Serialize)]
pub struct ZipPackReport {
    pub ok: bool,
    pub output: String,
    pub entries: usize,
    pub symlinks: usize,
    pub suppressed: usize,
    pub bytes: u64,
    pub elapsed_ms: f64,
}

fn rel_posix(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.to_string_lossy().replace('\\', "/")
}

fn pick_framework_version(versions_dir: &Path) -> Option<String> {
    let rd = fs::read_dir(versions_dir).ok()?;
    let mut dirs: Vec<String> = Vec::new();
    for ent in rd.filter_map(|e| e.ok()) {
        let p = ent.path();
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        if !meta.is_dir() || meta.file_type().is_symlink() {
            continue;
        }
        let name = ent.file_name().to_string_lossy().into_owned();
        if name == "Current" || name.starts_with('.') {
            continue;
        }
        dirs.push(name);
    }
    if dirs.is_empty() {
        return None;
    }
    dirs.sort();
    if dirs.iter().any(|d| d == "A") {
        Some("A".to_string())
    } else {
        dirs.into_iter().last()
    }
}

/// Scan `<root>` for versioned `*.framework` bundles and compute required POSIX
/// symlink entries plus flattened top-level paths to suppress during packaging.
pub fn scan_framework_symlinks(root: &Path) -> Result<FrameworkSymlinksReport, String> {
    let t0 = Instant::now();
    if !root.is_dir() {
        return Err(format!("Root directory does not exist: {}", root.display()));
    }

    let mut fw_dirs: Vec<PathBuf> = Vec::new();
    for ent in WalkDir::new(root).follow_links(false).into_iter() {
        let Ok(e) = ent else { continue };
        if !e.file_type().is_dir() || e.file_type().is_symlink() {
            continue;
        }
        if let Some(name) = e.file_name().to_str() {
            if name.ends_with(".framework") {
                fw_dirs.push(e.into_path());
            }
        }
    }
    fw_dirs.sort_by_key(|p| rel_posix(root, p));

    let mut frameworks: Vec<String> = Vec::new();
    let mut symlinks: Vec<SymlinkSpec> = Vec::new();
    let mut suppressed_set: BTreeSet<String> = BTreeSet::new();

    for fw_dir in fw_dirs {
        let versions_dir = fw_dir.join("Versions");
        if !versions_dir.is_dir() {
            continue;
        }
        let Some(ver) = pick_framework_version(&versions_dir) else {
            continue;
        };
        let Some(fw_dir_name) = fw_dir.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let fw_name = fw_dir_name.trim_end_matches(".framework");
        let fw_rel = rel_posix(root, &fw_dir);
        let ver_dir = versions_dir.join(&ver);

        frameworks.push(fw_rel.clone());

        let cur_rel = if fw_rel.is_empty() {
            "Versions/Current".to_string()
        } else {
            format!("{fw_rel}/Versions/Current")
        };
        symlinks.push(SymlinkSpec {
            rel_path: cur_rel.clone(),
            target: ver.clone(),
        });
        let cur_disk = versions_dir.join("Current");
        if fs::symlink_metadata(&cur_disk).is_ok() {
            suppressed_set.insert(cur_rel);
        }

        // Emit symlinks for <Fw> binary + existing standard top-level framework dirs
        let mut candidates: Vec<&str> = Vec::with_capacity(1 + STANDARD_FRAMEWORK_TOP_ENTRIES.len());
        candidates.push(fw_name);
        candidates.extend_from_slice(STANDARD_FRAMEWORK_TOP_ENTRIES);

        let mut seen_child: HashSet<&str> = HashSet::new();
        for child in candidates {
            if !seen_child.insert(child) {
                continue;
            }
            let target_in_ver = ver_dir.join(child);
            if fs::symlink_metadata(&target_in_ver).is_err() {
                continue;
            }
            let link_rel = if fw_rel.is_empty() {
                child.to_string()
            } else {
                format!("{fw_rel}/{child}")
            };
            symlinks.push(SymlinkSpec {
                rel_path: link_rel.clone(),
                target: format!("Versions/Current/{child}"),
            });
            let shallow_disk = fw_dir.join(child);
            if fs::symlink_metadata(&shallow_disk).is_ok() {
                suppressed_set.insert(link_rel);
            }
        }
    }

    Ok(FrameworkSymlinksReport {
        ok: true,
        root: root.to_string_lossy().into_owned(),
        frameworks,
        symlinks,
        suppressed_paths: suppressed_set.into_iter().collect(),
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
    })
}

fn is_macho_magic_bytes(buf: &[u8]) -> bool {
    if buf.len() < 4 {
        return false;
    }
    let m = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]);
    matches!(
        m,
        0xFEED_FACE
            | 0xCEFA_EDFE
            | 0xFEED_FACF
            | 0xCFFA_EDFE
            | 0xCAFE_BABE
            | 0xBEBA_FECA
            | 0xCAFE_BABF
            | 0xBFBA_FECA
    )
}

fn is_executable_file(path: &Path, rel: &str) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(path) {
            if (meta.permissions().mode() & 0o111) != 0 {
                return true;
            }
        }
    }

    if let Ok(mut fh) = File::open(path) {
        let mut hdr = [0u8; 4];
        if let Ok(n) = fh.read(&mut hdr) {
            if n >= 4 && is_macho_magic_bytes(&hdr[..n]) {
                return true;
            }
            if n >= 2 && &hdr[..2] == b"#!" {
                return true;
            }
        }
    }

    rel.contains("/Contents/MacOS/") || rel.starts_with("Contents/MacOS/")
}

fn is_path_suppressed(rel: &str, suppressed: &HashSet<String>) -> bool {
    if suppressed.contains(rel) {
        return true;
    }
    for prefix in suppressed {
        if rel.len() > prefix.len()
            && rel.starts_with(prefix.as_str())
            && rel.as_bytes()[prefix.len()] == b'/'
        {
            return true;
        }
    }
    false
}

fn system_time_to_dos(ts: SystemTime) -> (u16, u16) {
    let secs = ts
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(315_532_800);
    // Civil date from Unix epoch seconds (Howard Hinnant algorithm)
    let days = (secs / 86400) as i64;
    let rem = (secs % 86400) as u32;
    let hour = (rem / 3600).min(23);
    let min = ((rem % 3600) / 60).min(59);
    let sec = (rem % 60).min(59);

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = (if month <= 2 { y + 1 } else { y }).clamp(1980, 2107) as u32;

    let dos_time = (((hour & 0x1F) << 11) | ((min & 0x3F) << 5) | ((sec / 2) & 0x1F)) as u16;
    let dos_date = ((((year - 1980) & 0x7F) << 9) | ((month & 0x0F) << 5) | (day & 0x1F)) as u16;
    (dos_time, dos_date)
}

enum RawZipJob {
    Dir {
        arc_name: String,
    },
    Symlink {
        arc_name: String,
        target: String,
    },
    File {
        arc_name: String,
        disk_path: PathBuf,
        external_attr: u32,
        dos_time: u16,
        dos_date: u16,
    },
}

struct PreparedZipEntry {
    arc_name: String,
    method: u16,
    crc32: u32,
    uncomp_size: u64,
    data: Vec<u8>,
    external_attr: u32,
    dos_time: u16,
    dos_date: u16,
}

fn join_prefix(prefix: &str, rel: &str) -> String {
    if prefix.is_empty() {
        rel.to_string()
    } else if rel.is_empty() {
        prefix.to_string()
    } else {
        format!("{prefix}/{rel}")
    }
}

/// Pure-Rust ZIP / ZIP64 packer preserving Mach-O `0o100755` executable bits and
/// injecting versioned `.framework` POSIX `0o120777 << 16` symlinks in memory.
pub fn run_zip_pack(cfg: &ZipPackConfig) -> Result<ZipPackReport, String> {
    let t0 = Instant::now();
    if !cfg.input.is_dir() {
        return Err(format!(
            "zip-pack input is not a directory: {}",
            cfg.input.display()
        ));
    }

    let root_prefix = match &cfg.prefix {
        Some(p) => p.trim_matches('/').to_string(),
        None => cfg
            .input
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string(),
    };

    let mut suppressed_set: HashSet<String> = HashSet::new();
    let mut synth_symlinks: HashMap<String, String> = HashMap::new();
    if cfg.restore_framework_symlinks {
        let scan = scan_framework_symlinks(&cfg.input)?;
        for s in scan.suppressed_paths {
            suppressed_set.insert(s);
        }
        for sym in scan.symlinks {
            synth_symlinks.insert(sym.rel_path, sym.target);
        }
    }

    let mut jobs: Vec<RawZipJob> = Vec::new();
    let mut suppressed_count = 0usize;
    let mut symlink_count = 0usize;
    let mut emitted_arc_names: HashSet<String> = HashSet::new();

    if !root_prefix.is_empty() {
        for (slash_idx, _) in root_prefix.match_indices('/') {
            let anc = format!("{}/", &root_prefix[..slash_idx]);
            if emitted_arc_names.insert(anc.clone()) {
                jobs.push(RawZipJob::Dir { arc_name: anc });
            }
        }
        let root_arc = format!("{root_prefix}/");
        if emitted_arc_names.insert(root_arc.clone()) {
            jobs.push(RawZipJob::Dir { arc_name: root_arc });
        }
    }

    let mut walk_entries: Vec<(String, PathBuf, fs::Metadata)> = Vec::new();
    for ent in WalkDir::new(&cfg.input)
        .min_depth(1)
        .follow_links(false)
        .into_iter()
    {
        let Ok(e) = ent else { continue };
        let p = e.into_path();
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        let rel = rel_posix(&cfg.input, &p);
        if rel.is_empty() {
            continue;
        }
        walk_entries.push((rel, p, meta));
    }
    walk_entries.sort_by(|a, b| a.0.cmp(&b.0));

    let det_time: u16 = 0x0000;
    let det_date: u16 = 0x0021; // 1980-01-01 00:00:00

    for (rel, path, meta) in walk_entries {
        if !suppressed_set.is_empty() && is_path_suppressed(&rel, &suppressed_set) {
            suppressed_count += 1;
            continue;
        }
        if synth_symlinks.contains_key(&rel) {
            suppressed_count += 1;
            continue;
        }

        if meta.file_type().is_symlink() {
            let target = fs::read_link(&path)
                .map_err(|e| format!("Failed reading symlink {}: {e}", path.display()))?
                .to_string_lossy()
                .replace('\\', "/");
            let arc_name = join_prefix(&root_prefix, &rel);
            if emitted_arc_names.insert(arc_name.clone()) {
                symlink_count += 1;
                jobs.push(RawZipJob::Symlink { arc_name, target });
            }
        } else if meta.is_dir() {
            let arc_name = format!("{}/", join_prefix(&root_prefix, &rel));
            if emitted_arc_names.insert(arc_name.clone()) {
                jobs.push(RawZipJob::Dir { arc_name });
            }
        } else if meta.is_file() {
            let arc_name = join_prefix(&root_prefix, &rel);
            if emitted_arc_names.insert(arc_name.clone()) {
                let exec = is_executable_file(&path, &rel);
                let mode: u32 = if exec { 0o100755 } else { 0o100644 };
                let (dos_time, dos_date) = if cfg.deterministic {
                    (det_time, det_date)
                } else {
                    meta.modified()
                        .map(system_time_to_dos)
                        .unwrap_or((det_time, det_date))
                };
                jobs.push(RawZipJob::File {
                    arc_name,
                    disk_path: path,
                    external_attr: mode << 16,
                    dos_time,
                    dos_date,
                });
            }
        }
    }

    // Append synthesized framework POSIX symlinks in deterministic order
    let mut synth_sorted: Vec<(String, String)> = synth_symlinks.into_iter().collect();
    synth_sorted.sort_by(|a, b| a.0.cmp(&b.0));
    for (rel, target) in synth_sorted {
        let arc_name = join_prefix(&root_prefix, &rel);
        if emitted_arc_names.insert(arc_name.clone()) {
            symlink_count += 1;
            jobs.push(RawZipJob::Symlink { arc_name, target });
        }
    }

    let comp_level = Compression::new(cfg.compression_level.min(9));
    let use_deflate = cfg.compression_level > 0;

    // Parallel zlib-rs DEFLATE compression & CRC-32 across all cores (8 MiB rayon worker stack; sequential on wasm32)
    let compress_jobs = || -> Result<Vec<PreparedZipEntry>, String> {
        #[cfg(not(target_arch = "wasm32"))]
        let job_iter = jobs.into_par_iter();
        #[cfg(target_arch = "wasm32")]
        let job_iter = jobs.into_iter();
        job_iter
            .map(|job| match job {
                RawZipJob::Dir { arc_name } => Ok(PreparedZipEntry {
                    arc_name,
                    method: 0,
                    crc32: 0,
                    uncomp_size: 0,
                    data: Vec::new(),
                    external_attr: (0o040755u32 << 16) | 0x10,
                    dos_time: det_time,
                    dos_date: det_date,
                }),
                RawZipJob::Symlink { arc_name, target } => {
                    let payload = target.into_bytes();
                    let crc = crc32fast::hash(&payload);
                    let len = payload.len() as u64;
                    Ok(PreparedZipEntry {
                        arc_name,
                        method: 0,
                        crc32: crc,
                        uncomp_size: len,
                        data: payload,
                        external_attr: 0o120777u32 << 16,
                        dos_time: det_time,
                        dos_date: det_date,
                    })
                }
                RawZipJob::File {
                    arc_name,
                    disk_path,
                    external_attr,
                    dos_time,
                    dos_date,
                } => {
                    let raw = fs::read(&disk_path)
                        .map_err(|e| format!("Failed reading {}: {e}", disk_path.display()))?;
                    let crc = crc32fast::hash(&raw);
                    let uncomp_size = raw.len() as u64;
                    let (method, data) = if use_deflate && !raw.is_empty() {
                        let mut enc = DeflateEncoder::new(
                            Vec::with_capacity(raw.len() / 2 + 32),
                            comp_level,
                        );
                        enc.write_all(&raw)
                            .map_err(|e| format!("DEFLATE error on {}: {e}", disk_path.display()))?;
                        let deflated = enc.finish().map_err(|e| {
                            format!("DEFLATE finish error on {}: {e}", disk_path.display())
                        })?;
                        if deflated.len() < raw.len() {
                            (8u16, deflated)
                        } else {
                            (0u16, raw)
                        }
                    } else {
                        (0u16, raw)
                    };
                    Ok(PreparedZipEntry {
                        arc_name,
                        method,
                        crc32: crc,
                        uncomp_size,
                        data,
                        external_attr,
                        dos_time,
                        dos_date,
                    })
                }
            })
            .collect()
    };
    #[cfg(not(target_arch = "wasm32"))]
    let prepared: Vec<PreparedZipEntry> = if let Ok(pool) = build_rayon_pool(None) {
        pool.install(compress_jobs)?
    } else {
        compress_jobs()?
    };
    #[cfg(target_arch = "wasm32")]
    let prepared: Vec<PreparedZipEntry> = compress_jobs()?;

    if let Some(parent) = cfg.output.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating {}: {e}", parent.display()))?;
        }
    }
    let out_file = File::create(&cfg.output)
        .map_err(|e| format!("Failed creating {}: {e}", cfg.output.display()))?;
    let mut writer = BufWriter::with_capacity(1024 * 1024, out_file);

    struct CdRecord {
        name_bytes: Vec<u8>,
        method: u16,
        dos_time: u16,
        dos_date: u16,
        crc32: u32,
        comp_size: u64,
        uncomp_size: u64,
        local_offset: u64,
        external_attr: u32,
    }

    let mut offset = 0u64;
    let mut cd_records: Vec<CdRecord> = Vec::with_capacity(prepared.len());

    for entry in prepared {
        let name_bytes = entry.arc_name.into_bytes();
        let comp_size = entry.data.len() as u64;
        let needs_zip64_sizes =
            comp_size >= u32::MAX as u64 || entry.uncomp_size >= u32::MAX as u64;
        let local_offset = offset;

        let mut extra = Vec::new();
        let (lh_comp, lh_uncomp, ver_needed) = if needs_zip64_sizes {
            extra.extend_from_slice(&0x0001u16.to_le_bytes());
            extra.extend_from_slice(&16u16.to_le_bytes());
            extra.extend_from_slice(&entry.uncomp_size.to_le_bytes());
            extra.extend_from_slice(&comp_size.to_le_bytes());
            (u32::MAX, u32::MAX, 45u16)
        } else {
            (comp_size as u32, entry.uncomp_size as u32, 20u16)
        };

        let mut lh = Vec::with_capacity(30 + name_bytes.len() + extra.len());
        lh.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        lh.extend_from_slice(&ver_needed.to_le_bytes());
        lh.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8
        lh.extend_from_slice(&entry.method.to_le_bytes());
        lh.extend_from_slice(&entry.dos_time.to_le_bytes());
        lh.extend_from_slice(&entry.dos_date.to_le_bytes());
        lh.extend_from_slice(&entry.crc32.to_le_bytes());
        lh.extend_from_slice(&lh_comp.to_le_bytes());
        lh.extend_from_slice(&lh_uncomp.to_le_bytes());
        lh.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        lh.extend_from_slice(&(extra.len() as u16).to_le_bytes());
        lh.extend_from_slice(&name_bytes);
        lh.extend_from_slice(&extra);

        writer
            .write_all(&lh)
            .map_err(|e| format!("ZIP local header write error: {e}"))?;
        writer
            .write_all(&entry.data)
            .map_err(|e| format!("ZIP data write error: {e}"))?;
        offset += (lh.len() as u64) + comp_size;

        cd_records.push(CdRecord {
            name_bytes,
            method: entry.method,
            dos_time: entry.dos_time,
            dos_date: entry.dos_date,
            crc32: entry.crc32,
            comp_size,
            uncomp_size: entry.uncomp_size,
            local_offset,
            external_attr: entry.external_attr,
        });
    }

    let cd_start = offset;
    let mut cd_size = 0u64;
    let total_entries = cd_records.len();

    for rec in &cd_records {
        let z64_uncomp = rec.uncomp_size >= u32::MAX as u64;
        let z64_comp = rec.comp_size >= u32::MAX as u64;
        let z64_off = rec.local_offset >= u32::MAX as u64;
        let mut extra = Vec::new();
        if z64_uncomp || z64_comp || z64_off {
            let mut body = Vec::new();
            if z64_uncomp {
                body.extend_from_slice(&rec.uncomp_size.to_le_bytes());
            }
            if z64_comp {
                body.extend_from_slice(&rec.comp_size.to_le_bytes());
            }
            if z64_off {
                body.extend_from_slice(&rec.local_offset.to_le_bytes());
            }
            extra.extend_from_slice(&0x0001u16.to_le_bytes());
            extra.extend_from_slice(&(body.len() as u16).to_le_bytes());
            extra.extend_from_slice(&body);
        }

        let ver_needed: u16 = if extra.is_empty() { 20 } else { 45 };
        // create_system = 3 (UNIX) in high byte of version_made_by
        let ver_made_by: u16 = (3u16 << 8) | ver_needed;
        let c_comp = if z64_comp { u32::MAX } else { rec.comp_size as u32 };
        let c_uncomp = if z64_uncomp { u32::MAX } else { rec.uncomp_size as u32 };
        let c_off = if z64_off { u32::MAX } else { rec.local_offset as u32 };

        let mut cd = Vec::with_capacity(46 + rec.name_bytes.len() + extra.len());
        cd.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        cd.extend_from_slice(&ver_made_by.to_le_bytes());
        cd.extend_from_slice(&ver_needed.to_le_bytes());
        cd.extend_from_slice(&0x0800u16.to_le_bytes());
        cd.extend_from_slice(&rec.method.to_le_bytes());
        cd.extend_from_slice(&rec.dos_time.to_le_bytes());
        cd.extend_from_slice(&rec.dos_date.to_le_bytes());
        cd.extend_from_slice(&rec.crc32.to_le_bytes());
        cd.extend_from_slice(&c_comp.to_le_bytes());
        cd.extend_from_slice(&c_uncomp.to_le_bytes());
        cd.extend_from_slice(&(rec.name_bytes.len() as u16).to_le_bytes());
        cd.extend_from_slice(&(extra.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes()); // comment len
        cd.extend_from_slice(&0u16.to_le_bytes()); // disk start
        cd.extend_from_slice(&0u16.to_le_bytes()); // internal attr
        cd.extend_from_slice(&rec.external_attr.to_le_bytes());
        cd.extend_from_slice(&c_off.to_le_bytes());
        cd.extend_from_slice(&rec.name_bytes);
        cd.extend_from_slice(&extra);

        writer
            .write_all(&cd)
            .map_err(|e| format!("ZIP central directory write error: {e}"))?;
        cd_size += cd.len() as u64;
    }

    offset += cd_size;

    let needs_zip64_eocd = total_entries >= u16::MAX as usize
        || cd_size >= u32::MAX as u64
        || cd_start >= u32::MAX as u64;

    if needs_zip64_eocd {
        let z64_eocd_offset = offset;
        let mut z64 = Vec::with_capacity(56);
        z64.extend_from_slice(&0x0606_4B50u32.to_le_bytes());
        z64.extend_from_slice(&44u64.to_le_bytes());
        z64.extend_from_slice(&((3u16 << 8) | 45u16).to_le_bytes());
        z64.extend_from_slice(&45u16.to_le_bytes());
        z64.extend_from_slice(&0u32.to_le_bytes());
        z64.extend_from_slice(&0u32.to_le_bytes());
        z64.extend_from_slice(&(total_entries as u64).to_le_bytes());
        z64.extend_from_slice(&(total_entries as u64).to_le_bytes());
        z64.extend_from_slice(&cd_size.to_le_bytes());
        z64.extend_from_slice(&cd_start.to_le_bytes());
        writer
            .write_all(&z64)
            .map_err(|e| format!("ZIP64 EOCD write error: {e}"))?;
        offset += z64.len() as u64;

        let mut loc = Vec::with_capacity(20);
        loc.extend_from_slice(&0x0706_4B50u32.to_le_bytes());
        loc.extend_from_slice(&0u32.to_le_bytes());
        loc.extend_from_slice(&z64_eocd_offset.to_le_bytes());
        loc.extend_from_slice(&1u32.to_le_bytes());
        writer
            .write_all(&loc)
            .map_err(|e| format!("ZIP64 locator write error: {e}"))?;
        offset += loc.len() as u64;
    }

    let eocd_cnt = if total_entries >= u16::MAX as usize {
        u16::MAX
    } else {
        total_entries as u16
    };
    let eocd_cd_sz = if cd_size >= u32::MAX as u64 {
        u32::MAX
    } else {
        cd_size as u32
    };
    let eocd_cd_off = if cd_start >= u32::MAX as u64 {
        u32::MAX
    } else {
        cd_start as u32
    };

    let mut eocd = Vec::with_capacity(22);
    eocd.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes());
    eocd.extend_from_slice(&eocd_cnt.to_le_bytes());
    eocd.extend_from_slice(&eocd_cnt.to_le_bytes());
    eocd.extend_from_slice(&eocd_cd_sz.to_le_bytes());
    eocd.extend_from_slice(&eocd_cd_off.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes());
    writer
        .write_all(&eocd)
        .map_err(|e| format!("ZIP EOCD write error: {e}"))?;
    writer
        .flush()
        .map_err(|e| format!("ZIP flush error: {e}"))?;
    offset += eocd.len() as u64;

    Ok(ZipPackReport {
        ok: true,
        output: cfg.output.to_string_lossy().into_owned(),
        entries: total_entries,
        symlinks: symlink_count,
        suppressed: suppressed_count,
        bytes: offset,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_zip_cd_entries(zip_bytes: &[u8]) -> HashMap<String, (u16, u16, u32, Vec<u8>)> {
        let mut out = HashMap::new();
        let mut pos = 0usize;
        while pos + 4 <= zip_bytes.len() {
            if zip_bytes[pos..pos + 4] == 0x0201_4B50u32.to_le_bytes() {
                let ver_made_by = u16::from_le_bytes([zip_bytes[pos + 4], zip_bytes[pos + 5]]);
                let method = u16::from_le_bytes([zip_bytes[pos + 10], zip_bytes[pos + 11]]);
                let comp_sz = u32::from_le_bytes(zip_bytes[pos + 20..pos + 24].try_into().unwrap()) as usize;
                let nlen = u16::from_le_bytes([zip_bytes[pos + 28], zip_bytes[pos + 29]]) as usize;
                let elen = u16::from_le_bytes([zip_bytes[pos + 30], zip_bytes[pos + 31]]) as usize;
                let clen = u16::from_le_bytes([zip_bytes[pos + 32], zip_bytes[pos + 33]]) as usize;
                let ext_attr = u32::from_le_bytes(zip_bytes[pos + 38..pos + 42].try_into().unwrap());
                let lh_off = u32::from_le_bytes(zip_bytes[pos + 42..pos + 46].try_into().unwrap()) as usize;
                let name = String::from_utf8_lossy(&zip_bytes[pos + 46..pos + 46 + nlen]).into_owned();

                let lh_nlen = u16::from_le_bytes([zip_bytes[lh_off + 26], zip_bytes[lh_off + 27]]) as usize;
                let lh_elen = u16::from_le_bytes([zip_bytes[lh_off + 28], zip_bytes[lh_off + 29]]) as usize;
                let dstart = lh_off + 30 + lh_nlen + lh_elen;
                let payload = zip_bytes[dstart..dstart + comp_sz].to_vec();
                out.insert(name, (ver_made_by >> 8, method, ext_attr, payload));
                pos += 46 + nlen + elen + clen;
            } else {
                pos += 1;
            }
        }
        out
    }

    #[test]
    fn scans_flattened_framework_and_packs_zip_with_symlinks_and_macho_exec_bits() {
        let tmp = std::env::temp_dir().join(format!(
            "apple-cross-fwsym-test-{}-{}",
            crate::constants::safe_process_id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let app = tmp.join("ElectronDemo.app");
        let fw = app.join("Contents/Frameworks/Electron Framework.framework");
        let ver_a = fw.join("Versions/A");
        fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        fs::create_dir_all(ver_a.join("Resources")).unwrap();
        fs::create_dir_all(ver_a.join("Helpers")).unwrap();
        fs::create_dir_all(ver_a.join("Libraries")).unwrap();

        // Main Mach-O binary + Framework Mach-O binary + Resources/Libraries
        let mut fake_macho = vec![0xCF, 0xFA, 0xED, 0xFE];
        fake_macho.extend(vec![0x42u8; 4096]);
        fs::write(app.join("Contents/MacOS/ElectronDemo"), &fake_macho).unwrap();
        fs::write(app.join("Contents/Info.plist"), "<plist><dict/></plist>\n").unwrap();
        fs::write(ver_a.join("Electron Framework"), &fake_macho).unwrap();
        fs::write(ver_a.join("Resources/Info.plist"), "<plist><dict/></plist>\n").unwrap();
        fs::write(ver_a.join("Helpers/chrome_crashpad_handler"), &fake_macho).unwrap();
        fs::write(ver_a.join("Libraries/libffmpeg.dylib"), &fake_macho).unwrap();

        // Simulate Windows NTFS flattened shallow copies (NO symlinks on disk!)
        fs::write(fw.join("Electron Framework"), &fake_macho).unwrap();
        fs::create_dir_all(fw.join("Resources")).unwrap();
        fs::write(fw.join("Resources/Info.plist"), "<plist><dict/></plist>\n").unwrap();
        fs::create_dir_all(fw.join("Versions/Current")).unwrap();
        fs::write(fw.join("Versions/Current/Electron Framework"), &fake_macho).unwrap();

        // 1. framework-symlinks scan
        let scan = scan_framework_symlinks(&app).unwrap();
        assert!(scan.ok);
        assert_eq!(
            scan.frameworks,
            vec!["Contents/Frameworks/Electron Framework.framework"]
        );
        assert!(scan.symlinks.contains(&SymlinkSpec {
            rel_path: "Contents/Frameworks/Electron Framework.framework/Versions/Current".to_string(),
            target: "A".to_string(),
        }));
        assert!(scan.symlinks.contains(&SymlinkSpec {
            rel_path: "Contents/Frameworks/Electron Framework.framework/Electron Framework"
                .to_string(),
            target: "Versions/Current/Electron Framework".to_string(),
        }));
        assert!(scan.symlinks.contains(&SymlinkSpec {
            rel_path: "Contents/Frameworks/Electron Framework.framework/Resources".to_string(),
            target: "Versions/Current/Resources".to_string(),
        }));
        assert!(scan.symlinks.contains(&SymlinkSpec {
            rel_path: "Contents/Frameworks/Electron Framework.framework/Helpers".to_string(),
            target: "Versions/Current/Helpers".to_string(),
        }));
        assert!(scan.symlinks.contains(&SymlinkSpec {
            rel_path: "Contents/Frameworks/Electron Framework.framework/Libraries".to_string(),
            target: "Versions/Current/Libraries".to_string(),
        }));
        // Flattened copies flagged as suppressed_paths
        assert!(scan
            .suppressed_paths
            .contains(&"Contents/Frameworks/Electron Framework.framework/Electron Framework".to_string()));
        assert!(scan
            .suppressed_paths
            .contains(&"Contents/Frameworks/Electron Framework.framework/Resources".to_string()));
        assert!(scan
            .suppressed_paths
            .contains(&"Contents/Frameworks/Electron Framework.framework/Versions/Current".to_string()));

        // 2. zip-pack with --restore-framework-symlinks
        let zip_out = tmp.join("ElectronDemo.zip");
        let rep = run_zip_pack(&ZipPackConfig {
            input: app.clone(),
            output: zip_out.clone(),
            prefix: None,
            restore_framework_symlinks: true,
            deterministic: true,
            compression_level: 6,
        })
        .unwrap();
        assert!(rep.ok);
        assert_eq!(rep.symlinks, 5);
        assert!(rep.suppressed >= 4);
        assert!(rep.bytes > 0);

        // Confirm zero symlinks or NTFS reparse points were created on disk!
        for ent in WalkDir::new(&app).follow_links(false) {
            let e = ent.unwrap();
            let m = fs::symlink_metadata(e.path()).unwrap();
            assert!(!m.file_type().is_symlink());
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                assert_eq!(m.file_attributes() & 0x0400, 0);
            }
        }

        // Inspect generated ZIP central directory & payloads
        let zbytes = fs::read(&zip_out).unwrap();
        let cd = parse_zip_cd_entries(&zbytes);

        // Symlink entry: create_system=3, method=0 (stored), ext_attr=0o120777<<16, payload=target
        let (cs, method, attr, payload) = cd
            .get("ElectronDemo.app/Contents/Frameworks/Electron Framework.framework/Versions/Current")
            .expect("missing Versions/Current symlink");
        assert_eq!(*cs, 3);
        assert_eq!(*method, 0);
        assert_eq!(*attr, 0o120777u32 << 16);
        assert_eq!(payload, b"A");

        let (cs2, method2, attr2, payload2) = cd
            .get("ElectronDemo.app/Contents/Frameworks/Electron Framework.framework/Electron Framework")
            .expect("missing framework binary symlink");
        assert_eq!(*cs2, 3);
        assert_eq!(*method2, 0);
        assert_eq!(*attr2, 0o120777u32 << 16);
        assert_eq!(payload2, b"Versions/Current/Electron Framework");

        // Flattened duplicate file under Resources/ must NOT exist (replaced by symlink)
        assert!(!cd.contains_key(
            "ElectronDemo.app/Contents/Frameworks/Electron Framework.framework/Resources/Info.plist"
        ));
        assert!(!cd.contains_key(
            "ElectronDemo.app/Contents/Frameworks/Electron Framework.framework/Versions/Current/Electron Framework"
        ));

        // Mach-O executables must carry create_system=3 and 0o100755<<16
        let (ecs, _, eattr, _) = cd
            .get("ElectronDemo.app/Contents/MacOS/ElectronDemo")
            .expect("missing main executable");
        assert_eq!(*ecs, 3);
        assert_eq!(*eattr, 0o100755u32 << 16);

        let (fcs, _, fattr, _) = cd
            .get("ElectronDemo.app/Contents/Frameworks/Electron Framework.framework/Versions/A/Electron Framework")
            .expect("missing framework Mach-O");
        assert_eq!(*fcs, 3);
        assert_eq!(*fattr, 0o100755u32 << 16);

        // Info.plist regular file must carry 0o100644<<16
        let (pcs, _, pattr, _) = cd
            .get("ElectronDemo.app/Contents/Info.plist")
            .expect("missing Info.plist");
        assert_eq!(*pcs, 3);
        assert_eq!(*pattr, 0o100644u32 << 16);

        let _ = fs::remove_dir_all(&tmp);
    }
}
