#![allow(clippy::collapsible_if, clippy::collapsible_else_if, clippy::too_many_arguments, clippy::type_complexity, clippy::manual_div_ceil)]
// SPDX-License-Identifier: Apache-2.0
//! Zero-ISO In-Memory `BundleVfs` RockRidge → SIMD `UDZO .dmg` Packer (`apple-cross-core dmg-pack`).
//!
//! Eliminates the multi-hundred-MiB temporary `.raw.iso` disk write and Python 2048-byte
//! sector generator bottleneck by building the ISO 9660 + SUSP 1.12 + Rock Ridge (RRIP 1.12)
//! filesystem metadata sectors in memory (`BundleVfs`), mapping regular file extents directly
//! to their host files, and streaming 1 MiB windows straight into `rayon` + `zlib-rs` SIMD
//! `UDZO` compression (`ReparsePoint == 0`, WASI zero-`fork` compatible, 8/8 mountless gates).

use crate::udzo::{
    compress_sector_source_to_udzo, is_all_zero, IsoSectorSource, UdzoCompressReport,
    ISO_SECTOR_SIZE,
};
use core_macho::framework_symlinks::{scan_framework_symlinks, SymlinkSpec};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
#[cfg(not(any(unix, windows)))]
use std::io::{Seek, SeekFrom};
use std::path::{Path, PathBuf};
#[cfg(any(unix, windows))]
use std::sync::OnceLock;
use std::time::Instant;

const S_IFDIR: u32 = 0o040000;
const S_IFREG: u32 = 0o100000;
const S_IFLNK: u32 = 0o120000;

const RRIP_EXT_ID: &[u8] = b"RRIP_1991A";
const RRIP_EXT_DESC: &[u8] =
    b"THE ROCK RIDGE INTERCHANGE PROTOCOL PROVIDES POSIX FILE SYSTEM SUPPORT";
const RRIP_EXT_SRC: &[u8] = b"IEEE P1282 / ROCK RIDGE INTERCHANGE PROTOCOL 1.12";

// Deterministic UTC timestamp: 2026-01-01 00:00:00 UTC
const DET_DIR_DATETIME: [u8; 7] = [126, 1, 1, 0, 0, 0, 0];
const DET_PVD_DATETIME: &[u8; 17] = b"2026010100000000\x00";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VirtualSymlinkSpec {
    pub rel_path: String,
    pub target: String,
}

#[derive(Debug, Clone)]
pub struct DmgPackConfig {
    pub app_bundle: PathBuf,
    pub output: PathBuf,
    pub volume_name: String,
    pub compression_level: u32,
    pub include_applications_symlink: bool,
    pub restore_framework_symlinks: bool,
    pub extra_symlinks: Vec<VirtualSymlinkSpec>,
    pub deterministic: bool,
}

fn both16(v: u16) -> [u8; 4] {
    let le = v.to_le_bytes();
    let be = v.to_be_bytes();
    [le[0], le[1], be[0], be[1]]
}

fn both32(v: u32) -> [u8; 8] {
    let le = v.to_le_bytes();
    let be = v.to_be_bytes();
    [le[0], le[1], le[2], le[3], be[0], be[1], be[2], be[3]]
}

fn pad_iso_str(text: &str, len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    for ch in text.chars() {
        if out.len() >= len {
            break;
        }
        let up = ch.to_ascii_uppercase();
        let b = if up.is_ascii_alphanumeric() || matches!(up, '_' | ' ' | '.' | '-') {
            up as u8
        } else {
            b'_'
        };
        out.push(b);
    }
    out.resize(len, b' ');
    out
}

