#![allow(
    clippy::collapsible_if,
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::manual_div_ceil
)]
// SPDX-License-Identifier: Apache-2.0
//! GPU Parallel Mach-O `arm64` Relocatable Sub-Linker (`apple-cross-core gpu-prelink` / `GPU ld -r`).
//!
//! Language-agnostic GPU-accelerated `MH_OBJECT` (`CPU_TYPE_ARM64`) pre-linker capable of coalescing
//! hundreds or thousands of `.o` files (and `.a` static archive members) emitted by Clang C/C++20,
//! Objective-C ARC (`-fobjc-arc`), Swift, Rust, or `gpu_cc` into a single deterministic `MH_OBJECT`:
//! - Parallel input `.o` / `.a` header, section, relocation, and symbol table parsing (`rayon`).
//! - Content-addressed `S_CSTRING_LITERALS` deduplication (`__TEXT,__cstring`, `__TEXT,__objc_methname`,
//!   `__TEXT,__objc_classname`, `__TEXT,__objc_methtype`) with mid-string suffix offset preservation.
//! - `__DATA,__objc_imageinfo` 8-byte bitwise-OR flags merge (ObjC ARC + Swift ABI version safe).
//! - `MH_SUBSECTIONS_VIA_SYMBOLS` (`0x2000`) atom-boundary preservation (`ltmp_ac_*` synthetic markers
//!   and losing `N_WEAK_DEF` demotion) so final `ld64.lld -dead_strip` behaves identically to raw `.o` link.
//! - Strong > Weak (`N_WEAK_DEF`) > Common tentative (`__DATA,__common`) > Undefined symbol hash-join
//!   with strict 3-bucket `LC_DYSYMTAB` ordering (`local`, `extdef`, `undef`).
//! - Single-dispatch hardware GPU relocation table remapping (`gpu_macho_reloc_remap` on CUDA PTX64
//!   `sm_75`, Vulkan 1.0 SPIR-V, or lockstep `cpu-simd`).

use crate::gpu_runtime::{GpuBackendPref, GpuEngine};
#[cfg(not(target_arch = "wasm32"))]
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

const MH_MAGIC_64: u32 = 0xFEED_FACF;
const CPU_TYPE_ARM64: u32 = 0x0100_000C;
const CPU_SUBTYPE_ARM64E: u32 = 2;
const MH_OBJECT: u32 = 0x1;
const MH_SUBSECTIONS_VIA_SYMBOLS: u32 = 0x2000;

const LC_SEGMENT_64: u32 = 0x19;
const LC_SYMTAB: u32 = 0x02;
const LC_DYSYMTAB: u32 = 0x0B;
const LC_LINKER_OPTION: u32 = 0x2D;
const LC_BUILD_VERSION: u32 = 0x32;

const S_ZEROFILL: u32 = 0x01;
const S_CSTRING_LITERALS: u32 = 0x02;
const S_GB_ZEROFILL: u32 = 0x0C;
const S_THREAD_LOCAL_ZEROFILL: u32 = 0x12;

const N_STAB: u8 = 0xE0;
const N_PEXT: u8 = 0x10;
const N_TYPE: u8 = 0x0E;
const N_EXT: u8 = 0x01;
const N_UNDF: u8 = 0x00;
const N_SECT: u8 = 0x0E;
const N_ABS: u8 = 0x02;

const N_WEAK_DEF: u16 = 0x0080;
const N_ALT_ENTRY: u16 = 0x0200;

