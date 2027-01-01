// SPDX-License-Identifier: Apache-2.0
//! Pure-Rust Zero-Dependency Apple Ad-hoc Code Signing Engine (`codesign-adhoc`).
//!
//! Signs thin 64-bit (`MH_MAGIC_64`) and Universal2 Fat (`FAT_MAGIC` / `FAT_MAGIC_64`)
//! Mach-O binaries and Apple bundles (`.app`, `.framework`, `.appex`, `.bundle`, `.xpc`,
//! `.plugin`, `.vst3`, `.clap`) bottom-up with zero external C or CLI dependencies:
//! - Automatic F24 `LC_SYMTAB.stroff` 8-byte alignment + `LC_CODE_SIGNATURE` 16-byte alignment
//! - Apple `CSMAGIC_EMBEDDED_SIGNATURE` (`0xFADE0CC0`) SuperBlob containing:
//!   - `CSMAGIC_CODEDIRECTORY` (`0xFADE0C02`, v`0x20400`, SHA-256 `hashType=2`, `pageSize=12`,
//!     `CS_ADHOC` `0x2` | optional `CS_RUNTIME` `0x10000`, `execSegBase`/`execSegLimit`/`execSegFlags`,
//!     special slots `-1` `Info.plist`, `-2` requirements, `-3` `CodeResources`,
//!     `-5` XML entitlements, `-7` DER entitlements)
//!   - `CSMAGIC_REQUIREMENTS` (`0xFADE0C01`)
//!   - `CSMAGIC_EMBEDDED_ENTITLEMENTS` (`0xFADE7171`)
//!   - Pure-Rust ASN.1 `CSMAGIC_EMBEDDED_DER_ENTITLEMENTS` (`0xFADE7172`) for iOS 15+/27 AMFI
//!   - Empty `CSMAGIC_BLOBWRAPPER` (`0xFADE0B01`, slot `0x10000`)
//! - Standard `_CodeSignature/CodeResources` XML plist (`files` SHA-1, `files2` SHA-256,
//!   `rules` and `rules2`).

use crate::certs::sha1_digest;
use crate::entitlements::{parse_xml_plist, PlistVal};
#[cfg(not(target_arch = "wasm32"))]
use core_macho::constants::build_rayon_pool;
use core_macho::constants::canonicalize_clean;
use core_macho::framework_symlinks::scan_framework_symlinks;
use core_macho::macho::{
    align_macho64_linkedit_stroff_bytes, AR_MAGIC, CPU_TYPE_ARM64, CPU_TYPE_ARM64_32,
    CSMAGIC_CODEDIRECTORY, CSMAGIC_EMBEDDED_ENTITLEMENTS, CSMAGIC_EMBEDDED_SIGNATURE,
    CSSLOT_CODEDIRECTORY, CSSLOT_ENTITLEMENTS, FAT_MAGIC, FAT_MAGIC_64, MH_EXECUTE, MH_MAGIC_64,
};
#[cfg(not(target_arch = "wasm32"))]
use rayon::prelude::*;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;
use walkdir::WalkDir;

const MH_CIGAM_64: u32 = 0xCFFA_EDFE;
const LC_SEGMENT_64: u32 = 0x19;
const LC_CODE_SIGNATURE: u32 = 0x1D;
const LC_SYMTAB: u32 = 0x02;
const LC_DYSYMTAB: u32 = 0x0B;
const LC_DYLD_INFO: u32 = 0x22;
const LC_DYLD_INFO_ONLY: u32 = 0x8000_0022;
const LC_FUNCTION_STARTS: u32 = 0x26;
const LC_DATA_IN_CODE: u32 = 0x29;
const LC_DYLIB_CODE_SIGN_DRS: u32 = 0x2B;
const LC_LINKER_OPTIMIZATION_HINT: u32 = 0x2E;
const LC_DYLD_EXPORTS_TRIE: u32 = 0x8000_0033;
const LC_DYLD_CHAINED_FIXUPS: u32 = 0x8000_0034;

pub const CSMAGIC_REQUIREMENTS: u32 = 0xFADE_0C01;
pub const CSMAGIC_EMBEDDED_DER_ENTITLEMENTS: u32 = 0xFADE_7172;
pub const CSMAGIC_BLOBWRAPPER: u32 = 0xFADE_0B01;

pub const CSSLOT_REQUIREMENTS: u32 = 2;
pub const CSSLOT_ENTITLEMENTS_DER: u32 = 7;
pub const CSSLOT_SIGNATURESLOT: u32 = 0x10000;

pub const CS_ADHOC: u32 = 0x0000_0002;
pub const CS_RUNTIME: u32 = 0x0001_0000;

const CS_HASHTYPE_SHA256: u8 = 2;
const CS_HASH_SIZE_SHA256: u8 = 32;
const CS_PAGE_SIZE_SHIFT: u8 = 12;
const CS_PAGE_SIZE: usize = 1 << CS_PAGE_SIZE_SHIFT;
const CD_VERSION: u32 = 0x0002_0400;
const CD_HEADER_SIZE: usize = 88;

const CS_EXECSEG_MAIN_BINARY: u64 = 0x1;
const CS_EXECSEG_ALLOW_UNSIGNED: u64 = 0x10;
const CS_EXECSEG_DEBUGGER: u64 = 0x20;
const CS_EXECSEG_JIT: u64 = 0x40;
const CS_EXECSEG_SKIP_LV: u64 = 0x80;

#[derive(Debug, Clone, Default)]
pub struct CodesignAdhocConfig {
    pub target_path: PathBuf,
    pub identifier: Option<String>,
    pub entitlements_xml_file: Option<PathBuf>,
    pub extension_entitlements: std::collections::BTreeMap<String, PathBuf>,
    pub hardened_runtime: bool,
    pub deep: bool,
    pub p12_file: Option<PathBuf>,
    pub p12_password_file: Option<PathBuf>,
    pub p12_password: Option<String>,
    pub cert_sha1: Option<String>,
}

pub const PKCS12_FALLBACK_PREFIX: &str = "PKCS12_FALLBACK_RCODESIGN:";

#[derive(Debug, Clone, Serialize)]
pub struct SignedTargetInfo {
    pub path: String,
    pub identifier: String,
    pub slices: usize,
    pub is_universal: bool,
    pub has_entitlements: bool,
    pub has_der_entitlements: bool,
    pub hardened_runtime: bool,
}

#[derive(Debug, Serialize)]
pub struct CodesignAdhocReport {
    pub ok: bool,
    pub signed_targets: Vec<SignedTargetInfo>,
    pub code_resources: String,
    pub elapsed_ms: f64,
}

#[inline]
fn align_up(val: u64, align: u64) -> u64 {
    if align <= 1 {
        return val;
    }
    let rem = val % align;
    if rem == 0 {
        val
    } else {
        val + (align - rem)
    }
}

#[inline]
fn page_size_for_cputype(cputype: u32) -> u64 {
    if matches!(cputype, CPU_TYPE_ARM64 | CPU_TYPE_ARM64_32) {
        16384
    } else {
        4096
    }
}

#[inline]
fn read_u32(buf: &[u8], off: usize, be: bool) -> u32 {
    let b: [u8; 4] = buf[off..off + 4].try_into().unwrap();
    if be {
        u32::from_be_bytes(b)
    } else {
        u32::from_le_bytes(b)
    }
}

#[inline]
fn read_u64(buf: &[u8], off: usize, be: bool) -> u64 {
    let b: [u8; 8] = buf[off..off + 8].try_into().unwrap();
    if be {
        u64::from_be_bytes(b)
    } else {
        u64::from_le_bytes(b)
    }
}

#[inline]
fn write_u32(buf: &mut [u8], off: usize, val: u32, be: bool) {
    let b = if be {
        val.to_be_bytes()
    } else {
        val.to_le_bytes()
    };
    buf[off..off + 4].copy_from_slice(&b);
}

#[inline]
fn write_u64(buf: &mut [u8], off: usize, val: u64, be: bool) {
    let b = if be {
        val.to_be_bytes()
    } else {
        val.to_le_bytes()
    };
    buf[off..off + 8].copy_from_slice(&b);
}

fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(data);
    let res = h.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&res);
    out
}

// ---------------------------------------------------------------------------
// Pure-Rust RFC 4648 Base64 encode & decode (zero dependencies)
// ---------------------------------------------------------------------------