fn is_macho_or_shebang(path: &Path) -> bool {
    let Ok(mut fh) = File::open(path) else {
        return false;
    };
    let mut hdr = [0u8; 4];
    let Ok(n) = fh.read(&mut hdr) else {
        return false;
    };
    if n >= 2 && &hdr[..2] == b"#!" {
        return true;
    }
    if n >= 4 {
        let m = u32::from_be_bytes(hdr);
        if matches!(
            m,
            0xFEED_FACE
                | 0xCEFA_EDFE
                | 0xFEED_FACF
                | 0xCFFA_EDFE
                | 0xCAFE_BABE
                | 0xBEBA_FECA
                | 0xCAFE_BABF
                | 0xBFBA_FECA
        ) {
            return true;
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::symlink_metadata(path) {
            if (meta.permissions().mode() & 0o111) != 0 {
                return true;
            }
        }
    }
    false
}

fn encode_susp_sp() -> Vec<u8> {
    b"SP\x07\x01\xbe\xef\x00".to_vec()
}

fn encode_susp_ce(block_lba: u32, offset: u32, length: u32) -> Vec<u8> {
    let mut v = Vec::with_capacity(28);
    v.extend_from_slice(b"CE\x1c\x01");
    v.extend_from_slice(&both32(block_lba));
    v.extend_from_slice(&both32(offset));
    v.extend_from_slice(&both32(length));
    v
}

fn encode_susp_er() -> Vec<u8> {
    let total_len = (8 + RRIP_EXT_ID.len() + RRIP_EXT_DESC.len() + RRIP_EXT_SRC.len()) as u8;
    let mut v = Vec::with_capacity(total_len as usize);
    v.extend_from_slice(b"ER");
    v.push(total_len);
    v.push(1);
    v.push(RRIP_EXT_ID.len() as u8);
    v.push(RRIP_EXT_DESC.len() as u8);
    v.push(RRIP_EXT_SRC.len() as u8);
    v.push(1);
    v.extend_from_slice(RRIP_EXT_ID);
    v.extend_from_slice(RRIP_EXT_DESC);
    v.extend_from_slice(RRIP_EXT_SRC);
    v
}

fn encode_rrip_px(mode: u32, nlink: u32, inode: u32) -> Vec<u8> {
    let mut v = Vec::with_capacity(44);
    v.extend_from_slice(b"PX\x2c\x01");
    v.extend_from_slice(&both32(mode));
    v.extend_from_slice(&both32(nlink));
    v.extend_from_slice(&both32(0)); // uid
    v.extend_from_slice(&both32(0)); // gid
    v.extend_from_slice(&both32(inode));
    v
}

fn encode_rrip_tf() -> Vec<u8> {
    let mut v = Vec::with_capacity(26);
    v.extend_from_slice(b"TF\x1a\x01\x0e");
    v.extend_from_slice(&DET_DIR_DATETIME);
    v.extend_from_slice(&DET_DIR_DATETIME);
    v.extend_from_slice(&DET_DIR_DATETIME);
    v
}

fn encode_rrip_nm_chunks(name: &str) -> Vec<Vec<u8>> {
    let raw = name.as_bytes();
    if raw.is_empty() {
        return Vec::new();
    }
    let max_chunk = 120usize;
    let mut out = Vec::new();
    let mut idx = 0;
    while idx < raw.len() {
        let end = (idx + max_chunk).min(raw.len());
        let piece = &raw[idx..end];
        let flags = if end >= raw.len() { 0x00u8 } else { 0x01u8 };
        let mut entry = Vec::with_capacity(5 + piece.len());
        entry.extend_from_slice(b"NM");
        entry.push((5 + piece.len()) as u8);
        entry.push(1);
        entry.push(flags);
        entry.extend_from_slice(piece);
        out.push(entry);
        idx = end;
    }
    out
}

fn encode_rrip_sl_chunks(target: &str) -> Result<Vec<Vec<u8>>, String> {
    if target.is_empty() {
        return Err("Symbolic link target must be non-empty".to_string());
    }
    let mut comps: Vec<Vec<u8>> = Vec::new();
    if target.starts_with('/') {
        comps.push(vec![0x08, 0x00]);
    }
    for seg in target.split('/') {
        if seg.is_empty() {
            continue;
        }
        if seg == "." {
            comps.push(vec![0x02, 0x00]);
        } else if seg == ".." {
            comps.push(vec![0x04, 0x00]);
        } else {
            let raw = seg.as_bytes();
            let max_seg = 110usize;
            let mut off = 0;
            while off < raw.len() {
                let end = (off + max_seg).min(raw.len());
                let piece = &raw[off..end];
                let c_flag = if end >= raw.len() { 0x00u8 } else { 0x01u8 };
                let mut c = Vec::with_capacity(2 + piece.len());
                c.push(c_flag);
                c.push(piece.len() as u8);
                c.extend_from_slice(piece);
                comps.push(c);
                off = end;
            }
        }
    }
    if comps.is_empty() {
        comps.push(vec![0x02, 0x00]);
    }

    let mut sl_entries: Vec<Vec<u8>> = Vec::new();
    let mut cur_buf: Vec<u8> = Vec::new();
    for (idx, comp) in comps.iter().enumerate() {
        let is_last = idx + 1 == comps.len();
        if !cur_buf.is_empty() && (5 + cur_buf.len() + comp.len() > 128) {
            let mut e = Vec::with_capacity(5 + cur_buf.len());
            e.extend_from_slice(b"SL");
            e.push((5 + cur_buf.len()) as u8);
            e.push(1);
            e.push(0x01);
            e.extend_from_slice(&cur_buf);
            sl_entries.push(e);
            cur_buf.clear();
        }
        cur_buf.extend_from_slice(comp);
        if is_last {
            let mut e = Vec::with_capacity(5 + cur_buf.len());
            e.extend_from_slice(b"SL");
            e.push((5 + cur_buf.len()) as u8);
            e.push(1);
            e.push(0x00);
            e.extend_from_slice(&cur_buf);
            sl_entries.push(e);
            cur_buf.clear();
        }
    }
    Ok(sl_entries)
}

#[derive(Clone)]
enum NodeKind {
    Dir,
    File { host_path: PathBuf, size: u64 },
    Symlink { target: String },
}

struct VfsNode {
    name: String,
    kind: NodeKind,
    mode: u32,
    inode: u32,
    iso_id: Vec<u8>,
    parent: Option<usize>,
    children: Vec<usize>,
    dir_sector_count: u32,
    extent_lba: u32,
    path_table_index: u16,
    planned_records: Vec<PlannedRecord>,
}

#[derive(Clone)]
struct CeSlice {
    sector_index: usize,
    offset: u32,
    len: u32,
}

#[derive(Clone)]
struct PlannedRecord {
    target_idx: usize,
    iso_fi: Vec<u8>,
    inline_susp: Vec<Vec<u8>>,
    ce_slice: Option<CeSlice>,
    record_length: usize,
}

fn sanitize_iso_ident(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let up = ch.to_ascii_uppercase();
        if up.is_ascii_alphanumeric() || up == '_' {
            out.push(up);
        } else {
            out.push('_');
        }
    }
    out
}

