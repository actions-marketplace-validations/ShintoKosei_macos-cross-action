// SPDX-License-Identifier: Apache-2.0
//! Automatic Multi-PCH (`apple-cross-core plan-pch`) header closure clustering engine.
//!
//! Inspired by GPU-parallel Multi-PCH closure reuse, adapted for Clang C/ObjC/C++/ObjC++
//! Apple cross-compilation with strict semantic soundness:
//! 1. Buckets translation units by exact PCH-sensitive `FlagSignature` (language mode,
//!    target triple, sysroot, ARC/modules/PIC/exceptions/RTTI, optimization level, and
//!    ordered `-D`/`-U` macros + shared search paths), automatically isolating per-TU
//!    `-I<src.parent>` private include flags so files across subdirectories still cluster.
//! 2. Scans only the contiguous leading preamble of each source file (skipping BOM,
//!    whitespace, `//` and `/* ... */` comments) and stops immediately at the first
//!    `#define`, `#undef`, `#if`/`#ifdef`/`#ifndef`, `#pragma pack`, `#pragma clang`,
//!    `#include_next`, or code token—preventing any macro-mutation or include reordering.
//! 3. Hoists `<...>` angled headers and verified guarded (`#pragma once` / `#ifndef`)
//!    `"..."` headers that resolve inside shared `-I` directories into top-`K` prefix
//!    clusters (`K <= max_clusters`, `member_count >= min_tu_count`).

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