const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let mut i = 0;
    while i < input.len() {
        let b0 = input[i] as u32;
        let b1 = if i + 1 < input.len() {
            input[i + 1] as u32
        } else {
            0
        };
        let b2 = if i + 2 < input.len() {
            input[i + 2] as u32
        } else {
            0
        };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(B64_TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if i + 1 < input.len() {
            out.push(B64_TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if i + 2 < input.len() {
            out.push(B64_TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        i += 3;
    }
    out
}

fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    let mut vals: Vec<u8> = Vec::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            vals.push(0xFF);
            continue;
        }
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err(format!("Invalid base64 byte 0x{b:02x}")),
        };
        vals.push(v);
    }
    if vals.len() % 4 != 0 {
        return Err("Base64 payload length is not a multiple of 4".to_string());
    }
    let mut out = Vec::with_capacity((vals.len() / 4) * 3);
    for chunk in vals.chunks_exact(4) {
        if chunk[0] == 0xFF || chunk[1] == 0xFF {
            return Err("Invalid base64 padding".to_string());
        }
        out.push((chunk[0] << 2) | (chunk[1] >> 4));
        if chunk[2] != 0xFF {
            out.push((chunk[1] << 4) | (chunk[2] >> 2));
            if chunk[3] != 0xFF {
                out.push((chunk[2] << 6) | chunk[3]);
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Pure-Rust Apple ASN.1 DER Entitlements Encoder (`CSMAGIC_EMBEDDED_DER_ENTITLEMENTS`)
// ---------------------------------------------------------------------------

fn encode_der_tlv(tag: u8, payload: &[u8]) -> Vec<u8> {
    let len = payload.len();
    let mut out = Vec::with_capacity(1 + 5 + len);
    out.push(tag);
    if len < 0x80 {
        out.push(len as u8);
    } else if len <= 0xFF {
        out.push(0x81);
        out.push(len as u8);
    } else if len <= 0xFFFF {
        out.push(0x82);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else if len <= 0xFF_FFFF {
        out.push(0x83);
        let b = (len as u32).to_be_bytes();
        out.extend_from_slice(&b[1..4]);
    } else {
        out.push(0x84);
        out.extend_from_slice(&(len as u32).to_be_bytes());
    }
    out.extend_from_slice(payload);
    out
}

fn encode_der_integer(n: i64) -> Vec<u8> {
    let be = n.to_be_bytes();
    let mut start = 0usize;
    while start + 1 < be.len() {
        let cur = be[start];
        let nxt = be[start + 1];
        if (cur == 0x00 && (nxt & 0x80) == 0) || (cur == 0xFF && (nxt & 0x80) != 0) {
            start += 1;
        } else {
            break;
        }
    }
    encode_der_tlv(0x02, &be[start..])
}

fn encode_der_dict(entries: &[(String, PlistVal)]) -> Result<Vec<u8>, String> {
    let mut sorted: Vec<&(String, PlistVal)> = entries.iter().collect();
    sorted.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut body = Vec::new();
    for (k, v) in sorted {
        let mut pair = encode_der_tlv(0x0C, k.as_bytes());
        pair.extend_from_slice(&encode_der_plist_val(v)?);
        body.extend_from_slice(&encode_der_tlv(0x30, &pair));
    }
    // Apple AMFI dictionary tag: [CONTEXT 16] CONSTRUCTED = 0x80 | 0x20 | 0x10 = 0xB0
    Ok(encode_der_tlv(0xB0, &body))
}

fn encode_der_plist_val(val: &PlistVal) -> Result<Vec<u8>, String> {
    match val {
        PlistVal::Bool(b) => Ok(encode_der_tlv(0x01, &[if *b { 0xFF } else { 0x00 }])),
        PlistVal::Integer(n) => Ok(encode_der_integer(*n)),
        PlistVal::String(s) => Ok(encode_der_tlv(0x0C, s.as_bytes())),
        PlistVal::Real(r) => Ok(encode_der_tlv(0x0C, r.as_bytes())),
        PlistVal::Date(d) => Ok(encode_der_tlv(0x0C, d.as_bytes())),
        PlistVal::Data(b64) => {
            let raw = base64_decode(b64)?;
            Ok(encode_der_tlv(0x04, &raw))
        }
        PlistVal::Array(items) => {
            let mut body = Vec::new();
            for it in items {
                body.extend_from_slice(&encode_der_plist_val(it)?);
            }
            Ok(encode_der_tlv(0x30, &body))
        }
        PlistVal::Dict(entries) => encode_der_dict(entries),
    }
}

/// Encode XML entitlements plist into Apple AMFI ASN.1 DER payload
/// (`[APPLICATION 16] { INTEGER 1, [CONTEXT 16] { SEQUENCE { UTF8String, Value }... } }`).
pub fn encode_entitlements_der(xml: &str) -> Result<Vec<u8>, String> {
    let parsed = parse_xml_plist(xml)?;
    let entries = parsed
        .as_dict()
        .ok_or_else(|| "Entitlements plist root must be a <dict>".to_string())?;
    let mut inner = encode_der_integer(1);
    inner.extend_from_slice(&encode_der_dict(entries)?);
    // [APPLICATION 16] CONSTRUCTED = 0x40 | 0x20 | 0x10 = 0x70
    Ok(encode_der_tlv(0x70, &inner))
}

fn exec_seg_flags_from_entitlements(filetype: u32, ent_xml: Option<&str>) -> u64 {
    let mut flags: u64 = if filetype == MH_EXECUTE {
        CS_EXECSEG_MAIN_BINARY
    } else {
        0
    };
    if let Some(xml) = ent_xml {
        if let Ok(parsed) = parse_xml_plist(xml) {
            let is_true = |key: &str| {
                matches!(parsed.dict_get(key), Some(PlistVal::Bool(true)))
            };
            if is_true("com.apple.security.cs.allow-jit") {
                flags |= CS_EXECSEG_JIT;
            }
            if is_true("com.apple.security.cs.allow-unsigned-executable-memory") {
                flags |= CS_EXECSEG_ALLOW_UNSIGNED;
            }
            if is_true("com.apple.security.cs.debugger") {
                flags |= CS_EXECSEG_DEBUGGER;
            }
            if is_true("com.apple.security.cs.disable-library-validation") {
                flags |= CS_EXECSEG_SKIP_LV;
            }
        }
    }
    flags
}

// ---------------------------------------------------------------------------
// SuperBlob & CodeDirectory v0x20400 construction
// ---------------------------------------------------------------------------

struct PreparedSignatureBlobs {
    identifier: String,
    req_blob: Vec<u8>,
    xml_ent_blob: Option<Vec<u8>>,
    der_ent_blob: Option<Vec<u8>>,
    cms_blob: Vec<u8>,
    n_special_slots: usize,
    special_hashes: Vec<[u8; 32]>, // ordered slot -n_special_slots .. -1
    cd_flags: u32,
}

fn wrap_cs_blob(magic: u32, payload: &[u8]) -> Vec<u8> {
    let total = 8 + payload.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&magic.to_be_bytes());
    out.extend_from_slice(&(total as u32).to_be_bytes());
    out.extend_from_slice(payload);
    out
}

fn prepare_signature_blobs(
    identifier: &str,
    info_plist: Option<&[u8]>,
    code_resources: Option<&[u8]>,
    entitlements_xml: Option<&str>,
    hardened_runtime: bool,
) -> Result<PreparedSignatureBlobs, String> {
    // Empty RequirementsSet blob: magic 0xFADE0C01, length 12, count 0
    let req_blob = wrap_cs_blob(CSMAGIC_REQUIREMENTS, &0u32.to_be_bytes());
    let cms_blob = wrap_cs_blob(CSMAGIC_BLOBWRAPPER, &[]);

    let (xml_ent_blob, der_ent_blob) = if let Some(xml) = entitlements_xml {
        let der_payload = encode_entitlements_der(xml)?;
        (
            Some(wrap_cs_blob(CSMAGIC_EMBEDDED_ENTITLEMENTS, xml.as_bytes())),
            Some(wrap_cs_blob(CSMAGIC_EMBEDDED_DER_ENTITLEMENTS, &der_payload)),
        )
    } else {
        (None, None)
    };

    let n_special_slots = if xml_ent_blob.is_some() {
        7usize
    } else if code_resources.is_some() {
        3usize
    } else {
        2usize
    };

    // Build special slot hashes in ascending memory order:
    // index 0 -> slot -n_special_slots, ..., index n-1 -> slot -1
    let mut special_hashes = Vec::with_capacity(n_special_slots);
    for slot_num in (1..=n_special_slots).rev() {
        let h = match slot_num {
            1 => info_plist.map(sha256_bytes).unwrap_or([0u8; 32]),
            2 => sha256_bytes(&req_blob),
            3 => code_resources.map(sha256_bytes).unwrap_or([0u8; 32]),
            5 => xml_ent_blob
                .as_deref()
                .map(sha256_bytes)
                .unwrap_or([0u8; 32]),
            7 => der_ent_blob
                .as_deref()
                .map(sha256_bytes)
                .unwrap_or([0u8; 32]),
            _ => [0u8; 32],
        };
        special_hashes.push(h);
    }

    let mut cd_flags = CS_ADHOC;
    if hardened_runtime {
        cd_flags |= CS_RUNTIME;
    }

    Ok(PreparedSignatureBlobs {
        identifier: identifier.to_string(),
        req_blob,
        xml_ent_blob,
        der_ent_blob,
        cms_blob,
        n_special_slots,
        special_hashes,
        cd_flags,
    })
}

impl PreparedSignatureBlobs {
    fn ident_bytes_len(&self) -> usize {
        self.identifier.len() + 1
    }

    fn cd_hash_offset(&self) -> usize {
        CD_HEADER_SIZE + self.ident_bytes_len() + self.n_special_slots * (CS_HASH_SIZE_SHA256 as usize)
    }

    fn cd_length(&self, code_limit: u64) -> usize {
        let n_code_slots = (code_limit as usize).div_ceil(CS_PAGE_SIZE);
        self.cd_hash_offset() + n_code_slots * (CS_HASH_SIZE_SHA256 as usize)
    }

    fn blob_count(&self) -> usize {
        let mut count = 3; // CodeDirectory + Requirements + BlobWrapper(CMS)
        if self.xml_ent_blob.is_some() {
            count += 1;
        }
        if self.der_ent_blob.is_some() {
            count += 1;
        }
        count
    }

    fn superblob_length(&self, code_limit: u64) -> usize {
        let mut len = 12 + self.blob_count() * 8;
        len += self.cd_length(code_limit);
        len += self.req_blob.len();
        if let Some(ref b) = self.xml_ent_blob {
            len += b.len();
        }
        if let Some(ref b) = self.der_ent_blob {
            len += b.len();
        }
        len += self.cms_blob.len();
        len
    }

    fn build_superblob(
        &self,
        signed_prefix: &[u8],
        exec_seg_base: u64,
        exec_seg_limit: u64,
        exec_seg_flags: u64,
    ) -> Vec<u8> {
        let code_limit = signed_prefix.len() as u64;
        let n_code_slots = signed_prefix.len().div_ceil(CS_PAGE_SIZE);
        let hash_offset = self.cd_hash_offset();
        let cd_len = self.cd_length(code_limit);

        // Compute code page SHA-256 hashes (L1 GPU offload via CUDA/Vulkan when available, or 8 MiB rayon pool)
        #[cfg(not(target_arch = "wasm32"))]
        let gpu_pref = core_macho::gpu_runtime::GpuBackendPref::from_env();
        #[cfg(not(target_arch = "wasm32"))]
        let code_hashes: Vec<[u8; 32]> = if matches!(
            gpu_pref,
            core_macho::gpu_runtime::GpuBackendPref::Cuda
                | core_macho::gpu_runtime::GpuBackendPref::Vulkan
        ) || (gpu_pref == core_macho::gpu_runtime::GpuBackendPref::Auto
            && (n_code_slots >= 65_536
                || (n_code_slots >= 512 && core_macho::gpu_runtime::GpuEngine::is_global_warm()))
            && {
                let probe = core_macho::gpu_runtime::GpuEngine::global().probe_report(gpu_pref);
                probe.cuda_available || probe.vulkan_is_hardware_gpu
            })
        {
            core_macho::gpu_runtime::GpuEngine::global()
                .sha256_4k_pages(signed_prefix, gpu_pref)
                .0
        } else if n_code_slots >= 256 {
            let compute = || {
                (0..n_code_slots)
                    .into_par_iter()
                    .map(|page_idx| {
                        let start = page_idx * CS_PAGE_SIZE;
                        let end = (start + CS_PAGE_SIZE).min(signed_prefix.len());
                        sha256_bytes(&signed_prefix[start..end])
                    })
                    .collect()
            };
            if let Ok(pool) = build_rayon_pool(None) {
                pool.install(compute)
            } else {
                compute()
            }
        } else {
            (0..n_code_slots)
                .map(|page_idx| {
                    let start = page_idx * CS_PAGE_SIZE;
                    let end = (start + CS_PAGE_SIZE).min(signed_prefix.len());
                    sha256_bytes(&signed_prefix[start..end])
                })
                .collect()
        };
        #[cfg(target_arch = "wasm32")]
        let code_hashes: Vec<[u8; 32]> = (0..n_code_slots)
            .map(|page_idx| {
                let start = page_idx * CS_PAGE_SIZE;
                let end = (start + CS_PAGE_SIZE).min(signed_prefix.len());
                sha256_bytes(&signed_prefix[start..end])
            })
            .collect();

        // Assemble CodeDirectory v0x20400 (88-byte big-endian header)
        let mut cd = Vec::with_capacity(cd_len);
        cd.extend_from_slice(&CSMAGIC_CODEDIRECTORY.to_be_bytes()); // 0..4 magic
        cd.extend_from_slice(&(cd_len as u32).to_be_bytes()); // 4..8 length
        cd.extend_from_slice(&CD_VERSION.to_be_bytes()); // 8..12 version
        cd.extend_from_slice(&self.cd_flags.to_be_bytes()); // 12..16 flags
        cd.extend_from_slice(&(hash_offset as u32).to_be_bytes()); // 16..20 hashOffset
        cd.extend_from_slice(&(CD_HEADER_SIZE as u32).to_be_bytes()); // 20..24 identOffset
        cd.extend_from_slice(&(self.n_special_slots as u32).to_be_bytes()); // 24..28 nSpecialSlots
        cd.extend_from_slice(&(n_code_slots as u32).to_be_bytes()); // 28..32 nCodeSlots
        let (code_limit_32, code_limit_64) = if code_limit <= u32::MAX as u64 {
            (code_limit as u32, 0u64)
        } else {
            (0u32, code_limit)
        };
        cd.extend_from_slice(&code_limit_32.to_be_bytes()); // 32..36 codeLimit
        cd.push(CS_HASH_SIZE_SHA256); // 36 hashSize
        cd.push(CS_HASHTYPE_SHA256); // 37 hashType
        cd.push(0); // 38 platform
        cd.push(CS_PAGE_SIZE_SHIFT); // 39 pageSize
        cd.extend_from_slice(&0u32.to_be_bytes()); // 40..44 spare2
        cd.extend_from_slice(&0u32.to_be_bytes()); // 44..48 scatterOffset
        cd.extend_from_slice(&0u32.to_be_bytes()); // 48..52 teamOffset
        cd.extend_from_slice(&0u32.to_be_bytes()); // 52..56 spare3
        cd.extend_from_slice(&code_limit_64.to_be_bytes()); // 56..64 codeLimit64
        cd.extend_from_slice(&exec_seg_base.to_be_bytes()); // 64..72 execSegBase
        cd.extend_from_slice(&exec_seg_limit.to_be_bytes()); // 72..80 execSegLimit
        cd.extend_from_slice(&exec_seg_flags.to_be_bytes()); // 80..88 execSegFlags
        debug_assert_eq!(cd.len(), CD_HEADER_SIZE);

        cd.extend_from_slice(self.identifier.as_bytes());
        cd.push(0);
        for sh in &self.special_hashes {
            cd.extend_from_slice(sh);
        }
        debug_assert_eq!(cd.len(), hash_offset);
        for ch in &code_hashes {
            cd.extend_from_slice(ch);
        }
        debug_assert_eq!(cd.len(), cd_len);

        let mut blobs: Vec<(u32, &[u8])> = Vec::with_capacity(self.blob_count());
        blobs.push((CSSLOT_CODEDIRECTORY, &cd));
        blobs.push((CSSLOT_REQUIREMENTS, &self.req_blob));
        if let Some(ref b) = self.xml_ent_blob {
            blobs.push((CSSLOT_ENTITLEMENTS, b));
        }
        if let Some(ref b) = self.der_ent_blob {
            blobs.push((CSSLOT_ENTITLEMENTS_DER, b));
        }
        blobs.push((CSSLOT_SIGNATURESLOT, &self.cms_blob));

        let sb_len = self.superblob_length(code_limit);
        let mut sb = Vec::with_capacity(sb_len);
        sb.extend_from_slice(&CSMAGIC_EMBEDDED_SIGNATURE.to_be_bytes());
        sb.extend_from_slice(&(sb_len as u32).to_be_bytes());
        sb.extend_from_slice(&(blobs.len() as u32).to_be_bytes());

        let mut cur_off = 12 + blobs.len() * 8;
        for &(slot, payload) in &blobs {
            sb.extend_from_slice(&slot.to_be_bytes());
            sb.extend_from_slice(&(cur_off as u32).to_be_bytes());
            cur_off += payload.len();
        }
        for &(_, payload) in &blobs {
            sb.extend_from_slice(payload);
        }
        debug_assert_eq!(sb.len(), sb_len);
        sb
    }
}

// ---------------------------------------------------------------------------
// Embedded `__TEXT,__info_plist` Extraction (Thin 64-bit & Universal2 Fat)
// ---------------------------------------------------------------------------

const MAX_EMBEDDED_INFO_PLIST_BYTES: u64 = 16 * 1024 * 1024;

fn extract_macho64_slice_info_plist(slice: &[u8]) -> Option<Vec<u8>> {
    if slice.len() < 32 {
        return None;
    }
    let raw_magic = u32::from_le_bytes(slice[0..4].try_into().ok()?);
    let be = match raw_magic {
        MH_MAGIC_64 => false,
        MH_CIGAM_64 => true,
        _ => return None,
    };

    let ncmds = read_u32(slice, 16, be);
    let sizeofcmds = read_u32(slice, 20, be) as usize;
    let cmd_end = 32usize.checked_add(sizeofcmds)?;
    if cmd_end > slice.len() {
        return None;
    }

    let mut pos = 32usize;
    for _ in 0..ncmds {
        if pos.checked_add(8)? > cmd_end {
            return None;
        }
        let cmd = read_u32(slice, pos, be);
        let cmdsize = read_u32(slice, pos + 4, be) as usize;
        if cmdsize < 8 || pos.checked_add(cmdsize)? > cmd_end {
            return None;
        }

        if cmd == LC_SEGMENT_64 && cmdsize >= 72 {
            let seg_raw = &slice[pos + 8..pos + 24];
            let seg_end = seg_raw.iter().position(|&b| b == 0).unwrap_or(16);
            let segname = std::str::from_utf8(&seg_raw[..seg_end]).unwrap_or("");
            if segname == "__TEXT" {
                let nsects = read_u32(slice, pos + 64, be) as usize;
                let max_sects = (cmdsize - 72) / 80;
                for s in 0..nsects.min(max_sects) {
                    let soff = pos + 72 + s * 80;
                    let sect_raw = &slice[soff..soff + 16];
                    let sect_end = sect_raw.iter().position(|&b| b == 0).unwrap_or(16);
                    let sectname = std::str::from_utf8(&sect_raw[..sect_end]).unwrap_or("");
                    let sseg_raw = &slice[soff + 16..soff + 32];
                    let sseg_end = sseg_raw.iter().position(|&b| b == 0).unwrap_or(16);
                    let ssegname = std::str::from_utf8(&sseg_raw[..sseg_end]).unwrap_or("");
                    if sectname == "__info_plist" && (ssegname == "__TEXT" || ssegname.is_empty()) {
                        let sect_size = read_u64(slice, soff + 40, be);
                        let sect_offset = read_u32(slice, soff + 48, be) as u64;
                        if sect_size == 0
                            || sect_offset == 0
                            || sect_size > MAX_EMBEDDED_INFO_PLIST_BYTES
                        {
                            return None;
                        }
                        let start = usize::try_from(sect_offset).ok()?;
                        let size = usize::try_from(sect_size).ok()?;
                        let end = start.checked_add(size)?;
                        if end <= slice.len() {
                            return Some(slice[start..end].to_vec());
                        }
                        return None;
                    }
                }
            }
        }
        pos += cmdsize;
    }
    None
}

/// Extract the raw `__TEXT,__info_plist` section bytes embedded in a thin 64-bit
/// Mach-O (`0xFEEDFACF` / `0xCFFAEDFE`) or Universal2 Fat (`0xCAFEBABE` / `0xCAFEBABF`)
/// binary, with strict bounds checking on headers, slices, and section ranges.
pub fn extract_macho_embedded_info_plist(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 8 || &data[..8] == AR_MAGIC {
        return None;
    }
    let be_magic = u32::from_be_bytes(data[0..4].try_into().ok()?);
    let le_magic = u32::from_le_bytes(data[0..4].try_into().ok()?);

    if matches!(be_magic, FAT_MAGIC | FAT_MAGIC_64) || matches!(le_magic, FAT_MAGIC | FAT_MAGIC_64)
    {
        let (fat_be, is_fat64) = if matches!(be_magic, FAT_MAGIC | FAT_MAGIC_64) {
            (true, be_magic == FAT_MAGIC_64)
        } else {
            (false, le_magic == FAT_MAGIC_64)
        };
        let nfat = read_u32(data, 4, fat_be) as usize;
        if nfat == 0 || nfat > 64 {
            return None;
        }
        let entry_sz = if is_fat64 { 32usize } else { 20usize };
        let header_end = 8usize.checked_add(nfat.checked_mul(entry_sz)?)?;
        if header_end > data.len() {
            return None;
        }
        for idx in 0..nfat {
            let eoff = 8 + idx * entry_sz;
            let (sl_off, sl_sz) = if is_fat64 {
                (read_u64(data, eoff + 8, fat_be), read_u64(data, eoff + 16, fat_be))
            } else {
                (
                    read_u32(data, eoff + 8, fat_be) as u64,
                    read_u32(data, eoff + 12, fat_be) as u64,
                )
            };
            let sl_end = sl_off.checked_add(sl_sz)?;
            if sl_end > data.len() as u64 {
                continue;
            }
            let start = usize::try_from(sl_off).ok()?;
            let end = usize::try_from(sl_end).ok()?;
            if let Some(plist) = extract_macho64_slice_info_plist(&data[start..end]) {
                return Some(plist);
            }
        }
        return None;
    }

    extract_macho64_slice_info_plist(data)
}

fn unescape_xml_entities_simple(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

/// Extract `<key>CFBundleIdentifier</key><string>...</string>` from raw XML
/// plist bytes (for example from `__TEXT,__info_plist`).
pub fn extract_plist_bundle_identifier(plist_bytes: &[u8]) -> Option<String> {
    let last = plist_bytes.iter().rposition(|&b| b != 0)?;
    let trimmed_bytes = &plist_bytes[..=last];
    let text = std::str::from_utf8(trimmed_bytes).ok()?;
    if let Ok(val) = parse_xml_plist(text) {
        if let Some(bid) = val
            .dict_get("CFBundleIdentifier")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            return Some(bid);
        }
    }

    // Fallback XML tag scan so plists containing tags outside the entitlements
    // subset (e.g. `<data>`, `<date>`, `<real>`) still resolve CFBundleIdentifier.
    let key_tag = "<key>CFBundleIdentifier</key>";
    let mut rest = text;
    while let Some(pos) = rest.find(key_tag) {
        let after_key = rest[pos + key_tag.len()..].trim_start();
        if let Some(after_open) = after_key.strip_prefix("<string>") {
            if let Some(close_pos) = after_open.find("</string>") {
                let raw_val = after_open[..close_pos].trim();
                let decoded = unescape_xml_entities_simple(raw_val);
                let final_val = decoded.trim().to_string();
                if !final_val.is_empty() {
                    return Some(final_val);
                }
            }
        }
        rest = &rest[pos + key_tag.len()..];
    }
    None
}

// ---------------------------------------------------------------------------
// Thin 64-bit & Universal2 Fat Mach-O Signing
// ---------------------------------------------------------------------------

struct MachO64Layout {
    be: bool,
    cputype: u32,
    filetype: u32,
    ncmds: u32,
    sizeofcmds: u32,
    text_fileoff: u64,
    text_filesize: u64,
    linkedit_pos: usize,
    linkedit_fileoff: u64,
    linkedit_filesize: u64,
    codesig_pos: Option<usize>,
    codesig_off: u64,
    codesig_size: u64,
    min_section_off: u64,
    max_other_linkedit_end: u64,
}

fn parse_macho64_layout(data: &[u8]) -> Result<MachO64Layout, String> {
    if data.len() < 32 {
        return Err("Mach-O slice smaller than 32-byte header".to_string());
    }
    let raw_magic = u32::from_le_bytes(data[0..4].try_into().unwrap());
    let be = match raw_magic {
        MH_MAGIC_64 => false,
        MH_CIGAM_64 => true,
        other => {
            return Err(format!(
                "Unsupported Mach-O magic 0x{other:08x} (only 64-bit Mach-O is supported)"
            ))
        }
    };

    let cputype = read_u32(data, 4, be);
    let filetype = read_u32(data, 12, be);
    let ncmds = read_u32(data, 16, be);
    let sizeofcmds = read_u32(data, 20, be);
    let cmd_end = 32usize.saturating_add(sizeofcmds as usize);
    if cmd_end > data.len() {
        return Err(format!(
            "Mach-O load commands end ({cmd_end}) exceeds slice length ({})",
            data.len()
        ));
    }

    let mut pos = 32usize;
    let mut text_fileoff = 0u64;
    let mut text_filesize = 0u64;
    let mut linkedit_pos: Option<usize> = None;
    let mut linkedit_fileoff = 0u64;
    let mut linkedit_filesize = 0u64;
    let mut codesig_pos: Option<usize> = None;
    let mut codesig_off = 0u64;
    let mut codesig_size = 0u64;
    let mut min_section_off = u64::MAX;
    let mut max_other_linkedit_end = 0u64;

    for _ in 0..ncmds {
        if pos + 8 > cmd_end {
            return Err("Truncated load command header".to_string());
        }
        let cmd = read_u32(data, pos, be);
        let cmdsize = read_u32(data, pos + 4, be) as usize;
        if cmdsize < 8 || pos + cmdsize > cmd_end {
            return Err(format!("Invalid load command size {cmdsize} at {pos}"));
        }

        if cmd == LC_SEGMENT_64 && cmdsize >= 72 {
            let name_raw = &data[pos + 8..pos + 24];
            let end = name_raw.iter().position(|&b| b == 0).unwrap_or(16);
            let segname = std::str::from_utf8(&name_raw[..end]).unwrap_or("");
            let fileoff = read_u64(data, pos + 40, be);
            let filesize = read_u64(data, pos + 48, be);
            let nsects = read_u32(data, pos + 64, be) as usize;
            if segname == "__TEXT" {
                text_fileoff = fileoff;
                text_filesize = filesize;
            } else if segname == "__LINKEDIT" {
                linkedit_pos = Some(pos);
                linkedit_fileoff = fileoff;
                linkedit_filesize = filesize;
            }
            for s in 0..nsects {
                let soff = pos + 72 + s * 80;
                if soff + 80 <= pos + cmdsize {
                    let sect_fileoff = read_u32(data, soff + 48, be) as u64;
                    let sect_size = read_u64(data, soff + 40, be);
                    if sect_fileoff > 0 && sect_size > 0 && sect_fileoff < min_section_off {
                        min_section_off = sect_fileoff;
                    }
                }
            }
        } else if cmd == LC_CODE_SIGNATURE && cmdsize >= 16 {
            codesig_pos = Some(pos);
            codesig_off = read_u32(data, pos + 8, be) as u64;
            codesig_size = read_u32(data, pos + 12, be) as u64;
        } else if cmd == LC_SYMTAB && cmdsize >= 24 {
            let symoff = read_u32(data, pos + 8, be) as u64;
            let nsyms = read_u32(data, pos + 12, be) as u64;
            let stroff = read_u32(data, pos + 16, be) as u64;
            let strsize = read_u32(data, pos + 20, be) as u64;
            if symoff > 0 && nsyms > 0 {
                max_other_linkedit_end = max_other_linkedit_end.max(symoff + nsyms * 16);
            }
            if stroff > 0 && strsize > 0 {
                max_other_linkedit_end = max_other_linkedit_end.max(stroff + strsize);
            }
        } else if cmd == LC_DYSYMTAB && cmdsize >= 80 {
            for (o_rel, n_rel, esz) in [
                (32usize, 36usize, 8u64),
                (40, 44, 56),
                (48, 52, 8),
                (56, 60, 4),
                (64, 68, 8),
                (72, 76, 8),
            ] {
                let off = read_u32(data, pos + o_rel, be) as u64;
                let cnt = read_u32(data, pos + n_rel, be) as u64;
                if off > 0 && cnt > 0 {
                    max_other_linkedit_end = max_other_linkedit_end.max(off + cnt * esz);
                }
            }
        } else if (cmd == LC_DYLD_INFO || cmd == LC_DYLD_INFO_ONLY) && cmdsize >= 48 {
            for (o_rel, s_rel) in [(8usize, 12usize), (16, 20), (24, 28), (32, 36), (40, 44)] {
                let off = read_u32(data, pos + o_rel, be) as u64;
                let sz = read_u32(data, pos + s_rel, be) as u64;
                if off > 0 && sz > 0 {
                    max_other_linkedit_end = max_other_linkedit_end.max(off + sz);
                }
            }
        } else if matches!(
            cmd,
            LC_FUNCTION_STARTS
                | LC_DATA_IN_CODE
                | LC_DYLIB_CODE_SIGN_DRS
                | LC_LINKER_OPTIMIZATION_HINT
                | LC_DYLD_EXPORTS_TRIE
                | LC_DYLD_CHAINED_FIXUPS
        ) && cmdsize >= 16
        {
            let off = read_u32(data, pos + 8, be) as u64;
            let sz = read_u32(data, pos + 12, be) as u64;
            if off > 0 && sz > 0 {
                max_other_linkedit_end = max_other_linkedit_end.max(off + sz);
            }
        }

        pos += cmdsize;
    }

    let linkedit_pos = linkedit_pos
        .ok_or_else(|| "Cannot ad-hoc sign Mach-O slice without __LINKEDIT segment".to_string())?;
    if min_section_off == u64::MAX {
        min_section_off = data.len() as u64;
    }

    Ok(MachO64Layout {
        be,
        cputype,
        filetype,
        ncmds,
        sizeofcmds,
        text_fileoff,
        text_filesize,
        linkedit_pos,
        linkedit_fileoff,
        linkedit_filesize,
        codesig_pos,
        codesig_off,
        codesig_size,
        min_section_off,
        max_other_linkedit_end,
    })
}

fn sign_macho64_slice(
    raw_slice: &[u8],
    identifier: &str,
    info_plist: Option<&[u8]>,
    code_resources: Option<&[u8]>,
    entitlements_xml: Option<&str>,
    hardened_runtime: bool,
) -> Result<Vec<u8>, String> {
    let mut buf = raw_slice.to_vec();
    let initial = parse_macho64_layout(&buf)?;

    // 1. Strip any existing trailing LC_CODE_SIGNATURE payload cleanly before re-aligning/signing
    if let Some(cs_pos) = initial.codesig_pos {
        if initial.codesig_size > 0
            && initial.codesig_off >= initial.linkedit_fileoff
            && initial.codesig_off >= initial.max_other_linkedit_end
            && (initial.codesig_off as usize) <= buf.len()
        {
            let new_end = initial.codesig_off as usize;
            buf.truncate(new_end);
            let stripped_le_fs = initial.codesig_off - initial.linkedit_fileoff;
            let page_sz = page_size_for_cputype(initial.cputype);
            write_u64(&mut buf, initial.linkedit_pos + 48, stripped_le_fs, initial.be);
            write_u64(
                &mut buf,
                initial.linkedit_pos + 32,
                align_up(stripped_le_fs, page_sz),
                initial.be,
            );
            write_u32(&mut buf, cs_pos + 8, new_end as u32, initial.be);
            write_u32(&mut buf, cs_pos + 12, 0, initial.be);
        }
    }

    // 2. Enforce F24 LC_SYMTAB.stroff 8-byte alignment before signing
    if let Some(aligned) = align_macho64_linkedit_stroff_bytes(&buf)? {
        buf = aligned;
    }

    let mut layout = parse_macho64_layout(&buf)?;

    // 3. Ensure LC_CODE_SIGNATURE load command exists (append if absent)
    let cs_cmd_pos = if let Some(existing_pos) = layout.codesig_pos {
        existing_pos
    } else {
        let insert_pos = 32usize + layout.sizeofcmds as usize;
        if (insert_pos + 16) as u64 > layout.min_section_off || insert_pos + 16 > buf.len() {
            return Err(format!(
                "Insufficient Mach-O header padding to insert LC_CODE_SIGNATURE (need {} <= {})",
                insert_pos + 16,
                layout.min_section_off
            ));
        }
        write_u32(&mut buf, insert_pos, LC_CODE_SIGNATURE, layout.be);
        write_u32(&mut buf, insert_pos + 4, 16, layout.be);
        write_u32(&mut buf, insert_pos + 8, 0, layout.be);
        write_u32(&mut buf, insert_pos + 12, 0, layout.be);
        layout.ncmds += 1;
        layout.sizeofcmds += 16;
        write_u32(&mut buf, 16, layout.ncmds, layout.be);
        write_u32(&mut buf, 20, layout.sizeofcmds, layout.be);
        insert_pos
    };

    // 4. Trim any stray trailing bytes beyond __LINKEDIT, then align codeLimit to 16 bytes
    let le_end = (layout.linkedit_fileoff + layout.linkedit_filesize) as usize;
    if le_end <= buf.len() && le_end >= layout.max_other_linkedit_end as usize {
        buf.truncate(le_end);
    }
    let cs_off = align_up(buf.len() as u64, 16);
    buf.resize(cs_off as usize, 0);

    // 5. Prepare deterministic SuperBlob sizes and finalize Mach-O headers BEFORE hashing page 0
    let prepared = prepare_signature_blobs(
        identifier,
        info_plist,
        code_resources,
        entitlements_xml,
        hardened_runtime,
    )?;
    let sb_len = prepared.superblob_length(cs_off);
    let cs_datasize = align_up(sb_len as u64, 16);

    if cs_off > u32::MAX as u64 || cs_datasize > u32::MAX as u64 {
        return Err("Mach-O slice too large for 32-bit LC_CODE_SIGNATURE fields".to_string());
    }

    write_u32(&mut buf, cs_cmd_pos + 8, cs_off as u32, layout.be);
    write_u32(&mut buf, cs_cmd_pos + 12, cs_datasize as u32, layout.be);

    let new_linkedit_filesize = (cs_off + cs_datasize) - layout.linkedit_fileoff;
    let page_sz = page_size_for_cputype(layout.cputype);
    let new_linkedit_vmsize = align_up(new_linkedit_filesize, page_sz);
    write_u64(
        &mut buf,
        layout.linkedit_pos + 48,
        new_linkedit_filesize,
        layout.be,
    );
    write_u64(
        &mut buf,
        layout.linkedit_pos + 32,
        new_linkedit_vmsize,
        layout.be,
    );

    // 6. Compute CodeDirectory hashes over finalized [0..cs_off] and append padded SuperBlob
    let exec_seg_flags = exec_seg_flags_from_entitlements(layout.filetype, entitlements_xml);
    let sb = prepared.build_superblob(
        &buf[..cs_off as usize],
        layout.text_fileoff,
        layout.text_filesize,
        exec_seg_flags,
    );
    debug_assert_eq!(sb.len(), sb_len);
    buf.extend_from_slice(&sb);
    let final_len = (cs_off + cs_datasize) as usize;
    buf.resize(final_len, 0);

    Ok(buf)
}

/// Ad-hoc sign thin 64-bit or Universal2 Fat Mach-O bytes.
/// Returns `(signed_bytes, slice_count, is_universal)`.
pub fn sign_macho_bytes(
    data: &[u8],
    identifier: &str,
    info_plist: Option<&[u8]>,
    code_resources: Option<&[u8]>,
    entitlements_xml: Option<&str>,
    hardened_runtime: bool,
) -> Result<(Vec<u8>, usize, bool), String> {
    if data.len() < 8 || &data[..8] == AR_MAGIC {
        return Err("Target is not a signable Mach-O binary".to_string());
    }
    let be_magic = u32::from_be_bytes(data[0..4].try_into().unwrap());
    let le_magic = u32::from_le_bytes(data[0..4].try_into().unwrap());

    if matches!(be_magic, FAT_MAGIC | FAT_MAGIC_64) || matches!(le_magic, FAT_MAGIC | FAT_MAGIC_64)
    {
        let (fat_be, is_fat64) = if matches!(be_magic, FAT_MAGIC | FAT_MAGIC_64) {
            (true, be_magic == FAT_MAGIC_64)
        } else {
            (false, le_magic == FAT_MAGIC_64)
        };
        let fat_magic_val = read_u32(data, 0, fat_be);
        let nfat = read_u32(data, 4, fat_be) as usize;
        if nfat == 0 || nfat > 64 {
            return Err(format!("Invalid Fat Mach-O slice count: {nfat}"));
        }
        let entry_sz = if is_fat64 { 32 } else { 20 };
        let header_end = 8 + nfat * entry_sz;
        if header_end > data.len() {
            return Err("Truncated Fat Mach-O header".to_string());
        }

        let mut slices_meta: Vec<(u32, u32, u64, u64, u32, u32)> = Vec::with_capacity(nfat);
        for idx in 0..nfat {
            let eoff = 8 + idx * entry_sz;
            let cpu = read_u32(data, eoff, fat_be);
            let sub = read_u32(data, eoff + 4, fat_be);
            let (sl_off, sl_sz, align_bits, resv) = if is_fat64 {
                (
                    read_u64(data, eoff + 8, fat_be),
                    read_u64(data, eoff + 16, fat_be),
                    read_u32(data, eoff + 24, fat_be),
                    read_u32(data, eoff + 28, fat_be),
                )
            } else {
                (
                    read_u32(data, eoff + 8, fat_be) as u64,
                    read_u32(data, eoff + 12, fat_be) as u64,
                    read_u32(data, eoff + 16, fat_be),
                    0,
                )
            };
            if sl_off.saturating_add(sl_sz) > data.len() as u64 {
                return Err(format!(
                    "Fat slice #{idx} out of bounds ({sl_off}+{sl_sz} > {})",
                    data.len()
                ));
            }
            slices_meta.push((cpu, sub, sl_off, sl_sz, align_bits, resv));
        }

        let mut signed_slices: Vec<(u32, u32, Vec<u8>, u32, u32)> = Vec::with_capacity(nfat);
        for (cpu, sub, sl_off, sl_sz, align_bits, resv) in slices_meta {
            let sl_bytes = &data[sl_off as usize..(sl_off + sl_sz) as usize];
            let signed = sign_macho64_slice(
                sl_bytes,
                identifier,
                info_plist,
                code_resources,
                entitlements_xml,
                hardened_runtime,
            )?;
            signed_slices.push((cpu, sub, signed, align_bits, resv));
        }

        let mut cur_off = header_end as u64;
        let mut placements: Vec<(u32, u32, u64, u64, u32, u32)> = Vec::with_capacity(nfat);
        for (cpu, sub, bytes, align_bits, resv) in &signed_slices {
            let align = 1u64 << (*align_bits).min(24);
            let aligned_off = align_up(cur_off, align);
            let sz = bytes.len() as u64;
            if !is_fat64 && (aligned_off > u32::MAX as u64 || sz > u32::MAX as u64) {
                return Err("Signed Fat Mach-O slice exceeds 32-bit fat_arch limit".to_string());
            }
            placements.push((*cpu, *sub, aligned_off, sz, *align_bits, *resv));
            cur_off = aligned_off + sz;
        }

        let mut out = vec![0u8; cur_off as usize];
        write_u32(&mut out, 0, fat_magic_val, fat_be);
        write_u32(&mut out, 4, nfat as u32, fat_be);
        for (idx, &(cpu, sub, off, sz, align_bits, resv)) in placements.iter().enumerate() {
            let eoff = 8 + idx * entry_sz;
            write_u32(&mut out, eoff, cpu, fat_be);
            write_u32(&mut out, eoff + 4, sub, fat_be);
            if is_fat64 {
                write_u64(&mut out, eoff + 8, off, fat_be);
                write_u64(&mut out, eoff + 16, sz, fat_be);
                write_u32(&mut out, eoff + 24, align_bits, fat_be);
                write_u32(&mut out, eoff + 28, resv, fat_be);
            } else {
                write_u32(&mut out, eoff + 8, off as u32, fat_be);
                write_u32(&mut out, eoff + 12, sz as u32, fat_be);
                write_u32(&mut out, eoff + 16, align_bits, fat_be);
            }
            let src = &signed_slices[idx].2;
            out[off as usize..off as usize + src.len()].copy_from_slice(src);
        }

        return Ok((out, nfat, true));
    }

    let signed = sign_macho64_slice(
        data,
        identifier,
        info_plist,
        code_resources,
        entitlements_xml,
        hardened_runtime,
    )?;
    Ok((signed, 1, false))
}

fn is_macho_file(path: &Path) -> bool {
    let Ok(mut f) = fs::File::open(path) else {
        return false;
    };
    use std::io::Read as _;
    let mut hdr = [0u8; 8];
    let Ok(n) = f.read(&mut hdr) else {
        return false;
    };
    if n < 4 {
        return false;
    }
    if n >= 8 && &hdr[..8] == AR_MAGIC {
        return false;
    }
    let le = u32::from_le_bytes(hdr[0..4].try_into().unwrap());
    let be = u32::from_be_bytes(hdr[0..4].try_into().unwrap());
    matches!(le, MH_MAGIC_64 | MH_CIGAM_64 | FAT_MAGIC | FAT_MAGIC_64)
        || matches!(be, FAT_MAGIC | FAT_MAGIC_64)
}

// ---------------------------------------------------------------------------
// Apple `_CodeSignature/CodeResources` XML Plist Generator
// ---------------------------------------------------------------------------

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

enum ResourceEntry {
    File { sha1_b64: String, sha256_b64: String },
    Symlink { target: String },
}

fn is_suppressed_rel(rel: &str, suppressed: &HashSet<String>) -> bool {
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

fn build_code_resources_xml(content_root: &Path, main_exec_rel: Option<&str>) -> Result<String, String> {
    let mut entries: BTreeMap<String, ResourceEntry> = BTreeMap::new();

    // Detect versioned `.framework` virtual symlinks so flattened Windows NTFS
    // (`ReparsePoint == 0`) bundles (e.g. Electron) emit identical `<symlink>`
    // entries in `CodeResources` without hashing flattened duplicates.
    let (virtual_symlinks, suppressed_paths): (Vec<(String, String)>, HashSet<String>) =
        match scan_framework_symlinks(content_root) {
            Ok(fw_rep) => (
                fw_rep
                    .symlinks
                    .into_iter()
                    .map(|s| (s.rel_path, s.target))
                    .collect(),
                fw_rep.suppressed_paths.into_iter().collect(),
            ),
            Err(_) => (Vec::new(), HashSet::new()),
        };

    for ent in WalkDir::new(content_root)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if ent.depth() == 0 {
            continue;
        }
        let path = ent.path();
        let Ok(rel_p) = path.strip_prefix(content_root) else {
            continue;
        };
        let rel = rel_p.to_string_lossy().replace('\\', "/");
        if rel.is_empty()
            || rel == "_CodeSignature"
            || rel.starts_with("_CodeSignature/")
            || rel == "CodeResources"
        {
            continue;
        }
        if is_suppressed_rel(&rel, &suppressed_paths) {
            continue;
        }
        if let Some(mrel) = main_exec_rel {
            if rel == mrel {
                continue;
            }
        }
        let fname = ent.file_name().to_string_lossy();
        if fname == ".DS_Store" {
            continue;
        }
        if rel.ends_with(".lproj/locversion.plist") || rel.contains(".lproj/locversion.plist") {
            continue;
        }

        if ent.path_is_symlink() {
            if let Ok(target) = fs::read_link(path) {
                entries.insert(
                    rel,
                    ResourceEntry::Symlink {
                        target: target.to_string_lossy().replace('\\', "/"),
                    },
                );
            }
            continue;
        }

        if ent.file_type().is_file() {
            let raw = fs::read(path)
                .map_err(|e| format!("Failed reading bundle resource {}: {e}", path.display()))?;
            let sha1_b64 = base64_encode(&sha1_digest(&raw));
            let sha256_b64 = base64_encode(&sha256_bytes(&raw));
            entries.insert(rel, ResourceEntry::File { sha1_b64, sha256_b64 });
        }
    }

    // Inject canonical versioned `.framework` POSIX `<symlink>` entries
    for (rel, target) in virtual_symlinks {
        entries.entry(rel).or_insert(ResourceEntry::Symlink { target });
    }

    let mut out = String::with_capacity(4096 + entries.len() * 192);
    out.push_str(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
         \t<key>files</key>\n\
         \t<dict>\n",
    );

    for (rel, item) in &entries {
        if let ResourceEntry::File { sha1_b64, .. } = item {
            out.push_str("\t\t<key>");
            out.push_str(&xml_escape(rel));
            out.push_str("</key>\n\t\t<data>\n\t\t");
            out.push_str(sha1_b64);
            out.push_str("\n\t\t</data>\n");
        }
    }

    out.push_str("\t</dict>\n\t<key>files2</key>\n\t<dict>\n");
    for (rel, item) in &entries {
        // Per Apple rules2: omit top-level Info.plist & PkgInfo from files2
        if rel == "Info.plist" || rel == "PkgInfo" {
            continue;
        }
        match item {
            ResourceEntry::File { sha256_b64, .. } => {
                out.push_str("\t\t<key>");
                out.push_str(&xml_escape(rel));
                out.push_str("</key>\n\t\t<dict>\n\t\t\t<key>hash2</key>\n\t\t\t<data>\n\t\t\t");
                out.push_str(sha256_b64);
                out.push_str("\n\t\t\t</data>\n\t\t</dict>\n");
            }
            ResourceEntry::Symlink { target } => {
                out.push_str("\t\t<key>");
                out.push_str(&xml_escape(rel));
                out.push_str("</key>\n\t\t<dict>\n\t\t\t<key>symlink</key>\n\t\t\t<string>");
                out.push_str(&xml_escape(target));
                out.push_str("</string>\n\t\t</dict>\n");
            }
        }
    }

    out.push_str(
        "\t</dict>\n\
         \t<key>rules</key>\n\
         \t<dict>\n\
         \t\t<key>^.*</key>\n\
         \t\t<true/>\n\
         \t\t<key>^.*\\.lproj/</key>\n\
         \t\t<dict>\n\
         \t\t\t<key>optional</key>\n\
         \t\t\t<true/>\n\
         \t\t\t<key>weight</key>\n\
         \t\t\t<real>1000</real>\n\
         \t\t</dict>\n\
         \t\t<key>^.*\\.lproj/locversion.plist$</key>\n\
         \t\t<dict>\n\
         \t\t\t<key>omit</key>\n\
         \t\t\t<true/>\n\
         \t\t\t<key>weight</key>\n\
         \t\t\t<real>1100</real>\n\
         \t\t</dict>\n\
         \t\t<key>^Base\\.lproj/</key>\n\
         \t\t<dict>\n\
         \t\t\t<key>weight</key>\n\
         \t\t\t<real>1010</real>\n\
         \t\t</dict>\n\
         \t\t<key>^version.plist$</key>\n\
         \t\t<true/>\n\
         \t</dict>\n\
         \t<key>rules2</key>\n\
         \t<dict>\n\
         \t\t<key>.*\\.dSYM($|/)</key>\n\
         \t\t<dict>\n\
         \t\t\t<key>weight</key>\n\
         \t\t\t<real>11</real>\n\
         \t\t</dict>\n\
         \t\t<key>^(.*/)?\\.DS_Store$</key>\n\
         \t\t<dict>\n\
         \t\t\t<key>omit</key>\n\
         \t\t\t<true/>\n\
         \t\t\t<key>weight</key>\n\
         \t\t\t<real>2000</real>\n\
         \t\t</dict>\n\
         \t\t<key>^.*</key>\n\
         \t\t<true/>\n\
         \t\t<key>^.*\\.lproj/</key>\n\
         \t\t<dict>\n\
         \t\t\t<key>optional</key>\n\
         \t\t\t<true/>\n\
         \t\t\t<key>weight</key>\n\
         \t\t\t<real>1000</real>\n\
         \t\t</dict>\n\
         \t\t<key>^.*\\.lproj/locversion.plist$</key>\n\
         \t\t<dict>\n\
         \t\t\t<key>omit</key>\n\
         \t\t\t<true/>\n\
         \t\t\t<key>weight</key>\n\
         \t\t\t<real>1100</real>\n\
         \t\t</dict>\n\
         \t\t<key>^Base\\.lproj/</key>\n\
         \t\t<dict>\n\
         \t\t\t<key>weight</key>\n\
         \t\t\t<real>1010</real>\n\
         \t\t</dict>\n\
         \t\t<key>^Info\\.plist$</key>\n\
         \t\t<dict>\n\
         \t\t\t<key>omit</key>\n\
         \t\t\t<true/>\n\
         \t\t\t<key>weight</key>\n\
         \t\t\t<real>20</real>\n\
         \t\t</dict>\n\
         \t\t<key>^PkgInfo$</key>\n\
         \t\t<dict>\n\
         \t\t\t<key>omit</key>\n\
         \t\t\t<true/>\n\
         \t\t\t<key>weight</key>\n\
         \t\t\t<real>20</real>\n\
         \t\t</dict>\n\
         \t\t<key>^embedded\\.provisionprofile$</key>\n\
         \t\t<dict>\n\
         \t\t\t<key>weight</key>\n\
         \t\t\t<real>20</real>\n\
         \t\t</dict>\n\
         \t\t<key>^version\\.plist$</key>\n\
         \t\t<dict>\n\
         \t\t\t<key>weight</key>\n\
         \t\t\t<real>20</real>\n\
         \t\t</dict>\n\
         \t</dict>\n\
         </dict>\n\
         </plist>\n",
    );

    Ok(out)
}

// ---------------------------------------------------------------------------
// Bundle Layout Discovery & Bottom-Up Signing
// ---------------------------------------------------------------------------

fn is_bundle_dir_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".app")
        || lower.ends_with(".framework")
        || lower.ends_with(".appex")
        || lower.ends_with(".bundle")
        || lower.ends_with(".xpc")
        || lower.ends_with(".plugin")
        || lower.ends_with(".kext")
        || lower.ends_with(".vst3")
        || lower.ends_with(".clap")
        || lower.ends_with(".component")
}

struct BundleLayout {
    content_root: PathBuf,
    info_plist_path: Option<PathBuf>,
    code_resources_path: PathBuf,
    main_exec_path: Option<PathBuf>,
    main_exec_rel: Option<String>,
    bundle_id: Option<String>,
}

fn read_info_plist_fields(info_path: &Path) -> (Option<String>, Option<String>) {
    let Ok(raw) = fs::read_to_string(info_path) else {
        return (None, None);
    };
    let Ok(val) = parse_xml_plist(&raw) else {
        return (None, None);
    };
    let bid = val
        .dict_get("CFBundleIdentifier")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let bexec = val
        .dict_get("CFBundleExecutable")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    (bid, bexec)
}

fn inspect_bundle_layout(bundle_dir: &Path) -> BundleLayout {
    let stem = bundle_dir
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("binary")
        .to_string();

    let contents_dir = bundle_dir.join("Contents");
    let contents_info = contents_dir.join("Info.plist");
    let versions_a = bundle_dir.join("Versions/A");
    let shallow_info = bundle_dir.join("Info.plist");

    if contents_info.is_file() || contents_dir.join("MacOS").is_dir() {
        let info_opt = if contents_info.is_file() {
            Some(contents_info)
        } else {
            None
        };
        let (bid, bexec) = info_opt
            .as_deref()
            .map(read_info_plist_fields)
            .unwrap_or((None, None));
        let exec_name = bexec.unwrap_or(stem);
        let macos_cand = contents_dir.join("MacOS").join(&exec_name);
        let main_exec_path = if macos_cand.is_file() {
            Some(macos_cand)
        } else {
            None
        };
        let main_exec_rel = main_exec_path
            .as_ref()
            .and_then(|p| p.strip_prefix(&contents_dir).ok())
            .map(|r| r.to_string_lossy().replace('\\', "/"));
        return BundleLayout {
            code_resources_path: contents_dir.join("_CodeSignature/CodeResources"),
            content_root: contents_dir,
            info_plist_path: info_opt,
            main_exec_path,
            main_exec_rel,
            bundle_id: bid,
        };
    }

    if versions_a.is_dir() {
        let res_info = versions_a.join("Resources/Info.plist");
        let info_opt = if res_info.is_file() {
            Some(res_info)
        } else if shallow_info.is_file() {
            Some(shallow_info)
        } else {
            None
        };
        let (bid, bexec) = info_opt
            .as_deref()
            .map(read_info_plist_fields)
            .unwrap_or((None, None));
        let exec_name = bexec.unwrap_or(stem);
        let cand = versions_a.join(&exec_name);
        let main_exec_path = if cand.is_file() { Some(cand) } else { None };
        let main_exec_rel = main_exec_path
            .as_ref()
            .and_then(|p| p.strip_prefix(&versions_a).ok())
            .map(|r| r.to_string_lossy().replace('\\', "/"));
        return BundleLayout {
            code_resources_path: versions_a.join("_CodeSignature/CodeResources"),
            content_root: versions_a,
            info_plist_path: info_opt,
            main_exec_path,
            main_exec_rel,
            bundle_id: bid,
        };
    }

    let info_opt = if shallow_info.is_file() {
        Some(shallow_info)
    } else {
        None
    };
    let (bid, bexec) = info_opt
        .as_deref()
        .map(read_info_plist_fields)
        .unwrap_or((None, None));
    let exec_name = bexec.unwrap_or(stem);
    let cand = bundle_dir.join(&exec_name);
    let main_exec_path = if cand.is_file() { Some(cand) } else { None };
    let main_exec_rel = main_exec_path
        .as_ref()
        .and_then(|p| p.strip_prefix(bundle_dir).ok())
        .map(|r| r.to_string_lossy().replace('\\', "/"));
    BundleLayout {
        code_resources_path: bundle_dir.join("_CodeSignature/CodeResources"),
        content_root: bundle_dir.to_path_buf(),
        info_plist_path: info_opt,
        main_exec_path,
        main_exec_rel,
        bundle_id: bid,
    }
}

fn sign_single_binary_file(
    bin_path: &Path,
    identifier: &str,
    info_plist: Option<&[u8]>,
    code_resources: Option<&[u8]>,
    entitlements_xml: Option<&str>,
    hardened_runtime: bool,
) -> Result<SignedTargetInfo, String> {
    let raw = fs::read(bin_path)
        .map_err(|e| format!("Failed reading Mach-O {}: {e}", bin_path.display()))?;
    let (signed, slices, is_universal) = sign_macho_bytes(
        &raw,
        identifier,
        info_plist,
        code_resources,
        entitlements_xml,
        hardened_runtime,
    )?;

    // Preserve executable/read permissions when writing in place
    let orig_meta = fs::metadata(bin_path).ok();
    if let Some(ref m) = orig_meta {
        let mut perms = m.permissions();
        if perms.readonly() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                perms.set_mode(perms.mode() | 0o200);
            }
            #[cfg(not(unix))]
            {
                #[allow(clippy::permissions_set_readonly_false)]
                perms.set_readonly(false);
            }
            let _ = fs::set_permissions(bin_path, perms);
        }
    }

    fs::write(bin_path, &signed)
        .map_err(|e| format!("Failed writing signed Mach-O {}: {e}", bin_path.display()))?;

    if let Some(m) = orig_meta {
        let _ = fs::set_permissions(bin_path, m.permissions());
    }

    Ok(SignedTargetInfo {
        path: canonicalize_clean(bin_path).to_string_lossy().into_owned(),
        identifier: identifier.to_string(),
        slices,
        is_universal,
        has_entitlements: entitlements_xml.is_some(),
        has_der_entitlements: entitlements_xml.is_some(),
        hardened_runtime,
    })
}