fn assign_iso_identifiers(arena: &mut [VfsNode], parent_idx: usize) {
    let mut child_indices = arena[parent_idx].children.clone();
    child_indices.sort_by(|&a, &b| arena[a].name.cmp(&arena[b].name));

    let mut used: HashSet<Vec<u8>> = HashSet::new();
    for (idx, &cid) in child_indices.iter().enumerate() {
        let name = arena[cid].name.clone();
        let is_dir = matches!(arena[cid].kind, NodeKind::Dir);
        let p = Path::new(&name);
        let raw_stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(&name);
        let clean_stem = sanitize_iso_ident(raw_stem);
        let trimmed_stem = clean_stem.trim_matches('_');
        let stem = if trimmed_stem.is_empty() {
            "ITEM"
        } else {
            trimmed_stem
        };
        let raw_ext = p.extension().and_then(|s| s.to_str()).unwrap_or("");
        let ext_clean: String = sanitize_iso_ident(raw_ext).chars().take(3).collect();

        let iso_bytes = if is_dir {
            let mut cand: String = stem.chars().take(8).collect();
            if used.contains(cand.as_bytes()) {
                let mut pref: String = stem.chars().take(4).collect();
                while pref.len() < 4 {
                    pref.push('_');
                }
                cand = format!("{pref}{:04}", (idx + 1) % 10000);
                cand.truncate(8);
            }
            cand.into_bytes()
        } else {
            let base: String = stem.chars().take(8).collect();
            let mut cand = if ext_clean.is_empty() {
                format!("{base}.;1")
            } else {
                format!("{base}.{ext_clean};1")
            };
            if used.contains(cand.as_bytes()) {
                let mut pref: String = stem.chars().take(4).collect();
                while pref.len() < 4 {
                    pref.push('_');
                }
                let num = (idx + 1) % 10000;
                cand = if ext_clean.is_empty() {
                    format!("{pref}{num:04}.;1")
                } else {
                    format!("{pref}{num:04}.{ext_clean};1")
                };
            }
            cand.into_bytes()
        };

        used.insert(iso_bytes.clone());
        arena[cid].iso_id = iso_bytes;
    }

    child_indices.sort_by(|&a, &b| arena[a].iso_id.cmp(&arena[b].iso_id));
    arena[parent_idx].children = child_indices;
}

fn norm_rel_posix(raw: &str, strip_prefix: &str) -> String {
    let mut s = raw.replace('\\', "/");
    s = s.trim_matches('/').to_string();
    while let Some(rest) = s.strip_prefix("./") {
        s = rest.to_string();
    }
    if !strip_prefix.is_empty() {
        let pfx = format!("{strip_prefix}/");
        if let Some(rest) = s.strip_prefix(&pfx) {
            s = rest.to_string();
        }
    }
    s
}

fn is_rel_suppressed(rel_posix: &str, suppressed_set: &HashSet<String>) -> bool {
    if suppressed_set.is_empty() {
        return false;
    }
    if suppressed_set.contains(rel_posix) {
        return true;
    }
    for (pos, _) in rel_posix.match_indices('/') {
        if suppressed_set.contains(&rel_posix[..pos]) {
            return true;
        }
    }
    false
}

struct FileExtent {
    start_lba: usize,
    sector_count: usize,
    host_path: PathBuf,
    size: u64,
    #[cfg(any(unix, windows))]
    cached_file: OnceLock<File>,
}

impl FileExtent {
    fn read_at(&self, offset: u64, dst: &mut [u8]) -> Result<(), String> {
        if dst.is_empty() {
            return Ok(());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileExt;
            let fh = if let Some(f) = self.cached_file.get() {
                f
            } else {
                let opened = File::open(&self.host_path)
                    .map_err(|e| format!("Failed opening {}: {e}", self.host_path.display()))?;
                let _ = self.cached_file.set(opened);
                self.cached_file.get().expect("OnceLock set")
            };
            fh.read_exact_at(dst, offset)
                .map_err(|e| format!("Failed reading {} at {offset}: {e}", self.host_path.display()))
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::FileExt;
            let fh = if let Some(f) = self.cached_file.get() {
                f
            } else {
                let opened = File::open(&self.host_path)
                    .map_err(|e| format!("Failed opening {}: {e}", self.host_path.display()))?;
                let _ = self.cached_file.set(opened);
                self.cached_file.get().expect("OnceLock set")
            };
            let mut done = 0usize;
            while done < dst.len() {
                let n = fh
                    .seek_read(&mut dst[done..], offset + (done as u64))
                    .map_err(|e| {
                        format!(
                            "Failed seek_read {} at {}: {e}",
                            self.host_path.display(),
                            offset + (done as u64)
                        )
                    })?;
                if n == 0 {
                    return Err(format!(
                        "Unexpected EOF reading {} at {}",
                        self.host_path.display(),
                        offset + (done as u64)
                    ));
                }
                done += n;
            }
            Ok(())
        }
        #[cfg(not(any(unix, windows)))]
        {
            let mut fh = File::open(&self.host_path)
                .map_err(|e| format!("Failed opening {}: {e}", self.host_path.display()))?;
            fh.seek(SeekFrom::Start(offset))
                .map_err(|e| format!("Failed seeking {} to {offset}: {e}", self.host_path.display()))?;
            fh.read_exact(dst)
                .map_err(|e| format!("Failed reading {} at {offset}: {e}", self.host_path.display()))
        }
    }
}

struct RockRidgeVirtualImage {
    meta_sectors: Vec<u8>, // LBAs 16 .. file_base_lba
    file_base_lba: usize,
    file_extents: Vec<FileExtent>,
    total_iso_sectors: usize,
    total_payload_bytes: u64,
}

impl IsoSectorSource for RockRidgeVirtualImage {
    fn total_iso_sectors(&self) -> usize {
        self.total_iso_sectors
    }

    fn is_sector_zero(&self, iso_lba: usize) -> Result<bool, String> {
        if iso_lba < 16 || iso_lba >= self.total_iso_sectors.saturating_sub(16) {
            return Ok(true);
        }
        if iso_lba < self.file_base_lba {
            let off = (iso_lba - 16) * ISO_SECTOR_SIZE;
            return Ok(is_all_zero(&self.meta_sectors[off..off + ISO_SECTOR_SIZE]));
        }
        // Binary search file extent containing `iso_lba`
        let idx = self
            .file_extents
            .partition_point(|ext| ext.start_lba + ext.sector_count <= iso_lba);
        if idx >= self.file_extents.len() {
            return Ok(true);
        }
        let ext = &self.file_extents[idx];
        if iso_lba < ext.start_lba {
            return Ok(true);
        }
        let sec_in_file = iso_lba - ext.start_lba;
        let byte_off = (sec_in_file as u64) * (ISO_SECTOR_SIZE as u64);
        if byte_off >= ext.size {
            return Ok(true);
        }
        let to_read = ((ext.size - byte_off).min(ISO_SECTOR_SIZE as u64)) as usize;
        let mut buf = [0u8; ISO_SECTOR_SIZE];
        ext.read_at(byte_off, &mut buf[..to_read])?;
        Ok(is_all_zero(&buf[..to_read]))
    }