const ARM64_RELOC_UNSIGNED: u32 = 0;
const ARM64_RELOC_ADDEND: u32 = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuPrelinkConfig {
    pub inputs: Vec<PathBuf>,
    pub output: PathBuf,
    #[serde(default)]
    pub gpu_backend: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuPrelinkReport {
    pub ok: bool,
    pub gpu_backend_used: String,
    pub input_files_count: usize,
    pub object_members_merged: usize,
    pub input_total_bytes: usize,
    pub output_bytes: usize,
    pub merged_sections_count: usize,
    pub total_relocations_remapped: usize,
    pub cstring_bytes_before: usize,
    pub cstring_bytes_after: usize,
    pub cstring_bytes_saved: usize,
    pub local_symbols_count: usize,
    pub extdef_symbols_count: usize,
    pub undef_symbols_count: usize,
    pub common_symbols_coalesced: usize,
    pub weak_defs_coalesced: usize,
    pub parse_ms: f64,
    pub dedup_and_layout_ms: f64,
    pub gpu_reloc_ms: f64,
    pub assemble_ms: f64,
    pub total_elapsed_ms: f64,
    pub output_path: String,
}

#[inline]
fn rd_u16(b: &[u8], off: usize) -> Result<u16, String> {
    let s = b
        .get(off..off + 2)
        .ok_or_else(|| format!("Truncated Mach-O u16 at 0x{off:x}"))?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

#[inline]
fn rd_u32(b: &[u8], off: usize) -> Result<u32, String> {
    let s = b
        .get(off..off + 4)
        .ok_or_else(|| format!("Truncated Mach-O u32 at 0x{off:x}"))?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

#[inline]
fn rd_i32(b: &[u8], off: usize) -> Result<i32, String> {
    Ok(rd_u32(b, off)? as i32)
}

#[inline]
fn rd_u64(b: &[u8], off: usize) -> Result<u64, String> {
    let s = b
        .get(off..off + 8)
        .ok_or_else(|| format!("Truncated Mach-O u64 at 0x{off:x}"))?;
    Ok(u64::from_le_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

#[inline]
fn trim_fixed16(raw: &[u8]) -> String {
    let end = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
    String::from_utf8_lossy(&raw[..end]).into_owned()
}

#[inline]
fn pad_fixed16(s: &str) -> [u8; 16] {
    let mut out = [0u8; 16];
    let b = s.as_bytes();
    let n = b.len().min(16);
    out[..n].copy_from_slice(&b[..n]);
    out
}

#[inline]
const fn align_up(v: usize, align: usize) -> usize {
    if align <= 1 {
        v
    } else {
        (v + align - 1) & !(align - 1)
    }
}

#[inline]
fn is_zerofill_flags(flags: u32) -> bool {
    matches!(
        flags & 0xFF,
        S_ZEROFILL | S_GB_ZEROFILL | S_THREAD_LOCAL_ZEROFILL
    )
}

#[inline]
fn is_cstring_literal_section(seg: &str, sect: &str, flags: u32, nreloc: u32) -> bool {
    (flags & 0xFF) == S_CSTRING_LITERALS
        && nreloc == 0
        && seg == "__TEXT"
        && matches!(
            sect,
            "__cstring" | "__objc_methname" | "__objc_classname" | "__objc_methtype"
        )
}

#[inline]
fn is_objc_imageinfo_section(seg: &str, sect: &str, size: usize, nreloc: u32) -> bool {
    seg == "__DATA" && sect == "__objc_imageinfo" && size == 8 && nreloc == 0
}

#[derive(Debug, Clone)]
struct ParsedSection {
    segname: String,
    sectname: String,
    in_addr: u64,
    size: usize,
    in_file_off: usize,
    align_pow2: u32,
    reloff: usize,
    nreloc: usize,
    flags: u32,
    reserved1: u32,
    reserved2: u32,
}

#[derive(Debug, Clone)]
struct ParsedSymbol {
    name: String,
    n_type: u8,
    n_sect: u8, // 1-based in input .o
    n_desc: u16,
    n_value: u64,
}

#[derive(Debug, Clone)]
struct ParsedObject {
    label: String,
    raw: Vec<u8>,
    header_flags: u32,
    build_version: Option<(u32, u32, u32)>, // (platform, minos, sdk)
    linker_options: Vec<Vec<u8>>,           // raw payload after cmd+cmdsize
    sections: Vec<ParsedSection>,           // 0-indexed (1-based ordinal = idx + 1)
    symbols: Vec<ParsedSymbol>,
}

/// Unpack `.o` files and BSD/GNU `!<arch>\n` `.a` static archives into `(label, raw_bytes)` members.
pub fn unpack_objects_and_archives(paths: &[PathBuf]) -> Result<(Vec<(String, Vec<u8>)>, usize), String> {
    let mut out = Vec::with_capacity(paths.len());
    let mut total_in_bytes = 0usize;
    for p in paths {
        let raw = fs::read(p)
            .map_err(|e| format!("Failed reading prelink input {}: {e}", p.display()))?;
        total_in_bytes += raw.len();
        let disp = p.to_string_lossy().into_owned();
        if raw.starts_with(b"!<arch>\n") {
            extract_ar_members(&disp, &raw, &mut out)?;
        } else {
            out.push((disp, raw));
        }
    }
    Ok((out, total_in_bytes))
}

fn extract_ar_members(
    ar_label: &str,
    raw: &[u8],
    out: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), String> {
    let mut pos = 8usize;
    let mut gnu_strtab: Option<&[u8]> = None;
    while pos + 60 <= raw.len() {
        let hdr = &raw[pos..pos + 60];
        if &hdr[58..60] != b"`\n" {
            return Err(format!("Corrupt archive header magic in {ar_label} at 0x{pos:x}"));
        }
        let name_field = std::str::from_utf8(&hdr[0..16])
            .unwrap_or("")
            .trim_end_matches(' ');
        let size_str = std::str::from_utf8(&hdr[48..58])
            .map_err(|_| format!("Invalid archive size field in {ar_label}"))?
            .trim();
        let member_sz: usize = size_str
            .parse()
            .map_err(|_| format!("Non-numeric archive member size `{size_str}` in {ar_label}"))?;
        let data_start = pos + 60;
        let data_end = data_start
            .checked_add(member_sz)
            .filter(|&e| e <= raw.len())
            .ok_or_else(|| format!("Truncated archive member in {ar_label}"))?;

        let (mname, payload) = if let Some(ext_len_s) = name_field.strip_prefix("#1/") {
            let ext_len: usize = ext_len_s
                .parse()
                .map_err(|_| format!("Invalid BSD #1/ length in {ar_label}"))?;
            if ext_len > member_sz {
                return Err(format!("BSD #1/ name exceeds member size in {ar_label}"));
            }
            let raw_nm = &raw[data_start..data_start + ext_len];
            let nm_end = raw_nm.iter().position(|&c| c == 0).unwrap_or(raw_nm.len());
            (
                String::from_utf8_lossy(&raw_nm[..nm_end]).into_owned(),
                &raw[data_start + ext_len..data_end],
            )
        } else if name_field == "//" {
            gnu_strtab = Some(&raw[data_start..data_end]);
            pos = align_up(data_end, 2);
            continue;
        } else if let Some(off_s) = name_field.strip_prefix('/') {
            if off_s.is_empty() {
                // GNU symbol table `/`
                pos = align_up(data_end, 2);
                continue;
            }
            let off: usize = off_s.parse().unwrap_or(0);
            let resolved = if let Some(st) = gnu_strtab {
                if off < st.len() {
                    let sub = &st[off..];
                    let end = sub
                        .iter()
                        .position(|&c| c == b'/' || c == b'\n' || c == 0)
                        .unwrap_or(sub.len());
                    String::from_utf8_lossy(&sub[..end]).into_owned()
                } else {
                    name_field.to_string()
                }
            } else {
                name_field.to_string()
            };
            (resolved, &raw[data_start..data_end])
        } else {
            (
                name_field.trim_end_matches('/').to_string(),
                &raw[data_start..data_end],
            )
        };

        if !mname.starts_with("__.SYMDEF") && payload.len() >= 32 {
            let magic = rd_u32(payload, 0).unwrap_or(0);
            if magic == MH_MAGIC_64 {
                out.push((format!("{ar_label}({mname})"), payload.to_vec()));
            }
        }
        pos = align_up(data_end, 2);
    }
    Ok(())
}

fn parse_single_macho_object(label: String, raw: Vec<u8>) -> Result<ParsedObject, String> {
    if raw.len() < 32 {
        return Err(format!("{label}: file shorter than 32-byte mach_header_64"));
    }
    let magic = rd_u32(&raw, 0)?;
    if magic != MH_MAGIC_64 {
        return Err(format!(
            "{label}: expected 64-bit Mach-O MH_MAGIC_64 (0xFEEDFACF), got 0x{magic:08X}"
        ));
    }
    let cputype = rd_u32(&raw, 4)?;
    let cpusubtype = rd_u32(&raw, 8)? & 0x00FF_FFFF;
    if cputype != CPU_TYPE_ARM64 {
        return Err(format!(
            "{label}: expected CPU_TYPE_ARM64 (0x0100000C), got 0x{cputype:08X}"
        ));
    }
    if cpusubtype == CPU_SUBTYPE_ARM64E {
        return Err(format!(
            "{label}: arm64e PAC authenticated relocations are not supported by arm64 gpu-prelink"
        ));
    }
    let filetype = rd_u32(&raw, 12)?;
    if filetype != MH_OBJECT {
        return Err(format!(
            "{label}: expected MH_OBJECT (1), got filetype={filetype}"
        ));
    }
    let ncmds = rd_u32(&raw, 16)? as usize;
    let sizeofcmds = rd_u32(&raw, 20)? as usize;
    let header_flags = rd_u32(&raw, 24)?;
    if 32 + sizeofcmds > raw.len() {
        return Err(format!("{label}: load commands exceed file size"));
    }

    let mut sections = Vec::new();
    let mut symbols = Vec::new();
    let mut build_version: Option<(u32, u32, u32)> = None;
    let mut linker_options: Vec<Vec<u8>> = Vec::new();

    let mut off = 32usize;
    for _ in 0..ncmds {
        let cmd = rd_u32(&raw, off)?;
        let cmdsize = rd_u32(&raw, off + 4)? as usize;
        if cmdsize < 8 || off + cmdsize > 32 + sizeofcmds {
            return Err(format!("{label}: invalid load command size {cmdsize} at 0x{off:x}"));
        }
        match cmd {
            LC_SEGMENT_64 => {
                if cmdsize < 72 {
                    return Err(format!("{label}: truncated LC_SEGMENT_64"));
                }
                let nsects = rd_u32(&raw, off + 64)? as usize;
                if 72 + nsects * 80 > cmdsize {
                    return Err(format!("{label}: section headers exceed LC_SEGMENT_64"));
                }
                let mut soff = off + 72;
                for _ in 0..nsects {
                    let sectname = trim_fixed16(&raw[soff..soff + 16]);
                    let segname = trim_fixed16(&raw[soff + 16..soff + 32]);
                    let in_addr = rd_u64(&raw, soff + 32)?;
                    let size = rd_u64(&raw, soff + 40)? as usize;
                    let in_file_off = rd_u32(&raw, soff + 48)? as usize;
                    let align_pow2 = rd_u32(&raw, soff + 52)?.min(14);
                    let reloff = rd_u32(&raw, soff + 56)? as usize;
                    let nreloc = rd_u32(&raw, soff + 60)? as usize;
                    let flags = rd_u32(&raw, soff + 64)?;
                    let reserved1 = rd_u32(&raw, soff + 68)?;
                    let reserved2 = rd_u32(&raw, soff + 72)?;
                    if !is_zerofill_flags(flags) && size > 0 && in_file_off + size > raw.len() {
                        return Err(format!(
                            "{label}: section {segname},{sectname} data out of bounds"
                        ));
                    }
                    if nreloc > 0 && reloff + nreloc * 8 > raw.len() {
                        return Err(format!(
                            "{label}: section {segname},{sectname} relocations out of bounds"
                        ));
                    }
                    sections.push(ParsedSection {
                        segname,
                        sectname,
                        in_addr,
                        size,
                        in_file_off,
                        align_pow2,
                        reloff,
                        nreloc,
                        flags,
                        reserved1,
                        reserved2,
                    });
                    soff += 80;
                }
            }
            LC_SYMTAB => {
                if cmdsize < 24 {
                    return Err(format!("{label}: truncated LC_SYMTAB"));
                }
                let symoff = rd_u32(&raw, off + 8)? as usize;
                let nsyms = rd_u32(&raw, off + 12)? as usize;
                let stroff = rd_u32(&raw, off + 16)? as usize;
                let strsize = rd_u32(&raw, off + 20)? as usize;
                if symoff + nsyms * 16 > raw.len() || stroff + strsize > raw.len() {
                    return Err(format!("{label}: symtab/strtab out of bounds"));
                }
                let strtab = &raw[stroff..stroff + strsize];
                symbols.reserve(nsyms);
                for si in 0..nsyms {
                    let eoff = symoff + si * 16;
                    let n_strx = rd_u32(&raw, eoff)? as usize;
                    let n_type = raw[eoff + 4];
                    let n_sect = raw[eoff + 5];
                    let n_desc = rd_u16(&raw, eoff + 6)?;
                    let n_value = rd_u64(&raw, eoff + 8)?;
                    let name = if n_strx == 0 || n_strx >= strtab.len() {
                        String::new()
                    } else {
                        let sub = &strtab[n_strx..];
                        let end = sub.iter().position(|&c| c == 0).unwrap_or(sub.len());
                        String::from_utf8_lossy(&sub[..end]).into_owned()
                    };
                    symbols.push(ParsedSymbol {
                        name,
                        n_type,
                        n_sect,
                        n_desc,
                        n_value,
                    });
                }
            }
            LC_BUILD_VERSION if cmdsize >= 24 => {
                let plat = rd_u32(&raw, off + 8)?;
                let minos = rd_u32(&raw, off + 12)?;
                let sdk = rd_u32(&raw, off + 16)?;
                build_version = Some((plat, minos, sdk));
            }
            LC_LINKER_OPTION if cmdsize > 8 => {
                linker_options.push(raw[off + 8..off + cmdsize].to_vec());
            }
            _ => {}
        }
        off += cmdsize;
    }

    Ok(ParsedObject {
        label,
        raw,
        header_flags,
        build_version,
        linker_options,
        sections,
        symbols,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct SectKey {
    segname: String,
    sectname: String,
    is_zerofill: bool,
}

fn section_sort_rank(k: &SectKey) -> (u8, u8, String, String) {
    let zf_group = u8::from(k.is_zerofill);
    let seg_rank = match (k.segname.as_str(), k.sectname.as_str()) {
        ("__TEXT", "__text") => 0,
        ("__TEXT", _) => 1,
        ("__DATA_CONST", _) => 2,
        ("__DATA", "__objc_imageinfo") => 4,
        ("__DATA", _) => 3,
        ("__LD", _) => 5,
        ("__DWARF", _) => 7,
        _ => 6,
    };
    (zf_group, seg_rank, k.segname.clone(), k.sectname.clone())
}

/// Per-input-section literal deduplication map supporting mid-string / tail offsets.
#[derive(Default)]
struct InputCstringMap {
    /// Sorted `(in_start_off, in_end_excl, merged_start_off)`
    spans: Vec<(usize, usize, usize)>,
}

impl InputCstringMap {
    fn remap_offset(&self, in_off: usize) -> usize {
        if self.spans.is_empty() {
            return 0;
        }
        let idx = self.spans.partition_point(|s| s.1 <= in_off);
        if let Some(&(st, _en, dst)) = self.spans.get(idx) {
            dst + in_off.saturating_sub(st)
        } else {
            let &(st, _en, dst) = self.spans.last().unwrap();
            dst + in_off.saturating_sub(st)
        }
    }
}

enum MergedSectionPayload {
    Concatenated {
        slices: Vec<(usize, usize, usize)>, // (file_idx, in_sec_idx, slice_out_off)
        total_size: usize,
    },
    DeduplicatedCstrings {
        pool: Vec<u8>,
        per_slice_map: HashMap<(usize, usize), InputCstringMap>,
    },
    ObjcImageInfo {
        bytes: [u8; 8],
    },
    ZeroFill {
        total_size: usize,
    },
}

struct MergedSection {
    key: SectKey,
    out_ord: u8, // 1-based Mach-O section ordinal
    align_pow2: u32,
    flags: u32,
    reserved1: u32,
    reserved2: u32,
    out_vmaddr: u64,
    out_file_off: usize,
    out_reloff: usize,
    out_nreloc: usize,
    payload: MergedSectionPayload,
}

impl MergedSection {
    fn byte_size(&self) -> usize {
        match &self.payload {
            MergedSectionPayload::Concatenated { total_size, .. } => *total_size,
            MergedSectionPayload::DeduplicatedCstrings { pool, .. } => pool.len(),
            MergedSectionPayload::ObjcImageInfo { .. } => 8,
            MergedSectionPayload::ZeroFill { total_size, .. } => *total_size,
        }
    }
}

#[derive(Clone)]
struct OutSym {
    name: String,
    n_type: u8,
    n_sect: u8,
    n_desc: u16,
    n_value: u64,
}

/// Core in-memory GPU Mach-O `ld -r` pre-linker (`arm64` `MH_OBJECT`).
pub fn gpu_prelink_macho_objects_in_memory(
    raw_objects: &[(String, Vec<u8>)],
    pref: GpuBackendPref,
) -> Result<(Vec<u8>, GpuPrelinkReport), String> {
    let t_total = Instant::now();
    if raw_objects.is_empty() {
        return Err("gpu-prelink requires at least 1 arm64 MH_OBJECT input".to_string());
    }
    let input_total_bytes: usize = raw_objects.iter().map(|(_, b)| b.len()).sum();

    // -----------------------------------------------------------------------
    // Stage 1: Parallel Mach-O `.o` Parsing
    // -----------------------------------------------------------------------
    let t_parse = Instant::now();
    #[cfg(not(target_arch = "wasm32"))]
    let parsed_res: Result<Vec<ParsedObject>, String> = raw_objects
        .par_iter()
        .map(|(lbl, bytes)| parse_single_macho_object(lbl.clone(), bytes.clone()))
        .collect();
    #[cfg(target_arch = "wasm32")]
    let parsed_res: Result<Vec<ParsedObject>, String> = raw_objects
        .iter()
        .map(|(lbl, bytes)| parse_single_macho_object(lbl.clone(), bytes.clone()))
        .collect();
    let objs = parsed_res?;
    let parse_ms = t_parse.elapsed().as_secs_f64() * 1000.0;

    // -----------------------------------------------------------------------
    // Stage 2: Section Discovery, Prefix-Sum Layout & String Deduplication
    // -----------------------------------------------------------------------
    let t_layout = Instant::now();

    let mut header_flags = 0u32;
    let mut all_subsections = true;
    let mut merged_bv: Option<(u32, u32, u32)> = None;
    let mut seen_linker_opts: HashSet<Vec<u8>> = HashSet::new();
    let mut dedup_linker_opts: Vec<Vec<u8>> = Vec::new();

    // Collect distinct sections in deterministic order
    let mut sec_buckets: HashMap<SectKey, Vec<(usize, usize)>> = HashMap::new();
    for (f_idx, obj) in objs.iter().enumerate() {
        if (obj.header_flags & MH_SUBSECTIONS_VIA_SYMBOLS) == 0 {
            all_subsections = false;
        }
        header_flags |= obj.header_flags & MH_SUBSECTIONS_VIA_SYMBOLS;
        if let Some((plat, minos, sdk)) = obj.build_version {
            merged_bv = Some(match merged_bv {
                None => (plat, minos, sdk),
                Some((p0, m0, s0)) => (p0, m0.max(minos), s0.max(sdk)),
            });
        }
        for lo in &obj.linker_options {
            if seen_linker_opts.insert(lo.clone()) {
                dedup_linker_opts.push(lo.clone());
            }
        }
        for (s_idx, sec) in obj.sections.iter().enumerate() {
            // Skip DWARF debug sections only if empty; keep all real sections
            let key = SectKey {
                segname: sec.segname.clone(),
                sectname: sec.sectname.clone(),
                is_zerofill: is_zerofill_flags(sec.flags),
            };
            sec_buckets.entry(key).or_default().push((f_idx, s_idx));
        }
    }
    if all_subsections {
        header_flags |= MH_SUBSECTIONS_VIA_SYMBOLS;
    }

    // Scan external symbols first to discover tentative common symbols (`N_UNDF` with `n_value != 0`)
    // that have NO strong/weak `N_SECT` definition anywhere!
    #[derive(Clone)]
    struct GlobalWinner {
        rank: u8, // 0 = strong N_SECT, 1 = weak N_SECT, 2 = N_ABS, 3 = common tentative, 4 = undef
        file_idx: usize,
        sym_idx: usize,
        common_size: u64,
        common_align_pow2: u32,
    }
    let mut global_map: HashMap<String, GlobalWinner> = HashMap::new();
    let mut global_order: Vec<String> = Vec::new();
    let mut weak_defs_coalesced = 0usize;

    for (f_idx, obj) in objs.iter().enumerate() {
        for (sym_idx, sym) in obj.symbols.iter().enumerate() {
            if (sym.n_type & N_STAB) != 0 || (sym.n_type & N_EXT) == 0 {
                continue;
            }
            let stype = sym.n_type & N_TYPE;
            let is_weak_def = (sym.n_desc & N_WEAK_DEF) != 0;
            let rank = if stype == N_SECT {
                if is_weak_def {
                    1
                } else {
                    0
                }
            } else if stype == N_ABS {
                2
            } else if stype == N_UNDF && sym.n_value != 0 {
                3
            } else {
                4
            };
            let c_align = ((sym.n_desc >> 8) & 0x0F) as u32;

            if let Some(prev) = global_map.get_mut(&sym.name) {
                if rank == 0 && prev.rank == 0 {
                    // Two strong external definitions — check if private-extern (`N_PEXT`) mismatch; in ld -r strong dup is an error
                    return Err(format!(
                        "duplicate symbol `{}` in {} and {}",
                        sym.name, objs[prev.file_idx].label, obj.label
                    ));
                }
                if (rank <= 1 && prev.rank <= 1) && (rank == 1 || prev.rank == 1) {
                    weak_defs_coalesced += 1;
                }
                if rank == 3 && prev.rank == 3 {
                    prev.common_size = prev.common_size.max(sym.n_value);
                    prev.common_align_pow2 = prev.common_align_pow2.max(c_align.max(3));
                } else if rank < prev.rank {
                    *prev = GlobalWinner {
                        rank,
                        file_idx: f_idx,
                        sym_idx,
                        common_size: sym.n_value,
                        common_align_pow2: c_align.max(3),
                    };
                }
            } else {
                global_order.push(sym.name.clone());
                global_map.insert(
                    sym.name.clone(),
                    GlobalWinner {
                        rank,
                        file_idx: f_idx,
                        sym_idx,
                        common_size: sym.n_value,
                        common_align_pow2: c_align.max(3),
                    },
                );
            }
        }
    }

    let has_surviving_commons = global_order
        .iter()
        .any(|nm| global_map[nm].rank == 3);
    if has_surviving_commons {
        let common_key = SectKey {
            segname: "__DATA".to_string(),
            sectname: "__common".to_string(),
            is_zerofill: true,
        };
        sec_buckets.entry(common_key).or_default();
    }

    let mut sorted_keys: Vec<SectKey> = sec_buckets.keys().cloned().collect();
    sorted_keys.sort_by_key(section_sort_rank);
    if sorted_keys.len() > 254 {
        return Err(format!(
            "Merged MH_OBJECT exceeds 254 Mach-O section ordinal limit ({})",
            sorted_keys.len()
        ));
    }

    let mut cstring_bytes_before = 0usize;
    let mut cstring_bytes_after = 0usize;
    let mut merged_sections: Vec<MergedSection> = Vec::with_capacity(sorted_keys.len());
    // Map `(file_idx, in_sec_idx)` -> `(merged_sec_idx, slice_out_off)`
    let mut slice_placement: HashMap<(usize, usize), (usize, usize)> = HashMap::new();
    // Map common symbol name -> `(merged_sec_idx, byte_off_in_common)`
    let mut common_placement: HashMap<String, (usize, usize)> = HashMap::new();
    let mut common_symbols_coalesced = 0usize;

    for (m_idx, key) in sorted_keys.into_iter().enumerate() {
        let out_ord = (m_idx + 1) as u8;
        let entries = &sec_buckets[&key];

        let mut max_align = 0u32;
        let mut flags = if key.is_zerofill { S_ZEROFILL } else { 0 };
        let mut reserved1 = 0u32;
        let mut reserved2 = 0u32;
        let mut all_cstrings = !entries.is_empty() && !key.is_zerofill;
        let mut all_objc_imageinfo = !entries.is_empty() && !key.is_zerofill;

        for &(f_idx, s_idx) in entries {
            let sec = &objs[f_idx].sections[s_idx];
            max_align = max_align.max(sec.align_pow2);
            if flags == 0 {
                flags = sec.flags;
                reserved1 = sec.reserved1;
                reserved2 = sec.reserved2;
            } else {
                flags |= sec.flags & !0xFF;
            }
            if !is_cstring_literal_section(&sec.segname, &sec.sectname, sec.flags, sec.nreloc as u32)
            {
                all_cstrings = false;
            }
            if !is_objc_imageinfo_section(&sec.segname, &sec.sectname, sec.size, sec.nreloc as u32)
            {
                all_objc_imageinfo = false;
            }
        }

        let payload = if all_objc_imageinfo {
            let mut ver = 0u32;
            let mut img_flags = 0u32;
            for &(f_idx, s_idx) in entries {
                let sec = &objs[f_idx].sections[s_idx];
                let bytes = &objs[f_idx].raw[sec.in_file_off..sec.in_file_off + 8];
                let v = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                let fl = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
                ver = ver.max(v);
                img_flags |= fl;
                slice_placement.insert((f_idx, s_idx), (m_idx, 0));
            }
            let mut b8 = [0u8; 8];
            b8[..4].copy_from_slice(&ver.to_le_bytes());
            b8[4..8].copy_from_slice(&img_flags.to_le_bytes());
            MergedSectionPayload::ObjcImageInfo { bytes: b8 }
        } else if all_cstrings {
            // Content-addressed NUL-terminated string deduplication across all `.o` files!
            max_align = 0; // byte-packed C strings
            let mut pool: Vec<u8> = Vec::new();
            let mut str_intern: HashMap<Vec<u8>, usize> = HashMap::new();
            let mut per_slice_map: HashMap<(usize, usize), InputCstringMap> =
                HashMap::with_capacity(entries.len());

            for &(f_idx, s_idx) in entries {
                let sec = &objs[f_idx].sections[s_idx];
                let raw_slice = &objs[f_idx].raw[sec.in_file_off..sec.in_file_off + sec.size];
                cstring_bytes_before += raw_slice.len();
                let mut cmap = InputCstringMap::default();
                let mut p = 0usize;
                while p < raw_slice.len() {
                    let rel_nul = raw_slice[p..]
                        .iter()
                        .position(|&c| c == 0)
                        .map_or(raw_slice.len() - p, |k| k + 1);
                    let end = p + rel_nul;
                    let piece = &raw_slice[p..end];
                    let dedup_off = if let Some(&existing) = str_intern.get(piece) {
                        existing
                    } else {
                        let start = pool.len();
                        pool.extend_from_slice(piece);
                        if !piece.ends_with(&[0]) {
                            pool.push(0);
                        }
                        str_intern.insert(piece.to_vec(), start);
                        start
                    };
                    cmap.spans.push((p, end, dedup_off));
                    p = end;
                }
                slice_placement.insert((f_idx, s_idx), (m_idx, 0));
                per_slice_map.insert((f_idx, s_idx), cmap);
            }
            cstring_bytes_after += pool.len();
            MergedSectionPayload::DeduplicatedCstrings {
                pool,
                per_slice_map,
            }
        } else if key.is_zerofill {
            let mut cur = 0usize;
            for &(f_idx, s_idx) in entries {
                let sec = &objs[f_idx].sections[s_idx];
                let al = 1usize << sec.align_pow2;
                cur = align_up(cur, al);
                slice_placement.insert((f_idx, s_idx), (m_idx, cur));
                cur += sec.size;
            }
            if key.segname == "__DATA" && key.sectname == "__common" {
                for nm in &global_order {
                    let gw = &global_map[nm];
                    if gw.rank == 3 {
                        max_align = max_align.max(gw.common_align_pow2);
                        let al = 1usize << gw.common_align_pow2.min(14);
                        cur = align_up(cur, al);
                        common_placement.insert(nm.clone(), (m_idx, cur));
                        cur += gw.common_size as usize;
                        common_symbols_coalesced += 1;
                    }
                }
            }
            MergedSectionPayload::ZeroFill {
                total_size: cur,
            }
        } else {
            let mut cur = 0usize;
            let mut slices = Vec::with_capacity(entries.len());
            for &(f_idx, s_idx) in entries {
                let sec = &objs[f_idx].sections[s_idx];
                let al = 1usize << sec.align_pow2;
                cur = align_up(cur, al);
                slice_placement.insert((f_idx, s_idx), (m_idx, cur));
                slices.push((f_idx, s_idx, cur));
                cur += sec.size;
            }
            MergedSectionPayload::Concatenated {
                slices,
                total_size: cur,
            }
        };

        merged_sections.push(MergedSection {
            key,
            out_ord,
            align_pow2: max_align,
            flags,
            reserved1,
            reserved2,
            out_vmaddr: 0,
            out_file_off: 0,
            out_reloff: 0,
            out_nreloc: 0,
            payload,
        });
    }

    // Compute virtual addresses (`out_vmaddr`) for every merged section sequentially!
    let mut cur_vmaddr = 0u64;
    for msec in &mut merged_sections {
        let al = 1u64 << msec.align_pow2;
        cur_vmaddr = (cur_vmaddr + al - 1) & !(al - 1);
        msec.out_vmaddr = cur_vmaddr;
        cur_vmaddr += msec.byte_size() as u64;
    }
    let total_vmsize = cur_vmaddr;

    // -----------------------------------------------------------------------
    // Stage 3: Build Merged 3-Bucket Symbol Table + Flat GPU Remap Table
    // -----------------------------------------------------------------------
    let mut local_syms: Vec<OutSym> = Vec::new();
    let mut extdef_syms: Vec<OutSym> = Vec::new();
    let mut undef_syms: Vec<OutSym> = Vec::new();

    // Canonical local symbols for deduplicated C-string offsets `(merged_sec_idx, dedup_off) -> local_sym_idx`
    let mut canonical_cstr_syms: BTreeMap<(usize, usize), u32> = BTreeMap::new();
    // Track which `(file_idx, in_sec_idx)` slices already have a non-'L' atom-boundary symbol at relative offset 0
    let mut slice_has_zero_atom: HashSet<(usize, usize)> = HashSet::new();

    // Pre-assign temporary indices inside each bucket, then rebase extdef (+nlocal) and undef (+nlocal+nextdef)!
    #[derive(Clone, Copy)]
    enum SymBucketRef {
        Local(u32),
        ExtDef(u32),
        Undef(u32),
    }

    let mut global_bucket_ref: HashMap<String, SymBucketRef> =
        HashMap::with_capacity(global_order.len());
    for nm in &global_order {
        let gw = &global_map[nm];
        match gw.rank {
            0 | 1 => {
                let win_sym = &objs[gw.file_idx].symbols[gw.sym_idx];
                let in_s_idx = (win_sym.n_sect as usize).saturating_sub(1);
                let &(m_idx, slice_off) = slice_placement
                    .get(&(gw.file_idx, in_s_idx))
                    .ok_or_else(|| format!("Missing section placement for `{nm}`"))?;
                let in_sec = &objs[gw.file_idx].sections[in_s_idx];
                let rel_in_sec = win_sym.n_value.saturating_sub(in_sec.in_addr) as usize;
                if rel_in_sec == 0 && !nm.starts_with('L') && (win_sym.n_desc & N_ALT_ENTRY) == 0 {
                    slice_has_zero_atom.insert((gw.file_idx, in_s_idx));
                }
                let final_val = match &merged_sections[m_idx].payload {
                    MergedSectionPayload::DeduplicatedCstrings { per_slice_map, .. } => {
                        let d_off = per_slice_map[&(gw.file_idx, in_s_idx)].remap_offset(rel_in_sec);
                        merged_sections[m_idx].out_vmaddr + (d_off as u64)
                    }
                    _ => merged_sections[m_idx].out_vmaddr + ((slice_off + rel_in_sec) as u64),
                };
                let idx = extdef_syms.len() as u32;
                extdef_syms.push(OutSym {
                    name: nm.clone(),
                    n_type: win_sym.n_type,
                    n_sect: merged_sections[m_idx].out_ord,
                    n_desc: win_sym.n_desc,
                    n_value: final_val,
                });
                global_bucket_ref.insert(nm.clone(), SymBucketRef::ExtDef(idx));
            }
            2 => {
                let win_sym = &objs[gw.file_idx].symbols[gw.sym_idx];
                let idx = extdef_syms.len() as u32;
                extdef_syms.push(OutSym {
                    name: nm.clone(),
                    n_type: win_sym.n_type,
                    n_sect: 0,
                    n_desc: win_sym.n_desc,
                    n_value: win_sym.n_value,
                });
                global_bucket_ref.insert(nm.clone(), SymBucketRef::ExtDef(idx));
            }
            3 => {
                let &(m_idx, c_off) = &common_placement[nm];
                let idx = extdef_syms.len() as u32;
                extdef_syms.push(OutSym {
                    name: nm.clone(),
                    n_type: N_SECT | N_EXT,
                    n_sect: merged_sections[m_idx].out_ord,
                    n_desc: 0,
                    n_value: merged_sections[m_idx].out_vmaddr + (c_off as u64),
                });
                global_bucket_ref.insert(nm.clone(), SymBucketRef::ExtDef(idx));
            }
            _ => {
                let win_sym = &objs[gw.file_idx].symbols[gw.sym_idx];
                let idx = undef_syms.len() as u32;
                undef_syms.push(OutSym {
                    name: nm.clone(),
                    n_type: N_UNDF | N_EXT,
                    n_sect: 0,
                    n_desc: win_sym.n_desc,
                    n_value: 0,
                });
                global_bucket_ref.insert(nm.clone(), SymBucketRef::Undef(idx));
            }
        }
    }

    // Per-file symbol bucket refs + losing weak-def atom preservation!
    let mut per_file_sym_refs: Vec<Vec<SymBucketRef>> = Vec::with_capacity(objs.len());
    let mut synth_seq = 0usize;

    for (f_idx, obj) in objs.iter().enumerate() {
        let mut f_refs = Vec::with_capacity(obj.symbols.len());
        for (sym_idx, sym) in obj.symbols.iter().enumerate() {
            if (sym.n_type & N_STAB) != 0 {
                // Map stripped STAB slots harmlessly to 0
                f_refs.push(SymBucketRef::Local(0));
                continue;
            }
            if (sym.n_type & N_EXT) != 0 {
                // If this was a losing weak external N_SECT definition, emit a private local atom-boundary
                // symbol at its slice offset so `-dead_strip` & `__compact_unwind` atomization stay 100% intact!
                if (sym.n_type & N_TYPE) == N_SECT {
                    let gw = &global_map[&sym.name];
                    if gw.file_idx != f_idx || gw.sym_idx != sym_idx {
                        let in_s_idx = (sym.n_sect as usize).saturating_sub(1);
                        if let Some(&(m_idx, slice_off)) = slice_placement.get(&(f_idx, in_s_idx)) {
                            let in_sec = &obj.sections[in_s_idx];
                            let rel_in_sec = sym.n_value.saturating_sub(in_sec.in_addr) as usize;
                            if rel_in_sec == 0 {
                                slice_has_zero_atom.insert((f_idx, in_s_idx));
                            }
                            local_syms.push(OutSym {
                                name: format!("ltmp_ac_weak_{synth_seq}"),
                                n_type: N_SECT,
                                n_sect: merged_sections[m_idx].out_ord,
                                n_desc: 0,
                                n_value: merged_sections[m_idx].out_vmaddr
                                    + ((slice_off + rel_in_sec) as u64),
                            });
                            synth_seq += 1;
                        }
                    }
                }
                f_refs.push(global_bucket_ref[&sym.name]);
                continue;
            }

            // Local symbol (`N_EXT == 0`)
            let stype = sym.n_type & N_TYPE;
            if stype == N_SECT && sym.n_sect >= 1 {
                let in_s_idx = (sym.n_sect as usize) - 1;
                let &(m_idx, slice_off) = slice_placement
                    .get(&(f_idx, in_s_idx))
                    .ok_or_else(|| format!("Invalid local symbol section in {}", obj.label))?;
                let in_sec = &obj.sections[in_s_idx];
                let rel_in_sec = sym.n_value.saturating_sub(in_sec.in_addr) as usize;

                if let MergedSectionPayload::DeduplicatedCstrings { per_slice_map, .. } =
                    &merged_sections[m_idx].payload
                {
                    let d_off = per_slice_map[&(f_idx, in_s_idx)].remap_offset(rel_in_sec);
                    let l_idx = *canonical_cstr_syms
                        .entry((m_idx, d_off))
                        .or_insert_with(|| {
                            let id = local_syms.len() as u32;
                            local_syms.push(OutSym {
                                name: format!("l_.cstr.{id}"),
                                n_type: N_SECT,
                                n_sect: merged_sections[m_idx].out_ord,
                                n_desc: 0,
                                n_value: merged_sections[m_idx].out_vmaddr + (d_off as u64),
                            });
                            id
                        });
                    f_refs.push(SymBucketRef::Local(l_idx));
                } else {
                    if rel_in_sec == 0
                        && !sym.name.starts_with('L')
                        && (sym.n_desc & N_ALT_ENTRY) == 0
                    {
                        slice_has_zero_atom.insert((f_idx, in_s_idx));
                    }
                    let l_idx = local_syms.len() as u32;
                    let keep_name = if sym.name.is_empty() {
                        format!("ltmp_ac_{synth_seq}")
                    } else {
                        sym.name.clone()
                    };
                    synth_seq += 1;
                    local_syms.push(OutSym {
                        name: keep_name,
                        n_type: sym.n_type & !N_PEXT,
                        n_sect: merged_sections[m_idx].out_ord,
                        n_desc: sym.n_desc,
                        n_value: merged_sections[m_idx].out_vmaddr
                            + ((slice_off + rel_in_sec) as u64),
                    });
                    f_refs.push(SymBucketRef::Local(l_idx));
                }
            } else {
                let l_idx = local_syms.len() as u32;
                local_syms.push(OutSym {
                    name: sym.name.clone(),
                    n_type: sym.n_type,
                    n_sect: 0,
                    n_desc: sym.n_desc,
                    n_value: sym.n_value,
                });
                f_refs.push(SymBucketRef::Local(l_idx));
            }
        }
        per_file_sym_refs.push(f_refs);
    }

    // Ensure every non-empty concatenated non-debug/non-unwind section slice starts with an atom marker
    // under `MH_SUBSECTIONS_VIA_SYMBOLS` so `-dead_strip` never fuses adjacent `.o` slices!
    if (header_flags & MH_SUBSECTIONS_VIA_SYMBOLS) != 0 {
        for msec in &merged_sections {
            if msec.key.segname == "__LD" || msec.key.segname == "__DWARF" {
                continue;
            }
            if let MergedSectionPayload::Concatenated { slices, .. } = &msec.payload {
                for &(f_idx, s_idx, slice_off) in slices {
                    if objs[f_idx].sections[s_idx].size > 0
                        && !slice_has_zero_atom.contains(&(f_idx, s_idx))
                    {
                        local_syms.push(OutSym {
                            name: format!("ltmp_ac_ boundary_{synth_seq}").replace(' ', ""),
                            n_type: N_SECT,
                            n_sect: msec.out_ord,
                            n_desc: 0,
                            n_value: msec.out_vmaddr + (slice_off as u64),
                        });
                        synth_seq += 1;
                    }
                }
            }
        }
    }

    // Ensure any `r_extern == 0` `ADDEND` exceeding 24-bit signed range on large >8 MiB `__cstring`
    // can allocate a canonical local symbol before we freeze `nlocal`!
    // (Pre-scan `ADDEND` relocs targeting `DeduplicatedCstrings` > 8 MiB)
    let mut oversized_addend_upgrades: HashMap<(usize, usize, usize), u32> = HashMap::new();
    for (f_idx, obj) in objs.iter().enumerate() {
        for (s_idx, sec) in obj.sections.iter().enumerate() {
            for r in 0..sec.nreloc {
                let roff = sec.reloff + r * 8;
                let r_word = rd_u32(&obj.raw, roff + 4)?;
                let r_type = (r_word >> 28) & 0xF;
                if r_type == ARM64_RELOC_ADDEND && r + 1 < sec.nreloc {
                    let next_word = rd_u32(&obj.raw, roff + 12)?;
                    let next_ext = (next_word >> 27) & 1;
                    let next_sym = (next_word & 0x00FF_FFFF) as usize;
                    if next_ext == 0 && next_sym >= 1 && next_sym <= obj.sections.len() {
                        let tgt_s_idx = next_sym - 1;
                        let &(tgt_m_idx, _) = &slice_placement[&(f_idx, tgt_s_idx)];
                        if let MergedSectionPayload::DeduplicatedCstrings { per_slice_map, .. } =
                            &merged_sections[tgt_m_idx].payload
                        {
                            let raw_add24 = r_word & 0x00FF_FFFF;
                            let signed_add = if (raw_add24 & 0x0080_0000) != 0 {
                                (raw_add24 | 0xFF00_0000) as i32
                            } else {
                                raw_add24 as i32
                            };
                            if signed_add >= 0 {
                                let d_off = per_slice_map[&(f_idx, tgt_s_idx)]
                                    .remap_offset(signed_add as usize);
                                if d_off > 0x007F_FFFF {
                                    let l_idx = *canonical_cstr_syms
                                        .entry((tgt_m_idx, d_off))
                                        .or_insert_with(|| {
                                            let id = local_syms.len() as u32;
                                            local_syms.push(OutSym {
                                                name: format!("l_.cstr.{id}"),
                                                n_type: N_SECT,
                                                n_sect: merged_sections[tgt_m_idx].out_ord,
                                                n_desc: 0,
                                                n_value: merged_sections[tgt_m_idx].out_vmaddr
                                                    + (d_off as u64),
                                            });
                                            id
                                        });
                                    oversized_addend_upgrades.insert((f_idx, s_idx, r), l_idx);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let n_local = local_syms.len() as u32;
    let n_extdef = extdef_syms.len() as u32;
    let n_undef = undef_syms.len() as u32;
    if (n_local + n_extdef + n_undef) > 0x00FF_FFFF {
        return Err("Merged symbol table exceeds 24-bit Mach-O relocation limit".to_string());
    }

    let resolve_bucket = |b: SymBucketRef| -> u32 {
        match b {
            SymBucketRef::Local(i) => i,
            SymBucketRef::ExtDef(i) => n_local + i,
            SymBucketRef::Undef(i) => n_local + n_extdef + i,
        }
    };

    // Build flat GPU `remap_table`:
    // For each input file `f`:
    //   remap_table[file_base[f]] = nsyms_f
    //   remap_table[file_base[f] + 1 .. + 1 + nsyms_f] = resolved 24-bit out_sym_idx (`r_extern == 1`)
    //   remap_table[file_base[f] + 1 + nsyms_f + 1 .. + nsects_f] = out_sec_ord (`r_extern == 0`)
    let mut file_remap_bases: Vec<u32> = Vec::with_capacity(objs.len());
    let total_remap_words: usize = objs
        .iter()
        .map(|o| 1 + o.symbols.len() + 1 + o.sections.len())
        .sum();
    let mut remap_table: Vec<u32> = Vec::with_capacity(total_remap_words.max(4));
    for (f_idx, obj) in objs.iter().enumerate() {
        file_remap_bases.push(remap_table.len() as u32);
        remap_table.push(obj.symbols.len() as u32);
        for &bref in &per_file_sym_refs[f_idx] {
            remap_table.push(resolve_bucket(bref));
        }
        remap_table.push(0); // 1-based ordinal 0 unused placeholder
        for s_idx in 0..obj.sections.len() {
            let &(m_idx, _) = &slice_placement[&(f_idx, s_idx)];
            remap_table.push(merged_sections[m_idx].out_ord as u32);
        }
    }

    // Build flat GPU `in_tasks` (`[in_r_addr, in_r_word, sec_out_off, fbase]`) across all merged sections
    // AND record inline `r_extern == 0` `ARM64_RELOC_UNSIGNED` pointer adjustments!
    struct InlineUnsignedPatch {
        merged_sec_idx: usize,
        out_byte_off: usize,
        is_64bit: bool,
        new_val: u64,
    }
    let mut inline_patches: Vec<InlineUnsignedPatch> = Vec::new();
    let total_relocs_est: usize = objs
        .iter()
        .flat_map(|o| o.sections.iter().map(|s| s.nreloc))
        .sum();
    let mut gpu_reloc_tasks: Vec<[u32; 4]> = Vec::with_capacity(total_relocs_est);
    let mut sec_reloc_ranges: Vec<(usize, usize)> = Vec::with_capacity(merged_sections.len());

    for m_idx in 0..merged_sections.len() {
        let reloc_start = gpu_reloc_tasks.len();
        let slices_opt = match &merged_sections[m_idx].payload {
            MergedSectionPayload::Concatenated { slices, .. } => Some(slices.clone()),
            _ => None,
        };
        if let Some(slices) = slices_opt {
            for (f_idx, s_idx, slice_off) in slices {
                let obj = &objs[f_idx];
                let sec = &obj.sections[s_idx];
                let base_f = file_remap_bases[f_idx];
                let mut skip_next = false;

                for r in 0..sec.nreloc {
                    if skip_next {
                        skip_next = false;
                        continue;
                    }
                    let roff = sec.reloff + r * 8;
                    let in_r_addr = rd_i32(&obj.raw, roff)? as u32;
                    let in_r_word = rd_u32(&obj.raw, roff + 4)?;
                    let r_sym = (in_r_word & 0x00FF_FFFF) as usize;
                    let r_len = (in_r_word >> 25) & 0x3;
                    let r_ext = (in_r_word >> 27) & 0x1;
                    let r_type = (in_r_word >> 28) & 0xF;

                    // Handle `ARM64_RELOC_ADDEND` (`r_type == 10`) paired before `r + 1`
                    if r_type == ARM64_RELOC_ADDEND && r + 1 < sec.nreloc {
                        let next_addr = rd_i32(&obj.raw, roff + 8)? as u32;
                        let next_word = rd_u32(&obj.raw, roff + 12)?;
                        let next_ext = (next_word >> 27) & 0x1;
                        let next_sym = (next_word & 0x00FF_FFFF) as usize;
                        if next_ext == 0 && next_sym >= 1 && next_sym <= obj.sections.len() {
                            let tgt_s_idx = next_sym - 1;
                            let &(tgt_m_idx, tgt_slice_off) = &slice_placement[&(f_idx, tgt_s_idx)];
                            let raw_add24 = in_r_word & 0x00FF_FFFF;
                            let signed_add = if (raw_add24 & 0x0080_0000) != 0 {
                                (raw_add24 | 0xFF00_0000) as i32
                            } else {
                                raw_add24 as i32
                            };
                            if let Some(&l_sym) =
                                oversized_addend_upgrades.get(&(f_idx, s_idx, r))
                            {
                                // Zero ADDEND and upgrade paired reloc to `r_extern = 1` pointing to `l_sym`!
                                gpu_reloc_tasks.push([
                                    in_r_addr,
                                    in_r_word,
                                    slice_off as u32,
                                    0x8000_0000,
                                ]);
                                let upgraded_word = (next_word & 0xF700_0000)
                                    | (1u32 << 27)
                                    | (l_sym & 0x00FF_FFFF);
                                gpu_reloc_tasks.push([
                                    next_addr,
                                    upgraded_word,
                                    slice_off as u32,
                                    0x8000_0000 | (l_sym & 0x00FF_FFFF),
                                ]);
                                // Note: for upgraded `r_extern=1`, Kernel #5 checks `r_type == 10` first;
                                // for `r_type != 10`, pass a direct synthetic slot or pre-rewrite `base_f`?
                                // Even cleaner: push `l_sym` into `remap_table` as a 1-entry override!
                                let ov_base = remap_table.len() as u32;
                                remap_table.push(1);
                                remap_table.push(l_sym);
                                gpu_reloc_tasks.last_mut().unwrap()[1] =
                                    (next_word & 0xF700_0000) | (1u32 << 27);
                                gpu_reloc_tasks.last_mut().unwrap()[3] = ov_base;
                                skip_next = true;
                                continue;
                            }
                            let new_add: i64 = match &merged_sections[tgt_m_idx].payload {
                                MergedSectionPayload::DeduplicatedCstrings {
                                    per_slice_map,
                                    ..
                                } if signed_add >= 0 => {
                                    per_slice_map[&(f_idx, tgt_s_idx)]
                                        .remap_offset(signed_add as usize)
                                        as i64
                                }
                                _ => (tgt_slice_off as i64) + (signed_add as i64),
                            };
                            let encoded_add24 = (new_add as u32) & 0x00FF_FFFF;
                            gpu_reloc_tasks.push([
                                in_r_addr,
                                in_r_word,
                                slice_off as u32,
                                0x8000_0000 | encoded_add24,
                            ]);
                            continue;
                        }
                    }

                    // Handle `r_extern == 0` `ARM64_RELOC_UNSIGNED` inline pointer value rebase
                    if r_ext == 0
                        && r_type == ARM64_RELOC_UNSIGNED
                        && (r_len == 2 || r_len == 3)
                        && r_sym >= 1
                        && r_sym <= obj.sections.len()
                    {
                        let tgt_s_idx = r_sym - 1;
                        let in_tgt_sec = &obj.sections[tgt_s_idx];
                        let &(tgt_m_idx, tgt_slice_off) = &slice_placement[&(f_idx, tgt_s_idx)];
                        let byte_pos = sec.in_file_off + (in_r_addr as usize);
                        let old_val = if r_len == 3 {
                            rd_u64(&obj.raw, byte_pos)?
                        } else {
                            rd_u32(&obj.raw, byte_pos)? as u64
                        };
                        let new_val = match &merged_sections[tgt_m_idx].payload {
                            MergedSectionPayload::DeduplicatedCstrings { per_slice_map, .. } => {
                                let rel = old_val.saturating_sub(in_tgt_sec.in_addr) as usize;
                                let d_off = per_slice_map[&(f_idx, tgt_s_idx)].remap_offset(rel);
                                merged_sections[tgt_m_idx].out_vmaddr + (d_off as u64)
                            }
                            _ => {
                                let delta = (merged_sections[tgt_m_idx].out_vmaddr
                                    + (tgt_slice_off as u64))
                                    as i64
                                    - (in_tgt_sec.in_addr as i64);
                                ((old_val as i64) + delta) as u64
                            }
                        };
                        inline_patches.push(InlineUnsignedPatch {
                            merged_sec_idx: m_idx,
                            out_byte_off: slice_off + (in_r_addr as usize),
                            is_64bit: r_len == 3,
                            new_val,
                        });
                    }

                    gpu_reloc_tasks.push([in_r_addr, in_r_word, slice_off as u32, base_f]);
                }
            }
        }
        let reloc_end = gpu_reloc_tasks.len();
        merged_sections[m_idx].out_nreloc = reloc_end - reloc_start;
        sec_reloc_ranges.push((reloc_start, reloc_end));
    }

    let dedup_and_layout_ms = t_layout.elapsed().as_secs_f64() * 1000.0;

    // -----------------------------------------------------------------------
    // Stage 4: Hardware GPU Single-Dispatch Relocation Table Remapping!
    // -----------------------------------------------------------------------
    let t_gpu = Instant::now();
    let (remapped_relocs, backend_tag) = if gpu_reloc_tasks.is_empty() {
        (
            Vec::new(),
            GpuEngine::global().select_backend_tag(pref),
        )
    } else {
        GpuEngine::global().macho_reloc_remap(&gpu_reloc_tasks, &remap_table, pref)
    };
    let gpu_reloc_ms = t_gpu.elapsed().as_secs_f64() * 1000.0;

    // -----------------------------------------------------------------------
    // Stage 5: Assemble Final Deterministic `arm64` `MH_OBJECT`
    // -----------------------------------------------------------------------
    let t_asm = Instant::now();

    let nsects = merged_sections.len();
    let seg_cmdsize = 72 + nsects * 80;
    let bv_cmdsize = if merged_bv.is_some() { 24 } else { 0 };
    let lo_cmds_bytes: Vec<Vec<u8>> = dedup_linker_opts
        .iter()
        .map(|payload| {
            let csz = align_up(8 + payload.len(), 8);
            let mut b = vec![0u8; csz];
            b[..4].copy_from_slice(&LC_LINKER_OPTION.to_le_bytes());
            b[4..8].copy_from_slice(&(csz as u32).to_le_bytes());
            b[8..8 + payload.len()].copy_from_slice(payload);
            b
        })
        .collect();
    let lo_total_cmdsize: usize = lo_cmds_bytes.iter().map(Vec::len).sum();
    let symtab_cmdsize = 24usize;
    let dysymtab_cmdsize = 80usize;

    let ncmds = 1
        + usize::from(merged_bv.is_some())
        + lo_cmds_bytes.len()
        + 1
        + 1;
    let sizeofcmds =
        seg_cmdsize + bv_cmdsize + lo_total_cmdsize + symtab_cmdsize + dysymtab_cmdsize;

    let seg_fileoff = align_up(32 + sizeofcmds, 16);
    let mut cur_file_off = seg_fileoff;
    for msec in &mut merged_sections {
        if msec.key.is_zerofill {
            msec.out_file_off = 0;
        } else {
            let al = 1usize << msec.align_pow2;
            cur_file_off = align_up(cur_file_off, al);
            msec.out_file_off = cur_file_off;
            cur_file_off += msec.byte_size();
        }
    }
    let seg_filesize = cur_file_off - seg_fileoff;

    // Relocation tables immediately follow section data (4-byte aligned)
    cur_file_off = align_up(cur_file_off, 4);
    for msec in &mut merged_sections {
        if msec.out_nreloc > 0 {
            msec.out_reloff = cur_file_off;
            cur_file_off += msec.out_nreloc * 8;
        } else {
            msec.out_reloff = 0;
        }
    }

    // Symbol table (8-byte aligned) + String table (8-byte padded)
    cur_file_off = align_up(cur_file_off, 8);
    let symoff = cur_file_off;
    let total_syms = (n_local + n_extdef + n_undef) as usize;
    cur_file_off += total_syms * 16;
    let stroff = cur_file_off;

    let mut strtab: Vec<u8> = Vec::with_capacity(total_syms * 16 + 16);
    strtab.push(0); // index 0 = empty string
    let mut sym_strx: Vec<u32> = Vec::with_capacity(total_syms);
    for s in local_syms
        .iter()
        .chain(extdef_syms.iter())
        .chain(undef_syms.iter())
    {
        if s.name.is_empty() {
            sym_strx.push(0);
        } else {
            let off = strtab.len() as u32;
            strtab.extend_from_slice(s.name.as_bytes());
            strtab.push(0);
            sym_strx.push(off);
        }
    }
    while (strtab.len() & 7) != 0 {
        strtab.push(0);
    }
    let strsize = strtab.len();
    let total_out_len = stroff + strsize;

    let mut out = vec![0u8; total_out_len];

    // 1. Write `mach_header_64`
    out[0..4].copy_from_slice(&MH_MAGIC_64.to_le_bytes());
    out[4..8].copy_from_slice(&CPU_TYPE_ARM64.to_le_bytes());
    out[8..12].copy_from_slice(&0u32.to_le_bytes());
    out[12..16].copy_from_slice(&MH_OBJECT.to_le_bytes());
    out[16..20].copy_from_slice(&(ncmds as u32).to_le_bytes());
    out[20..24].copy_from_slice(&(sizeofcmds as u32).to_le_bytes());
    out[24..28].copy_from_slice(&header_flags.to_le_bytes());
    out[28..32].copy_from_slice(&0u32.to_le_bytes());

    // 2. Write `LC_SEGMENT_64` + `section_64[]`
    let mut lc_off = 32usize;
    out[lc_off..lc_off + 4].copy_from_slice(&LC_SEGMENT_64.to_le_bytes());
    out[lc_off + 4..lc_off + 8].copy_from_slice(&(seg_cmdsize as u32).to_le_bytes());
    // segname[16] is all zeros for MH_OBJECT
    out[lc_off + 24..lc_off + 32].copy_from_slice(&0u64.to_le_bytes()); // vmaddr = 0
    out[lc_off + 32..lc_off + 40].copy_from_slice(&total_vmsize.to_le_bytes());
    out[lc_off + 40..lc_off + 48].copy_from_slice(&(seg_fileoff as u64).to_le_bytes());
    out[lc_off + 48..lc_off + 56].copy_from_slice(&(seg_filesize as u64).to_le_bytes());
    out[lc_off + 56..lc_off + 60].copy_from_slice(&7u32.to_le_bytes()); // maxprot RWX
    out[lc_off + 60..lc_off + 64].copy_from_slice(&7u32.to_le_bytes()); // initprot RWX
    out[lc_off + 64..lc_off + 68].copy_from_slice(&(nsects as u32).to_le_bytes());
    out[lc_off + 68..lc_off + 72].copy_from_slice(&0u32.to_le_bytes());
    lc_off += 72;

    for msec in &merged_sections {
        out[lc_off..lc_off + 16].copy_from_slice(&pad_fixed16(&msec.key.sectname));
        out[lc_off + 16..lc_off + 32].copy_from_slice(&pad_fixed16(&msec.key.segname));
        out[lc_off + 32..lc_off + 40].copy_from_slice(&msec.out_vmaddr.to_le_bytes());
        out[lc_off + 40..lc_off + 48].copy_from_slice(&(msec.byte_size() as u64).to_le_bytes());
        out[lc_off + 48..lc_off + 52].copy_from_slice(&(msec.out_file_off as u32).to_le_bytes());
        out[lc_off + 52..lc_off + 56].copy_from_slice(&msec.align_pow2.to_le_bytes());
        out[lc_off + 56..lc_off + 60].copy_from_slice(&(msec.out_reloff as u32).to_le_bytes());
        out[lc_off + 60..lc_off + 64].copy_from_slice(&(msec.out_nreloc as u32).to_le_bytes());
        out[lc_off + 64..lc_off + 68].copy_from_slice(&msec.flags.to_le_bytes());
        out[lc_off + 68..lc_off + 72].copy_from_slice(&msec.reserved1.to_le_bytes());
        out[lc_off + 72..lc_off + 76].copy_from_slice(&msec.reserved2.to_le_bytes());
        out[lc_off + 76..lc_off + 80].copy_from_slice(&0u32.to_le_bytes());
        lc_off += 80;
    }

    // 3. Write `LC_BUILD_VERSION` (if present) + deduplicated `LC_LINKER_OPTION`s
    if let Some((plat, minos, sdk)) = merged_bv {
        out[lc_off..lc_off + 4].copy_from_slice(&LC_BUILD_VERSION.to_le_bytes());
        out[lc_off + 4..lc_off + 8].copy_from_slice(&24u32.to_le_bytes());
        out[lc_off + 8..lc_off + 12].copy_from_slice(&plat.to_le_bytes());
        out[lc_off + 12..lc_off + 16].copy_from_slice(&minos.to_le_bytes());
        out[lc_off + 16..lc_off + 20].copy_from_slice(&sdk.to_le_bytes());
        out[lc_off + 20..lc_off + 24].copy_from_slice(&0u32.to_le_bytes());
        lc_off += 24;
    }
    for lo_cmd in &lo_cmds_bytes {
        out[lc_off..lc_off + lo_cmd.len()].copy_from_slice(lo_cmd);
        lc_off += lo_cmd.len();
    }

    // 4. Write `LC_SYMTAB` & `LC_DYSYMTAB`
    out[lc_off..lc_off + 4].copy_from_slice(&LC_SYMTAB.to_le_bytes());
    out[lc_off + 4..lc_off + 8].copy_from_slice(&24u32.to_le_bytes());
    out[lc_off + 8..lc_off + 12].copy_from_slice(&(symoff as u32).to_le_bytes());
    out[lc_off + 12..lc_off + 16].copy_from_slice(&(total_syms as u32).to_le_bytes());
    out[lc_off + 16..lc_off + 20].copy_from_slice(&(stroff as u32).to_le_bytes());
    out[lc_off + 20..lc_off + 24].copy_from_slice(&(strsize as u32).to_le_bytes());
    lc_off += 24;

    out[lc_off..lc_off + 4].copy_from_slice(&LC_DYSYMTAB.to_le_bytes());
    out[lc_off + 4..lc_off + 8].copy_from_slice(&80u32.to_le_bytes());
    out[lc_off + 8..lc_off + 12].copy_from_slice(&0u32.to_le_bytes()); // ilocalsym
    out[lc_off + 12..lc_off + 16].copy_from_slice(&n_local.to_le_bytes());
    out[lc_off + 16..lc_off + 20].copy_from_slice(&n_local.to_le_bytes()); // iextdefsym
    out[lc_off + 20..lc_off + 24].copy_from_slice(&n_extdef.to_le_bytes());
    out[lc_off + 24..lc_off + 28].copy_from_slice(&(n_local + n_extdef).to_le_bytes()); // iundefsym
    out[lc_off + 28..lc_off + 32].copy_from_slice(&n_undef.to_le_bytes());
    lc_off += 80;
    debug_assert_eq!(lc_off, 32 + sizeofcmds);

    // 5. Gather section payloads & apply inline `r_extern == 0` pointer rebases
    for msec in &merged_sections {
        if msec.key.is_zerofill {
            continue;
        }
        let base = msec.out_file_off;
        match &msec.payload {
            MergedSectionPayload::Concatenated { slices, .. } => {
                for &(f_idx, s_idx, slice_off) in slices {
                    let sec = &objs[f_idx].sections[s_idx];
                    if sec.size > 0 {
                        let src = &objs[f_idx].raw[sec.in_file_off..sec.in_file_off + sec.size];
                        out[base + slice_off..base + slice_off + sec.size].copy_from_slice(src);
                    }
                }
            }
            MergedSectionPayload::DeduplicatedCstrings { pool, .. } => {
                out[base..base + pool.len()].copy_from_slice(pool);
            }
            MergedSectionPayload::ObjcImageInfo { bytes } => {
                out[base..base + 8].copy_from_slice(bytes);
            }
            MergedSectionPayload::ZeroFill { .. } => {}
        }
    }
    for patch in &inline_patches {
        let pos = merged_sections[patch.merged_sec_idx].out_file_off + patch.out_byte_off;
        if patch.is_64bit {
            out[pos..pos + 8].copy_from_slice(&patch.new_val.to_le_bytes());
        } else {
            out[pos..pos + 4].copy_from_slice(&(patch.new_val as u32).to_le_bytes());
        }
    }

    // 6. Write GPU-remapped `relocation_info` arrays
    for (m_idx, msec) in merged_sections.iter().enumerate() {
        let (r_start, r_end) = sec_reloc_ranges[m_idx];
        let mut dst_pos = msec.out_reloff;
        for &[r_addr, r_word] in &remapped_relocs[r_start..r_end] {
            out[dst_pos..dst_pos + 4].copy_from_slice(&r_addr.to_le_bytes());
            out[dst_pos + 4..dst_pos + 8].copy_from_slice(&r_word.to_le_bytes());
            dst_pos += 8;
        }
    }

    // 7. Write 3-bucket `nlist_64` symbol table + string table
    let mut sym_pos = symoff;
    for (idx, s) in local_syms
        .iter()
        .chain(extdef_syms.iter())
        .chain(undef_syms.iter())
        .enumerate()
    {
        out[sym_pos..sym_pos + 4].copy_from_slice(&sym_strx[idx].to_le_bytes());
        out[sym_pos + 4] = s.n_type;
        out[sym_pos + 5] = s.n_sect;
        out[sym_pos + 6..sym_pos + 8].copy_from_slice(&s.n_desc.to_le_bytes());
        out[sym_pos + 8..sym_pos + 16].copy_from_slice(&s.n_value.to_le_bytes());
        sym_pos += 16;
    }
    out[stroff..stroff + strsize].copy_from_slice(&strtab);

    let assemble_ms = t_asm.elapsed().as_secs_f64() * 1000.0;
    let total_elapsed_ms = t_total.elapsed().as_secs_f64() * 1000.0;

    let report = GpuPrelinkReport {
        ok: true,
        gpu_backend_used: backend_tag.to_string(),
        input_files_count: raw_objects.len(),
        object_members_merged: objs.len(),
        input_total_bytes,
        output_bytes: out.len(),
        merged_sections_count: merged_sections.len(),
        total_relocations_remapped: remapped_relocs.len(),
        cstring_bytes_before,
        cstring_bytes_after,
        cstring_bytes_saved: cstring_bytes_before.saturating_sub(cstring_bytes_after),
        local_symbols_count: n_local as usize,
        extdef_symbols_count: n_extdef as usize,
        undef_symbols_count: n_undef as usize,
        common_symbols_coalesced,
        weak_defs_coalesced,
        parse_ms,
        dedup_and_layout_ms,
        gpu_reloc_ms,
        assemble_ms,
        total_elapsed_ms,
        output_path: String::new(),
    };
    Ok((out, report))
}

pub fn run_gpu_prelink(cfg: &GpuPrelinkConfig) -> Result<GpuPrelinkReport, String> {
    if cfg.inputs.is_empty() {
        return Err("gpu-prelink requires at least 1 input `.o` or `.a` file".to_string());
    }
    let pref = GpuBackendPref::parse_str(&cfg.gpu_backend)?;
    let (members, raw_disk_bytes) = unpack_objects_and_archives(&cfg.inputs)?;
    if members.is_empty() {
        return Err("No arm64 MH_OBJECT members found in gpu-prelink inputs".to_string());
    }
    let (merged_bytes, mut rep) = gpu_prelink_macho_objects_in_memory(&members, pref)?;
    rep.input_files_count = cfg.inputs.len();
    rep.input_total_bytes = raw_disk_bytes;
    if let Some(parent) = cfg.output.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating output dir {}: {e}", parent.display()))?;
        }
    }
    fs::write(&cfg.output, &merged_bytes)
        .map_err(|e| format!("Failed writing prelinked Mach-O {}: {e}", cfg.output.display()))?;
    rep.output_path = cfg.output.to_string_lossy().into_owned();
    Ok(rep)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_synthetic_macho_obj(
        fn_name: &str,
        callee_undef: Option<&str>,
        cstr_lit: &str,
        is_weak: bool,
        objc_flags: Option<u32>,
    ) -> Vec<u8> {
        // Minimal valid arm64 MH_OBJECT with __TEXT,__text + __TEXT,__cstring (+ optional __DATA,__objc_imageinfo)
        let code: [u8; 16] = [
            0x00, 0x00, 0x00, 0x90, // adrp x0, cstr@PAGE
            0x00, 0x00, 0x00, 0x91, // add  x0, x0, cstr@PAGEOFF
            0x00, 0x00, 0x00, 0x94, // bl   callee (or nop)
            0xC0, 0x03, 0x5F, 0xD6, // ret
        ];
        let mut cstr = cstr_lit.as_bytes().to_vec();
        cstr.push(0);

        let has_objc = objc_flags.is_some();
        let nsects = if has_objc { 3usize } else { 2usize };
        let seg_cmdsz = 72 + nsects * 80;
        let sizeofcmds = seg_cmdsz + 24 + 24; // LC_SEGMENT_64 + LC_BUILD_VERSION + LC_SYMTAB
        let text_off = align_up(32 + sizeofcmds, 16);
        let cstr_off = text_off + code.len();
        let objc_off = cstr_off + cstr.len();
        let end_data = if has_objc { objc_off + 8 } else { objc_off };
        let reloc_off = align_up(end_data, 4);

        // Relocs on __text: PAGE21(l_.str=0), PAGEOFF12(l_.str=0), optional BRANCH26(callee=2)
        let nreloc = if callee_undef.is_some() { 3usize } else { 2usize };
        let symoff = align_up(reloc_off + nreloc * 8, 8);
        let nsyms = if callee_undef.is_some() { 3usize } else { 2usize };
        let stroff = symoff + nsyms * 16;

        let mut strtab = vec![0u8];
        let strx_cstr = strtab.len() as u32;
        strtab.extend_from_slice(b"l_.str\0");
        let strx_fn = strtab.len() as u32;
        strtab.extend_from_slice(fn_name.as_bytes());
        strtab.push(0);
        let strx_callee = if let Some(c) = callee_undef {
            let o = strtab.len() as u32;
            strtab.extend_from_slice(c.as_bytes());
            strtab.push(0);
            o
        } else {
            0
        };
        while (strtab.len() & 7) != 0 {
            strtab.push(0);
        }

        let total = stroff + strtab.len();
        let mut b = vec![0u8; total];
        b[0..4].copy_from_slice(&MH_MAGIC_64.to_le_bytes());
        b[4..8].copy_from_slice(&CPU_TYPE_ARM64.to_le_bytes());
        b[12..16].copy_from_slice(&MH_OBJECT.to_le_bytes());
        b[16..20].copy_from_slice(&3u32.to_le_bytes());
        b[20..24].copy_from_slice(&(sizeofcmds as u32).to_le_bytes());
        b[24..28].copy_from_slice(&MH_SUBSECTIONS_VIA_SYMBOLS.to_le_bytes());

        let vmsz = (end_data - text_off) as u64;
        let mut lc = 32usize;
        b[lc..lc + 4].copy_from_slice(&LC_SEGMENT_64.to_le_bytes());
        b[lc + 4..lc + 8].copy_from_slice(&(seg_cmdsz as u32).to_le_bytes());
        b[lc + 32..lc + 40].copy_from_slice(&vmsz.to_le_bytes());
        b[lc + 40..lc + 48].copy_from_slice(&(text_off as u64).to_le_bytes());
        b[lc + 48..lc + 56].copy_from_slice(&vmsz.to_le_bytes());
        b[lc + 56..lc + 60].copy_from_slice(&7u32.to_le_bytes());
        b[lc + 60..lc + 64].copy_from_slice(&7u32.to_le_bytes());
        b[lc + 64..lc + 68].copy_from_slice(&(nsects as u32).to_le_bytes());
        lc += 72;

        // sect 1: __TEXT,__text
        b[lc..lc + 16].copy_from_slice(&pad_fixed16("__text"));
        b[lc + 16..lc + 32].copy_from_slice(&pad_fixed16("__TEXT"));
        b[lc + 32..lc + 40].copy_from_slice(&0u64.to_le_bytes());
        b[lc + 40..lc + 48].copy_from_slice(&(code.len() as u64).to_le_bytes());
        b[lc + 48..lc + 52].copy_from_slice(&(text_off as u32).to_le_bytes());
        b[lc + 52..lc + 56].copy_from_slice(&2u32.to_le_bytes());
        b[lc + 56..lc + 60].copy_from_slice(&(reloc_off as u32).to_le_bytes());
        b[lc + 60..lc + 64].copy_from_slice(&(nreloc as u32).to_le_bytes());
        b[lc + 64..lc + 68].copy_from_slice(&0x8000_0400u32.to_le_bytes());
        lc += 80;

        // sect 2: __TEXT,__cstring
        let cstr_vm = code.len() as u64;
        b[lc..lc + 16].copy_from_slice(&pad_fixed16("__cstring"));
        b[lc + 16..lc + 32].copy_from_slice(&pad_fixed16("__TEXT"));
        b[lc + 32..lc + 40].copy_from_slice(&cstr_vm.to_le_bytes());
        b[lc + 40..lc + 48].copy_from_slice(&(cstr.len() as u64).to_le_bytes());
        b[lc + 48..lc + 52].copy_from_slice(&(cstr_off as u32).to_le_bytes());
        b[lc + 64..lc + 68].copy_from_slice(&S_CSTRING_LITERALS.to_le_bytes());
        lc += 80;

        if let Some(_fl) = objc_flags {
            let objc_vm = (code.len() + cstr.len()) as u64;
            b[lc..lc + 16].copy_from_slice(&pad_fixed16("__objc_imageinfo"));
            b[lc + 16..lc + 32].copy_from_slice(&pad_fixed16("__DATA"));
            b[lc + 32..lc + 40].copy_from_slice(&objc_vm.to_le_bytes());
            b[lc + 40..lc + 48].copy_from_slice(&8u64.to_le_bytes());
            b[lc + 48..lc + 52].copy_from_slice(&(objc_off as u32).to_le_bytes());
            lc += 80;
        }

        // LC_BUILD_VERSION (macOS 14.0)
        b[lc..lc + 4].copy_from_slice(&LC_BUILD_VERSION.to_le_bytes());
        b[lc + 4..lc + 8].copy_from_slice(&24u32.to_le_bytes());
        b[lc + 8..lc + 12].copy_from_slice(&1u32.to_le_bytes());
        b[lc + 12..lc + 16].copy_from_slice(&0x000E_0000u32.to_le_bytes());
        b[lc + 16..lc + 20].copy_from_slice(&0x000E_0000u32.to_le_bytes());
        lc += 24;

        // LC_SYMTAB
        b[lc..lc + 4].copy_from_slice(&LC_SYMTAB.to_le_bytes());
        b[lc + 4..lc + 8].copy_from_slice(&24u32.to_le_bytes());
        b[lc + 8..lc + 12].copy_from_slice(&(symoff as u32).to_le_bytes());
        b[lc + 12..lc + 16].copy_from_slice(&(nsyms as u32).to_le_bytes());
        b[lc + 16..lc + 20].copy_from_slice(&(stroff as u32).to_le_bytes());
        b[lc + 20..lc + 24].copy_from_slice(&(strtab.len() as u32).to_le_bytes());

        b[text_off..text_off + code.len()].copy_from_slice(&code);
        b[cstr_off..cstr_off + cstr.len()].copy_from_slice(&cstr);
        if let Some(fl) = objc_flags {
            b[objc_off..objc_off + 4].copy_from_slice(&0u32.to_le_bytes());
            b[objc_off + 4..objc_off + 8].copy_from_slice(&fl.to_le_bytes());
        }

        // Relocs
        let pack_r = |addr: u32, sym: u32, pcrel: u32, len: u32, ext: u32, rtype: u32| -> [u8; 8] {
            let mut o = [0u8; 8];
            o[0..4].copy_from_slice(&addr.to_le_bytes());
            let w = (sym & 0x00FF_FFFF)
                | (pcrel << 24)
                | (len << 25)
                | (ext << 27)
                | (rtype << 28);
            o[4..8].copy_from_slice(&w.to_le_bytes());
            o
        };
        b[reloc_off..reloc_off + 8].copy_from_slice(&pack_r(0, 0, 1, 2, 1, 3)); // PAGE21 -> sym 0
        b[reloc_off + 8..reloc_off + 16].copy_from_slice(&pack_r(4, 0, 0, 2, 1, 4)); // PAGEOFF12 -> sym 0
        if callee_undef.is_some() {
            b[reloc_off + 16..reloc_off + 24].copy_from_slice(&pack_r(8, 2, 1, 2, 1, 2)); // BRANCH26 -> sym 2
        }

        // Syms: [0]=l_.str (local sect 2), [1]=fn_name (ext sect 1), [2]=callee (undef)
        b[symoff..symoff + 4].copy_from_slice(&strx_cstr.to_le_bytes());
        b[symoff + 4] = N_SECT;
        b[symoff + 5] = 2;
        b[symoff + 8..symoff + 16].copy_from_slice(&cstr_vm.to_le_bytes());

        b[symoff + 16..symoff + 20].copy_from_slice(&strx_fn.to_le_bytes());
        b[symoff + 20] = N_SECT | N_EXT;
        b[symoff + 21] = 1;
        if is_weak {
            b[symoff + 22..symoff + 24].copy_from_slice(&N_WEAK_DEF.to_le_bytes());
        }

        if callee_undef.is_some() {
            b[symoff + 32..symoff + 36].copy_from_slice(&strx_callee.to_le_bytes());
            b[symoff + 36] = N_UNDF | N_EXT;
        }

        b[stroff..stroff + strtab.len()].copy_from_slice(&strtab);
        b
    }

    #[test]
    fn test_gpu_prelink_dedups_cstrings_merges_objc_flags_and_coalesces_weak_symbols() {
        let o1 = build_synthetic_macho_obj(
            "_entry_a",
            Some("_entry_b"),
            "shared_apple_cross_literal",
            false,
            Some(0x40),
        );
        let o2 = build_synthetic_macho_obj(
            "_entry_b",
            Some("_external_printf"),
            "shared_apple_cross_literal",
            false,
            Some(0x0501_0700),
        );
        let o3 = build_synthetic_macho_obj(
            "_weak_inline_fn",
            None,
            "shared_apple_cross_literal",
            true,
            None,
        );
        let o4 = build_synthetic_macho_obj(
            "_weak_inline_fn",
            None,
            "unique_tail_literal",
            true,
            None,
        );

        let inputs = vec![
            ("o1.o".to_string(), o1),
            ("o2.o".to_string(), o2),
            ("o3.o".to_string(), o3),
            ("o4.o".to_string(), o4),
        ];

        let (merged_cpu, rep_cpu) =
            gpu_prelink_macho_objects_in_memory(&inputs, GpuBackendPref::Cpu)
                .expect("CPU prelink failed");
        assert!(rep_cpu.ok);
        assert_eq!(rep_cpu.object_members_merged, 4);
        // 3 copies of "shared_apple_cross_literal\0" (27B each) deduplicated down to 1 copy!
        assert_eq!(rep_cpu.cstring_bytes_saved, 54);
        assert_eq!(rep_cpu.weak_defs_coalesced, 1);
        // _entry_b resolved internally -> only _external_printf remains undefined!
        assert_eq!(rep_cpu.undef_symbols_count, 1);
        assert_eq!(rep_cpu.extdef_symbols_count, 3); // _entry_a, _entry_b, _weak_inline_fn

        // Parse back merged MH_OBJECT and verify __objc_imageinfo bitwise-OR = 0x0501_0740 & strict 8 bytes!
        let parsed = parse_single_macho_object("merged.o".to_string(), merged_cpu.clone())
            .expect("Merged MH_OBJECT parse failed");
        let objc_sec = parsed
            .sections
            .iter()
            .find(|s| s.sectname == "__objc_imageinfo")
            .unwrap();
        assert_eq!(objc_sec.size, 8);
        let merged_flags = rd_u32(&parsed.raw, objc_sec.in_file_off + 4).unwrap();
        assert_eq!(merged_flags, 0x0501_0740);

        // If Vulkan is available on this host, assert 100% byte-for-byte deterministic parity between GPU & CPU!
        if GpuEngine::global()
            .probe_report(GpuBackendPref::Auto)
            .vulkan_available
        {
            let (merged_vk, rep_vk) =
                gpu_prelink_macho_objects_in_memory(&inputs, GpuBackendPref::Vulkan)
                    .expect("Vulkan GPU prelink failed");
            assert!(rep_vk.gpu_backend_used.contains("vulkan"));
            assert_eq!(merged_vk, merged_cpu);
        }
    }
}