#[allow(clippy::too_many_arguments)]
fn sign_bundle_recursive(
    bundle_dir: &Path,
    explicit_identifier: Option<&str>,
    entitlements_xml: Option<&str>,
    ext_entitlements_map: &std::collections::BTreeMap<String, String>,
    hardened_runtime: bool,
    deep: bool,
    signed_targets: &mut Vec<SignedTargetInfo>,
    already_signed: &mut HashSet<PathBuf>,
) -> Result<String, String> {
    let layout = inspect_bundle_layout(bundle_dir);

    // 1. Bottom-up: find and sign direct nested bundles first (deepest-first)
    if deep {
        let mut nested_bundles: Vec<PathBuf> = Vec::new();
        for ent in WalkDir::new(&layout.content_root)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if ent.depth() == 0 || !ent.file_type().is_dir() || ent.path_is_symlink() {
                continue;
            }
            let name = ent.file_name().to_string_lossy();
            if is_bundle_dir_name(&name) {
                nested_bundles.push(ent.into_path());
            }
        }
        // Sort deepest-first so inner frameworks/extensions are signed before outer ones
        nested_bundles.sort_by(|a, b| {
            let da = a.components().count();
            let db = b.components().count();
            db.cmp(&da).then_with(|| a.cmp(b))
        });

        for nb in nested_bundles {
            let nb_canon = canonicalize_clean(&nb);
            if already_signed.contains(&nb_canon) {
                continue;
            }
            // Nested bundles do NOT inherit the top-level app's entitlements, except explicit per-extension overrides
            let nested_ent = nb
                .file_name()
                .and_then(|s| s.to_str())
                .and_then(|nm| ext_entitlements_map.get(nm))
                .or_else(|| {
                    nb.file_stem()
                        .and_then(|s| s.to_str())
                        .and_then(|st| ext_entitlements_map.get(st))
                })
                .map(|s| s.as_str());
            sign_bundle_recursive(
                &nb,
                None,
                nested_ent,
                ext_entitlements_map,
                hardened_runtime,
                true,
                signed_targets,
                already_signed,
            )?;
            already_signed.insert(nb_canon);
        }

        // 2. Sign loose Mach-O binaries (dylibs/helpers) inside content_root not yet signed
        let suppressed_paths: HashSet<String> = scan_framework_symlinks(&layout.content_root)
            .map(|r| r.suppressed_paths.into_iter().collect())
            .unwrap_or_default();
        let main_canon = layout.main_exec_path.as_deref().map(canonicalize_clean);
        let mut loose_machos: Vec<PathBuf> = Vec::new();
        for ent in WalkDir::new(&layout.content_root)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if !ent.file_type().is_file() || ent.path_is_symlink() {
                continue;
            }
            let p = ent.path();
            if let Ok(rel_p) = p.strip_prefix(&layout.content_root) {
                let rel = rel_p.to_string_lossy().replace('\\', "/");
                if is_suppressed_rel(&rel, &suppressed_paths) {
                    continue;
                }
            }
            let canon = canonicalize_clean(p);
            if already_signed.contains(&canon) {
                continue;
            }
            if main_canon.as_ref() == Some(&canon) {
                continue;
            }
            if is_macho_file(p) {
                loose_machos.push(p.to_path_buf());
            }
        }
        loose_machos.sort();
        for lm in loose_machos {
            let canon = canonicalize_clean(&lm);
            if already_signed.contains(&canon) {
                continue;
            }
            let embedded_info = fs::read(&lm)
                .ok()
                .and_then(|b| extract_macho_embedded_info_plist(&b));
            let embedded_bid = embedded_info
                .as_deref()
                .and_then(extract_plist_bundle_identifier);
            let ident = embedded_bid.unwrap_or_else(|| {
                lm.file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("dylib")
                    .to_string()
            });
            let info = sign_single_binary_file(
                &lm,
                &ident,
                embedded_info.as_deref(),
                None,
                None,
                hardened_runtime,
            )?;
            signed_targets.push(info);
            already_signed.insert(canon);
        }
    }

    // 3. Build & write `_CodeSignature/CodeResources` over all sealed resources & nested code
    let cr_xml = build_code_resources_xml(&layout.content_root, layout.main_exec_rel.as_deref())?;
    if let Some(parent) = layout.code_resources_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed creating {}: {e}", parent.display()))?;
    }
    fs::write(&layout.code_resources_path, cr_xml.as_bytes()).map_err(|e| {
        format!(
            "Failed writing {}: {e}",
            layout.code_resources_path.display()
        )
    })?;

    // 4. Sign the bundle's main executable (if present and Mach-O)
    let info_bytes = layout
        .info_plist_path
        .as_deref()
        .and_then(|p| fs::read(p).ok());
    if let Some(ref main_exec) = layout.main_exec_path {
        if is_macho_file(main_exec) {
            let ident = explicit_identifier
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .or(layout.bundle_id)
                .unwrap_or_else(|| {
                    main_exec
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("binary")
                        .to_string()
                });
            let info = sign_single_binary_file(
                main_exec,
                &ident,
                info_bytes.as_deref(),
                Some(cr_xml.as_bytes()),
                entitlements_xml,
                hardened_runtime,
            )?;
            signed_targets.push(info);
            already_signed.insert(canonicalize_clean(main_exec));
        }
    }

    already_signed.insert(canonicalize_clean(bundle_dir));
    Ok(canonicalize_clean(&layout.code_resources_path)
        .to_string_lossy()
        .into_owned())
}