    fn read_iso_range(
        &self,
        start_iso: usize,
        count_iso: usize,
        dst: &mut [u8],
    ) -> Result<(), String> {
        dst.fill(0);
        if count_iso == 0 {
            return Ok(());
        }
        let end_iso = (start_iso + count_iso).min(self.total_iso_sectors);

        // 1. Copy overlapping metadata sectors [16 .. file_base_lba)
        let meta_start = start_iso.max(16);
        let meta_end = end_iso.min(self.file_base_lba);
        if meta_start < meta_end {
            let dst_off = (meta_start - start_iso) * ISO_SECTOR_SIZE;
            let src_off = (meta_start - 16) * ISO_SECTOR_SIZE;
            let copy_len = (meta_end - meta_start) * ISO_SECTOR_SIZE;
            dst[dst_off..dst_off + copy_len]
                .copy_from_slice(&self.meta_sectors[src_off..src_off + copy_len]);
        }

        // 2. Copy overlapping file extents in contiguous multi-sector reads (1 open+read per file!)
        if end_iso > self.file_base_lba {
            let file_win_start = start_iso.max(self.file_base_lba);
            let mut idx = self
                .file_extents
                .partition_point(|ext| ext.start_lba + ext.sector_count <= file_win_start);
            while idx < self.file_extents.len() {
                let ext = &self.file_extents[idx];
                if ext.start_lba >= end_iso {
                    break;
                }
                let ov_start = ext.start_lba.max(file_win_start);
                let ov_end = (ext.start_lba + ext.sector_count).min(end_iso);
                if ov_start < ov_end {
                    let dst_off = (ov_start - start_iso) * ISO_SECTOR_SIZE;
                    let file_byte_off = ((ov_start - ext.start_lba) as u64) * (ISO_SECTOR_SIZE as u64);
                    let max_win_bytes = ((ov_end - ov_start) * ISO_SECTOR_SIZE) as u64;
                    if file_byte_off < ext.size {
                        let read_len = (ext.size - file_byte_off).min(max_win_bytes) as usize;
                        ext.read_at(file_byte_off, &mut dst[dst_off..dst_off + read_len])?;
                    }
                }
                idx += 1;
            }
        }
        Ok(())
    }
}