pub const DEFAULT_MAX_PCH_CLUSTERS: usize = 8;
pub const DEFAULT_MIN_TU_COUNT: usize = 4;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompileUnitSpec {
    pub id: String,
    pub source: PathBuf,
    pub compiler: String,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanPchConfig {
    pub units: Vec<CompileUnitSpec>,
    pub output_dir: PathBuf,
    #[serde(default = "default_max_clusters")]
    pub max_clusters: usize,
    #[serde(default = "default_min_tu_count")]
    pub min_tu_count: usize,
}

fn default_max_clusters() -> usize {
    DEFAULT_MAX_PCH_CLUSTERS
}

fn default_min_tu_count() -> usize {
    DEFAULT_MIN_TU_COUNT
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlannedPchCluster {
    pub cluster_id: String,
    pub signature: String,
    pub language: String,
    pub header_language: String,
    pub header_path: String,
    pub pch_path: String,
    pub compiler: String,
    pub pch_compile_args: Vec<String>,
    pub headers: Vec<String>,
    pub unit_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanPchReport {
    pub ok: bool,
    pub total_units: usize,
    pub covered_units: usize,
    pub clusters: Vec<PlannedPchCluster>,
    pub unit_pch_map: BTreeMap<String, String>,
    pub elapsed_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct HeaderDirective {
    directive: &'static str, // "#include" or "#import"
    angled: bool,
    spec: String,
}

impl HeaderDirective {
    fn render_line(&self) -> String {
        if self.angled {
            format!("{} <{}>", self.directive, self.spec)
        } else {
            format!("{} \"{}\"", self.directive, self.spec)
        }
    }
}

fn infer_language(source: &Path, explicit_x: Option<&str>, compiler: &str) -> Option<(&'static str, &'static str)> {
    if let Some(x) = explicit_x {
        return match x.trim() {
            "c" => Some(("c", "c-header")),
            "objective-c" => Some(("objective-c", "objective-c-header")),
            "c++" => Some(("c++", "c++-header")),
            "objective-c++" => Some(("objective-c++", "objective-c++-header")),
            _ => None, // assembly or precompiled input
        };
    }
    let ext = source
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let is_clangxx = compiler.ends_with("++") || compiler.contains("clang++") || compiler.contains("g++");
    match ext.as_str() {
        "c" => {
            if is_clangxx {
                Some(("c++", "c++-header"))
            } else {
                Some(("c", "c-header"))
            }
        }
        "m" => Some(("objective-c", "objective-c-header")),
        "mm" | "mii" => Some(("objective-c++", "objective-c++-header")),
        "cc" | "cpp" | "cxx" | "c++" => Some(("c++", "c++-header")),
        _ => None,
    }
}

struct ParsedUnitFlags {
    explicit_x: Option<String>,
    has_existing_pch: bool,
    pch_sensitive_flags: Vec<String>,
    include_dirs: Vec<PathBuf>,
}

fn extract_include_dir_token(args: &[String], idx: usize) -> Option<(PathBuf, usize)> {
    let tok = args[idx].as_str();
    if tok == "-I" && idx + 1 < args.len() {
        return Some((PathBuf::from(&args[idx + 1]), 2));
    }
    if let Some(rest) = tok.strip_prefix("-I") {
        if !rest.is_empty() {
            return Some((PathBuf::from(rest), 1));
        }
    }
    None
}

fn parse_unit_flags(unit: &CompileUnitSpec, shared_i_set: &HashSet<PathBuf>) -> ParsedUnitFlags {
    let args = &unit.args;
    let src_str = unit.source.to_string_lossy();
    let mut explicit_x: Option<String> = None;
    let mut has_existing_pch = false;
    let mut kept: Vec<String> = Vec::with_capacity(args.len());
    let mut shared_inc_dirs: Vec<PathBuf> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        // Skip per-TU input/output/depfile flags
        if a == "-c" || a == "-MD" || a == "-MMD" || a == src_str.as_ref() {
            i += 1;
            continue;
        }
        if matches!(a, "-o" | "-MF" | "-MT" | "-MQ") {
            i += if i + 1 < args.len() { 2 } else { 1 };
            continue;
        }
        if a.starts_with("-o") && a.len() > 2 && !a.starts_with("-O") && !a.starts_with("-ObjC") {
            i += 1;
            continue;
        }
        if a == "-include-pch" || a.starts_with("--precompile") {
            has_existing_pch = true;
            i += if a == "-include-pch" && i + 1 < args.len() { 2 } else { 1 };
            continue;
        }
        if a == "-x" && i + 1 < args.len() {
            explicit_x = Some(args[i + 1].clone());
            i += 2;
            continue;
        }
        if let Some((inc_dir, step)) = extract_include_dir_token(args, i) {
            if shared_i_set.contains(&inc_dir) {
                kept.push(format!("-I{}", inc_dir.to_string_lossy()));
                shared_inc_dirs.push(inc_dir);
            }
            i += step;
            continue;
        }
        if matches!(
            a,
            "-target"
                | "-isysroot"
                | "--sysroot"
                | "-isystem"
                | "-iquote"
                | "-F"
                | "-iframework"
                | "-D"
                | "-U"
                | "-include"
                | "-imacros"
                | "-arch"
                | "-resource-dir"
                | "-Xclang"
        ) && i + 1 < args.len()
        {
            if a == "-isystem" || a == "-iquote" {
                shared_inc_dirs.push(PathBuf::from(&args[i + 1]));
            }
            kept.push(a.to_string());
            kept.push(args[i + 1].clone());
            i += 2;
            continue;
        }
        if let Some(rest) = a.strip_prefix("-isystem") {
            if !rest.is_empty() {
                shared_inc_dirs.push(PathBuf::from(rest));
            }
        }
        kept.push(a.to_string());
        i += 1;
    }

    ParsedUnitFlags {
        explicit_x,
        has_existing_pch,
        pch_sensitive_flags: kept,
        include_dirs: shared_inc_dirs,
    }
}

fn header_has_idempotent_guard(hdr_path: &Path) -> bool {
    let Ok(raw) = fs::read(hdr_path) else {
        return false;
    };
    let slice = if raw.len() > 32_768 {
        &raw[..32_768]
    } else {
        &raw[..]
    };
    let mut i = 0usize;
    let n = slice.len();
    // Skip UTF-8 BOM if present
    if n >= 3 && slice[0] == 0xEF && slice[1] == 0xBB && slice[2] == 0xBF {
        i = 3;
    }
    let mut at_line_start = true;
    while i < n {
        let b = slice[i];
        if b == b'\n' {
            at_line_start = true;
            i += 1;
            continue;
        }
        if b == b' ' || b == b'\t' || b == b'\r' || b == 0x0C {
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < n && slice[i + 1] == b'/' {
            i += 2;
            while i < n && slice[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && i + 1 < n && slice[i + 1] == b'*' {
            i += 2;
            let mut closed = false;
            while i + 1 < n {
                if slice[i] == b'*' && slice[i + 1] == b'/' {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return false;
            }
            continue;
        }
        if !at_line_start || b != b'#' {
            return false;
        }
        let line_start = i + 1;
        let mut line_end = line_start;
        while line_end < n && slice[line_end] != b'\n' {
            line_end += 1;
        }
        let Ok(raw_dir) = std::str::from_utf8(&slice[line_start..line_end]) else {
            return false;
        };
        let clean = strip_inline_comments(raw_dir);
        let directive = clean.trim();
        if directive.is_empty() {
            i = line_end;
            continue;
        }
        if directive
            .strip_prefix("pragma")
            .is_some_and(|r| r.trim_start().starts_with("once"))
        {
            return true;
        }
        if directive.starts_with("ifndef")
            || (directive.starts_with("if") && directive.contains("!defined"))
        {
            return true;
        }
        return false;
    }
    false
}

fn quoted_header_is_safe_shared(
    spec: &str,
    shared_inc_dirs: &[PathBuf],
    guard_cache: &mut HashMap<PathBuf, bool>,
) -> bool {
    if spec.contains("..") {
        return false;
    }
    for dir in shared_inc_dirs {
        let cand = dir.join(spec);
        if cand.is_file() {
            return *guard_cache
                .entry(cand.clone())
                .or_insert_with(|| header_has_idempotent_guard(&cand));
        }
    }
    false
}

/// Scan only the strictly leading, unconditional `#include` / `#import` preamble of a C-family file.
/// Stops immediately at the first `#define`, `#undef`, `#if*`, `#pragma`, `#include_next`,
/// unshareable local header, or non-preprocessor token so header order and macro state are 100% preserved.
fn scan_leading_preamble_headers(
    src_bytes: &[u8],
    shared_inc_dirs: &[PathBuf],
    guard_cache: &mut HashMap<PathBuf, bool>,
) -> Vec<HeaderDirective> {
    let mut out = Vec::new();
    let mut i = 0usize;
    let n = src_bytes.len();

    // Skip UTF-8 BOM if present
    if n >= 3 && src_bytes[0] == 0xEF && src_bytes[1] == 0xBB && src_bytes[2] == 0xBF {
        i = 3;
    }

    let mut at_line_start = true;
    while i < n {
        let b = src_bytes[i];
        if b == b'\n' {
            at_line_start = true;
            i += 1;
            continue;
        }
        if b == b' ' || b == b'\t' || b == b'\r' || b == 0x0C {
            i += 1;
            continue;
        }
        // Line comment
        if b == b'/' && i + 1 < n && src_bytes[i + 1] == b'/' {
            i += 2;
            while i < n && src_bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        // Block comment
        if b == b'/' && i + 1 < n && src_bytes[i + 1] == b'*' {
            i += 2;
            let mut closed = false;
            while i + 1 < n {
                if src_bytes[i] == b'*' && src_bytes[i + 1] == b'/' {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                break;
            }
            continue;
        }

        if !at_line_start || b != b'#' {
            break;
        }

        // Parse preprocessor directive up to end of logical line (abort if backslash line-continuation)
        let line_start = i + 1;
        let mut line_end = line_start;
        let mut has_backslash = false;
        while line_end < n && src_bytes[line_end] != b'\n' {
            if src_bytes[line_end] == b'\\' {
                has_backslash = true;
            }
            line_end += 1;
        }
        if has_backslash {
            break;
        }
        let Ok(raw_dir) = std::str::from_utf8(&src_bytes[line_start..line_end]) else {
            break;
        };
        // Strip trailing `//` or inline `/* ... */` comment on directive line
        let clean_dir = strip_inline_comments(raw_dir);
        let trimmed = clean_dir.trim();
        if trimmed.is_empty() {
            i = line_end;
            continue;
        }

        let (kw, after_kw) = if let Some(r) = trimmed.strip_prefix("import") {
            ("#import", r)
        } else if let Some(r) = trimmed.strip_prefix("include") {
            // Reject `#include_next`
            if r.starts_with('_') {
                break;
            }
            ("#include", r)
        } else {
            // Any `#define`, `#undef`, `#if`, `#ifdef`, `#ifndef`, `#pragma` terminates preamble!
            break;
        };

        if !after_kw.starts_with(|c: char| c.is_ascii_whitespace() || c == '<' || c == '"') {
            break;
        }
        let arg = after_kw.trim();
        if let Some(after_lt) = arg.strip_prefix('<') {
            let Some(close) = after_lt.find('>') else {
                break;
            };
            let spec = after_lt[..close].trim();
            if spec.is_empty() || !after_lt[close + 1..].trim().is_empty() {
                break;
            }
            out.push(HeaderDirective {
                directive: kw,
                angled: true,
                spec: spec.to_string(),
            });
        } else if let Some(after_q) = arg.strip_prefix('"') {
            let Some(close) = after_q.find('"') else {
                break;
            };
            let spec = after_q[..close].trim();
            if spec.is_empty() || !after_q[close + 1..].trim().is_empty() {
                break;
            }
            // `#import "..."` is inherently idempotent in Clang ObjC; `#include "..."` requires guard check
            let safe = if kw == "#import" {
                shared_inc_dirs.iter().any(|d| d.join(spec).is_file())
            } else {
                quoted_header_is_safe_shared(spec, shared_inc_dirs, guard_cache)
            };
            if !safe {
                // Stop strictly here so we never hoist a later header ahead of a local unhoisted header!
                break;
            }
            out.push(HeaderDirective {
                directive: kw,
                angled: false,
                spec: spec.to_string(),
            });
        } else {
            // Macro-expanded `#include FOO` -> stop immediately
            break;
        }

        i = line_end;
        at_line_start = true;
    }

    // Deduplicate while preserving first-seen prefix order
    let mut seen = HashSet::new();
    let mut dedup = Vec::with_capacity(out.len());
    for h in out {
        if seen.insert(h.clone()) {
            dedup.push(h);
        }
    }
    dedup
}

fn strip_inline_comments(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let mut in_quotes = false;
    let mut in_angles = false;
    while i < bytes.len() {
        let b = bytes[i];
        if !in_angles && b == b'"' {
            in_quotes = !in_quotes;
            out.push('"');
            i += 1;
            continue;
        }
        if !in_quotes && b == b'<' {
            in_angles = true;
            out.push('<');
            i += 1;
            continue;
        }
        if !in_quotes && in_angles && b == b'>' {
            in_angles = false;
            out.push('>');
            i += 1;
            continue;
        }
        if !in_quotes && !in_angles && b == b'/' && i + 1 < bytes.len() {
            if bytes[i + 1] == b'/' {
                break;
            }
            if bytes[i + 1] == b'*' {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
                out.push(' ');
                continue;
            }
        }
        out.push(b as char);
        i += 1;
    }
    out
}

struct BucketItem {
    unit_idx: usize,
    headers: Vec<HeaderDirective>,
}

struct BucketMeta {
    signature_hex: String,
    lang: &'static str,
    header_lang: &'static str,
    compiler: String,
    shared_flags: Vec<String>,
    items: Vec<BucketItem>,
}

fn select_prefix_clusters_for_bucket(
    bucket: &BucketMeta,
    min_tu_count: usize,
    remaining_slots: usize,
) -> Vec<(Vec<HeaderDirective>, Vec<usize>)> {
    if bucket.items.len() < min_tu_count || remaining_slots == 0 {
        return Vec::new();
    }

    let mut unassigned: HashSet<usize> = (0..bucket.items.len()).collect();
    let mut chosen: Vec<(Vec<HeaderDirective>, Vec<usize>)> = Vec::new();

    while chosen.len() < remaining_slots && unassigned.len() >= min_tu_count {
        // Count every contiguous prefix `headers[0..len]` across currently unassigned items
        let mut prefix_members: HashMap<&[HeaderDirective], Vec<usize>> = HashMap::new();
        for &item_pos in &unassigned {
            let hdrs = &bucket.items[item_pos].headers;
            for plen in 1..=hdrs.len() {
                prefix_members
                    .entry(&hdrs[..plen])
                    .or_default()
                    .push(item_pos);
            }
        }

        // Pick prefix maximizing `(covered_tus * (2 + header_len))`, tie-breaking deterministically
        let mut best: Option<(usize, Vec<HeaderDirective>, Vec<usize>)> = None;
        for (pref, mut members) in prefix_members {
            if members.len() < min_tu_count {
                continue;
            }
            members.sort_unstable();
            // Weight covered TUs heavily while preferring deeper shared prefixes when equal/close
            let score = members.len() * (3 + pref.len());
            let pref_vec = pref.to_vec();
            let take = match &best {
                None => true,
                Some((b_score, b_pref, b_mem)) => {
                    score > *b_score
                        || (score == *b_score && members.len() > b_mem.len())
                        || (score == *b_score
                            && members.len() == b_mem.len()
                            && pref_vec > *b_pref)
                }
            };
            if take {
                best = Some((score, pref_vec, members));
            }
        }

        let Some((_, best_pref, best_members)) = best else {
            break;
        };
        for &m in &best_members {
            unassigned.remove(&m);
        }
        chosen.push((best_pref, best_members));
    }

    chosen
}

pub fn run_plan_pch(cfg: &PlanPchConfig) -> Result<PlanPchReport, String> {
    let t0 = Instant::now();
    let min_tu = cfg.min_tu_count.max(2);
    let max_clusters = if cfg.max_clusters == 0 {
        DEFAULT_MAX_PCH_CLUSTERS
    } else {
        cfg.max_clusters
    };

    if cfg.units.len() < min_tu {
        return Ok(PlanPchReport {
            ok: true,
            total_units: cfg.units.len(),
            covered_units: 0,
            clusters: Vec::new(),
            unit_pch_map: BTreeMap::new(),
            elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
        });
    }

    // Pass 1: group units by their non-`-I` core FlagSignature and take the exact intersection
    // of `-I<dir>` paths across all members of each core group (`cnt == group_len`).
    // This prevents subdirectories containing `>= min_tu` files from fragmenting a target into
    // N duplicate PCH builds due to per-subdirectory `-I<src.parent>` flags!
    let empty_i_set: HashSet<PathBuf> = HashSet::new();
    let mut core_group_totals: HashMap<String, usize> = HashMap::new();
    let mut core_group_i_counts: HashMap<String, HashMap<PathBuf, usize>> = HashMap::new();
    let mut unit_core_keys: Vec<Option<(String, &'static str, &'static str)>> =
        Vec::with_capacity(cfg.units.len());

    for u in &cfg.units {
        let base_parsed = parse_unit_flags(u, &empty_i_set);
        if base_parsed.has_existing_pch {
            unit_core_keys.push(None);
            continue;
        }
        let Some((lang, header_lang)) =
            infer_language(&u.source, base_parsed.explicit_x.as_deref(), &u.compiler)
        else {
            unit_core_keys.push(None);
            continue;
        };
        let mut ch = Sha256::new();
        ch.update(u.compiler.as_bytes());
        ch.update(b"\x00");
        ch.update(header_lang.as_bytes());
        ch.update(b"\x00");
        for fl in &base_parsed.pch_sensitive_flags {
            ch.update(fl.as_bytes());
            ch.update(b"\x00");
        }
        let cbytes = ch.finalize();
        let mut ckey = String::with_capacity(24);
        for b in &cbytes[..12] {
            use std::fmt::Write as _;
            let _ = write!(&mut ckey, "{b:02x}");
        }
        *core_group_totals.entry(ckey.clone()).or_insert(0) += 1;
        let g_map = core_group_i_counts.entry(ckey.clone()).or_default();
        let mut seen_in_u: HashSet<PathBuf> = HashSet::new();
        let mut idx = 0;
        while idx < u.args.len() {
            if let Some((dir, step)) = extract_include_dir_token(&u.args, idx) {
                if seen_in_u.insert(dir.clone()) {
                    *g_map.entry(dir).or_insert(0) += 1;
                }
                idx += step;
            } else {
                idx += 1;
            }
        }
        unit_core_keys.push(Some((ckey, lang, header_lang)));
    }

    let mut group_shared_i: HashMap<String, HashSet<PathBuf>> = HashMap::new();
    for (ckey, total) in &core_group_totals {
        if *total < min_tu {
            continue;
        }
        if let Some(ic) = core_group_i_counts.get(ckey) {
            let shared_set: HashSet<PathBuf> = ic
                .iter()
                .filter_map(|(d, cnt)| if *cnt == *total { Some(d.clone()) } else { None })
                .collect();
            group_shared_i.insert(ckey.clone(), shared_set);
        }
    }

    // Pass 2: bucket units by full FlagSignature (core flags + group-intersected shared `-I`s) & scan preamble
    let mut guard_cache: HashMap<PathBuf, bool> = HashMap::new();
    let mut buckets: BTreeMap<String, BucketMeta> = BTreeMap::new();

    for (u_idx, u) in cfg.units.iter().enumerate() {
        let Some((ref ckey, lang, header_lang)) = unit_core_keys[u_idx] else {
            continue;
        };
        let Some(shared_i_set) = group_shared_i.get(ckey) else {
            continue;
        };
        let parsed = parse_unit_flags(u, shared_i_set);
        let Ok(src_bytes) = fs::read(&u.source) else {
            continue;
        };
        let headers =
            scan_leading_preamble_headers(&src_bytes, &parsed.include_dirs, &mut guard_cache);
        if headers.is_empty() {
            continue;
        }

        let mut hasher = Sha256::new();
        hasher.update(u.compiler.as_bytes());
        hasher.update(b"\x00");
        hasher.update(header_lang.as_bytes());
        hasher.update(b"\x00");
        for fl in &parsed.pch_sensitive_flags {
            hasher.update(fl.as_bytes());
            hasher.update(b"\x00");
        }
        let sig_bytes = hasher.finalize();
        let mut sig_hex = String::with_capacity(24);
        for b in &sig_bytes[..12] {
            use std::fmt::Write as _;
            let _ = write!(&mut sig_hex, "{b:02x}");
        }

        let entry = buckets.entry(sig_hex.clone()).or_insert_with(|| BucketMeta {
            signature_hex: sig_hex,
            lang,
            header_lang,
            compiler: u.compiler.clone(),
            shared_flags: parsed.pch_sensitive_flags,
            items: Vec::new(),
        });
        entry.items.push(BucketItem {
            unit_idx: u_idx,
            headers,
        });
    }

    // Pass 3: rank candidate clusters across all buckets & emit synthetic `.h` files
    let mut all_candidates: Vec<(&BucketMeta, Vec<HeaderDirective>, Vec<usize>)> = Vec::new();
    for bucket in buckets.values() {
        let local = select_prefix_clusters_for_bucket(bucket, min_tu, max_clusters);
        for (pref, member_positions) in local {
            all_candidates.push((bucket, pref, member_positions));
        }
    }
    all_candidates.sort_by(|a, b| {
        let sa = a.2.len() * (3 + a.1.len());
        let sb = b.2.len() * (3 + b.1.len());
        sb.cmp(&sa)
            .then_with(|| a.0.signature_hex.cmp(&b.0.signature_hex))
    });
    if all_candidates.len() > max_clusters {
        all_candidates.truncate(max_clusters);
    }

    if !all_candidates.is_empty() {
        fs::create_dir_all(&cfg.output_dir).map_err(|e| {
            format!(
                "Failed creating PCH output directory {}: {e}",
                cfg.output_dir.display()
            )
        })?;
    }

    let mut clusters = Vec::with_capacity(all_candidates.len());
    let mut unit_pch_map = BTreeMap::new();
    let mut covered_units = 0usize;

    for (k_idx, (bucket, pref, member_positions)) in all_candidates.into_iter().enumerate() {
        let cluster_id = format!("pch_{}_{}", &bucket.signature_hex[..12], k_idx);
        let hdr_file = cfg.output_dir.join(format!("{cluster_id}.h"));
        let pch_file = cfg.output_dir.join(format!("{cluster_id}.h.pch"));

        let mut hdr_body = String::from("// Synthesized by apple-cross-core plan-pch\n");
        let mut hdr_lines = Vec::with_capacity(pref.len());
        for h in &pref {
            let line = h.render_line();
            hdr_body.push_str(&line);
            hdr_body.push('\n');
            hdr_lines.push(line);
        }
        fs::write(&hdr_file, hdr_body.as_bytes())
            .map_err(|e| format!("Failed writing synthetic PCH header {}: {e}", hdr_file.display()))?;

        let mut pch_args = Vec::with_capacity(bucket.shared_flags.len() + 8);
        pch_args.push("-x".to_string());
        pch_args.push(bucket.header_lang.to_string());
        pch_args.extend(bucket.shared_flags.iter().cloned());
        if matches!(bucket.lang, "c++" | "objective-c++")
            && !pch_args.iter().any(|a| a == "-fpch-instantiate-templates")
        {
            pch_args.push("-fpch-instantiate-templates".to_string());
        }
        pch_args.push("-c".to_string());
        pch_args.push(hdr_file.to_string_lossy().into_owned());
        pch_args.push("-o".to_string());
        let pch_str = pch_file.to_string_lossy().into_owned();
        pch_args.push(pch_str.clone());

        let mut unit_ids = Vec::with_capacity(member_positions.len());
        for pos in member_positions {
            let u = &cfg.units[bucket.items[pos].unit_idx];
            unit_ids.push(u.id.clone());
            unit_pch_map.insert(u.id.clone(), pch_str.clone());
            covered_units += 1;
        }

        clusters.push(PlannedPchCluster {
            cluster_id,
            signature: bucket.signature_hex.clone(),
            language: bucket.lang.to_string(),
            header_language: bucket.header_lang.to_string(),
            header_path: hdr_file.to_string_lossy().into_owned(),
            pch_path: pch_str,
            compiler: bucket.compiler.clone(),
            pch_compile_args: pch_args,
            headers: hdr_lines,
            unit_ids,
        });
    }

    Ok(PlanPchReport {
        ok: true,
        total_units: cfg.units.len(),
        covered_units,
        clusters,
        unit_pch_map,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ac_auto_pch_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn clusters_across_subdirs_isolates_flags_and_stops_at_macro_or_local_boundaries() {
        let root = make_temp_dir("cluster");
        let shared_inc = root.join("include");
        fs::create_dir_all(&shared_inc).unwrap();
        fs::write(
            shared_inc.join("SharedGuarded.h"),
            "#pragma once\nint shared_fn(void);\n",
        )
        .unwrap();

        let mut units = Vec::new();

        // Cluster A: 5 ObjC ARC `.m` files in different subdirs with private `-I<src.parent>`
        for idx in 0..5 {
            let sub = root.join(format!("objc_sub_{idx}"));
            fs::create_dir_all(&sub).unwrap();
            fs::write(sub.join("PrivateLocal.h"), "#define PRIV 1\n").unwrap();
            let src = sub.join(format!("View{idx}.m"));
            let body = if idx == 0 {
                "// Leading comment\n/* Block comment with fake #include <Trap.h> */\n#import <Foundation/Foundation.h>\n#import <UIKit/UIKit.h>\n#include \"SharedGuarded.h\"\n#define FEATURE_X 1\n#import <Metal/Metal.h>\nint f0(void) { return 0; }\n"
            } else {
                "#import <Foundation/Foundation.h>\n#import <UIKit/UIKit.h>\n#include \"SharedGuarded.h\"\n#include \"PrivateLocal.h\"\n#import <CoreGraphics/CoreGraphics.h>\nint fn_x(void) { return 1; }\n"
            };
            fs::write(&src, body).unwrap();
            units.push(CompileUnitSpec {
                id: format!("objc_{idx}"),
                source: src.clone(),
                compiler: "ios-arm64-clang".to_string(),
                args: vec![
                    "-O2".into(),
                    "-fobjc-arc".into(),
                    format!("-I{}", shared_inc.display()),
                    format!("-I{}", sub.display()),
                    "-c".into(),
                    src.to_string_lossy().into_owned(),
                    "-o".into(),
                    sub.join("out.o").to_string_lossy().into_owned(),
                ],
            });
        }

        // Cluster B: 4 C++20 IL2CPP `.cpp` files
        for idx in 0..4 {
            let src = root.join(format!("Bulk_{idx}.cpp"));
            fs::write(
                &src,
                "#include <cstdint>\n#include \"SharedGuarded.h\"\n#ifdef SOME_GUARD\n#include <vector>\n#endif\n",
            )
            .unwrap();
            units.push(CompileUnitSpec {
                id: format!("cpp_{idx}"),
                source: src.clone(),
                compiler: "ios-arm64-clang++".to_string(),
                args: vec![
                    "-O2".into(),
                    "-std=c++20".into(),
                    format!("-I{}", shared_inc.display()),
                    "-c".into(),
                    src.to_string_lossy().into_owned(),
                ],
            });
        }

        // Outlier: `-fno-objc-arc` file must NOT merge into `-fobjc-arc` cluster!
        let mrc = root.join("LegacyMrc.m");
        fs::write(&mrc, "#import <Foundation/Foundation.h>\n#import <UIKit/UIKit.h>\n").unwrap();
        units.push(CompileUnitSpec {
            id: "mrc_0".into(),
            source: mrc.clone(),
            compiler: "ios-arm64-clang".into(),
            args: vec![
                "-O2".into(),
                "-fno-objc-arc".into(),
                format!("-I{}", shared_inc.display()),
                "-c".into(),
                mrc.to_string_lossy().into_owned(),
            ],
        });

        let out_pch = root.join("pch-out");
        let rep = run_plan_pch(&PlanPchConfig {
            units,
            output_dir: out_pch,
            max_clusters: 8,
            min_tu_count: 4,
        })
        .unwrap();

        assert!(rep.ok);
        assert_eq!(rep.clusters.len(), 2);
        assert_eq!(rep.covered_units, 9);
        assert!(!rep.unit_pch_map.contains_key("mrc_0"));

        let objc_c = rep
            .clusters
            .iter()
            .find(|c| c.language == "objective-c")
            .unwrap();
        // Must hoist Foundation, UIKit, and SharedGuarded.h, and STOP before #define / PrivateLocal.h!
        assert_eq!(
            objc_c.headers,
            vec![
                "#import <Foundation/Foundation.h>",
                "#import <UIKit/UIKit.h>",
                "#include \"SharedGuarded.h\""
            ]
        );
        // Per-subdir `-I` must NOT leak into shared PCH compile command
        assert!(!objc_c
            .pch_compile_args
            .iter()
            .any(|a| a.contains("objc_sub_")));

        let cpp_c = rep.clusters.iter().find(|c| c.language == "c++").unwrap();
        assert!(cpp_c
            .pch_compile_args
            .contains(&"-fpch-instantiate-templates".to_string()));
        assert_eq!(
            cpp_c.headers,
            vec!["#include <cstdint>", "#include \"SharedGuarded.h\""]
        );

        // Verify SDL3/zlib-style multi-line block comment WITHOUT leading `*` passes guard check
        let sdl_hdr = shared_inc.join("SDL_internal_like.h");
        fs::write(
            &sdl_hdr,
            concat!(
                "/*\n",
                "  Simple DirectMedia Layer\n",
                "  Copyright (C) 1997-2026 Sam Lantinga <slouken@libsdl.org>\n",
                "  This software is provided 'as-is', without any express or implied warranty.\n",
                "*/\n",
                "#ifndef SDL_internal_like_h_\n",
                "#define SDL_internal_like_h_\n",
                "typedef int SDL_DummyInt;\n",
                "#endif\n"
            ),
        )
        .unwrap();
        assert!(header_has_idempotent_guard(&sdl_hdr));

        let _ = fs::remove_dir_all(&root);
    }
}