/// Entrypoint for `apple-cross-core codesign` (and alias `codesign-adhoc`).
pub fn run_codesign_adhoc(cfg: &CodesignAdhocConfig) -> Result<CodesignAdhocReport, String> {
    let t0 = Instant::now();
    if let Some(ref p12) = cfg.p12_file {
        if !p12.is_file() {
            return Err(format!("PKCS#12 file does not exist: {}", p12.display()));
        }
        if let Some(ref pw_file) = cfg.p12_password_file {
            if !pw_file.is_file() {
                return Err(format!(
                    "PKCS#12 password file does not exist: {}",
                    pw_file.display()
                ));
            }
        }
        let sha_note = cfg
            .cert_sha1
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|s| format!(" (cert_sha1={s})"))
            .unwrap_or_default();
        return Err(format!(
            "{PKCS12_FALLBACK_PREFIX} PKCS#12 CMS signing for {}{sha_note} requires external rcodesign backend (pure-Rust codesign implements zero-dep ad-hoc signing, XML/DER entitlements, and CodeResources)",
            p12.display()
        ));
    }
    if !cfg.target_path.exists() {
        return Err(format!(
            "Code signing target does not exist: {}",
            cfg.target_path.display()
        ));
    }

    let ent_xml = if let Some(ref ep) = cfg.entitlements_xml_file {
        let raw = fs::read_to_string(ep)
            .map_err(|e| format!("Failed reading entitlements XML {}: {e}", ep.display()))?;
        let cleaned = raw.replace("\r\n", "\n").replace('\r', "\n");
        // Validate XML + DER encodability upfront
        let _ = encode_entitlements_der(&cleaned)?;
        Some(cleaned)
    } else {
        None
    };

    let mut ext_ent_xml_map = std::collections::BTreeMap::new();
    for (ext_key, ext_path) in &cfg.extension_entitlements {
        let raw = fs::read_to_string(ext_path).map_err(|e| {
            format!(
                "Failed reading extension entitlements XML {} ({}): {e}",
                ext_key,
                ext_path.display()
            )
        })?;
        let cleaned = raw.replace("\r\n", "\n").replace('\r', "\n");
        let _ = encode_entitlements_der(&cleaned)?;
        ext_ent_xml_map.insert(ext_key.clone(), cleaned);
    }

    let mut signed_targets = Vec::new();
    let mut already_signed = HashSet::new();

    let code_resources = if cfg.target_path.is_dir() {
        sign_bundle_recursive(
            &cfg.target_path,
            cfg.identifier.as_deref(),
            ent_xml.as_deref(),
            &ext_ent_xml_map,
            cfg.hardened_runtime,
            cfg.deep,
            &mut signed_targets,
            &mut already_signed,
        )?
    } else {
        if !is_macho_file(&cfg.target_path) {
            return Err(format!(
                "Target is not a 64-bit or Universal2 Mach-O binary: {}",
                cfg.target_path.display()
            ));
        }
        let embedded_info = fs::read(&cfg.target_path)
            .ok()
            .and_then(|b| extract_macho_embedded_info_plist(&b));
        let embedded_bid = embedded_info
            .as_deref()
            .and_then(extract_plist_bundle_identifier);
        let ident = cfg
            .identifier
            .as_deref()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .or(embedded_bid)
            .unwrap_or_else(|| {
                cfg.target_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("binary")
                    .to_string()
            });
        let info = sign_single_binary_file(
            &cfg.target_path,
            &ident,
            embedded_info.as_deref(),
            None,
            ent_xml.as_deref(),
            cfg.hardened_runtime,
        )?;
        signed_targets.push(info);
        String::new()
    };

    Ok(CodesignAdhocReport {
        ok: true,
        signed_targets,
        code_resources,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_macho::macho::{
        run_macho_verify, MachoVerifyOptions, CPU_TYPE_X86_64, MH_DYLIB, PLATFORM_IOS,
    };

    fn build_unsigned_macho64(cputype: u32, filetype: u32, misalign_stroff: usize) -> Vec<u8> {
        let mut cmds: Vec<u8> = Vec::new();
        let text_file_size = 0x4000u64;
        let le_fileoff = text_file_size;

        // LC_SEGMENT_64(__TEXT) with 1 section at fileoff 0x1000
        let mut c_text = vec![0u8; 72 + 80];
        write_u32(&mut c_text, 0, LC_SEGMENT_64, false);
        write_u32(&mut c_text, 4, 152, false);
        c_text[8..14].copy_from_slice(b"__TEXT");
        write_u64(&mut c_text, 24, 0x1_0000_0000, false);
        write_u64(&mut c_text, 32, text_file_size, false);
        write_u64(&mut c_text, 40, 0, false);
        write_u64(&mut c_text, 48, text_file_size, false);
        write_u32(&mut c_text, 64, 1, false); // nsects
        c_text[72..78].copy_from_slice(b"__text");
        c_text[88..94].copy_from_slice(b"__TEXT");
        write_u64(&mut c_text, 72 + 40, 0x100, false); // size
        write_u32(&mut c_text, 72 + 48, 0x1000, false); // offset (leaves headerpad up to 0x1000!)
        cmds.extend_from_slice(&c_text);

        // LC_BUILD_VERSION (iOS 16.0)
        let mut c_bv = vec![0u8; 24];
        write_u32(&mut c_bv, 0, 0x32, false);
        write_u32(&mut c_bv, 4, 24, false);
        write_u32(&mut c_bv, 8, PLATFORM_IOS, false);
        write_u32(&mut c_bv, 12, 0x0010_0000, false);
        write_u32(&mut c_bv, 16, 0x0010_0000, false);
        cmds.extend_from_slice(&c_bv);

        let symoff = le_fileoff as usize;
        let stroff = symoff + 16 + misalign_stroff;
        let strtab = b"\x00_main\x00";
        let le_filesize = (stroff - symoff) + strtab.len();
        let page_sz = page_size_for_cputype(cputype);

        // LC_SEGMENT_64(__LINKEDIT)
        let mut c_le = vec![0u8; 72];
        write_u32(&mut c_le, 0, LC_SEGMENT_64, false);
        write_u32(&mut c_le, 4, 72, false);
        c_le[8..18].copy_from_slice(b"__LINKEDIT");
        write_u64(&mut c_le, 24, 0x1_0000_0000 + text_file_size, false);
        write_u64(&mut c_le, 32, align_up(le_filesize as u64, page_sz), false);
        write_u64(&mut c_le, 40, le_fileoff, false);
        write_u64(&mut c_le, 48, le_filesize as u64, false);
        cmds.extend_from_slice(&c_le);

        // LC_SYMTAB
        let mut c_sym = vec![0u8; 24];
        write_u32(&mut c_sym, 0, LC_SYMTAB, false);
        write_u32(&mut c_sym, 4, 24, false);
        write_u32(&mut c_sym, 8, symoff as u32, false);
        write_u32(&mut c_sym, 12, 1, false);
        write_u32(&mut c_sym, 16, stroff as u32, false);
        write_u32(&mut c_sym, 20, strtab.len() as u32, false);
        cmds.extend_from_slice(&c_sym);

        let total_len = (le_fileoff as usize) + le_filesize;
        let mut buf = vec![0u8; total_len];
        write_u32(&mut buf, 0, MH_MAGIC_64, false);
        write_u32(&mut buf, 4, cputype, false);
        write_u32(&mut buf, 8, 0, false);
        write_u32(&mut buf, 12, filetype, false);
        write_u32(&mut buf, 16, 4, false); // ncmds
        write_u32(&mut buf, 20, cmds.len() as u32, false);
        buf[32..32 + cmds.len()].copy_from_slice(&cmds);
        buf[stroff..stroff + strtab.len()].copy_from_slice(strtab);
        buf
    }

    fn build_universal_fat(s1: (u32, &[u8]), s2: (u32, &[u8])) -> Vec<u8> {
        let off1 = 0x4000usize;
        let off2 = align_up((off1 + s1.1.len()) as u64, 0x4000) as usize;
        let mut fat = vec![0u8; off2 + s2.1.len()];
        write_u32(&mut fat, 0, FAT_MAGIC, true);
        write_u32(&mut fat, 4, 2, true);
        write_u32(&mut fat, 8, s1.0, true);
        write_u32(&mut fat, 16, off1 as u32, true);
        write_u32(&mut fat, 20, s1.1.len() as u32, true);
        write_u32(&mut fat, 24, 14, true);
        write_u32(&mut fat, 28, s2.0, true);
        write_u32(&mut fat, 36, off2 as u32, true);
        write_u32(&mut fat, 40, s2.1.len() as u32, true);
        write_u32(&mut fat, 44, 14, true);
        fat[off1..off1 + s1.1.len()].copy_from_slice(s1.1);
        fat[off2..off2 + s2.1.len()].copy_from_slice(s2.1);
        fat
    }

    #[test]
    fn der_entitlements_matches_apple_amfi_wire_format_byte_for_byte() {
        let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\">\n\
<dict>\n\
\t<key>com.apple.security.application-groups</key>\n\
\t<array>\n\
\t\t<string>group.org.example.unityiphone</string>\n\
\t</array>\n\
\t<key>keychain-access-groups</key>\n\
\t<array>\n\
\t\t<string>org.example.unityiphone</string>\n\
\t</array>\n\
</dict>\n\
</plist>\n";
        let der = encode_entitlements_der(xml).unwrap();
        let hex: String = der.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "708184020101b07f30480c25636f6d2e6170706c652e73656375726974792e6170706c69636174696f6e2d67726f757073301f0c1d67726f75702e6f72672e6578616d706c652e756e6974796970686f6e6530330c166b6579636861696e2d6163636573732d67726f75707330190c176f72672e6578616d706c652e756e6974796970686f6e65"
        );

        // Also test bool, integer (including 128/-1), dict, and data
        let rich = "<plist><dict>\
            <key>z-flag</key><true/>\
            <key>a-num</key><integer>128</integer>\
            <key>b-neg</key><integer>-1</integer>\
            <key>c-raw</key><data>AQID</data>\
        </dict></plist>";
        let rich_der = encode_entitlements_der(rich).unwrap();
        assert_eq!(rich_der[0], 0x70);
        // Verify leading 0x00 positive integer 128 encoding (02 02 00 80) is present
        assert!(rich_der.windows(4).any(|w| w == [0x02, 0x02, 0x00, 0x80]));
        // Verify DER true boolean encoding (01 01 ff) is present
        assert!(rich_der.windows(3).any(|w| w == [0x01, 0x01, 0xFF]));
    }

    #[test]
    fn codesign_adhoc_signs_thin_universal2_and_nested_app_bundle_passing_strict_verify() {
        let tmp = std::env::temp_dir().join(format!(
            "apple-cross-codesign-test-{}-{}",
            core_macho::constants::safe_process_id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let ent_file = tmp.join("app.entitlements");
        fs::write(
            &ent_file,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\">\n\
             <dict>\n\
             \t<key>com.apple.security.application-groups</key>\n\
             \t<array>\n\
             \t\t<string>group.com.example.demo</string>\n\
             \t</array>\n\
             \t<key>com.apple.security.cs.allow-jit</key>\n\
             \t<true/>\n\
             </dict>\n\
             </plist>\n",
        )
        .unwrap();

        // 1. Thin Mach-O with misaligned stroff (+3) + entitlements + hardened runtime
        let thin_path = tmp.join("thin_tool");
        fs::write(&thin_path, build_unsigned_macho64(CPU_TYPE_ARM64, MH_EXECUTE, 3)).unwrap();
        let rep_thin = run_codesign_adhoc(&CodesignAdhocConfig {
            target_path: thin_path.clone(),
            identifier: Some("com.example.thin".to_string()),
            entitlements_xml_file: Some(ent_file.clone()),
            hardened_runtime: true,
            deep: false,
            ..Default::default()
        })
        .unwrap();
        assert!(rep_thin.ok);
        assert_eq!(rep_thin.signed_targets.len(), 1);
        assert!(rep_thin.signed_targets[0].has_der_entitlements);
        assert!(rep_thin.signed_targets[0].hardened_runtime);

        // Verify SuperBlob contains slot 7 (0xFADE7172) and CS_RUNTIME flag
        let signed_thin_bytes = fs::read(&thin_path).unwrap();
        let layout = parse_macho64_layout(&signed_thin_bytes).unwrap();
        assert!(layout.codesig_pos.is_some());
        assert_eq!(layout.codesig_off % 16, 0);
        let sb = &signed_thin_bytes
            [layout.codesig_off as usize..(layout.codesig_off + layout.codesig_size) as usize];
        let sbc = read_u32(sb, 8, true) as usize;
        let mut saw_der = false;
        let mut saw_runtime = false;
        for idx in 0..sbc {
            let slot = read_u32(sb, 12 + idx * 8, true);
            let boff = read_u32(sb, 16 + idx * 8, true) as usize;
            let bm = read_u32(sb, boff, true);
            if slot == CSSLOT_CODEDIRECTORY && bm == CSMAGIC_CODEDIRECTORY {
                let flags = read_u32(sb, boff + 12, true);
                saw_runtime = (flags & CS_RUNTIME) != 0 && (flags & CS_ADHOC) != 0;
            } else if slot == CSSLOT_ENTITLEMENTS_DER && bm == CSMAGIC_EMBEDDED_DER_ENTITLEMENTS {
                saw_der = true;
            }
        }
        assert!(saw_der, "missing CSMAGIC_EMBEDDED_DER_ENTITLEMENTS (0xFADE7172)");
        assert!(saw_runtime, "missing CS_ADHOC | CS_RUNTIME flags");

        let v_thin = run_macho_verify(&MachoVerifyOptions {
            paths: vec![thin_path.clone()],
            expected_archs: Some(vec!["arm64".to_string()]),
            expected_platforms: Some(vec![PLATFORM_IOS]),
            allowed_filetypes: Some(vec![MH_EXECUTE]),
            require_codesign: true,
            strict_codesign: true,
            check_linkage: true,
            check_nested: false,
            bundle_root: None,
            executable_dir: None,
            entitlements_path: Some(ent_file.clone()),
            require_authentic_ui: false,
            ui_stack: String::new(),
            min_bytes: None,
        });
        assert!(v_thin.ok, "strict verify thin failed: {:?}", v_thin.errors);

        // 2. Re-signing an already signed binary stays idempotent & passes strict verify
        let rep_resign = run_codesign_adhoc(&CodesignAdhocConfig {
            target_path: thin_path.clone(),
            identifier: Some("com.example.thin.v2".to_string()),
            entitlements_xml_file: Some(ent_file.clone()),
            hardened_runtime: false,
            deep: false,
            ..Default::default()
        })
        .unwrap();
        assert!(rep_resign.ok);
        let v_resign = run_macho_verify(&MachoVerifyOptions {
            paths: vec![thin_path.clone()],
            expected_archs: Some(vec!["arm64".to_string()]),
            expected_platforms: Some(vec![PLATFORM_IOS]),
            allowed_filetypes: Some(vec![MH_EXECUTE]),
            require_codesign: true,
            strict_codesign: true,
            check_linkage: true,
            check_nested: false,
            bundle_root: None,
            executable_dir: None,
            entitlements_path: Some(ent_file.clone()),
            require_authentic_ui: false,
            ui_stack: String::new(),
            min_bytes: None,
        });
        assert!(v_resign.ok, "re-sign verify failed: {:?}", v_resign.errors);

        // 3. Universal2 Fat Mach-O (arm64 + x86_64)
        let fat_path = tmp.join("universal_bin");
        let s_arm64 = build_unsigned_macho64(CPU_TYPE_ARM64, MH_EXECUTE, 1);
        let s_x64 = build_unsigned_macho64(CPU_TYPE_X86_64, MH_EXECUTE, 5);
        fs::write(
            &fat_path,
            build_universal_fat((CPU_TYPE_ARM64, &s_arm64), (CPU_TYPE_X86_64, &s_x64)),
        )
        .unwrap();
        let rep_fat = run_codesign_adhoc(&CodesignAdhocConfig {
            target_path: fat_path.clone(),
            identifier: Some("com.example.universal".to_string()),
            entitlements_xml_file: None,
            hardened_runtime: false,
            deep: false,
            ..Default::default()
        })
        .unwrap();
        assert!(rep_fat.ok);
        assert!(rep_fat.signed_targets[0].is_universal);
        assert_eq!(rep_fat.signed_targets[0].slices, 2);

        let v_fat = run_macho_verify(&MachoVerifyOptions {
            paths: vec![fat_path.clone()],
            expected_archs: Some(vec!["arm64".to_string(), "x86_64".to_string()]),
            expected_platforms: Some(vec![PLATFORM_IOS]),
            allowed_filetypes: Some(vec![MH_EXECUTE]),
            require_codesign: true,
            strict_codesign: true,
            check_linkage: true,
            check_nested: false,
            bundle_root: None,
            executable_dir: None,
            entitlements_path: None,
            require_authentic_ui: false,
            ui_stack: String::new(),
            min_bytes: None,
        });
        assert!(v_fat.ok, "strict verify universal2 failed: {:?}", v_fat.errors);

        // 4. Bottom-up nested `.app` bundle with embedded `.framework` + entitlements
        let app_dir = tmp.join("DemoApp.app");
        let fw_dir = app_dir.join("Frameworks/DemoCore.framework");
        fs::create_dir_all(&fw_dir).unwrap();
        fs::write(
            app_dir.join("Info.plist"),
            "<plist version=\"1.0\"><dict>\
                <key>CFBundleIdentifier</key><string>com.example.demoapp</string>\
                <key>CFBundleExecutable</key><string>DemoApp</string>\
             </dict></plist>\n",
        )
        .unwrap();
        fs::write(
            app_dir.join("DemoApp"),
            build_unsigned_macho64(CPU_TYPE_ARM64, MH_EXECUTE, 2),
        )
        .unwrap();
        fs::write(
            fw_dir.join("Info.plist"),
            "<plist version=\"1.0\"><dict>\
                <key>CFBundleIdentifier</key><string>com.example.democore</string>\
                <key>CFBundleExecutable</key><string>DemoCore</string>\
             </dict></plist>\n",
        )
        .unwrap();
        fs::write(
            fw_dir.join("DemoCore"),
            build_unsigned_macho64(CPU_TYPE_ARM64, MH_DYLIB, 3),
        )
        .unwrap();
        fs::write(app_dir.join("Assets.car"), b"SYNTHETIC_ASSETS").unwrap();

        let rep_app = run_codesign_adhoc(&CodesignAdhocConfig {
            target_path: app_dir.clone(),
            identifier: None,
            entitlements_xml_file: Some(ent_file.clone()),
            hardened_runtime: false,
            deep: true,
            ..Default::default()
        })
        .unwrap();
        assert!(rep_app.ok);
        assert_eq!(rep_app.signed_targets.len(), 2);
        // Bottom-up order: nested DemoCore.framework signed before DemoApp
        assert_eq!(rep_app.signed_targets[0].identifier, "com.example.democore");
        assert!(!rep_app.signed_targets[0].has_entitlements);
        assert_eq!(rep_app.signed_targets[1].identifier, "com.example.demoapp");
        assert!(rep_app.signed_targets[1].has_entitlements);
        assert!(app_dir.join("_CodeSignature/CodeResources").is_file());
        assert!(fw_dir.join("_CodeSignature/CodeResources").is_file());

        let cr_text = fs::read_to_string(app_dir.join("_CodeSignature/CodeResources")).unwrap();
        assert!(cr_text.contains("<key>Assets.car</key>"));
        assert!(cr_text.contains("<key>Frameworks/DemoCore.framework/DemoCore</key>"));
        assert!(!cr_text.contains('\r'));

        let v_app = run_macho_verify(&MachoVerifyOptions {
            paths: vec![app_dir.clone()],
            expected_archs: Some(vec!["arm64".to_string()]),
            expected_platforms: Some(vec![PLATFORM_IOS]),
            allowed_filetypes: None,
            require_codesign: true,
            strict_codesign: true,
            check_linkage: true,
            check_nested: true,
            bundle_root: None,
            executable_dir: None,
            entitlements_path: Some(ent_file.clone()),
            require_authentic_ui: false,
            ui_stack: String::new(),
            min_bytes: None,
        });
        assert!(v_app.ok, "strict verify nested app failed: {:?}", v_app.errors);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn codesign_emits_virtual_framework_symlinks_in_code_resources_on_flattened_bundle() {
        let tmp = std::env::temp_dir().join(format!(
            "apple-cross-codesign-vfw-{}-{}",
            core_macho::constants::safe_process_id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&tmp);

        // Simulate a Windows NTFS flattened Electron-style macOS `.app` (zero on-disk symlinks)
        let app_dir = tmp.join("ElectronDemo.app");
        let macos_dir = app_dir.join("Contents/MacOS");
        let fw_dir = app_dir.join("Contents/Frameworks/Electron Framework.framework");
        let fw_ver_a = fw_dir.join("Versions/A");
        fs::create_dir_all(&macos_dir).unwrap();
        fs::create_dir_all(fw_ver_a.join("Resources")).unwrap();
        fs::write(
            app_dir.join("Contents/Info.plist"),
            "<plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>com.example.electrondemo</string><key>CFBundleExecutable</key><string>ElectronDemo</string></dict></plist>\n",
        )
        .unwrap();
        fs::write(
            macos_dir.join("ElectronDemo"),
            build_unsigned_macho64(CPU_TYPE_ARM64, MH_EXECUTE, 0),
        )
        .unwrap();
        fs::write(
            fw_ver_a.join("Resources/Info.plist"),
            "<plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>com.github.Electron.framework</string><key>CFBundleExecutable</key><string>Electron Framework</string></dict></plist>\n",
        )
        .unwrap();
        let fw_bin = build_unsigned_macho64(CPU_TYPE_ARM64, MH_DYLIB, 0);
        fs::write(fw_ver_a.join("Electron Framework"), &fw_bin).unwrap();
        // Flattened top-level duplicate that must be suppressed in favor of <symlink>
        fs::write(fw_dir.join("Electron Framework"), &fw_bin).unwrap();

        let rep = run_codesign_adhoc(&CodesignAdhocConfig {
            target_path: app_dir.clone(),
            hardened_runtime: true,
            deep: true,
            ..Default::default()
        })
        .unwrap();
        assert!(rep.ok);
        // Must sign only Versions/A/Electron Framework and Contents/MacOS/ElectronDemo (not flattened duplicate)
        assert_eq!(rep.signed_targets.len(), 2);

        let cr = fs::read_to_string(app_dir.join("Contents/_CodeSignature/CodeResources")).unwrap();
        assert!(cr.contains("<key>Frameworks/Electron Framework.framework/Versions/Current</key>"));
        assert!(cr.contains("<key>symlink</key>\n\t\t\t<string>A</string>"));
        assert!(cr.contains("<key>Frameworks/Electron Framework.framework/Electron Framework</key>"));
        assert!(cr.contains("<key>symlink</key>\n\t\t\t<string>Versions/Current/Electron Framework</string>"));
        assert!(cr.contains("<key>Frameworks/Electron Framework.framework/Resources</key>"));
        assert!(cr.contains("<key>symlink</key>\n\t\t\t<string>Versions/Current/Resources</string>"));

        let _ = fs::remove_dir_all(&tmp);
    }

    fn build_unsigned_macho64_with_info_plist(cputype: u32, info_plist: &[u8]) -> Vec<u8> {
        let mut cmds: Vec<u8> = Vec::new();
        let text_file_size = 0x4000u64;
        let le_fileoff = text_file_size;
        let plist_off = 0x1200usize;
        assert!(plist_off + info_plist.len() <= text_file_size as usize);

        // LC_SEGMENT_64(__TEXT) with 2 sections: __text and __info_plist
        let mut c_text = vec![0u8; 72 + 160];
        write_u32(&mut c_text, 0, LC_SEGMENT_64, false);
        write_u32(&mut c_text, 4, (72 + 160) as u32, false);
        c_text[8..14].copy_from_slice(b"__TEXT");
        write_u64(&mut c_text, 24, 0x1_0000_0000, false);
        write_u64(&mut c_text, 32, text_file_size, false);
        write_u64(&mut c_text, 40, 0, false);
        write_u64(&mut c_text, 48, text_file_size, false);
        write_u32(&mut c_text, 64, 2, false); // nsects
        // Section 0: __text
        c_text[72..78].copy_from_slice(b"__text");
        c_text[88..94].copy_from_slice(b"__TEXT");
        write_u64(&mut c_text, 72 + 40, 0x100, false);
        write_u32(&mut c_text, 72 + 48, 0x1000, false);
        // Section 1: __info_plist
        let s1 = 72 + 80;
        c_text[s1..s1 + 12].copy_from_slice(b"__info_plist");
        c_text[s1 + 16..s1 + 22].copy_from_slice(b"__TEXT");
        write_u64(&mut c_text, s1 + 40, info_plist.len() as u64, false);
        write_u32(&mut c_text, s1 + 48, plist_off as u32, false);
        cmds.extend_from_slice(&c_text);

        // LC_BUILD_VERSION (macOS 14.0)
        let mut c_bv = vec![0u8; 24];
        write_u32(&mut c_bv, 0, 0x32, false);
        write_u32(&mut c_bv, 4, 24, false);
        write_u32(&mut c_bv, 8, 1, false); // PLATFORM_MACOS
        write_u32(&mut c_bv, 12, 0x000E_0000, false);
        write_u32(&mut c_bv, 16, 0x000E_0000, false);
        cmds.extend_from_slice(&c_bv);

        let symoff = le_fileoff as usize;
        let stroff = symoff + 16;
        let strtab = b"\x00_main\x00";
        let le_filesize = (stroff - symoff) + strtab.len();
        let page_sz = page_size_for_cputype(cputype);

        // LC_SEGMENT_64(__LINKEDIT)
        let mut c_le = vec![0u8; 72];
        write_u32(&mut c_le, 0, LC_SEGMENT_64, false);
        write_u32(&mut c_le, 4, 72, false);
        c_le[8..18].copy_from_slice(b"__LINKEDIT");
        write_u64(&mut c_le, 24, 0x1_0000_0000 + text_file_size, false);
        write_u64(&mut c_le, 32, align_up(le_filesize as u64, page_sz), false);
        write_u64(&mut c_le, 40, le_fileoff, false);
        write_u64(&mut c_le, 48, le_filesize as u64, false);
        cmds.extend_from_slice(&c_le);

        // LC_SYMTAB
        let mut c_sym = vec![0u8; 24];
        write_u32(&mut c_sym, 0, LC_SYMTAB, false);
        write_u32(&mut c_sym, 4, 24, false);
        write_u32(&mut c_sym, 8, symoff as u32, false);
        write_u32(&mut c_sym, 12, 1, false);
        write_u32(&mut c_sym, 16, stroff as u32, false);
        write_u32(&mut c_sym, 20, strtab.len() as u32, false);
        cmds.extend_from_slice(&c_sym);

        let total_len = (le_fileoff as usize) + le_filesize;
        let mut buf = vec![0u8; total_len];
        write_u32(&mut buf, 0, MH_MAGIC_64, false);
        write_u32(&mut buf, 4, cputype, false);
        write_u32(&mut buf, 8, 0, false);
        write_u32(&mut buf, 12, MH_EXECUTE, false);
        write_u32(&mut buf, 16, 4, false);
        write_u32(&mut buf, 20, cmds.len() as u32, false);
        buf[32..32 + cmds.len()].copy_from_slice(&cmds);
        buf[plist_off..plist_off + info_plist.len()].copy_from_slice(info_plist);
        buf[stroff..stroff + strtab.len()].copy_from_slice(strtab);
        buf
    }

    fn inspect_codedir_ident_and_info_slot(slice_bytes: &[u8]) -> (String, [u8; 32]) {
        let layout = parse_macho64_layout(slice_bytes).unwrap();
        let sb = &slice_bytes
            [layout.codesig_off as usize..(layout.codesig_off + layout.codesig_size) as usize];
        let count = read_u32(sb, 8, true) as usize;
        for idx in 0..count {
            let slot = read_u32(sb, 12 + idx * 8, true);
            let boff = read_u32(sb, 16 + idx * 8, true) as usize;
            if slot == CSSLOT_CODEDIRECTORY {
                let cd_len = read_u32(sb, boff + 4, true) as usize;
                let cd = &sb[boff..boff + cd_len];
                let hash_offset = read_u32(cd, 16, true) as usize;
                let ident_offset = read_u32(cd, 20, true) as usize;
                let n_special = read_u32(cd, 24, true) as usize;
                assert!(n_special >= 1, "expected CD_INFO_SLOT (-1) to be present");
                let nul = cd[ident_offset..].iter().position(|&b| b == 0).unwrap();
                let ident = std::str::from_utf8(&cd[ident_offset..ident_offset + nul])
                    .unwrap()
                    .to_string();
                let mut info_hash = [0u8; 32];
                info_hash.copy_from_slice(&cd[hash_offset - 32..hash_offset]);
                return (ident, info_hash);
            }
        }
        panic!("CodeDirectory blob not found in signed Mach-O slice");
    }

    #[test]
    fn codesign_extracts_embedded_info_plist_identifier_and_info_slot_for_thin_universal_and_nested_helpers() {
        let tmp = std::env::temp_dir().join(format!(
            "apple-cross-codesign-infoplist-{}-{}",
            core_macho::constants::safe_process_id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let helper_plist = b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
            <plist version=\"1.0\"><dict>\n\
            <key>CFBundleIdentifier</key><string>io.github.oenderg.percolate.helper</string>\n\
            <key>CFBundleName</key><string>percolate-helper</string>\n\
            </dict></plist>\n";
        let cli_plist = b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
            <plist version=\"1.0\"><dict>\n\
            <key>CFBundleIdentifier</key><string>io.github.oenderg.percolate.cli</string>\n\
            </dict></plist>\n";

        // 1. Thin 64-bit Mach-O standalone binary with embedded __TEXT,__info_plist
        let thin_bytes = build_unsigned_macho64_with_info_plist(CPU_TYPE_ARM64, helper_plist);
        assert_eq!(
            extract_macho_embedded_info_plist(&thin_bytes).as_deref(),
            Some(helper_plist.as_slice())
        );
        assert_eq!(
            extract_plist_bundle_identifier(helper_plist).as_deref(),
            Some("io.github.oenderg.percolate.helper")
        );

        let thin_path = tmp.join("percolate-helper");
        fs::write(&thin_path, &thin_bytes).unwrap();
        let rep_thin = run_codesign_adhoc(&CodesignAdhocConfig {
            target_path: thin_path.clone(),
            identifier: None,
            hardened_runtime: true,
            ..Default::default()
        })
        .unwrap();
        assert!(rep_thin.ok);
        assert_eq!(
            rep_thin.signed_targets[0].identifier,
            "io.github.oenderg.percolate.helper"
        );
        let signed_thin = fs::read(&thin_path).unwrap();
        let (cd_ident, cd_info_hash) = inspect_codedir_ident_and_info_slot(&signed_thin);
        assert_eq!(cd_ident, "io.github.oenderg.percolate.helper");
        assert_ne!(cd_info_hash, [0u8; 32]);
        assert_eq!(cd_info_hash, sha256_bytes(helper_plist));

        // 2. Universal2 Fat Mach-O standalone binary with embedded __TEXT,__info_plist
        let s_arm64 = build_unsigned_macho64_with_info_plist(CPU_TYPE_ARM64, cli_plist);
        let s_x64 = build_unsigned_macho64_with_info_plist(CPU_TYPE_X86_64, cli_plist);
        let fat_bytes = build_universal_fat((CPU_TYPE_ARM64, &s_arm64), (CPU_TYPE_X86_64, &s_x64));
        assert_eq!(
            extract_macho_embedded_info_plist(&fat_bytes).as_deref(),
            Some(cli_plist.as_slice())
        );

        let fat_path = tmp.join("percolate");
        fs::write(&fat_path, &fat_bytes).unwrap();
        let rep_fat = run_codesign_adhoc(&CodesignAdhocConfig {
            target_path: fat_path.clone(),
            identifier: None,
            hardened_runtime: true,
            ..Default::default()
        })
        .unwrap();
        assert!(rep_fat.ok);
        assert!(rep_fat.signed_targets[0].is_universal);
        assert_eq!(rep_fat.signed_targets[0].slices, 2);
        assert_eq!(
            rep_fat.signed_targets[0].identifier,
            "io.github.oenderg.percolate.cli"
        );
        let signed_fat = fs::read(&fat_path).unwrap();
        for idx in 0..2 {
            let eoff = 8 + idx * 20;
            let sl_off = read_u32(&signed_fat, eoff + 8, true) as usize;
            let sl_sz = read_u32(&signed_fat, eoff + 12, true) as usize;
            let (s_ident, s_info_hash) =
                inspect_codedir_ident_and_info_slot(&signed_fat[sl_off..sl_off + sl_sz]);
            assert_eq!(s_ident, "io.github.oenderg.percolate.cli");
            assert_ne!(s_info_hash, [0u8; 32]);
            assert_eq!(s_info_hash, sha256_bytes(cli_plist));
        }

        // 3. Nested loose Mach-O helpers inside an `.app` bundle (Contents/MacOS/percolate-helper & Contents/Helpers/percolate)
        let app_dir = tmp.join("Percolate.app");
        fs::create_dir_all(app_dir.join("Contents/MacOS")).unwrap();
        fs::create_dir_all(app_dir.join("Contents/Helpers")).unwrap();
        fs::write(
            app_dir.join("Contents/Info.plist"),
            "<plist version=\"1.0\"><dict>\
             <key>CFBundleIdentifier</key><string>io.github.oenderg.percolate</string>\
             <key>CFBundleExecutable</key><string>Percolate</string>\
             </dict></plist>\n",
        )
        .unwrap();
        fs::write(
            app_dir.join("Contents/MacOS/Percolate"),
            build_unsigned_macho64(CPU_TYPE_ARM64, MH_EXECUTE, 0),
        )
        .unwrap();
        fs::write(app_dir.join("Contents/MacOS/percolate-helper"), &thin_bytes).unwrap();
        fs::write(app_dir.join("Contents/Helpers/percolate"), &fat_bytes).unwrap();

        let rep_app = run_codesign_adhoc(&CodesignAdhocConfig {
            target_path: app_dir.clone(),
            identifier: None,
            hardened_runtime: true,
            deep: true,
            ..Default::default()
        })
        .unwrap();
        assert!(rep_app.ok);
        assert_eq!(rep_app.signed_targets.len(), 3);
        let idents: Vec<&str> = rep_app
            .signed_targets
            .iter()
            .map(|t| t.identifier.as_str())
            .collect();
        assert!(idents.contains(&"io.github.oenderg.percolate"));
        assert!(idents.contains(&"io.github.oenderg.percolate.helper"));
        assert!(idents.contains(&"io.github.oenderg.percolate.cli"));

        // 4. Out-of-bounds __info_plist offset/size must fail closed to None
        let mut corrupt = thin_bytes.clone();
        // __info_plist section header starts at 32 (mach_header_64) + 72 (segment) + 80 (sect 0) = 184
        write_u64(&mut corrupt, 184 + 40, 0x9999_9999, false);
        assert!(extract_macho_embedded_info_plist(&corrupt).is_none());

        let _ = fs::remove_dir_all(&tmp);
    }
}