fn build_rockridge_virtual_image(cfg: &DmgPackConfig) -> Result<RockRidgeVirtualImage, String> {
    if !cfg.app_bundle.is_dir() {
        return Err(format!(
            "Application bundle directory does not exist: {}",
            cfg.app_bundle.display()
        ));
    }
    let bundle_name = cfg
        .app_bundle
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| format!("Invalid bundle directory name: {}", cfg.app_bundle.display()))?
        .to_string();

    let mut fw_links: Vec<SymlinkSpec> = Vec::new();
    let mut suppressed_set: HashSet<String> = HashSet::new();
    if cfg.restore_framework_symlinks {
        let rep = scan_framework_symlinks(&cfg.app_bundle)?;
        for sym in rep.symlinks {
            let rp = norm_rel_posix(&sym.rel_path, &bundle_name);
            if !rp.is_empty() {
                fw_links.push(SymlinkSpec {
                    rel_path: rp,
                    target: sym.target,
                });
            }
        }
        for sup in rep.suppressed_paths {
            let rp = norm_rel_posix(&sup, &bundle_name);
            if !rp.is_empty() {
                suppressed_set.insert(rp);
            }
        }
    }

    let mut arena: Vec<VfsNode> = Vec::new();
    let mut next_inode = 1u32;
    let mut alloc_inode = || {
        let v = next_inode;
        next_inode += 1;
        v
    };

    // Root node at index 0
    arena.push(VfsNode {
        name: String::new(),
        kind: NodeKind::Dir,
        mode: S_IFDIR | 0o755,
        inode: alloc_inode(),
        iso_id: Vec::new(),
        parent: None,
        children: Vec::new(),
        dir_sector_count: 1,
        extent_lba: 0,
        path_table_index: 1,
        planned_records: Vec::new(),
    });

    let mut total_payload_bytes = 0u64;

    fn scan_host_dir(
        host_dir: &Path,
        bundle_root: &Path,
        parent_idx: usize,
        suppressed_set: &HashSet<String>,
        arena: &mut Vec<VfsNode>,
        alloc_inode: &mut dyn FnMut() -> u32,
        total_payload_bytes: &mut u64,
    ) -> Result<usize, String> {
        let name = host_dir
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("App.app")
            .to_string();
        let my_idx = arena.len();
        arena.push(VfsNode {
            name,
            kind: NodeKind::Dir,
            mode: S_IFDIR | 0o755,
            inode: alloc_inode(),
            iso_id: Vec::new(),
            parent: Some(parent_idx),
            children: Vec::new(),
            dir_sector_count: 1,
            extent_lba: 0,
            path_table_index: 1,
            planned_records: Vec::new(),
        });

        let rd = fs::read_dir(host_dir)
            .map_err(|e| format!("Failed reading directory {}: {e}", host_dir.display()))?;
        let mut entries: Vec<_> = rd.filter_map(|e| e.ok()).collect();
        entries.sort_by_key(|e| e.file_name());

        for ent in entries {
            let entry_path = ent.path();
            let Ok(meta) = fs::symlink_metadata(&entry_path) else {
                continue;
            };
            let rel_posix = entry_path
                .strip_prefix(bundle_root)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            if !rel_posix.is_empty() && is_rel_suppressed(&rel_posix, suppressed_set) {
                continue;
            }
            let child_name = ent.file_name().to_string_lossy().into_owned();
            if meta.file_type().is_symlink() {
                let target = fs::read_link(&entry_path)
                    .map_err(|e| format!("Failed reading symlink {}: {e}", entry_path.display()))?
                    .to_string_lossy()
                    .replace('\\', "/");
                let cid = arena.len();
                arena.push(VfsNode {
                    name: child_name,
                    kind: NodeKind::Symlink { target },
                    mode: S_IFLNK | 0o777,
                    inode: alloc_inode(),
                    iso_id: Vec::new(),
                    parent: Some(my_idx),
                    children: Vec::new(),
                    dir_sector_count: 0,
                    extent_lba: 0,
                    path_table_index: 0,
                    planned_records: Vec::new(),
                });
                arena[my_idx].children.push(cid);
            } else if meta.is_dir() {
                let cid = scan_host_dir(
                    &entry_path,
                    bundle_root,
                    my_idx,
                    suppressed_set,
                    arena,
                    alloc_inode,
                    total_payload_bytes,
                )?;
                arena[my_idx].children.push(cid);
            } else if meta.is_file() {
                let sz = meta.len();
                *total_payload_bytes += sz;
                let perm = if is_macho_or_shebang(&entry_path) {
                    0o755
                } else {
                    0o644
                };
                let cid = arena.len();
                arena.push(VfsNode {
                    name: child_name,
                    kind: NodeKind::File {
                        host_path: entry_path,
                        size: sz,
                    },
                    mode: S_IFREG | perm,
                    inode: alloc_inode(),
                    iso_id: Vec::new(),
                    parent: Some(my_idx),
                    children: Vec::new(),
                    dir_sector_count: 0,
                    extent_lba: 0,
                    path_table_index: 0,
                    planned_records: Vec::new(),
                });
                arena[my_idx].children.push(cid);
            }
        }
        Ok(my_idx)
    }

    let app_idx = scan_host_dir(
        &cfg.app_bundle,
        &cfg.app_bundle,
        0,
        &suppressed_set,
        &mut arena,
        &mut alloc_inode,
        &mut total_payload_bytes,
    )?;
    arena[0].children.push(app_idx);

    // Inject virtual symlinks (`<App>.app/...` framework symlinks + extra_symlinks + `/Applications`)
    let mut vlinks: Vec<VirtualSymlinkSpec> = fw_links
        .into_iter()
        .map(|v| VirtualSymlinkSpec {
            rel_path: format!("{bundle_name}/{}", v.rel_path),
            target: v.target,
        })
        .collect();
    vlinks.extend(cfg.extra_symlinks.iter().cloned());
    if cfg.include_applications_symlink
        && !vlinks
            .iter()
            .any(|v| v.rel_path.trim_matches('/') == "Applications")
    {
        vlinks.push(VirtualSymlinkSpec {
            rel_path: "Applications".to_string(),
            target: "/Applications".to_string(),
        });
    }

    for vlink in vlinks {
        let cleaned = vlink.rel_path.replace('\\', "/");
        let parts: Vec<&str> = cleaned
            .trim_matches('/')
            .split('/')
            .filter(|p| !p.is_empty())
            .collect();
        if parts.is_empty() {
            continue;
        }
        let mut cur = 0usize;
        for &inter in &parts[..parts.len() - 1] {
            let found = arena[cur]
                .children
                .iter()
                .copied()
                .find(|&cid| matches!(arena[cid].kind, NodeKind::Dir) && arena[cid].name == inter);
            cur = match found {
                Some(existing) => existing,
                None => {
                    let nid = arena.len();
                    arena.push(VfsNode {
                        name: inter.to_string(),
                        kind: NodeKind::Dir,
                        mode: S_IFDIR | 0o755,
                        inode: alloc_inode(),
                        iso_id: Vec::new(),
                        parent: Some(cur),
                        children: Vec::new(),
                        dir_sector_count: 1,
                        extent_lba: 0,
                        path_table_index: 1,
                        planned_records: Vec::new(),
                    });
                    arena[cur].children.push(nid);
                    nid
                }
            };
        }
        let leaf = parts[parts.len() - 1];
        let kept_children: Vec<usize> = arena[cur]
            .children
            .iter()
            .copied()
            .filter(|&cid| arena[cid].name != leaf)
            .collect();
        arena[cur].children = kept_children;
        let sid = arena.len();
        arena.push(VfsNode {
            name: leaf.to_string(),
            kind: NodeKind::Symlink {
                target: vlink.target,
            },
            mode: S_IFLNK | 0o777,
            inode: alloc_inode(),
            iso_id: Vec::new(),
            parent: Some(cur),
            children: Vec::new(),
            dir_sector_count: 0,
            extent_lba: 0,
            path_table_index: 0,
            planned_records: Vec::new(),
        });
        arena[cur].children.push(sid);
    }

    // Two-pass Rock Ridge layout planning
    let mut ce_sectors: Vec<Vec<u8>> = Vec::new();
    let mut alloc_ce_slice = |payload: Vec<u8>| -> Result<CeSlice, String> {
        if payload.len() > ISO_SECTOR_SIZE {
            return Err(format!(
                "Rock Ridge Continuation Area payload ({} B) exceeds 2048 B sector",
                payload.len()
            ));
        }
        if ce_sectors.is_empty()
            || ce_sectors.last().unwrap().len() + payload.len() > ISO_SECTOR_SIZE
        {
            ce_sectors.push(Vec::with_capacity(ISO_SECTOR_SIZE));
        }
        let sec_idx = ce_sectors.len() - 1;
        let last = ce_sectors.last_mut().unwrap();
        let off = last.len() as u32;
        let len = payload.len() as u32;
        last.extend_from_slice(&payload);
        Ok(CeSlice {
            sector_index: sec_idx,
            offset: off,
            len,
        })
    };

    let nlink_of = |arena: &[VfsNode], idx: usize| -> u32 {
        if matches!(arena[idx].kind, NodeKind::Dir) {
            2 + arena[idx]
                .children
                .iter()
                .filter(|&&c| matches!(arena[c].kind, NodeKind::Dir))
                .count() as u32
        } else {
            1
        }
    };

    let mut dirs_bfs: Vec<usize> = Vec::new();
    let mut files_ordered: Vec<usize> = Vec::new();
    let mut queue = std::collections::VecDeque::new();
    queue.push_back(0usize);

    while let Some(cur) = queue.pop_front() {
        dirs_bfs.push(cur);
        assign_iso_identifiers(&mut arena, cur);

        let mut records: Vec<PlannedRecord> = Vec::new();
        let is_root = cur == 0;
        let mut dot_susp = Vec::new();
        let mut dot_ce_extra = Vec::new();
        if is_root {
            dot_susp.push(encode_susp_sp());
            dot_ce_extra.push(encode_susp_er());
        }
        dot_susp.push(encode_rrip_px(
            arena[cur].mode,
            nlink_of(&arena, cur),
            arena[cur].inode,
        ));
        dot_susp.push(encode_rrip_tf());
        records.push(plan_single_record(
            cur,
            vec![0x00],
            dot_susp,
            if dot_ce_extra.is_empty() {
                None
            } else {
                Some(dot_ce_extra)
            },
            &mut alloc_ce_slice,
        )?);

        let parent_idx = arena[cur].parent.unwrap_or(cur);
        let dotdot_susp = vec![
            encode_rrip_px(
                arena[parent_idx].mode,
                nlink_of(&arena, parent_idx),
                arena[parent_idx].inode,
            ),
            encode_rrip_tf(),
        ];
        records.push(plan_single_record(
            parent_idx,
            vec![0x01],
            dotdot_susp,
            None,
            &mut alloc_ce_slice,
        )?);

        let children = arena[cur].children.clone();
        for cid in children {
            let mut c_susp = vec![
                encode_rrip_px(arena[cid].mode, nlink_of(&arena, cid), arena[cid].inode),
                encode_rrip_tf(),
            ];
            c_susp.extend(encode_rrip_nm_chunks(&arena[cid].name));
            if let NodeKind::Symlink { ref target } = arena[cid].kind {
                c_susp.extend(encode_rrip_sl_chunks(target)?);
            }
            let iso_fi = arena[cid].iso_id.clone();
            records.push(plan_single_record(
                cid,
                iso_fi,
                c_susp,
                None,
                &mut alloc_ce_slice,
            )?);

            match arena[cid].kind {
                NodeKind::Dir => queue.push_back(cid),
                NodeKind::File { .. } => files_ordered.push(cid),
                NodeKind::Symlink { .. } => {}
            }
        }

        let mut sectors_used = 1u32;
        let mut off_in_sec = 0usize;
        for rec in &records {
            if off_in_sec + rec.record_length > ISO_SECTOR_SIZE {
                sectors_used += 1;
                off_in_sec = 0;
            }
            off_in_sec += rec.record_length;
        }
        arena[cur].planned_records = records;
        arena[cur].dir_sector_count = sectors_used;
    }

    // Assign path table indices & compute path table size
    for (pt_i, &d_idx) in dirs_bfs.iter().enumerate() {
        arena[d_idx].path_table_index = (pt_i + 1) as u16;
    }
    let dummy_pt_len: usize = dirs_bfs
        .iter()
        .map(|&d_idx| {
            let id_len = if d_idx == 0 { 1 } else { arena[d_idx].iso_id.len() };
            8 + id_len + (id_len % 2)
        })
        .sum();
    let pt_sectors = dummy_pt_len.div_ceil(ISO_SECTOR_SIZE).max(1) as u32;

    let mut cur_lba = 18u32;
    let l_path_lba = cur_lba;
    cur_lba += pt_sectors;
    let m_path_lba = cur_lba;
    cur_lba += pt_sectors;

    for &d_idx in &dirs_bfs {
        arena[d_idx].extent_lba = cur_lba;
        cur_lba += arena[d_idx].dir_sector_count;
    }

    let ce_base_lba = cur_lba;
    cur_lba += ce_sectors.len() as u32;
    let file_base_lba = cur_lba as usize;

    let mut file_extents: Vec<FileExtent> = Vec::with_capacity(files_ordered.len());
    for &f_idx in &files_ordered {
        let file_info = match arena[f_idx].kind {
            NodeKind::File { ref host_path, size } => Some((host_path.clone(), size)),
            _ => None,
        };
        if let Some((hp, size)) = file_info {
            if size > 0 {
                let secs = size.div_ceil(ISO_SECTOR_SIZE as u64) as u32;
                arena[f_idx].extent_lba = cur_lba;
                file_extents.push(FileExtent {
                    start_lba: cur_lba as usize,
                    sector_count: secs as usize,
                    host_path: hp,
                    size,
                    #[cfg(any(unix, windows))]
                    cached_file: OnceLock::new(),
                });
                cur_lba += secs;
            } else {
                arena[f_idx].extent_lba = 0;
            }
        }
    }

    let total_iso_sectors = (cur_lba as usize) + 16;

    // Build real L & M path tables
    let mut pt_l = Vec::with_capacity(dummy_pt_len);
    let mut pt_m = Vec::with_capacity(dummy_pt_len);
    for &d_idx in &dirs_bfs {
        let ident: &[u8] = if d_idx == 0 {
            &[0x00]
        } else {
            &arena[d_idx].iso_id
        };
        let parent_pt = arena[d_idx]
            .parent
            .map(|p| arena[p].path_table_index)
            .unwrap_or(1);
        let ext_lba = arena[d_idx].extent_lba;

        pt_l.push(ident.len() as u8);
        pt_l.push(0);
        pt_l.extend_from_slice(&ext_lba.to_le_bytes());
        pt_l.extend_from_slice(&parent_pt.to_le_bytes());
        pt_l.extend_from_slice(ident);
        if ident.len() % 2 == 1 {
            pt_l.push(0);
        }

        pt_m.push(ident.len() as u8);
        pt_m.push(0);
        pt_m.extend_from_slice(&ext_lba.to_be_bytes());
        pt_m.extend_from_slice(&parent_pt.to_be_bytes());
        pt_m.extend_from_slice(ident);
        if ident.len() % 2 == 1 {
            pt_m.push(0);
        }
    }

    // Materialize metadata sectors [16 .. file_base_lba) into one compact Vec<u8>
    let meta_sector_count = file_base_lba - 16;
    let mut meta_sectors = vec![0u8; meta_sector_count * ISO_SECTOR_SIZE];

    let vol_raw = if cfg.volume_name.trim().is_empty() {
        cfg.app_bundle
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Application")
    } else {
        cfg.volume_name.trim()
    };
    let vol_name_32: String = vol_raw.chars().take(27).collect();
    let vol_name_32 = if vol_name_32.is_empty() {
        "APPLE_CROSS"
    } else {
        vol_name_32.as_str()
    };

    // LBA 16: Primary Volume Descriptor
    {
        let pvd = &mut meta_sectors[0..ISO_SECTOR_SIZE];
        pvd[0] = 0x01;
        pvd[1..6].copy_from_slice(b"CD001");
        pvd[6] = 0x01;
        pvd[8..40].copy_from_slice(&pad_iso_str("APPLE CROSS", 32));
        pvd[40..72].copy_from_slice(&pad_iso_str(vol_name_32, 32));
        pvd[80..88].copy_from_slice(&both32(total_iso_sectors as u32));
        pvd[120..124].copy_from_slice(&both16(1));
        pvd[124..128].copy_from_slice(&both16(1));
        pvd[128..132].copy_from_slice(&both16(ISO_SECTOR_SIZE as u16));
        pvd[132..140].copy_from_slice(&both32(pt_l.len() as u32));
        pvd[140..144].copy_from_slice(&l_path_lba.to_le_bytes());
        pvd[148..152].copy_from_slice(&m_path_lba.to_be_bytes());

        // Root directory 34-byte record at PVD[156..190]
        pvd[156] = 34;
        pvd[157] = 0;
        pvd[158..166].copy_from_slice(&both32(arena[0].extent_lba));
        pvd[166..174].copy_from_slice(&both32(arena[0].dir_sector_count * (ISO_SECTOR_SIZE as u32)));
        pvd[174..181].copy_from_slice(&DET_DIR_DATETIME);
        pvd[181] = 0x02;
        pvd[184..188].copy_from_slice(&both16(1));
        pvd[188] = 0x01;
        pvd[189] = 0x00;

        pvd[190..318].copy_from_slice(&pad_iso_str(vol_name_32, 128));
        pvd[318..446].copy_from_slice(&pad_iso_str("APPLE TOOLCHAIN ALTERNATIVE", 128));
        pvd[446..574].copy_from_slice(&pad_iso_str("APPLE_CROSS_UDIF_WRITER", 128));
        pvd[574..702].copy_from_slice(&pad_iso_str("APPLE_CROSS", 128));
        pvd[702..813].fill(b' ');
        pvd[813..830].copy_from_slice(DET_PVD_DATETIME);
        pvd[830..847].copy_from_slice(DET_PVD_DATETIME);
        pvd[847..863].fill(b'0');
        pvd[863] = 0;
        pvd[864..881].copy_from_slice(DET_PVD_DATETIME);
        pvd[881] = 0x01;
    }

    // LBA 17: Volume Descriptor Set Terminator
    {
        let term = &mut meta_sectors[ISO_SECTOR_SIZE..2 * ISO_SECTOR_SIZE];
        term[0] = 0xFF;
        term[1..6].copy_from_slice(b"CD001");
        term[6] = 0x01;
    }

    // Path tables
    {
        let l_off = ((l_path_lba - 16) as usize) * ISO_SECTOR_SIZE;
        meta_sectors[l_off..l_off + pt_l.len()].copy_from_slice(&pt_l);
        let m_off = ((m_path_lba - 16) as usize) * ISO_SECTOR_SIZE;
        meta_sectors[m_off..m_off + pt_m.len()].copy_from_slice(&pt_m);
    }

    // Directories
    for &d_idx in &dirs_bfs {
        let mut sec_idx = (arena[d_idx].extent_lba - 16) as usize;
        let mut off_in_sec = 0usize;
        let recs = arena[d_idx].planned_records.clone();
        for rec in &recs {
            let rec_bytes = encode_dir_record_bytes(&arena, rec, ce_base_lba);
            if off_in_sec + rec_bytes.len() > ISO_SECTOR_SIZE {
                sec_idx += 1;
                off_in_sec = 0;
            }
            let base = sec_idx * ISO_SECTOR_SIZE + off_in_sec;
            meta_sectors[base..base + rec_bytes.len()].copy_from_slice(&rec_bytes);
            off_in_sec += rec_bytes.len();
        }
    }

    // Continuation Area sectors
    for (c_i, ce_buf) in ce_sectors.iter().enumerate() {
        let base = ((ce_base_lba - 16) as usize + c_i) * ISO_SECTOR_SIZE;
        meta_sectors[base..base + ce_buf.len()].copy_from_slice(ce_buf);
    }

    Ok(RockRidgeVirtualImage {
        meta_sectors,
        file_base_lba,
        file_extents,
        total_iso_sectors,
        total_payload_bytes,
    })
}

fn plan_single_record(
    target_idx: usize,
    iso_fi: Vec<u8>,
    susp_entries: Vec<Vec<u8>>,
    force_ce_entries: Option<Vec<Vec<u8>>>,
    alloc_ce_slice: &mut dyn FnMut(Vec<u8>) -> Result<CeSlice, String>,
) -> Result<PlannedRecord, String> {
    let base_len = 33 + iso_fi.len() + ((iso_fi.len() + 1) % 2);
    let max_inline = 254 - base_len;

    let total_if_inline: usize = susp_entries.iter().map(|e| e.len()).sum();
    let (inline_susp, ce_slice, sua_len) =
        if force_ce_entries.is_none() && total_if_inline <= max_inline {
            (susp_entries, None, total_if_inline)
        } else {
            let budget = max_inline - 28;
            let mut inline = Vec::new();
            let mut overflow: Vec<u8> = Vec::new();
            let mut used = 0usize;
            for (idx, entry) in susp_entries.iter().enumerate() {
                if used + entry.len() <= budget && overflow.is_empty() {
                    inline.push(entry.clone());
                    used += entry.len();
                } else {
                    for rem in &susp_entries[idx..] {
                        overflow.extend_from_slice(rem);
                    }
                    break;
                }
            }
            if let Some(extra) = force_ce_entries {
                for e in extra {
                    overflow.extend_from_slice(&e);
                }
            }
            let slice = alloc_ce_slice(overflow)?;
            (inline, Some(slice), used + 28)
        };

    let mut rec_len = base_len + sua_len;
    if rec_len % 2 == 1 {
        rec_len += 1;
    }
    if rec_len > 254 {
        return Err(format!("ISO directory record exceeded 254 bytes: {rec_len}"));
    }

    Ok(PlannedRecord {
        target_idx,
        iso_fi,
        inline_susp,
        ce_slice,
        record_length: rec_len,
    })
}

fn encode_dir_record_bytes(arena: &[VfsNode], rec: &PlannedRecord, ce_base_lba: u32) -> Vec<u8> {
    let node = &arena[rec.target_idx];
    let (ext_lba, data_len, flags) = match node.kind {
        NodeKind::Dir => (
            node.extent_lba,
            node.dir_sector_count * (ISO_SECTOR_SIZE as u32),
            0x02u8,
        ),
        NodeKind::Symlink { .. } => (0u32, 0u32, 0x00u8),
        NodeKind::File { size, .. } => (node.extent_lba, size as u32, 0x00u8),
    };

    let mut out = Vec::with_capacity(rec.record_length);
    out.push(rec.record_length as u8);
    out.push(0);
    out.extend_from_slice(&both32(ext_lba));
    out.extend_from_slice(&both32(data_len));
    out.extend_from_slice(&DET_DIR_DATETIME);
    out.push(flags);
    out.push(0);
    out.push(0);
    out.extend_from_slice(&both16(1));
    out.push(rec.iso_fi.len() as u8);
    out.extend_from_slice(&rec.iso_fi);
    if (rec.iso_fi.len() + 1) % 2 == 1 {
        out.push(0);
    }
    for s in &rec.inline_susp {
        out.extend_from_slice(s);
    }
    if let Some(ref ce) = rec.ce_slice {
        out.extend_from_slice(&encode_susp_ce(
            ce_base_lba + (ce.sector_index as u32),
            ce.offset,
            ce.len,
        ));
    }
    if out.len() % 2 == 1 {
        out.push(0);
    }
    debug_assert_eq!(out.len(), rec.record_length);
    out
}

pub fn run_dmg_pack(cfg: &DmgPackConfig) -> Result<UdzoCompressReport, String> {
    let t0 = Instant::now();
    let vimg = build_rockridge_virtual_image(cfg)?;
    let vol_title = if cfg.volume_name.trim().is_empty() {
        cfg.app_bundle
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Application")
            .to_string()
    } else {
        cfg.volume_name.trim().to_string()
    };
    compress_sector_source_to_udzo(
        &vimg,
        &cfg.app_bundle.to_string_lossy(),
        vimg.total_payload_bytes,
        &cfg.output,
        &vol_title,
        cfg.compression_level,
        cfg.deterministic,
        t0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_macho::constants::safe_process_id;

    #[test]
    fn packs_versioned_framework_app_directly_to_udzo_dmg_with_zero_temp_iso() {
        let tmp = std::env::temp_dir().join(format!("ac_dmg_pack_test_{}", safe_process_id()));
        let _ = fs::remove_dir_all(&tmp);
        let app = tmp.join("DemoApp.app");
        fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        fs::create_dir_all(app.join("Contents/Frameworks/Foo.framework/Versions/A/Resources"))
            .unwrap();
        fs::write(
            app.join("Contents/MacOS/DemoApp"),
            b"\xcf\xfa\xed\xfe\x0c\x00\x00\x01\x00\x00\x00\x00\x02\x00\x00\x00",
        )
        .unwrap();
        fs::write(
            app.join("Contents/Frameworks/Foo.framework/Versions/A/Foo"),
            b"\xcf\xfa\xed\xfe\x0c\x00\x00\x01\x00\x00\x00\x00\x06\x00\x00\x00",
        )
        .unwrap();
        fs::write(
            app.join("Contents/Frameworks/Foo.framework/Versions/A/Resources/Info.plist"),
            b"<plist/>",
        )
        .unwrap();

        let out_dmg = tmp.join("DemoApp.dmg");
        let rep = run_dmg_pack(&DmgPackConfig {
            app_bundle: app,
            output: out_dmg.clone(),
            volume_name: "DemoApp".to_string(),
            compression_level: 6,
            include_applications_symlink: true,
            restore_framework_symlinks: true,
            extra_symlinks: Vec::new(),
            deterministic: true,
        })
        .unwrap();

        assert!(rep.ok);
        assert!(out_dmg.is_file());
        // Confirm zero `.iso` temporary files exist anywhere in `tmp`
        let has_iso = fs::read_dir(&tmp)
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| e.file_name().to_string_lossy().ends_with(".iso"));
        assert!(!has_iso);
        let dmg_bytes = fs::read(&out_dmg).unwrap();
        assert_eq!(&dmg_bytes[dmg_bytes.len() - 512..dmg_bytes.len() - 508], b"koly");

        let _ = fs::remove_dir_all(&tmp);
    }
}
