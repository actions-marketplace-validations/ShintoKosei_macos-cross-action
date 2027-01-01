// SPDX-License-Identifier: Apache-2.0
//! Hot Path 2: Native `< 0.3ms` `argv[0]` Multicall compiler & linker wrapper driver.
//!
//! Resolves per-stem config from sibling `.<stem>.json` or `.apple-cross-drivers.json`
//! and executes `macos-clang`, `ios-clang`, `macos-ld64`, `ld64-wrapper`, `swiftc`, or
//! `exec` modes with zero Python/Bash startup overhead:
//! - Windows backslash-safe GNU `@responsefile` recursive parsing & spilling
//! - Non-macOS F25 `_MACOS_ONLY_FRAMEWORKS` filtering (`ApplicationServices` remapped
//!   to `CoreGraphics`/`CoreText`/`ImageIO`, others stripped) + `-dead_strip_dylibs`
//! - Pure-Rust `.xcframework` slice resolution & fat static `.a` thinning
//! - iOS F23 `apple_cross_scene_bridge.o` + `-u _OBJC_CLASS_$___AppleCrossSceneBridgeDelegate`
//! - `memmap2`-accelerated multi-Rust `staticlib` (`>= 2` `.a` with `_rust_eh_personality`)
//!   duplicate symbol `N_WEAK_DEF` (`0x0080`) weakening.

use core_macho::constants::{
    discover_harmonybrew_paths_with, find_harmonybrew_tool, is_harmonyos_environment_with,
    is_macos_only_framework, is_ohos_sdk_legacy_llvm_path, prepend_ld_library_path,
    safe_process_id, strip_verbatim_prefix_str,
};
use core_macho::xcfw::{
    classify_apple_binary, extract_thin_archive_slice, is_fat_apple_binary,
    resolve_xcframework_slice,
};
use aho_corasick::AhoCorasick;
use memchr::{memchr, memmem};
use memmap2::Mmap;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

const NON_RESPONSE_PREV_FLAGS: &[&str] = &[
    "-rpath",
    "-install_name",
    "-id",
    "-alias",
    "-reexported_symbols_list",
];
const DROPPED_FLAGS: &[&str] = &[
    "-ld_classic",
    "-ld_new",
    "--as-needed",
    "--no-as-needed",
    "--start-group",
    "--end-group",
    "-(",
    "-)",
    "--gc-sections",
    "--no-gc-sections",
    "--allow-shlib-undefined",
    "--no-allow-shlib-undefined",
    "--export-dynamic",
    "-rdynamic",
    "--eh-frame-hdr",
    "--enable-new-dtags",
    "--disable-new-dtags",
    "--no-undefined",
    "--allow-multiple-definition",
    "-Bsymbolic",
    "-Bsymbolic-functions",
    "-Bstatic",
    "-Bdynamic",
    "--build-id",
];

const DROPPED_TWO_TOKEN_NON_MACHO_FLAGS: &[&str] = &[
    "-z",
    "--hash-style",
    "--version-script",
    "-version-script",
    "--soname",
    "-soname",
];

fn is_dropped_single_non_macho_flag(arg: &str) -> bool {
    DROPPED_FLAGS.contains(&arg)
        || arg.starts_with("--build-id=")
        || arg.starts_with("--hash-style=")
        || arg.starts_with("--version-script=")
        || arg.starts_with("-version-script=")
        || arg.starts_with("--soname=")
        || arg.starts_with("-soname=")
        || (arg.starts_with("-z") && arg.len() > 2)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LldParallelCaps {
    pub supports_threads: bool,
    pub supports_thinlto_jobs: bool,
}

/// Default `ld64.lld` thread budget: `min(available_parallelism, 16)`.
pub fn default_lld_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(1, 16)
}

type LldProbeCache = Mutex<HashMap<(String, Vec<String>), LldParallelCaps>>;

/// Millisecond-level probe of `ld64.lld --help` (cached per `(program, prefix_args)`)
/// to detect `--threads` and `--thinlto-jobs` support across LLVM 18-23.
/// Silently returns `false/false` if the linker cannot be probed or lacks support.
pub fn probe_ld64_lld_parallel_flags(program: &str, prefix_args: &[String]) -> LldParallelCaps {
    static CACHE: OnceLock<LldProbeCache> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = (program.to_string(), prefix_args.to_vec());
    if let Ok(guard) = cache.lock() {
        if let Some(&caps) = guard.get(&key) {
            return caps;
        }
    }

    let caps = Command::new(program)
        .args(prefix_args)
        .arg("--help")
        .output()
        .map(|out| {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            LldParallelCaps {
                supports_threads: stdout.contains("--threads") || stderr.contains("--threads"),
                supports_thinlto_jobs: stdout.contains("--thinlto-jobs")
                    || stderr.contains("--thinlto-jobs"),
            }
        })
        .unwrap_or_default();

    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, caps);
    }
    caps
}

/// Resolve effective `ld64.lld` parallel capability flags from `DriverConfig`,
/// probing `ld64.lld --help` at most once only for fields left `None`.
pub fn resolve_lld_parallel_caps(
    cfg: &DriverConfig,
    program: &str,
    prefix_args: &[String],
) -> LldParallelCaps {
    match (cfg.lld_supports_threads, cfg.lld_supports_thinlto_jobs) {
        (Some(t), Some(j)) => LldParallelCaps {
            supports_threads: t,
            supports_thinlto_jobs: j,
        },
        (opt_t, opt_j) => {
            let probed = probe_ld64_lld_parallel_flags(program, prefix_args);
            LldParallelCaps {
                supports_threads: opt_t.unwrap_or(probed.supports_threads),
                supports_thinlto_jobs: opt_j.unwrap_or(probed.supports_thinlto_jobs),
            }
        }
    }
}

/// Inject `--threads=N` and `--thinlto-jobs=N` when supported by `ld64.lld`,
/// without ever overriding explicit user `--threads=` or `--thinlto-jobs=` flags
/// (including flags passed inside `@responsefile`s).
pub fn inject_ld64_parallel_flags(
    args: &mut Vec<String>,
    caps: LldParallelCaps,
    threads: usize,
) {
    if threads == 0 || (!caps.supports_threads && !caps.supports_thinlto_jobs) {
        return;
    }
    let inspected = collect_all_tokens_for_inspection(args);
    if inspected.is_empty()
        || inspected
            .iter()
            .any(|t| PROBE_FLAGS.contains(&t.as_str()) || t == "-r" || t == "-static")
    {
        return;
    }
    let has_user_threads = inspected.iter().any(|t| {
        t == "--threads"
            || t == "-threads"
            || t.starts_with("--threads=")
            || t.starts_with("-threads=")
    });
    let has_user_thinlto = inspected.iter().any(|t| {
        t == "--thinlto-jobs"
            || t == "-thinlto-jobs"
            || t.starts_with("--thinlto-jobs=")
            || t.starts_with("-thinlto-jobs=")
    });
    if caps.supports_threads && !has_user_threads {
        args.push(format!("--threads={threads}"));
    }
    if caps.supports_thinlto_jobs && !has_user_thinlto {
        args.push(format!("--thinlto-jobs={threads}"));
    }
}

fn normalize_search_dir_key(raw: &str) -> String {
    let trimmed = raw.trim();
    let stripped = if trimmed.len() > 1 {
        trimmed.trim_end_matches(['/', '\\'])
    } else {
        trimmed
    };
    if stripped.is_empty() {
        trimmed.to_string()
    } else {
        stripped.to_string()
    }
}

/// Deduplicate repeated `-framework <X>` / `-L <dir>` / `-F <dir>` linker flags
/// (preserving first-seen search order) and strip non-Mach-O GNU/ELF flags in a
/// single O(N) pass for high-frequency Kotlin/Native and CMake link invocations.
pub fn dedup_and_sanitize_linker_args(tokens: Vec<String>) -> Vec<String> {
    let mut out = Vec::with_capacity(tokens.len());
    let mut seen_lib_dirs: HashSet<String> = HashSet::new();
    let mut seen_fw_dirs: HashSet<String> = HashSet::new();
    let mut seen_frameworks: HashSet<(String, String)> = HashSet::new();
    let mut seen_needed_frameworks: HashSet<String> = HashSet::new();

    // First record any explicit `-needed_framework <X>` so a redundant `-framework <X>`
    // elsewhere in the arg list does not duplicate or weaken it.
    let mut scan = 0usize;
    while scan + 1 < tokens.len() {
        if tokens[scan] == "-needed_framework" {
            seen_needed_frameworks.insert(tokens[scan + 1].trim().to_string());
            scan += 2;
            continue;
        }
        scan += 1;
    }

    let fw_flags = [
        "-framework",
        "-weak_framework",
        "-reexport_framework",
        "-upward_framework",
        "-needed_framework",
    ];
    let opaque_pair_flags = [
        "-o",
        "-arch",
        "-syslibroot",
        "-install_name",
        "-id",
        "-rpath",
        "-filelist",
        "-u",
        "-alias",
        "-exported_symbol",
        "-unexported_symbol",
        "-exported_symbols_list",
        "-unexported_symbols_list",
        "-reexported_symbols_list",
        "-force_load",
        "-sectcreate",
        "-segprot",
    ];

    let mut i = 0usize;
    while i < tokens.len() {
        let tok = &tokens[i];
        if is_dropped_single_non_macho_flag(tok) {
            i += 1;
            continue;
        }
        if DROPPED_TWO_TOKEN_NON_MACHO_FLAGS.contains(&tok.as_str()) {
            i += if i + 1 < tokens.len() { 2 } else { 1 };
            continue;
        }
        if tok == "-platform_version" && i + 3 < tokens.len() {
            out.extend_from_slice(&tokens[i..i + 4]);
            i += 4;
            continue;
        }
        if opaque_pair_flags.contains(&tok.as_str()) && i + 1 < tokens.len() {
            out.push(tokens[i].clone());
            out.push(tokens[i + 1].clone());
            i += 2;
            continue;
        }
        if tok == "-L" && i + 1 < tokens.len() {
            let key = normalize_search_dir_key(&tokens[i + 1]);
            if seen_lib_dirs.insert(key) {
                out.push("-L".to_string());
                out.push(tokens[i + 1].clone());
            }
            i += 2;
            continue;
        }
        if let Some(dir) = tok.strip_prefix("-L") {
            if !dir.is_empty() {
                let key = normalize_search_dir_key(dir);
                if seen_lib_dirs.insert(key) {
                    out.push(tok.clone());
                }
                i += 1;
                continue;
            }
        }
        if tok == "-F" && i + 1 < tokens.len() {
            let key = normalize_search_dir_key(&tokens[i + 1]);
            if seen_fw_dirs.insert(key) {
                out.push("-F".to_string());
                out.push(tokens[i + 1].clone());
            }
            i += 2;
            continue;
        }
        if let Some(dir) = tok.strip_prefix("-F") {
            if !dir.is_empty() {
                let key = normalize_search_dir_key(dir);
                if seen_fw_dirs.insert(key) {
                    out.push(tok.clone());
                }
                i += 1;
                continue;
            }
        }
        if fw_flags.contains(&tok.as_str()) && i + 1 < tokens.len() {
            let name = tokens[i + 1].trim().to_string();
            if tok == "-framework" && seen_needed_frameworks.contains(&name) {
                i += 2;
                continue;
            }
            if seen_frameworks.insert((tok.clone(), name)) {
                out.push(tokens[i].clone());
                out.push(tokens[i + 1].clone());
            }
            i += 2;
            continue;
        }
        out.push(tok.clone());
        i += 1;
    }
    out
}
const PROBE_FLAGS: &[&str] = &["--version", "-v", "-V", "--help", "-h"];
const LLVM_PREFERRED_VERSIONS: &[&str] = &["21", "20", "19", "18"];
const DEFAULT_RSP_THRESHOLD_CHARS: usize = 24_000;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

fn make_temp_path(prefix: &str, suffix: &str) -> PathBuf {
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = safe_process_id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    env::temp_dir().join(format!("{prefix}{pid}-{seq}-{nanos}{suffix}"))
}

#[derive(Debug, Default, Clone, Deserialize, Serialize)]
pub struct DriverConfig {
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub arch: String,
    #[serde(default)]
    pub is_cxx: bool,
    #[serde(default)]
    pub is_sim: bool,
    #[serde(default)]
    pub llvm_sys: String,
    #[serde(default)]
    pub sdk_path: String,
    #[serde(default)]
    pub sdk_env_key: String,
    #[serde(default)]
    pub deployment_target: String,
    #[serde(default)]
    pub deploy_env_key: String,
    #[serde(default)]
    pub clang_rt_path: String,
    #[serde(default)]
    pub rt_env_key: String,
    #[serde(default)]
    pub swift_macosx_dir: String,
    #[serde(default)]
    pub cxx_include_dir: String,
    #[serde(default)]
    pub clang_include_dir: String,
    #[serde(default)]
    pub clang_resource_dir: String,
    #[serde(default)]
    pub brew_sysroot_dir: String,
    #[serde(default)]
    pub brew_sysroot_arm64: String,
    #[serde(default)]
    pub brew_sysroot_x64: String,
    #[serde(default)]
    pub ld_bin_dir: String,
    #[serde(default)]
    pub bin_dir: String,
    #[serde(default)]
    pub compiler_path: String,
    #[serde(default)]
    pub linker_path: String,
    #[serde(default)]
    pub linker_args: Vec<String>,
    // ld64-wrapper explicit overrides
    #[serde(default)]
    pub macosx_sdk: String,
    #[serde(default)]
    pub iphoneos_sdk: String,
    #[serde(default)]
    pub iphonesimulator_sdk: String,
    #[serde(default)]
    pub watchos_sdk: String,
    #[serde(default)]
    pub watchsimulator_sdk: String,
    #[serde(default)]
    pub appletvos_sdk: String,
    #[serde(default)]
    pub appletvsimulator_sdk: String,
    #[serde(default)]
    pub xros_sdk: String,
    #[serde(default)]
    pub xrsimulator_sdk: String,
    #[serde(default)]
    pub swift_lib_dir: String,
    #[serde(default)]
    pub clang_rt_osx: String,
    #[serde(default)]
    pub clang_rt_ios: String,
    #[serde(default)]
    pub clang_rt_iossim: String,
    #[serde(default)]
    pub ios_scene_bridge_obj: String,
    #[serde(default)]
    pub iossim_scene_bridge_obj: String,
    // swiftc / generic exec
    #[serde(default)]
    pub swiftc_exe: String,
    #[serde(default)]
    pub default_target: String,
    #[serde(default)]
    pub base_flags: Vec<String>,
    #[serde(default)]
    pub executable: String,
    #[serde(default)]
    pub prefix_args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
    // Optional pre-probed ld64.lld parallel linking flags (LLVM 18-23)
    #[serde(default)]
    pub lld_supports_threads: Option<bool>,
    #[serde(default)]
    pub lld_supports_thinlto_jobs: Option<bool>,
    #[serde(default)]
    pub lld_threads: Option<usize>,
}

impl DriverConfig {
    /// Strip any Windows `\\?\` or `\\?\UNC\` verbatim prefix from path fields
    /// so Clang `-isysroot`, `ld64.lld -syslibroot`, and `swiftc -sdk` never
    /// receive extended-length prefixes (F32).
    pub fn sanitize_windows_paths(&mut self) {
        for field in [
            &mut self.sdk_path,
            &mut self.clang_rt_path,
            &mut self.swift_macosx_dir,
            &mut self.cxx_include_dir,
            &mut self.clang_include_dir,
            &mut self.clang_resource_dir,
            &mut self.brew_sysroot_dir,
            &mut self.brew_sysroot_arm64,
            &mut self.brew_sysroot_x64,
            &mut self.ld_bin_dir,
            &mut self.bin_dir,
            &mut self.compiler_path,
            &mut self.linker_path,
            &mut self.macosx_sdk,
            &mut self.iphoneos_sdk,
            &mut self.iphonesimulator_sdk,
            &mut self.watchos_sdk,
            &mut self.watchsimulator_sdk,
            &mut self.appletvos_sdk,
            &mut self.appletvsimulator_sdk,
            &mut self.xros_sdk,
            &mut self.xrsimulator_sdk,
            &mut self.swift_lib_dir,
            &mut self.clang_rt_osx,
            &mut self.clang_rt_ios,
            &mut self.clang_rt_iossim,
            &mut self.ios_scene_bridge_obj,
            &mut self.iossim_scene_bridge_obj,
            &mut self.swiftc_exe,
            &mut self.executable,
        ] {
            if field.starts_with(r"\\?\") {
                *field = strip_verbatim_prefix_str(field);
            }
        }
    }
}

#[derive(Debug, Serialize)]
struct DryRunOutput {
    ok: bool,
    stem: String,
    mode: String,
    program: String,
    args: Vec<String>,
}

pub struct TempGuard {
    files: Vec<PathBuf>,
}

impl TempGuard {
    pub fn new() -> Self {
        Self { files: Vec::new() }
    }
    pub fn push(&mut self, p: PathBuf) {
        self.files.push(p);
    }
}

impl Default for TempGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for TempGuard {
    fn drop(&mut self) {
        for p in &self.files {
            let _ = fs::remove_file(p);
        }
    }
}

/// Parse response-file tokens portably (Windows backslash-safe & GNU quote-compatible).
pub fn split_response_tokens(raw_text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    let mut chars = raw_text.chars().peekable();

    while let Some(ch) = chars.next() {
        match quote {
            Some('"') => {
                if ch == '\\' {
                    if let Some(&nxt) = chars.peek() {
                        if nxt == '\\' || nxt == '"' {
                            cur.push(chars.next().unwrap());
                            continue;
                        
                        }
                    }
                    cur.push(ch);
                } else if ch == '"' {
                    quote = None;
                } else {
                    cur.push(ch);
                }
            }
            Some('\'') => {
                if ch == '\'' {
                    quote = None;
                } else {
                    cur.push(ch);
                }
            }
            None => {
                if ch.is_whitespace() {
                    if in_token {
                        tokens.push(std::mem::take(&mut cur));
                        in_token = false;
                    }
                } else if ch == '"' || ch == '\'' {
                    quote = Some(ch);
                    in_token = true;
                } else if ch == '\\' && !cfg!(windows) {
                    in_token = true;
                    if let Some(nxt) = chars.next() {
                        cur.push(nxt);
                    }
                } else {
                    cur.push(ch);
                    in_token = true;
                }
            }
            _ => {}
        }
    }
    if in_token {
        tokens.push(cur);
    }
    tokens
}

/// Format a token safely for GNU/LLVM/ld64.lld `@responsefile` parsing (including Windows `\` escaping).
pub fn format_response_token(token: &str) -> String {
    if token.is_empty() {
        return "\"\"".to_string();
    }
    let needs_quote = token
        .chars()
        .any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '\\' | '@' | '#'));
    if !needs_quote {
        return token.to_string();
    }
    let mut out = String::with_capacity(token.len() + 8);
    out.push('"');
    for ch in token.chars() {
        if ch == '\\' {
            out.push_str("\\\\");
        } else if ch == '"' {
            out.push_str("\\\"");
        } else {
            out.push(ch);
        }
    }
    out.push('"');
    out
}

fn is_wsl_env(env_map: &HashMap<String, String>) -> bool {
    if env_map
        .get("WSL_DISTRO_NAME")
        .is_some_and(|v| !v.trim().is_empty())
        || env_map
            .get("WSL_INTEROP")
            .is_some_and(|v| !v.trim().is_empty())
    {
        return true;
    }
    if cfg!(unix)
        && Path::new("/proc/sys/fs/binfmt_misc/WSLInterop").exists() {
            return true;
        }
    false
}

fn is_wsl_drvfs_entry(entry: &str) -> bool {
    let s = entry.trim();
    let b = s.as_bytes();
    b.len() >= 6
        && &b[..5] == b"/mnt/"
        && b[5].is_ascii_alphabetic()
        && (b.len() == 6 || b[6] == b'/')
}

pub fn sanitize_wsl_path(raw_path: &str, is_wsl: bool) -> String {
    if !is_wsl || raw_path.is_empty() {
        return raw_path.to_string();
    }
    let sep = if cfg!(windows) && raw_path.contains(';') {
        ';'
    } else {
        ':'
    };
    raw_path
        .split(sep)
        .filter(|e| !e.is_empty() && !is_wsl_drvfs_entry(e))
        .collect::<Vec<_>>()
        .join(&sep.to_string())
}

fn is_executable_file(p: &Path) -> bool {
    p.is_file()
}

fn which_tool(name: &str, env_map: &HashMap<String, String>, wsl: bool) -> Option<PathBuf> {
    if name.contains('/') || name.contains('\\') {
        let p = PathBuf::from(name);
        if wsl
            && (is_wsl_drvfs_entry(name)
                || name.to_ascii_lowercase().ends_with(".exe")
                || name.to_ascii_lowercase().ends_with(".cmd")
                || name.to_ascii_lowercase().ends_with(".bat"))
        {
            return None;
        }
        return if is_executable_file(&p) { Some(p) } else { None };
    }

    let raw_path = env_map.get("PATH").map(|s| s.as_str()).unwrap_or("");
    let eff_path = sanitize_wsl_path(raw_path, wsl);
    let sep = if cfg!(windows) { ';' } else { ':' };

    let candidates: Vec<String> = if cfg!(windows) && !name.to_ascii_lowercase().ends_with(".exe") {
        vec![format!("{name}.exe"), name.to_string()]
    } else {
        vec![name.to_string()]
    };

    for dir in eff_path.split(sep) {
        let clean = dir.trim().trim_matches('"');
        if clean.is_empty() {
            continue;
        }
        for cname in &candidates {
            if wsl && cname.to_ascii_lowercase().ends_with(".exe") {
                continue;
            }
            let cand = Path::new(clean).join(cname);
            if is_executable_file(&cand) {
                return Some(cand);
            }
        }
    }
    None
}

fn find_llvm_tool(stem: &str, env_map: &HashMap<String, String>, wsl: bool) -> Option<String> {
    let is_ohos = is_harmonyos_environment_with(env_map);
    // On HarmonyOS (or when Harmonybrew is staged), prefer split Harmonybrew LLVM 19+
    // (`opt/llvm/bin`, `opt/lld/bin`, `bin`) ahead of older `ohos-sdk` LLVM 15 on PATH.
    let mut hb_cands: Vec<String> = LLVM_PREFERRED_VERSIONS
        .iter()
        .map(|ver| format!("{stem}-{ver}"))
        .collect();
    hb_cands.push(stem.to_string());
    let hb_refs: Vec<&str> = hb_cands.iter().map(|s| s.as_str()).collect();
    if is_ohos || !discover_harmonybrew_paths_with(env_map).bin_dirs.is_empty() {
        if let Some(hit) = find_harmonybrew_tool(&hb_refs, env_map) {
            return Some(hit.to_string_lossy().into_owned());
        }
    }

    let mut legacy_ohos_fallback: Option<String> = None;

    for ver in LLVM_PREFERRED_VERSIONS {
        if let Some(hit) = which_tool(&format!("{stem}-{ver}"), env_map, wsl) {
            if is_ohos_sdk_legacy_llvm_path(&hit) {
                if legacy_ohos_fallback.is_none() {
                    legacy_ohos_fallback = Some(hit.to_string_lossy().into_owned());
                }
            } else {
                return Some(hit.to_string_lossy().into_owned());
            }
        }
        if cfg!(unix) {
            let sys_p = PathBuf::from(format!("/usr/lib/llvm-{ver}/bin/{stem}"));
            if is_executable_file(&sys_p) {
                return Some(sys_p.to_string_lossy().into_owned());
            }
        }
    }
    if let Some(hit) = which_tool(stem, env_map, wsl) {
        if is_ohos_sdk_legacy_llvm_path(&hit) {
            if legacy_ohos_fallback.is_none() {
                legacy_ohos_fallback = Some(hit.to_string_lossy().into_owned());
            }
        } else {
            return Some(hit.to_string_lossy().into_owned());
        }
    }
    #[cfg(windows)]
    {
        for key in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
            if let Some(base) = env_map.get(key) {
                let p1 = Path::new(base).join("LLVM/bin").join(format!("{stem}.exe"));
                if p1.is_file() {
                    return Some(p1.to_string_lossy().into_owned());
                }
                let p2 = Path::new(base)
                    .join("Programs/LLVM/bin")
                    .join(format!("{stem}.exe"));
                if p2.is_file() {
                    return Some(p2.to_string_lossy().into_owned());
                }
            }
        }
    }
    legacy_ohos_fallback
}

fn find_ld64_lld_command(
    cfg: &DriverConfig,
    env_map: &HashMap<String, String>,
    wsl: bool,
) -> Result<(String, Vec<String>), String> {
    if let Some(exp) = env_map
        .get("LD64_LLD_BIN")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        return Ok((exp.to_string(), Vec::new()));
    }
    if !cfg.linker_path.trim().is_empty() {
        return Ok((cfg.linker_path.clone(), cfg.linker_args.clone()));
    }

    let swift_dir: Option<PathBuf> = which_tool("swift", env_map, wsl)
        .and_then(|p| fs::canonicalize(&p).ok().or(Some(p)))
        .and_then(|p| p.parent().map(PathBuf::from));
    let mut fallback_swift_lld: Option<String> = None;
    let mut fallback_ohos_lld: Option<String> = None;

    let is_wrapper = |p: &Path| -> bool {
        if let Some(parent) = p.parent() {
            let pname = parent.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if matches!(pname, "ios-ld-bin" | "swift-darwin-tools") {
                return true;
            }
            if parent.join(".ld64.lld-driver.py").is_file()
                || parent.join(".ld-driver.py").is_file()
                || parent.join(".ld64.lld.json").is_file()
                || parent.join(".apple-cross-drivers.json").is_file() {
                if let Ok(cur) = env::current_exe() {
                    if fs::canonicalize(p).ok() == fs::canonicalize(cur).ok() {
                        return true;
                    
                    }
                }
            }
        }
        false
    };

    // On HarmonyOS / Harmonybrew split `llvm` + `lld` installs, prefer opt/lld/bin & opt/llvm/bin
    if is_harmonyos_environment_with(env_map)
        || !discover_harmonybrew_paths_with(env_map).bin_dirs.is_empty()
    {
        if let Some(hit) = find_harmonybrew_tool(
            &[
                "ld64.lld-21",
                "ld64.lld-20",
                "ld64.lld-19",
                "ld64.lld-18",
                "ld64.lld",
            ],
            env_map,
        ) {
            if !is_wrapper(&hit) {
                return Ok((hit.to_string_lossy().into_owned(), Vec::new()));
            }
        }
        if let Some(hit) = find_harmonybrew_tool(
            &["lld-21", "lld-20", "lld-19", "lld-18", "lld"],
            env_map,
        ) {
            if !is_wrapper(&hit) {
                return Ok((
                    hit.to_string_lossy().into_owned(),
                    vec!["-flavor".to_string(), "darwin".to_string()],
                ));
            }
        }
    }

    let mut probe = |cand: &str| -> Option<String> {
        let hit = which_tool(cand, env_map, wsl)?;
        if is_wrapper(&hit) {
            return None;
        }
        if is_ohos_sdk_legacy_llvm_path(&hit) {
            if fallback_ohos_lld.is_none() {
                fallback_ohos_lld = Some(hit.to_string_lossy().into_owned());
            }
            return None;
        }
        if let Some(ref sdir) = swift_dir {
            let hp = fs::canonicalize(&hit).unwrap_or_else(|_| hit.clone());
            if hp.parent() == Some(sdir.as_path()) {
                if fallback_swift_lld.is_none() {
                    fallback_swift_lld = Some(hit.to_string_lossy().into_owned());
                }
                return None;
            }
        }
        Some(hit.to_string_lossy().into_owned())
    };

    for ver in LLVM_PREFERRED_VERSIONS {
        if let Some(hit) = probe(&format!("ld64.lld-{ver}")) {
            return Ok((hit, Vec::new()));
        }
    }
    if cfg!(unix) {
        for ver in LLVM_PREFERRED_VERSIONS {
            for c in [
                format!("/usr/lib/llvm-{ver}/bin/ld64.lld"),
                format!("/usr/bin/ld64.lld-{ver}"),
            ] {
                if let Some(hit) = probe(&c) {
                    return Ok((hit, Vec::new()));
                }
            }
        }
    }
    if let Some(hit) = probe("ld64.lld") {
        return Ok((hit, Vec::new()));
    }
    if let Some(hit) = fallback_swift_lld {
        return Ok((hit, Vec::new()));
    }
    if let Some(hit) = fallback_ohos_lld {
        return Ok((hit, Vec::new()));
    }

    for ver in LLVM_PREFERRED_VERSIONS {
        if let Some(hit) = which_tool(&format!("lld-{ver}"), env_map, wsl) {
            return Ok((
                hit.to_string_lossy().into_owned(),
                vec!["-flavor".to_string(), "darwin".to_string()],
            ));
        }
    }
    if let Some(hit) = which_tool("lld", env_map, wsl) {
        return Ok((
            hit.to_string_lossy().into_owned(),
            vec!["-flavor".to_string(), "darwin".to_string()],
        ));
    }

    Err("Unable to locate ld64.lld or lld (-flavor darwin) in PATH".to_string())
}

// ---------------------------------------------------------------------------
// ld64-wrapper context, path rewriting, F25 filtering, F23 bridge, Rust weakener
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct LinkerContext {
    pub platform: String,
    pub macosx_sdk: String,
    pub iphoneos_sdk: String,
    pub iphonesimulator_sdk: String,
    pub watchos_sdk: String,
    pub watchsimulator_sdk: String,
    pub appletvos_sdk: String,
    pub appletvsimulator_sdk: String,
    pub xros_sdk: String,
    pub xrsimulator_sdk: String,
    pub swift_lib_dir: String,
    pub clang_rt_osx: String,
    pub clang_rt_ios: String,
    pub clang_rt_iossim: String,
    pub ios_scene_bridge_obj: String,
    pub iossim_scene_bridge_obj: String,
}

impl LinkerContext {
    fn sdk_for_platform(&self, plat: Option<&str>) -> &str {
        let target = plat.unwrap_or(&self.platform).to_ascii_lowercase();
        fn pick<'a>(cands: &[&'a str]) -> &'a str {
            for &c in cands {
                if !c.is_empty() {
                    return c;
                }
            }
            ""
        }
        match target.as_str() {
            "iphonesimulator" | "ios-simulator" | "ios_simulator" => {
                pick(&[&self.iphonesimulator_sdk, &self.macosx_sdk])
            }
            "iphoneos" | "ios" => pick(&[&self.iphoneos_sdk, &self.macosx_sdk]),
            "watchsimulator" | "watchos-simulator" | "watchos_simulator" => pick(&[
                &self.watchsimulator_sdk,
                &self.watchos_sdk,
                &self.iphonesimulator_sdk,
                &self.macosx_sdk,
            ]),
            "watchos" => pick(&[&self.watchos_sdk, &self.iphoneos_sdk, &self.macosx_sdk]),
            "appletvsimulator" | "tvos-simulator" | "tvos_simulator" => pick(&[
                &self.appletvsimulator_sdk,
                &self.appletvos_sdk,
                &self.iphonesimulator_sdk,
                &self.macosx_sdk,
            ]),
            "appletvos" | "tvos" => {
                pick(&[&self.appletvos_sdk, &self.iphoneos_sdk, &self.macosx_sdk])
            }
            "xrsimulator" | "xros-simulator" | "xros_simulator" | "visionos-simulator" => pick(&[
                &self.xrsimulator_sdk,
                &self.xros_sdk,
                &self.iphonesimulator_sdk,
                &self.macosx_sdk,
            ]),
            "xros" | "visionos" => pick(&[&self.xros_sdk, &self.iphoneos_sdk, &self.macosx_sdk]),
            _ => &self.macosx_sdk,
        }
    }

    fn swift_dir_for_platform(&self, plat: Option<&str>) -> String {
        let target = plat.unwrap_or(&self.platform).to_ascii_lowercase();
        if matches!(target.as_str(), "macos" | "macosx") && !self.swift_lib_dir.is_empty() {
            return self.swift_lib_dir.clone();
        }
        let sdk = self.sdk_for_platform(Some(&target));
        if !sdk.is_empty() {
            let sdk_path = Path::new(sdk);
            let leaf = match target.as_str() {
                "iphonesimulator" | "ios-simulator" | "ios_simulator" => "iphonesimulator",
                "iphoneos" | "ios" => "iphoneos",
                _ => "macosx",
            };
            let mut cands = Vec::new();
            if let Some(p1) = sdk_path.parent() {
                cands.push(p1.join("usr/lib/swift").join(leaf));
                if let Some(p2) = p1.parent() {
                    cands.push(p2.join("usr/lib/swift").join(leaf));
                }
            }
            cands.push(sdk_path.join("usr/lib/swift"));
            for c in cands {
                if c.is_dir() {
                    return c.to_string_lossy().into_owned();
                }
            }
        }
        self.swift_lib_dir.clone()
    }
}

fn version_min_meta(flag: &str) -> Option<(&'static str, &'static str)> {
    match flag {
        "-macos_version_min" | "-macosx_version_min" => Some(("macos", "13.0")),
        "-ios_version_min" | "-iphoneos_version_min" => Some(("ios", "15.0")),
        "-ios_simulator_version_min" | "-iphonesimulator_version_min" => {
            Some(("ios-simulator", "15.0"))
        }
        "-tvos_version_min" | "-appletvos_version_min" => Some(("tvos", "15.0")),
        "-tvos_simulator_version_min" | "-appletvsimulator_version_min" => {
            Some(("tvos-simulator", "15.0"))
        }
        "-watchos_version_min" => Some(("watchos", "9.0")),
        "-watchos_simulator_version_min" | "-watchsimulator_version_min" => {
            Some(("watchos-simulator", "9.0"))
        }
        "-xros_version_min" => Some(("xros", "1.0")),
        "-xros_simulator_version_min" => Some(("xros-simulator", "1.0")),
        _ => None,
    }
}

fn detect_target_platform_inner(
    argv: &[String],
    visited: &mut HashSet<PathBuf>,
    depth: usize,
) -> Option<String> {
    if depth > 16 {
        return None;
    }
    let mut i = 0;
    let mut prev_tok = "";
    while i < argv.len() {
        let arg = &argv[i];
        if arg.starts_with('@')
            && arg.len() > 1
            && !arg.starts_with("@rpath")
            && !arg.starts_with("@loader_path")
            && !arg.starts_with("@executable_path")
            && !NON_RESPONSE_PREV_FLAGS.contains(&prev_tok)
        {
            let rsp_path = Path::new(&arg[1..]);
            if rsp_path.is_file() {
                let canon = fs::canonicalize(rsp_path).unwrap_or_else(|_| rsp_path.to_path_buf());
                if visited.insert(canon.clone()) {
                    if let Ok(raw) = fs::read_to_string(&canon) {
                        let tokens = split_response_tokens(&raw);
                        if let Some(found) =
                            detect_target_platform_inner(&tokens, visited, depth + 1)
                        {
                            return Some(found);
                        }
                    }
                    visited.remove(&canon);
                }
            }
            prev_tok = arg.as_str();
            i += 1;
            continue;
        }
        if arg == "-platform_version" && i + 1 < argv.len() {
            let plat = argv[i + 1].trim().to_ascii_lowercase();
            if plat.contains("watch") && plat.contains("sim") {
                return Some("watchos-simulator".to_string());
            }
            if plat.contains("watch") {
                return Some("watchos".to_string());
            }
            if (plat.contains("tvos") || plat.contains("appletv")) && plat.contains("sim") {
                return Some("tvos-simulator".to_string());
            }
            if plat.contains("tvos") || plat.contains("appletv") {
                return Some("tvos".to_string());
            }
            if (plat.contains("xros") || plat.contains("visionos")) && plat.contains("sim") {
                return Some("xros-simulator".to_string());
            }
            if plat.contains("xros") || plat.contains("visionos") {
                return Some("xros".to_string());
            }
            if plat.contains("ios-simulator") || plat.contains("iphonesimulator") {
                return Some("ios-simulator".to_string());
            }
            if plat == "ios" || plat.contains("iphoneos") {
                return Some("ios".to_string());
            }
            return Some("macos".to_string());
        }
        if let Some((plat, _)) = version_min_meta(arg) {
            return Some(plat.to_string());
        }
        if arg.contains("WatchSimulator") {
            return Some("watchos-simulator".to_string());
        }
        if arg.contains("WatchOS.sdk") {
            return Some("watchos".to_string());
        }
        if arg.contains("AppleTVSimulator") {
            return Some("tvos-simulator".to_string());
        }
        if arg.contains("AppleTVOS.sdk") {
            return Some("tvos".to_string());
        }
        if arg.contains("XRSimulator") {
            return Some("xros-simulator".to_string());
        }
        if arg.contains("XROS.sdk") {
            return Some("xros".to_string());
        }
        if arg.contains("iPhoneSimulator") {
            return Some("ios-simulator".to_string());
        }
        if arg.contains("iPhoneOS") {
            return Some("ios".to_string());
        }
        prev_tok = arg.as_str();
        i += 1;
    }
    None
}

pub fn detect_target_platform(argv: &[String]) -> String {
    let mut visited = HashSet::new();
    detect_target_platform_inner(argv, &mut visited, 0).unwrap_or_else(|| "macos".to_string())
}

fn env_or_cfg(env_map: &HashMap<String, String>, keys: &[&str], fallback: &str) -> String {
    for &k in keys {
        if let Some(v) = env_map.get(k) {
            let t = v.trim();
            if !t.is_empty() {
                return strip_verbatim_prefix_str(t);
            }
        }
    }
    strip_verbatim_prefix_str(fallback.trim())
}

fn build_linker_context(
    argv: &[String],
    cfg: &DriverConfig,
    env_map: &HashMap<String, String>,
) -> LinkerContext {
    let platform = detect_target_platform(argv);
    let macosx_sdk = env_or_cfg(env_map, &["MACOSX_SDKROOT", "SDKROOT"], &cfg.macosx_sdk);
    let iphoneos_sdk = env_or_cfg(env_map, &["IPHONEOS_SDKROOT"], &cfg.iphoneos_sdk);
    let iphonesimulator_sdk = env_or_cfg(
        env_map,
        &["IPHONESIMULATOR_SDKROOT"],
        &cfg.iphonesimulator_sdk,
    );
    let clang_rt_osx = env_or_cfg(env_map, &["APPLE_CLANG_RT_OSX"], &cfg.clang_rt_osx);
    let mut clang_rt_ios = env_or_cfg(env_map, &["APPLE_CLANG_RT_IOS"], &cfg.clang_rt_ios);
    let mut clang_rt_iossim = env_or_cfg(
        env_map,
        &["APPLE_CLANG_RT_IOSSIM"],
        &cfg.clang_rt_iossim,
    );
    if !clang_rt_osx.is_empty() {
        if let Some(rt_parent) = Path::new(&clang_rt_osx).parent() {
            if clang_rt_ios.is_empty() && rt_parent.join("libclang_rt.ios.a").is_file() {
                clang_rt_ios = rt_parent
                    .join("libclang_rt.ios.a")
                    .to_string_lossy()
                    .into_owned();
            }
            if clang_rt_iossim.is_empty() && rt_parent.join("libclang_rt.iossim.a").is_file() {
                clang_rt_iossim = rt_parent
                    .join("libclang_rt.iossim.a")
                    .to_string_lossy()
                    .into_owned();
            }
        
        }
    }

    let mut swift_lib_dir = env_or_cfg(
        env_map,
        &["APPLE_SWIFT_LIB_DIR", "APPLE_SWIFT_MACOSX_LIB"],
        &cfg.swift_lib_dir,
    );
    if swift_lib_dir.is_empty() && !clang_rt_osx.is_empty() {
        for anc in Path::new(&clang_rt_osx).ancestors().skip(1) {
            let cand = anc.join("swift/macosx");
            if cand.is_dir() {
                swift_lib_dir = cand.to_string_lossy().into_owned();
                break;
            }
        }
    }
    if swift_lib_dir.is_empty() && !macosx_sdk.is_empty() {
        let sdk_p = Path::new(&macosx_sdk);
        let mut roots = Vec::new();
        if let Some(p1) = sdk_p.parent() {
            roots.push(p1);
            if let Some(p2) = p1.parent() {
                roots.push(p2);
            }
        }
        'outer: for root in roots {
            for rel in ["usr/lib/swift/macosx", "clt/usr/lib/swift/macosx", "swift/macosx"] {
                let cand = root.join(rel);
                if cand.is_dir() {
                    swift_lib_dir = cand.to_string_lossy().into_owned();
                    break 'outer;
                }
            }
        }
    }

    LinkerContext {
        platform,
        macosx_sdk,
        iphoneos_sdk,
        iphonesimulator_sdk,
        watchos_sdk: env_or_cfg(env_map, &["WATCHOS_SDKROOT"], &cfg.watchos_sdk),
        watchsimulator_sdk: env_or_cfg(
            env_map,
            &["WATCHSIMULATOR_SDKROOT"],
            &cfg.watchsimulator_sdk,
        ),
        appletvos_sdk: env_or_cfg(env_map, &["APPLETVOS_SDKROOT"], &cfg.appletvos_sdk),
        appletvsimulator_sdk: env_or_cfg(
            env_map,
            &["APPLETVSIMULATOR_SDKROOT"],
            &cfg.appletvsimulator_sdk,
        ),
        xros_sdk: env_or_cfg(env_map, &["XROS_SDKROOT"], &cfg.xros_sdk),
        xrsimulator_sdk: env_or_cfg(env_map, &["XRSIMULATOR_SDKROOT"], &cfg.xrsimulator_sdk),
        swift_lib_dir,
        clang_rt_osx,
        clang_rt_ios,
        clang_rt_iossim,
        ios_scene_bridge_obj: env_or_cfg(
            env_map,
            &["APPLE_CROSS_IOS_SCENE_BRIDGE_OBJ"],
            &cfg.ios_scene_bridge_obj,
        ),
        iossim_scene_bridge_obj: env_or_cfg(
            env_map,
            &["APPLE_CROSS_IOSSIM_SCENE_BRIDGE_OBJ"],
            &cfg.iossim_scene_bridge_obj,
        ),
    }
}

fn token_end(s: &str, start: usize) -> usize {
    let b = s.as_bytes();
    let mut i = start;
    while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'"' && b[i] != b'\'' {
        i += 1;
    }
    i
}

/// Rewrite hardcoded Xcode.app & CommandLineTools paths inside a single linker argument token.
pub fn rewrite_path_token(token: &str, ctx: &LinkerContext) -> String {
    let mut s = token.to_string();

    // 1. /Applications/Xcode*.app/Contents/Developer/Platforms/<Plat>.platform/Developer/SDKs/<Name>.sdk(/rest)?
    if s.contains("/Applications/Xcode") && s.contains(".platform/Developer/SDKs/") {
        if let Some(idx) = s.find("/Applications/Xcode") {
            let end = token_end(&s, idx);
            let sub = &s[idx..end];
            if let Some(p_idx) = sub.find("/Contents/Developer/Platforms/") {
                let after_p = &sub[p_idx + "/Contents/Developer/Platforms/".len()..];
                if let Some(dot_p) = after_p.find(".platform/Developer/SDKs/") {
                    let plat = &after_p[..dot_p];
                    let after_sdks = &after_p[dot_p + ".platform/Developer/SDKs/".len()..];
                    if let Some(sdk_dot) = after_sdks.find(".sdk") {
                        let rest = &after_sdks[sdk_dot + 4..];
                        let sdk = ctx.sdk_for_platform(Some(plat));
                        if !sdk.is_empty() {
                            let clean = sdk.trim_end_matches(['/', '\\']);
                            s.replace_range(idx..end, &format!("{clean}{rest}"));
                        }
                    }
                }
            }
        
        }
    }

    // 2. /Library/Developer/CommandLineTools/SDKs/<Name>.sdk(/rest)?
    if let Some(idx) = s.find("/Library/Developer/CommandLineTools/SDKs/") {
        let end = token_end(&s, idx);
        let sub = &s[idx..end];
        let after = &sub["/Library/Developer/CommandLineTools/SDKs/".len()..];
        if let Some(sdk_dot) = after.find(".sdk") {
            let rest = &after[sdk_dot + 4..];
            let sdk = ctx.sdk_for_platform(Some("macos"));
            if !sdk.is_empty() {
                let clean = sdk.trim_end_matches(['/', '\\']);
                s.replace_range(idx..end, &format!("{clean}{rest}"));
            }
        }
    }

    // 3. Xcode/CLT usr/lib/swift/<plat>(/rest)?
    for base_marker in [
        "XcodeDefault.xctoolchain/usr/lib/swift/",
        "/Library/Developer/CommandLineTools/usr/lib/swift/",
    ] {
        if let Some(m_idx) = s.find(base_marker) {
            let start = if base_marker.starts_with("XcodeDefault") {
                s[..m_idx].rfind("/Applications/Xcode").unwrap_or(m_idx)
            } else {
                m_idx
            };
            let end = token_end(&s, start);
            let after = &s[m_idx + base_marker.len()..end];
            let slash = after.find('/').unwrap_or(after.len());
            let plat = &after[..slash];
            let rest = &after[slash..];
            let swift_dir = ctx.swift_dir_for_platform(Some(plat));
            if !swift_dir.is_empty() {
                let clean = swift_dir.trim_end_matches(['/', '\\']);
                s.replace_range(start..end, &format!("{clean}{rest}"));
            }
        }
    }

    // 4. Xcode/CLT usr/lib/clang/<ver>/lib/darwin/libclang_rt.*
    if s.contains("/usr/lib/clang/") && s.contains("/lib/darwin/libclang_rt.") {
        let start = s
            .find("/Applications/Xcode")
            .or_else(|| s.find("/Library/Developer/CommandLineTools"));
        if let Some(st) = start {
            let end = token_end(&s, st);
            let sub = &s[st..end];
            if let Some(dar) = sub.find("/lib/darwin/") {
                let lib_name = &sub[dar + "/lib/darwin/".len()..];
                let repl = if lib_name == "libclang_rt.osx.a" && !ctx.clang_rt_osx.is_empty() {
                    Some(ctx.clang_rt_osx.clone())
                } else if lib_name == "libclang_rt.ios.a" && !ctx.clang_rt_ios.is_empty() {
                    Some(ctx.clang_rt_ios.clone())
                } else if lib_name == "libclang_rt.iossim.a" && !ctx.clang_rt_iossim.is_empty() {
                    Some(ctx.clang_rt_iossim.clone())
                } else if !ctx.clang_rt_osx.is_empty() {
                    Path::new(&ctx.clang_rt_osx)
                        .parent()
                        .map(|p| p.join(lib_name))
                        .filter(|p| p.exists())
                        .map(|p| p.to_string_lossy().into_owned())
                } else {
                    None
                };
                if let Some(r) = repl {
                    s.replace_range(st..end, &r);
                }
            }
        }
    }

    s
}

fn is_response_file_arg(arg: &str, prev_arg: Option<&str>) -> bool {
    if !arg.starts_with('@') || arg.len() <= 1 {
        return false;
    }
    if let Some(prev) = prev_arg {
        if NON_RESPONSE_PREV_FLAGS.contains(&prev) {
            return false;
        
        }
    }
    let cand = &arg[1..];
    if cand.starts_with("executable_path")
        || cand.starts_with("loader_path")
        || cand.starts_with("rpath")
    {
        return false;
    }
    Path::new(cand).is_file()
}

fn rewrite_filelist_file(
    fl_path: &Path,
    ctx: &LinkerContext,
    temps: &mut TempGuard,
) -> Result<PathBuf, String> {
    let raw = fs::read_to_string(fl_path)
        .map_err(|e| format!("Failed reading filelist {}: {e}", fl_path.display()))?;
    let lines: Vec<String> = raw
        .lines()
        .map(|ln| rewrite_path_token(ln, ctx))
        .collect();
    let tmp = make_temp_path("ld64-filelist-", ".txt");
    fs::write(&tmp, format!("{}\n", lines.join("\n")))
        .map_err(|e| format!("Failed writing temp filelist: {e}"))?;
    temps.push(tmp.clone());
    Ok(tmp)
}

fn rewrite_response_file(
    resp_path: &Path,
    ctx: &LinkerContext,
    visited: &mut HashSet<PathBuf>,
    temps: &mut TempGuard,
) -> Result<PathBuf, String> {
    let resolved = fs::canonicalize(resp_path).unwrap_or_else(|_| resp_path.to_path_buf());
    if !visited.insert(resolved.clone()) {
        return Err(format!(
            "Cyclic @responsefile reference detected: {}",
            resolved.display()
        ));
    }
    let res = (|| -> Result<PathBuf, String> {
        let raw = fs::read_to_string(resp_path)
            .map_err(|e| format!("Failed reading @responsefile {}: {e}", resp_path.display()))?;
        let tokens = split_response_tokens(&raw);
        let rewritten = rewrite_args_recursive(&tokens, ctx, visited, temps)?;
        let tmp = make_temp_path("ld64-rsp-", ".rsp");
        let body = rewritten
            .iter()
            .map(|t| format_response_token(t))
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        fs::write(&tmp, body).map_err(|e| format!("Failed writing temp @rsp: {e}"))?;
        temps.push(tmp.clone());
        Ok(tmp)
    })();
    visited.remove(&resolved);
    res
}

fn rewrite_args_recursive(
    argv: &[String],
    ctx: &LinkerContext,
    visited: &mut HashSet<PathBuf>,
    temps: &mut TempGuard,
) -> Result<Vec<String>, String> {
    let mut out = Vec::with_capacity(argv.len());
    let mut idx = 0;
    let mut prev: Option<String> = None;

    while idx < argv.len() {
        let arg = &argv[idx];
        if is_dropped_single_non_macho_flag(arg) {
            prev = Some(arg.clone());
            idx += 1;
            continue;
        }
        if DROPPED_TWO_TOKEN_NON_MACHO_FLAGS.contains(&arg.as_str()) {
            prev = Some(arg.clone());
            idx += if idx + 1 < argv.len() { 2 } else { 1 };
            continue;
        }
        if arg == "-filelist" && idx + 1 < argv.len() {
            let fl_raw = rewrite_path_token(&argv[idx + 1], ctx);
            let fl_p = Path::new(&fl_raw);
            if fl_p.is_file() {
                let rw = rewrite_filelist_file(fl_p, ctx, temps)?;
                out.push("-filelist".to_string());
                out.push(rw.to_string_lossy().into_owned());
            } else {
                out.push("-filelist".to_string());
                out.push(fl_raw.clone());
            }
            prev = Some(fl_raw);
            idx += 2;
            continue;
        }
        if is_response_file_arg(arg, prev.as_deref()) {
            let rw = rewrite_response_file(Path::new(&arg[1..]), ctx, visited, temps)?;
            out.push(format!("@{}", rw.display()));
            prev = Some(arg.clone());
            idx += 1;
            continue;
        }
        out.push(rewrite_path_token(arg, ctx));
        prev = Some(arg.clone());
        idx += 1;
    }
    Ok(out)
}

/// F25: Filter macOS-only frameworks on non-macOS targets recursively across argv & `@rsp`.
/// Remaps `ApplicationServices` -> `CoreGraphics` + `CoreText` + `ImageIO`, strips all other
/// `_MACOS_ONLY_FRAMEWORKS`.
fn filter_f25_frameworks_recursive(
    tokens: &[String],
    temps: &mut TempGuard,
    depth: usize,
) -> (Vec<String>, bool) {
    let mut out = Vec::with_capacity(tokens.len());
    let mut changed = false;
    let mut i = 0;
    let fw_flags = [
        "-framework",
        "-weak_framework",
        "-reexport_framework",
        "-upward_framework",
        "-needed_framework",
    ];

    while i < tokens.len() {
        let tok = &tokens[i];
        if tok.starts_with('@') && tok.len() > 1 && depth < 8 {
            let rsp_p = Path::new(&tok[1..]);
            if rsp_p.is_file() {
                if let Ok(raw) = fs::read_to_string(rsp_p) {
                    let inner = split_response_tokens(&raw);
                    let (new_inner, inner_ch) =
                        filter_f25_frameworks_recursive(&inner, temps, depth + 1);
                    if inner_ch {
                        let tmp = make_temp_path("ld64-f25-rsp-", ".rsp");
                        let body = new_inner
                            .iter()
                            .map(|t| format_response_token(t))
                            .collect::<Vec<_>>()
                            .join("\n")
                            + "\n";
                        if fs::write(&tmp, body).is_ok() {
                            temps.push(tmp.clone());
                            out.push(format!("@{}", tmp.display()));
                            changed = true;
                            i += 1;
                            continue;
                        }
                    }
                
                }
            }
        }

        if fw_flags.contains(&tok.as_str()) && i + 1 < tokens.len() {
            let fw_name = tokens[i + 1].trim();
            if fw_name == "ApplicationServices" {
                for repl in ["CoreGraphics", "CoreText", "ImageIO"] {
                    out.push("-framework".to_string());
                    out.push(repl.to_string());
                }
                changed = true;
                i += 2;
                continue;
            }
            if is_macos_only_framework(fw_name) {
                changed = true;
                i += 2;
                continue;
            }
        }

        // Direct path to a macOS-only framework binary/tbd (e.g. .../ApplicationServices.framework/ApplicationServices.tbd)
        if !tok.starts_with('-') && tok.contains(".framework/") {
            let norm = tok.replace('\\', "/");
            if let Some(fw_pos) = norm.rfind(".framework/") {
                let before = &norm[..fw_pos];
                let fw_name = before.rsplit('/').next().unwrap_or("");
                if fw_name == "ApplicationServices" {
                    for repl in ["CoreGraphics", "CoreText", "ImageIO"] {
                        out.push("-framework".to_string());
                        out.push(repl.to_string());
                    }
                    changed = true;
                    i += 1;
                    continue;
                }
                if is_macos_only_framework(fw_name) {
                    changed = true;
                    i += 1;
                    continue;
                }
            }
        }

        out.push(tok.clone());
        i += 1;
    }

    (out, changed)
}

/// Frameworks resolved dynamically via `objc_getClass` (e.g. `objc2-web-kit`
/// `WKWebViewConfiguration`) with zero direct C/ObjC symbol refs that `ld64.lld`
/// would otherwise strip under `-dead_strip_dylibs` (F35).
const F35_NEEDED_UNDER_DEAD_STRIP_FRAMEWORKS: &[&str] = &["WebKit"];

/// F35: Promote `-framework WebKit` to `-needed_framework WebKit` recursively
/// across inline argv and `@responsefile`s whenever `-dead_strip_dylibs` is active.
fn promote_f35_needed_frameworks_recursive(
    tokens: &[String],
    temps: &mut TempGuard,
    depth: usize,
) -> (Vec<String>, bool) {
    let mut out = Vec::with_capacity(tokens.len());
    let mut changed = false;
    let mut i = 0;

    while i < tokens.len() {
        let tok = &tokens[i];
        if tok.starts_with('@') && tok.len() > 1 && depth < 8 {
            let rsp_p = Path::new(&tok[1..]);
            if rsp_p.is_file() {
                if let Ok(raw) = fs::read_to_string(rsp_p) {
                    let inner = split_response_tokens(&raw);
                    let (new_inner, inner_ch) =
                        promote_f35_needed_frameworks_recursive(&inner, temps, depth + 1);
                    if inner_ch {
                        let tmp = make_temp_path("ld64-f35-rsp-", ".rsp");
                        let body = new_inner
                            .iter()
                            .map(|t| format_response_token(t))
                            .collect::<Vec<_>>()
                            .join("\n")
                            + "\n";
                        if fs::write(&tmp, body).is_ok() {
                            temps.push(tmp.clone());
                            out.push(format!("@{}", tmp.display()));
                            changed = true;
                            i += 1;
                            continue;
                        }
                    }
                }
            }
        }

        if tok == "-framework" && i + 1 < tokens.len() {
            let fw_name = tokens[i + 1].trim();
            if F35_NEEDED_UNDER_DEAD_STRIP_FRAMEWORKS.contains(&fw_name) {
                out.push("-needed_framework".to_string());
                out.push(tokens[i + 1].clone());
                changed = true;
                i += 2;
                continue;
            }
        }

        out.push(tok.clone());
        i += 1;
    }

    (out, changed)
}

fn collect_all_tokens_for_inspection(argv: &[String]) -> Vec<String> {
    let mut flat = Vec::with_capacity(argv.len());
    let mut prev: Option<&str> = None;
    for arg in argv {
        if is_response_file_arg(arg, prev) {
            if let Ok(raw) = fs::read_to_string(&arg[1..]) {
                flat.extend(split_response_tokens(&raw));
            } else {
                flat.push(arg.clone());
            }
        } else {
            flat.push(arg.clone());
        }
        prev = Some(arg.as_str());
    }
    flat
}

fn detect_target_arch(tokens: &[String]) -> &'static str {
    for i in 0..tokens.len() {
        if tokens[i] == "-arch" && i + 1 < tokens.len() {
            let a = tokens[i + 1].trim().to_ascii_lowercase();
            if a.starts_with("arm64") {
                return "arm64";
            }
            if a == "x86_64" {
                return "x86_64";
            }
        }
    }
    "arm64"
}

fn maybe_thin_static_archive(
    path: &Path,
    target_arch: &str,
    temps: &mut TempGuard,
) -> Option<PathBuf> {
    if !path.is_file() || !is_fat_apple_binary(path) || classify_apple_binary(path) != "static" {
        return None;
    }
    let tmp = make_temp_path(&format!("ld64-thin-{target_arch}-"), ".a");
    if extract_thin_archive_slice(path, target_arch, &tmp).is_ok() {
        temps.push(tmp.clone());
        Some(tmp)
    } else {
        None
    }
}

fn resolve_xcframework_linker_args(
    xcfw_path: &Path,
    ctx: &LinkerContext,
    target_arch: &str,
    temps: &mut TempGuard,
) -> Result<Vec<String>, String> {
    let is_sim = ctx.platform.contains("simulator");
    let plat = if ctx.platform.starts_with("ios") {
        "ios"
    } else if ctx.platform.starts_with("tvos") {
        "tvos"
    } else if ctx.platform.starts_with("watchos") {
        "watchos"
    } else if ctx.platform.starts_with("xros") || ctx.platform.starts_with("visionos") {
        "xros"
    } else {
        "macos"
    };
    let sl = resolve_xcframework_slice(xcfw_path, plat, target_arch, is_sim)?;
    if sl.binary_kind == "static" {
        let chosen = maybe_thin_static_archive(&sl.binary_path, target_arch, temps)
            .unwrap_or(sl.binary_path);
        return Ok(vec![chosen.to_string_lossy().into_owned()]);
    }
    if sl
        .library_path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("framework"))
    {
        let stem = sl
            .library_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        return Ok(vec![
            format!("-F{}", sl.slice_dir.display()),
            "-framework".to_string(),
            stem,
        ]);
    }
    Ok(vec![sl.library_path.to_string_lossy().into_owned()])
}

fn expand_xcframeworks_and_thin_fat_archives(
    tokens: &[String],
    ctx: &LinkerContext,
    temps: &mut TempGuard,
) -> Vec<String> {
    let inspected = collect_all_tokens_for_inspection(tokens);
    let target_arch = detect_target_arch(&inspected);
    let mut framework_dirs: Vec<PathBuf> = Vec::new();
    let mut i = 0;
    while i < inspected.len() {
        let tok = &inspected[i];
        if tok == "-F" && i + 1 < inspected.len() {
            framework_dirs.push(PathBuf::from(&inspected[i + 1]));
            i += 2;
            continue;
        }
        if let Some(dir) = tok.strip_prefix("-F") {
            if !dir.is_empty() {
                framework_dirs.push(PathBuf::from(dir));
            
            }
        }
        i += 1;
    }

    fn rewrite_seq(
        seq: &[String],
        ctx: &LinkerContext,
        target_arch: &str,
        framework_dirs: &[PathBuf],
        temps: &mut TempGuard,
        depth: usize,
    ) -> (Vec<String>, bool) {
        let mut out = Vec::with_capacity(seq.len());
        let mut changed = false;
        let mut idx = 0;
        while idx < seq.len() {
            let tok = &seq[idx];
            if tok.starts_with('@') && tok.len() > 1 && depth < 8 {
                let rsp_p = Path::new(&tok[1..]);
                if rsp_p.is_file() {
                    if let Ok(raw) = fs::read_to_string(rsp_p) {
                        let inner = split_response_tokens(&raw);
                        let (new_inner, inner_ch) = rewrite_seq(
                            &inner,
                            ctx,
                            target_arch,
                            framework_dirs,
                            temps,
                            depth + 1,
                        );
                        if inner_ch {
                            let tmp = make_temp_path("ld64-xcfw-rsp-", ".rsp");
                            let body = new_inner
                                .iter()
                                .map(|t| format_response_token(t))
                                .collect::<Vec<_>>()
                                .join("\n")
                                + "\n";
                            if fs::write(&tmp, body).is_ok() {
                                temps.push(tmp.clone());
                                out.push(format!("@{}", tmp.display()));
                                changed = true;
                                idx += 1;
                                continue;
                            }
                        }
                    
                    }
                }
            }
            if tok == "-xcframework" && idx + 1 < seq.len() {
                let xcfw = Path::new(&seq[idx + 1]);
                if xcfw.is_dir() {
                    if let Ok(resolved) =
                        resolve_xcframework_linker_args(xcfw, ctx, target_arch, temps) {
                        out.extend(resolved);
                        changed = true;
                        idx += 2;
                        continue;
                    
                    }
                }
            }
            if tok.ends_with(".xcframework") && !tok.starts_with('-') && Path::new(tok).is_dir() {
                if let Ok(resolved) =
                    resolve_xcframework_linker_args(Path::new(tok), ctx, target_arch, temps) {
                    out.extend(resolved);
                    changed = true;
                    idx += 1;
                    continue;
                
                }
            }
            if tok == "-framework" && idx + 1 < seq.len() {
                let fw_name = &seq[idx + 1];
                let mut replaced = false;
                for fdir in framework_dirs {
                    let cand_bin = fdir.join(format!("{fw_name}.framework")).join(fw_name);
                    if cand_bin.is_file() {
                        if let Some(thinned) = maybe_thin_static_archive(&cand_bin, target_arch, temps)
                        {
                            out.push(thinned.to_string_lossy().into_owned());
                            replaced = true;
                            changed = true;
                        }
                        break;
                    }
                }
                if !replaced {
                    out.push(tok.clone());
                    out.push(fw_name.clone());
                }
                idx += 2;
                continue;
            }
            if tok.ends_with(".a") && !tok.starts_with('-') && Path::new(tok).is_file() {
                if let Some(thinned) =
                    maybe_thin_static_archive(Path::new(tok), target_arch, temps) {
                    out.push(thinned.to_string_lossy().into_owned());
                    changed = true;
                    idx += 1;
                    continue;
                
                }
            }
            out.push(tok.clone());
            idx += 1;
        }
        (out, changed)
    }

    let (res, _) = rewrite_seq(tokens, ctx, target_arch, &framework_dirs, temps, 0);
    res
}

fn rust_eh_finder() -> &'static memmem::Finder<'static> {
    static FINDER: OnceLock<memmem::Finder<'static>> = OnceLock::new();
    FINDER.get_or_init(|| memmem::Finder::new(b"_rust_eh_personality"))
}

fn rust_dup_runtime_ac() -> &'static AhoCorasick {
    static AC: OnceLock<AhoCorasick> = OnceLock::new();
    AC.get_or_init(|| {
        AhoCorasick::new([b"std9panicking11EMPTY_PANIC".as_slice(), b"17compiler_builtins".as_slice()])
            .expect("valid rust runtime dup patterns")
    })
}

/// Set Mach-O `N_WEAK_DEF` (`0x0080`) on duplicate Rust runtime symbols in an `MH_OBJECT` buffer.
pub fn weaken_rust_runtime_dups_in_macho_obj(buf: &mut [u8]) -> usize {
    if buf.len() < 32 {
        return 0;
    }
    let magic = u32::from_le_bytes(buf[0..4].try_into().unwrap());
    if magic != 0xFEED_FACF {
        return 0;
    }
    let filetype = u32::from_le_bytes(buf[12..16].try_into().unwrap());
    let ncmds = u32::from_le_bytes(buf[16..20].try_into().unwrap()) as usize;
    if filetype != 1 {
        return 0;
    }

    let mut off = 32usize;
    let mut symoff = 0usize;
    let mut nsyms = 0usize;
    let mut stroff = 0usize;
    let mut strsize = 0usize;

    for _ in 0..ncmds {
        if off + 8 > buf.len() {
            return 0;
        }
        let cmd = u32::from_le_bytes(buf[off..off + 4].try_into().unwrap());
        let cmdsize = u32::from_le_bytes(buf[off + 4..off + 8].try_into().unwrap()) as usize;
        if cmdsize < 8 || off + cmdsize > buf.len() {
            return 0;
        }
        if cmd == 0x2 && off + 24 <= buf.len() {
            symoff = u32::from_le_bytes(buf[off + 8..off + 12].try_into().unwrap()) as usize;
            nsyms = u32::from_le_bytes(buf[off + 12..off + 16].try_into().unwrap()) as usize;
            stroff = u32::from_le_bytes(buf[off + 16..off + 20].try_into().unwrap()) as usize;
            strsize = u32::from_le_bytes(buf[off + 20..off + 24].try_into().unwrap()) as usize;
            break;
        }
        off += cmdsize;
    }

    if nsyms == 0
        || symoff.saturating_add(nsyms.saturating_mul(16)) > buf.len()
        || stroff.saturating_add(strsize) > buf.len()
    {
        return 0;
    }

    let mut patched = 0usize;
    for i in 0..nsyms {
        let noff = symoff + i * 16;
        let n_strx = u32::from_le_bytes(buf[noff..noff + 4].try_into().unwrap()) as usize;
        let n_type = buf[noff + 4];
        let n_desc = u16::from_le_bytes(buf[noff + 6..noff + 8].try_into().unwrap());

        if (n_type & 0xE0) == 0 && (n_type & 0x0F) == 0x0F && n_strx < strsize {
            let s_start = stroff + n_strx;
            let s_slice = &buf[s_start..stroff + strsize];
            let Some(nul) = memchr(0, s_slice) else {
                continue;
            };
            let sname = &s_slice[..nul];
            let is_dup_rt = sname == b"_rust_eh_personality"
                || sname.starts_with(b"___rust_")
                || rust_dup_runtime_ac().is_match(sname);
            if is_dup_rt && (n_desc & 0x0080) == 0 {
                let new_desc = n_desc | 0x0080;
                buf[noff + 6..noff + 8].copy_from_slice(&new_desc.to_le_bytes());
                patched += 1;
            }
        }
    }
    patched
}

fn weaken_rust_staticlib_archive_bytes(mut data: Vec<u8>) -> Option<Vec<u8>> {
    if data.len() < 8 || &data[..8] != b"!<arch>\n" {
        return None;
    }
    let n = data.len();
    let mut pos = 8usize;
    let mut total = 0usize;

    while pos + 60 <= n {
        if &data[pos + 58..pos + 60] != b"`\n" {
            break;
        }
        let name_field = String::from_utf8_lossy(&data[pos..pos + 16])
            .trim()
            .to_string();
        let size_str = String::from_utf8_lossy(&data[pos + 48..pos + 58])
            .trim()
            .to_string();
        let Ok(size) = size_str.parse::<usize>() else {
            break;
        };
        let body_start = pos + 60;
        let body_end = body_start.saturating_add(size);
        if body_end > n {
            break;
        }
        let mut obj_start = body_start;
        if let Some(ext) = name_field.strip_prefix("#1/") {
            if let Ok(ext_len) = ext.parse::<usize>() {
                obj_start = obj_start.saturating_add(ext_len);
            
            }
        }
        if obj_start + 32 <= body_end && &data[obj_start..obj_start + 4] == b"\xcf\xfa\xed\xfe" {
            total += weaken_rust_runtime_dups_in_macho_obj(&mut data[obj_start..body_end]);
        }
        pos = body_end + (body_end & 1);
    }

    if total > 0 {
        Some(data)
    } else {
        None
    }
}

/// Memory-mapped (`memmap2`) multi-Rust `staticlib` coalescer: detects `>= 2` `.a` archives
/// containing `_rust_eh_personality` (across argv, `@rsp`, and `-filelist`) and weakens
/// duplicate runtime symbols (`N_WEAK_DEF` = `0x0080`) in parallel temp copies.
pub fn coalesce_duplicate_rust_staticlibs(
    tokens: &[String],
    temps: &mut TempGuard,
) -> Vec<String> {
    let mut candidate_paths: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();

    let mut consider = |raw: &str| {
        let s = raw.trim();
        if s.is_empty() || s.starts_with('-') || !s.ends_with(".a") {
            return;
        }
        let p = Path::new(s);
        if !p.is_file() {
            return;
        }
        let rp = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        if seen.insert(rp.clone()) {
            candidate_paths.push(rp);
        }
    };

    let mut scan_tokens = |seq: &[String]| {
        let mut i = 0;
        while i < seq.len() {
            let tok = &seq[i];
            if tok == "-filelist" && i + 1 < seq.len() {
                if let Ok(raw) = fs::read_to_string(&seq[i + 1]) {
                    for ln in raw.lines() {
                        consider(ln);
                    }
                }
                i += 2;
                continue;
            }
            if tok.starts_with('@') && tok.len() > 1 && Path::new(&tok[1..]).is_file() {
                if let Ok(raw) = fs::read_to_string(&tok[1..]) {
                    let inner = split_response_tokens(&raw);
                    let mut j = 0;
                    while j < inner.len() {
                        if inner[j] == "-filelist" && j + 1 < inner.len() {
                            if let Ok(fl) = fs::read_to_string(&inner[j + 1]) {
                                for ln in fl.lines() {
                                    consider(ln);
                                }
                            }
                            j += 2;
                            continue;
                        }
                        consider(&inner[j]);
                        j += 1;
                    }
                }
                i += 1;
                continue;
            }
            consider(tok);
            i += 1;
        }
    };

    scan_tokens(tokens);

    // Parallel memmap2 scan for `!<arch>\n` + `_rust_eh_personality`
    let rust_archives: Vec<PathBuf> = candidate_paths
        .into_par_iter()
        .filter(|rp| {
            let Ok(fh) = File::open(rp) else {
                return false;
            };
            let Ok(meta) = fh.metadata() else {
                return false;
            };
            if meta.len() < 8 {
                return false;
            }
            let Ok(mmap) = (unsafe { Mmap::map(&fh) }) else {
                return false;
            };
            &mmap[..8] == b"!<arch>\n" && rust_eh_finder().find(&mmap).is_some()
        })
        .collect();

    if rust_archives.len() < 2 {
        return tokens.to_vec();
    }

    // Parallel archive weakening via memmap2 read -> copy -> N_WEAK_DEF patch -> temp file
    let weakened_pairs: Vec<(PathBuf, PathBuf)> = rust_archives
        .into_par_iter()
        .filter_map(|rp| {
            let fh = File::open(&rp).ok()?;
            let mmap = unsafe { Mmap::map(&fh) }.ok()?;
            let patched = weaken_rust_staticlib_archive_bytes(mmap.to_vec())?;
            let tmp = make_temp_path("ld64-rust-weak-", ".a");
            fs::write(&tmp, patched).ok()?;
            Some((rp, tmp))
        })
        .collect();

    let mut weakened_map: HashMap<PathBuf, String> = HashMap::new();
    for (orig, tmp) in weakened_pairs {
        temps.push(tmp.clone());
        weakened_map.insert(orig, tmp.to_string_lossy().into_owned());
    }
    if weakened_map.is_empty() {
        return tokens.to_vec();
    }

    let rewrite_fl = |fl_path: &Path, temps: &mut TempGuard| -> Option<String> {
        let raw = fs::read_to_string(fl_path).ok()?;
        let mut changed = false;
        let mut new_lines = Vec::new();
        for ln in raw.lines() {
            let s = ln.trim();
            if s.ends_with(".a") && Path::new(s).is_file() {
                let rp = fs::canonicalize(s).unwrap_or_else(|_| PathBuf::from(s));
                if let Some(repl) = weakened_map.get(&rp) {
                    new_lines.push(repl.clone());
                    changed = true;
                    continue;
                }
            }
            new_lines.push(ln.to_string());
        }
        if !changed {
            return None;
        }
        let tmp = make_temp_path("ld64-fl-rust-", ".txt");
        fs::write(&tmp, format!("{}\n", new_lines.join("\n"))).ok()?;
        temps.push(tmp.clone());
        Some(tmp.to_string_lossy().into_owned())
    };

    let mut out = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        let tok = &tokens[i];
        if tok == "-filelist" && i + 1 < tokens.len() {
            let fl_p = Path::new(&tokens[i + 1]);
            if let Some(new_fl) = rewrite_fl(fl_p, temps) {
                out.push("-filelist".to_string());
                out.push(new_fl);
            } else {
                out.push(tok.clone());
                out.push(tokens[i + 1].clone());
            }
            i += 2;
            continue;
        }
        if tok.starts_with('@') && tok.len() > 1 && Path::new(&tok[1..]).is_file() {
            if let Ok(raw) = fs::read_to_string(&tok[1..]) {
                let inner = split_response_tokens(&raw);
                let mut new_inner = Vec::with_capacity(inner.len());
                let mut inner_changed = false;
                let mut j = 0;
                while j < inner.len() {
                    let it = &inner[j];
                    if it == "-filelist" && j + 1 < inner.len() {
                        if let Some(new_fl) = rewrite_fl(Path::new(&inner[j + 1]), temps) {
                            new_inner.push("-filelist".to_string());
                            new_inner.push(new_fl);
                            inner_changed = true;
                            j += 2;
                            continue;
                        
                        }
                    }
                    if it.ends_with(".a") && !it.starts_with('-') && Path::new(it).is_file() {
                        let rp = fs::canonicalize(it).unwrap_or_else(|_| PathBuf::from(it));
                        if let Some(repl) = weakened_map.get(&rp) {
                            new_inner.push(repl.clone());
                            inner_changed = true;
                            j += 1;
                            continue;
                        }
                    }
                    new_inner.push(it.clone());
                    j += 1;
                }
                if inner_changed {
                    let tmp = make_temp_path("ld64-rsp-rust-", ".rsp");
                    let body = new_inner
                        .iter()
                        .map(|t| format_response_token(t))
                        .collect::<Vec<_>>()
                        .join("\n")
                        + "\n";
                    if fs::write(&tmp, body).is_ok() {
                        temps.push(tmp.clone());
                        out.push(format!("@{}", tmp.display()));
                        i += 1;
                        continue;
                    }
                }
            
            }
        }
        if tok.ends_with(".a") && !tok.starts_with('-') && Path::new(tok).is_file() {
            let rp = fs::canonicalize(tok).unwrap_or_else(|_| PathBuf::from(tok));
            if let Some(repl) = weakened_map.get(&rp) {
                out.push(repl.clone());
                i += 1;
                continue;
            }
        }
        out.push(tok.clone());
        i += 1;
    }
    out
}

fn read_sdk_version_json(sdk_path: &Path, fallback: &str) -> String {
    let settings = sdk_path.join("SDKSettings.json");
    if let Ok(raw) = fs::read_to_string(settings) {
        if let Ok(val) = serde_json::from_str::<Value>(&raw) {
            if let Some(v) = val.get("Version").and_then(|x| x.as_str()) {
                let t = v.trim();
                if !t.is_empty() {
                    return t.to_string();
                }
            
            }
        }
    }
    fallback.to_string()
}

fn infer_platform_version_from_legacy(tokens: &[String], sdk_path: &str) -> Option<Vec<String>> {
    if tokens.iter().any(|t| t == "-platform_version") {
        return None;
    }
    for (idx, tok) in tokens.iter().enumerate() {
        if let Some((plat, default_min)) = version_min_meta(tok) {
            let min_ver = if idx + 1 < tokens.len() && !tokens[idx + 1].starts_with('-') {
                tokens[idx + 1].as_str()
            } else {
                default_min
            };
            let sdk_ver = if !sdk_path.is_empty() {
                read_sdk_version_json(Path::new(sdk_path), min_ver)
            } else {
                min_ver.to_string()
            };
            return Some(vec![
                "-platform_version".to_string(),
                plat.to_string(),
                min_ver.to_string(),
                sdk_ver,
            ]);
        }
    }
    None
}

fn strip_legacy_version_min(tokens: Vec<String>) -> Vec<String> {
    let mut out = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        if version_min_meta(&tokens[i]).is_some() {
            i += 1;
            if i < tokens.len() && !tokens[i].starts_with('-') {
                i += 1;
            }
            continue;
        }
        out.push(tokens[i].clone());
        i += 1;
    }
    out
}

pub fn build_ld64_wrapper_args(
    raw_args: &[String],
    cfg: &DriverConfig,
    env_map: &HashMap<String, String>,
    temps: &mut TempGuard,
) -> Result<(Vec<String>, LinkerContext), String> {
    let ctx = build_linker_context(raw_args, cfg, env_map);
    let mut visited = HashSet::new();
    let mut rewritten = rewrite_args_recursive(raw_args, &ctx, &mut visited, temps)?;

    let is_probe = rewritten.is_empty()
        || rewritten
            .iter()
            .any(|t| PROBE_FLAGS.contains(&t.as_str()));
    if is_probe || rewritten.iter().any(|t| t == "-r") {
        return Ok((rewritten, ctx));
    }

    // F25: Non-macOS framework filtering across argv & @rsp
    if ctx.platform != "macos" {
        let (filtered, _) = filter_f25_frameworks_recursive(&rewritten, temps, 0);
        rewritten = filtered;
    }

    rewritten = expand_xcframeworks_and_thin_fat_archives(&rewritten, &ctx, temps);
    rewritten = coalesce_duplicate_rust_staticlibs(&rewritten, temps);

    let inspected = collect_all_tokens_for_inspection(&rewritten);
    let sdk = ctx.sdk_for_platform(None).to_string();
    if !sdk.is_empty() {
        let sdk_clean = sdk.trim_end_matches(['/', '\\']);
        let lib_flag = format!("-L{sdk_clean}/usr/lib");
        if !inspected.contains(&lib_flag) {
            rewritten.push(lib_flag);
        }
        let sdk_swift = Path::new(&sdk).join("usr/lib/swift");
        if sdk_swift.is_dir() {
            let f = format!("-L{}", sdk_swift.display());
            if !inspected.contains(&f) {
                rewritten.push(f);
            }
        }
        let fw_flag = format!("-F{sdk_clean}/System/Library/Frameworks");
        if !inspected.contains(&fw_flag) {
            rewritten.push(fw_flag);
        }
    }

    let swift_dir = ctx.swift_dir_for_platform(None);
    if !swift_dir.is_empty() {
        let clean = swift_dir.trim_end_matches(['/', '\\']);
        let f = format!("-L{clean}");
        if !inspected.contains(&f) {
            rewritten.push(f);
        }
    }

    if ctx.platform == "macos" && !ctx.clang_rt_osx.is_empty() {
        if !inspected.iter().any(|t| t.contains("libclang_rt.osx.a")) {
            rewritten.push(ctx.clang_rt_osx.clone());
        }
    } else if ctx.platform == "ios" && !ctx.clang_rt_ios.is_empty() {
        if !inspected.iter().any(|t| t.contains("libclang_rt.ios.a")) {
            rewritten.push(ctx.clang_rt_ios.clone());
        }
        if !sdk.is_empty() {
            let compat56 = Path::new(&sdk).join("usr/lib/swift/libswiftCompatibility56.a");
            if compat56.is_file() {
                let s = compat56.to_string_lossy().into_owned();
                if !rewritten.contains(&s) {
                    rewritten.push(s);
                }
            }
        }
    } else if ctx.platform == "ios-simulator" && !ctx.clang_rt_iossim.is_empty()
        && !inspected.iter().any(|t| t.contains("libclang_rt.iossim.a")) {
            rewritten.push(ctx.clang_rt_iossim.clone());
        }

    // F25: Default `-dead_strip_dylibs` for mobile/embedded executables & dynamic libs
    let has_dead_strip = inspected.iter().any(|t| t == "-dead_strip_dylibs");
    let mut dead_strip_active = has_dead_strip;
    if ctx.platform != "macos" {
        let is_static = inspected.iter().any(|t| t == "-static" || t == "-r");
        let has_no_dead_strip = inspected
            .iter()
            .any(|t| t == "-no_dead_strip_inits_and_terms");
        if !is_static && !has_no_dead_strip && !has_dead_strip {
            rewritten.push("-dead_strip_dylibs".to_string());
            dead_strip_active = true;
        }
    }

    // F35: Keep dynamically-queried frameworks (WebKit / objc2-web-kit) loaded under -dead_strip_dylibs
    if dead_strip_active {
        let (promoted, _) = promote_f35_needed_frameworks_recursive(&rewritten, temps, 0);
        rewritten = promoted;
    }

    // F23: iOS UIKit scene bridge injection
    if matches!(ctx.platform.as_str(), "ios" | "ios-simulator")
        && env_map
            .get("APPLE_CROSS_SKIP_SCENE_BRIDGE")
            .map(|s| s.trim())
            != Some("1")
    {
        let non_exec = [
            "-dylib",
            "-dynamiclib",
            "-bundle",
            "-r",
            "-preload",
            "-static",
            "-kext",
            "-dylinker",
        ];
        let is_exec = !inspected.iter().any(|t| non_exec.contains(&t.as_str()));
        if is_exec {
            let mut links_uikit = false;
            let mut links_swiftui = false;
            let fw_flags = [
                "-framework",
                "-weak_framework",
                "-reexport_framework",
                "-upward_framework",
                "-needed_framework",
            ];
            for (idx, tok) in inspected.iter().enumerate() {
                if fw_flags.contains(&tok.as_str()) && idx + 1 < inspected.len() {
                    match inspected[idx + 1].as_str() {
                        "UIKit" => links_uikit = true,
                        "SwiftUI" => links_swiftui = true,
                        _ => {}
                    }
                } else if tok.contains("UIKit.framework/") || tok.ends_with("/UIKit.tbd") {
                    links_uikit = true;
                } else if tok.contains("SwiftUI.framework/") || tok.ends_with("/SwiftUI.tbd") {
                    links_swiftui = true;
                }
            }
            if links_uikit && !links_swiftui {
                let is_sim = ctx.platform == "ios-simulator";
                let mut br_obj = if is_sim {
                    ctx.iossim_scene_bridge_obj.clone()
                } else {
                    ctx.ios_scene_bridge_obj.clone()
                };
                if br_obj.is_empty() {
                    if let Some(mc_bin) = env_map.get("MACOS_CROSS_BIN").filter(|s| !s.trim().is_empty()) {
                        if let Some(parent) = Path::new(mc_bin.trim()).parent() {
                            let cand = parent.join("ios-scene-bridge").join(format!(
                                "apple_cross_scene_bridge_{}.o",
                                if is_sim { "iossim" } else { "ios" }
                            ));
                            if cand.is_file() {
                                br_obj = cand.to_string_lossy().into_owned();
                            }
                        
                        }
                    }
                }
                if !br_obj.is_empty()
                    && Path::new(&br_obj).is_file()
                    && !inspected.iter().any(|t| t.contains("apple_cross_scene_bridge"))
                {
                    rewritten.push(br_obj);
                    rewritten.push("-u".to_string());
                    rewritten.push("_OBJC_CLASS_$___AppleCrossSceneBridgeDelegate".to_string());
                }
            }
        }
    }

    if let Some(mut pv) = infer_platform_version_from_legacy(&inspected, &sdk) {
        let cleaned = strip_legacy_version_min(rewritten);
        pv.extend(cleaned);
        rewritten = pv;
    } else if inspected.iter().any(|t| t == "-platform_version") {
        rewritten = strip_legacy_version_min(rewritten);
    }

    rewritten = dedup_and_sanitize_linker_args(rewritten);

    Ok((rewritten, ctx))
}

pub fn maybe_spill_rsp(
    program: &str,
    prefix_unspilled: &[String],
    args: Vec<String>,
    env_map: &HashMap<String, String>,
    temps: &mut TempGuard,
) -> Result<Vec<String>, String> {
    let threshold = env_map
        .get("APPLE_CROSS_RSP_THRESHOLD")
        .and_then(|s| s.trim().parse::<usize>().ok())
        .unwrap_or(DEFAULT_RSP_THRESHOLD_CHARS);

    let est_len: usize = program.len()
        + 3
        + prefix_unspilled.iter().map(|t| t.len() + 3).sum::<usize>()
        + args.iter().map(|t| t.len() + 3).sum::<usize>();

    if args.is_empty() || est_len <= threshold {
        let mut combined = prefix_unspilled.to_vec();
        combined.extend(args);
        return Ok(combined);
    }

    let rsp = make_temp_path("apple-cross-cmd-", ".rsp");
    let body = args
        .iter()
        .map(|t| format_response_token(t))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    fs::write(&rsp, body).map_err(|e| format!("Failed writing spilled @rsp: {e}"))?;
    temps.push(rsp.clone());

    let mut combined = prefix_unspilled.to_vec();
    combined.push(format!("@{}", rsp.display()));
    Ok(combined)
}

fn resolve_clang_driver_cmd(
    cfg: &DriverConfig,
    user_args: &[String],
    env_map: &HashMap<String, String>,
    wsl: bool,
    temps: &mut TempGuard,
) -> Result<(String, Vec<String>, Option<String>), String> {
    let is_ios = cfg.mode == "ios-clang";
    let is_cxx = cfg.is_cxx;
    let is_sim = cfg.is_sim;
    let arch = if cfg.arch.is_empty() {
        "arm64"
    } else {
        cfg.arch.as_str()
    };
    let compiler_env_key = if is_cxx {
        "MACOS_CROSS_CLANGXX"
    } else {
        "MACOS_CROSS_CLANG"
    };
    let compiler_stem = if is_cxx { "clang++" } else { "clang" };

    let compiler = env_map
        .get(compiler_env_key)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let cp = cfg.compiler_path.trim();
            if !cp.is_empty() {
                Some(cp.to_string())
            } else {
                None
            }
        })
        .or_else(|| find_llvm_tool(compiler_stem, env_map, wsl))
        .unwrap_or_else(|| {
            if cfg!(windows) {
                format!("{compiler_stem}.exe")
            } else {
                format!("{compiler_stem}-18")
            }
        });

    // Handle --print-prog-name / -print-prog-name
    let mut prog_name = String::new();
    let mut next_is_prog = false;
    for tok in user_args {
        if next_is_prog {
            prog_name = tok.clone();
            next_is_prog = false;
            continue;
        }
        if tok == "--print-prog-name" || tok == "-print-prog-name" {
            next_is_prog = true;
        } else if let Some(v) = tok
            .strip_prefix("--print-prog-name=")
            .or_else(|| tok.strip_prefix("-print-prog-name="))
        {
            prog_name = v.to_string();
        }
    }
    if !prog_name.is_empty() {
        let mapped = match prog_name.as_str() {
            "strip" => Some("llvm-strip"),
            "dsymutil" => Some("dsymutil"),
            "ar" => Some("llvm-ar"),
            "ranlib" => Some("llvm-ranlib"),
            "lipo" => Some("llvm-lipo"),
            "install_name_tool" => Some("llvm-install-name-tool"),
            _ => None,
        };
        if let Some(mstem) = mapped {
            if !cfg.bin_dir.is_empty() {
                let local_cand = Path::new(&cfg.bin_dir).join(if cfg!(windows) {
                    format!("{mstem}.exe")
                } else {
                    mstem.to_string()
                });
                if local_cand.is_file() {
                    return Ok((
                        compiler,
                        Vec::new(),
                        Some(local_cand.to_string_lossy().into_owned()),
                    ));
                }
            }
            if let Some(hit) = find_llvm_tool(mstem, env_map, wsl) {
                return Ok((compiler, Vec::new(), Some(hit)));
            }
        }
        return Ok((compiler, user_args.to_vec(), None));
    }

    let llvm_sys = if !cfg.llvm_sys.is_empty() {
        cfg.llvm_sys.as_str()
    } else if is_ios {
        "ios"
    } else {
        "macos"
    };
    let sdk_env_key = if !cfg.sdk_env_key.is_empty() {
        cfg.sdk_env_key.as_str()
    } else if is_ios {
        if is_sim {
            "IPHONESIMULATOR_SDKROOT"
        } else {
            "IPHONEOS_SDKROOT"
        }
    } else {
        "MACOSX_SDKROOT"
    };
    let sdk = env_or_cfg(env_map, &[sdk_env_key], &cfg.sdk_path);

    let deploy_env_key = if !cfg.deploy_env_key.is_empty() {
        cfg.deploy_env_key.as_str()
    } else if is_ios {
        "IPHONEOS_DEPLOYMENT_TARGET"
    } else {
        "MACOSX_DEPLOYMENT_TARGET"
    };
    let deploy_fallback = if cfg.deployment_target.is_empty() {
        "13.0"
    } else {
        cfg.deployment_target.as_str()
    };
    let deploy = env_or_cfg(env_map, &[deploy_env_key], deploy_fallback);

    let rt_env_key = if !cfg.rt_env_key.is_empty() {
        cfg.rt_env_key.as_str()
    } else if is_ios {
        if is_sim {
            "APPLE_CLANG_RT_IOSSIM"
        } else {
            "APPLE_CLANG_RT_IOS"
        }
    } else {
        "APPLE_CLANG_RT_OSX"
    };
    let clang_rt = env_or_cfg(env_map, &[rt_env_key], &cfg.clang_rt_path);

    let mut is_info = user_args.len() == 1 && user_args[0] == "-v";
    let mut is_compile_only = false;
    let mut has_min_ver = false;
    let mut has_target = false;
    let mut has_sysroot = false;
    let mut has_clang_rt = false;
    let mut expanded_args: Vec<String> = Vec::with_capacity(user_args.len());
    let mut expect_xcfw = false;
    let mut expect_isysroot = false;

    for tok in user_args {
        if expect_isysroot {
            expect_isysroot = false;
            if is_ios
                && (tok.contains("MacOSX") && (tok.ends_with(".sdk") || tok.ends_with(".sdk/")))
                && !sdk.is_empty()
            {
                expanded_args.push(sdk.clone());
            } else {
                expanded_args.push(tok.clone());
            }
            continue;
        }
        if expect_xcfw {
            expect_xcfw = false;
            let sl = resolve_xcframework_slice(Path::new(tok), llvm_sys, arch, is_sim)?;
            if sl
                .library_path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("framework"))
            {
                expanded_args.push(format!("-F{}", sl.slice_dir.display()));
                expanded_args.push("-framework".to_string());
                expanded_args.push(
                    sl.library_path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .to_string(),
                );
            } else {
                if let Some(hdir) = sl.headers_dir {
                    if hdir.is_dir() {
                        expanded_args.push(format!("-I{}", hdir.display()));
                    
                    }
                }
                expanded_args.push(sl.library_path.to_string_lossy().into_owned());
            }
            continue;
        }

        if tok == "-xcframework" {
            expect_xcfw = true;
            continue;
        }
        if matches!(tok.as_str(), "--version" | "-dumpversion" | "-dumpmachine")
            || tok.starts_with("-print-")
            || tok.starts_with("--print-")
        {
            is_info = true;
        } else if matches!(
            tok.as_str(),
            "-c" | "-E" | "-S" | "-M" | "-MM" | "-fsyntax-only"
        ) {
            is_compile_only = true;
        } else if tok.starts_with("-mmacosx-version-min=")
            || tok.starts_with("-mmacos-version-min=")
            || tok.starts_with("-miphoneos-version-min=")
            || tok.starts_with("-mtargetos=")
        {
            has_min_ver = true;
        } else if tok == "-target" || tok == "--target" || tok.starts_with("--target=") {
            has_target = true;
        } else if tok == "-isysroot" {
            has_sysroot = true;
            expect_isysroot = true;
            expanded_args.push(tok.clone());
            continue;
        } else if tok == "--sysroot" || tok.starts_with("--sysroot=") {
            has_sysroot = true;
        } else if tok.contains("libclang_rt.") && tok.ends_with(".a") {
            has_clang_rt = true;
        }
        expanded_args.push(tok.clone());
    }

    if is_info {
        return Ok((compiler, user_args.to_vec(), None));
    }

    let mut common_args: Vec<String> = Vec::with_capacity(16);
    if !has_target {
        common_args.push("-target".to_string());
        if is_ios {
            let sim_suf = if is_sim { "-simulator" } else { "" };
            common_args.push(format!("{arch}-apple-{llvm_sys}{deploy}{sim_suf}"));
        } else if has_min_ver {
            common_args.push(format!("{arch}-apple-darwin"));
        } else {
            common_args.push(format!("{arch}-apple-macos{deploy}"));
        }
    }
    if !has_sysroot && !sdk.is_empty() {
        common_args.push("-isysroot".to_string());
        common_args.push(sdk.clone());
    }
    if !sdk.is_empty() {
        common_args.push("-iframework".to_string());
        common_args.push(
            Path::new(&sdk)
                .join("System/Library/Frameworks")
                .to_string_lossy()
                .into_owned(),
        );
    }
    let applied_res_dir = !cfg.clang_resource_dir.is_empty()
        && Path::new(&cfg.clang_resource_dir).join("include").is_dir();
    if applied_res_dir {
        common_args.push("-resource-dir".to_string());
        common_args.push(cfg.clang_resource_dir.clone());
    }
    if is_cxx && !cfg.cxx_include_dir.is_empty() && Path::new(&cfg.cxx_include_dir).is_dir() {
        common_args.push("-idirafter".to_string());
        common_args.push(cfg.cxx_include_dir.clone());
    }
    if !applied_res_dir
        && !cfg.clang_include_dir.is_empty()
        && Path::new(&cfg.clang_include_dir).is_dir()
        && !Path::new(&cfg.clang_include_dir).join("module.modulemap").is_file()
    {
        common_args.push("-idirafter".to_string());
        common_args.push(cfg.clang_include_dir.clone());
    }
    if !cfg.brew_sysroot_dir.is_empty()
        && Path::new(&cfg.brew_sysroot_dir).join("include").is_dir()
    {
        common_args.push("-isystem".to_string());
        common_args.push(
            Path::new(&cfg.brew_sysroot_dir)
                .join("include")
                .to_string_lossy()
                .into_owned(),
        );
    }

    let mut full_args = common_args;
    if is_compile_only {
        full_args.extend(expanded_args);
    } else {
        full_args.push("-fuse-ld=lld".to_string());
        if !cfg.ld_bin_dir.is_empty() && Path::new(&cfg.ld_bin_dir).is_dir() {
            full_args.push(format!("-B{}", cfg.ld_bin_dir));
            let cands: &[&str] = if cfg!(windows) {
                &["ld64.lld.exe", "ld64.lld"]
            } else {
                &["ld64.lld"]
            };
            for c in cands {
                let p = Path::new(&cfg.ld_bin_dir).join(c);
                if is_executable_file(&p) {
                    full_args.push(format!("--ld-path={}", p.display()));
                    break;
                }
            }
        } else {
            let found_ld = if cfg!(windows) && !cfg.bin_dir.is_empty() {
                let cand = Path::new(&cfg.bin_dir).join("ld64.lld.exe");
                if cand.is_file() {
                    Some(cand.to_string_lossy().into_owned())
                } else {
                    find_llvm_tool("ld64.lld", env_map, wsl)
                }
            } else {
                find_llvm_tool("ld64.lld", env_map, wsl)
            };
            if let Some(ld_p) = found_ld {
                if let Some(parent) = Path::new(&ld_p).parent() {
                    full_args.push(format!("-B{}", parent.display()));
                }
                if cfg!(windows) {
                    full_args.push(format!("--ld-path={ld_p}"));
                }
            }
        }

        if !sdk.is_empty() {
            full_args.push(format!(
                "-F{}",
                Path::new(&sdk).join("System/Library/Frameworks").display()
            ));
            full_args.push(format!("-L{}", Path::new(&sdk).join("usr/lib").display()));
        }
        if !is_ios && !cfg.swift_macosx_dir.is_empty() && Path::new(&cfg.swift_macosx_dir).is_dir()
        {
            full_args.push(format!("-L{}", cfg.swift_macosx_dir));
        }
        if !cfg.brew_sysroot_dir.is_empty()
            && Path::new(&cfg.brew_sysroot_dir).join("lib").is_dir()
        {
            full_args.push(format!(
                "-L{}",
                Path::new(&cfg.brew_sysroot_dir).join("lib").display()
            ));
        }

        full_args.extend(expanded_args);

        if !has_clang_rt && !clang_rt.is_empty() && Path::new(&clang_rt).is_file() {
            full_args.push("-x".to_string());
            full_args.push("none".to_string());
            full_args.push(clang_rt);
        }
    }

    let final_args = maybe_spill_rsp(&compiler, &[], full_args, env_map, temps)?;
    Ok((compiler, final_args, None))
}

pub fn load_driver_config(
    exe_dir: &Path,
    stem: &str,
    explicit_config: Option<&Path>,
) -> Result<DriverConfig, String> {
    if let Some(p) = explicit_config {
        let raw = fs::read_to_string(p)
            .map_err(|e| format!("Failed reading driver config {}: {e}", p.display()))?;
        return parse_driver_json(&raw, stem);
    }

    let per_stem = exe_dir.join(format!(".{stem}.json"));
    if per_stem.is_file() {
        let raw = fs::read_to_string(&per_stem)
            .map_err(|e| format!("Failed reading {}: {e}", per_stem.display()))?;
        return parse_driver_json(&raw, stem);
    }

    let shared = exe_dir.join(".apple-cross-drivers.json");
    if shared.is_file() {
        let raw = fs::read_to_string(&shared)
            .map_err(|e| format!("Failed reading {}: {e}", shared.display()))?;
        return parse_driver_json(&raw, stem);
    }

    // Also allow ld64.lld invoked without config to default to `ld64-wrapper` mode!
    if stem == "ld64.lld" || stem == "ld64" {
        return Ok(DriverConfig {
            mode: "ld64-wrapper".to_string(),
            ..Default::default()
        });
    }

    Err(format!(
        "No driver config found for {stem:?} in {} (checked .{stem}.json and .apple-cross-drivers.json)",
        exe_dir.display()
    ))
}

fn parse_driver_json(raw: &str, stem: &str) -> Result<DriverConfig, String> {
    let val: Value =
        serde_json::from_str(raw).map_err(|e| format!("Invalid driver config JSON: {e}"))?;
    let mut cfg: DriverConfig = if val.get("mode").is_some() {
        serde_json::from_value(val)
            .map_err(|e| format!("Failed decoding driver config for {stem:?}: {e}"))?
    } else if let Some(entry) = val
        .get("drivers")
        .and_then(|d| d.as_object())
        .and_then(|d| d.get(stem))
    {
        serde_json::from_value(entry.clone())
            .map_err(|e| format!("Failed decoding drivers.{stem}: {e}"))?
    } else if let Some(entry) = val.as_object().and_then(|o| o.get(stem)) {
        serde_json::from_value(entry.clone())
            .map_err(|e| format!("Failed decoding {stem} config: {e}"))?
    } else {
        return Err(format!("Driver stem {stem:?} not found in JSON manifest"));
    };
    cfg.sanitize_windows_paths();
    Ok(cfg)
}

pub fn run_driver_invocation(
    stem: &str,
    exe_dir: &Path,
    explicit_config: Option<&Path>,
    user_args: &[String],
) -> Result<i32, String> {
    let cfg = load_driver_config(exe_dir, stem, explicit_config)?;
    let mut env_map: HashMap<String, String> = env::vars().collect();
    let wsl = is_wsl_env(&env_map);
    if wsl {
        if let Some(p) = env_map.get("PATH").cloned() {
            env_map.insert("PATH".to_string(), sanitize_wsl_path(&p, true));
        
        }
    }
    // Clear Termux LD_PRELOAD if present
    if env_map
        .get("LD_PRELOAD")
        .is_some_and(|v| v.contains("libtermux-exec"))
    {
        env_map.remove("LD_PRELOAD");
    }

    let mut temps = TempGuard::new();

    let (program, final_args, extra_env) = match cfg.mode.as_str() {
        "macos-clang" | "ios-clang" => {
            let (prog, args, direct_stdout) =
                resolve_clang_driver_cmd(&cfg, user_args, &env_map, wsl, &mut temps)?;
            if let Some(out_line) = direct_stdout {
                println!("{out_line}");
                return Ok(0);
            }
            (prog, args, Vec::new())
        }
        "macos-ld64" => {
            let (prog, prefix) = if let Some(exp) = env_map
                .get("MACOS_CROSS_LD64")
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
            {
                (exp.to_string(), Vec::new())
            } else if !cfg.linker_path.is_empty() {
                (cfg.linker_path.clone(), cfg.linker_args.clone())
            } else if cfg!(windows)
                && !cfg.bin_dir.is_empty()
                && Path::new(&cfg.bin_dir).join("ld64.lld.exe").is_file()
            {
                (
                    Path::new(&cfg.bin_dir)
                        .join("ld64.lld.exe")
                        .to_string_lossy()
                        .into_owned(),
                    Vec::new(),
                )
            } else {
                find_ld64_lld_command(&cfg, &env_map, wsl)?
            };

            let sdk = env_or_cfg(&env_map, &["MACOSX_SDKROOT"], &cfg.sdk_path);
            let clang_rt = env_or_cfg(&env_map, &["APPLE_CLANG_RT_OSX"], &cfg.clang_rt_path);
            let mut has_sysroot = false;
            let mut target_arch = String::new();
            let mut next_arch = false;
            for tok in user_args {
                if next_arch {
                    target_arch = tok.clone();
                    next_arch = false;
                    continue;
                }
                if tok == "-syslibroot" {
                    has_sysroot = true;
                } else if tok == "-arch" {
                    next_arch = true;
                }
            }
            let mut payload = Vec::new();
            if !has_sysroot && !sdk.is_empty() {
                payload.push("-syslibroot".to_string());
                payload.push(sdk.clone());
            }
            if !sdk.is_empty() {
                payload.push(format!(
                    "-F{}",
                    Path::new(&sdk).join("System/Library/Frameworks").display()
                ));
                payload.push(format!("-L{}", Path::new(&sdk).join("usr/lib").display()));
            }
            if !cfg.swift_macosx_dir.is_empty() && Path::new(&cfg.swift_macosx_dir).is_dir() {
                payload.push(format!("-L{}", cfg.swift_macosx_dir));
            }
            if target_arch == "x86_64"
                && !cfg.brew_sysroot_x64.is_empty()
                && Path::new(&cfg.brew_sysroot_x64).join("lib").is_dir()
            {
                payload.push(format!(
                    "-L{}",
                    Path::new(&cfg.brew_sysroot_x64).join("lib").display()
                ));
            } else if !cfg.brew_sysroot_arm64.is_empty()
                && Path::new(&cfg.brew_sysroot_arm64).join("lib").is_dir()
            {
                payload.push(format!(
                    "-L{}",
                    Path::new(&cfg.brew_sysroot_arm64).join("lib").display()
                ));
            }
            payload.extend(user_args.iter().cloned());
            if collect_all_tokens_for_inspection(&payload)
                .iter()
                .any(|t| t == "-dead_strip_dylibs")
            {
                let (promoted, _) =
                    promote_f35_needed_frameworks_recursive(&payload, &mut temps, 0);
                payload = promoted;
            }
            if !clang_rt.is_empty() && Path::new(&clang_rt).is_file() {
                payload.push(clang_rt);
            }
            payload = dedup_and_sanitize_linker_args(payload);
            if env_map
                .get("APPLE_CROSS_DISABLE_LLD_THREADS")
                .map(|s| s.trim())
                != Some("1")
            {
                let caps = resolve_lld_parallel_caps(&cfg, &prog, &prefix);
                let threads = cfg
                    .lld_threads
                    .filter(|&n| n > 0)
                    .unwrap_or_else(default_lld_threads);
                inject_ld64_parallel_flags(&mut payload, caps, threads);
            }
            let args = maybe_spill_rsp(&prog, &prefix, payload, &env_map, &mut temps)?;
            (prog, args, Vec::new())
        }
        "ld64-wrapper" => {
            let (mut rewritten, _ctx) =
                build_ld64_wrapper_args(user_args, &cfg, &env_map, &mut temps)?;
            let (prog, prefix) = find_ld64_lld_command(&cfg, &env_map, wsl)?;
            if env_map
                .get("APPLE_CROSS_DISABLE_LLD_THREADS")
                .map(|s| s.trim())
                != Some("1")
            {
                let caps = resolve_lld_parallel_caps(&cfg, &prog, &prefix);
                let threads = cfg
                    .lld_threads
                    .filter(|&n| n > 0)
                    .unwrap_or_else(default_lld_threads);
                inject_ld64_parallel_flags(&mut rewritten, caps, threads);
            }
            let args = maybe_spill_rsp(&prog, &prefix, rewritten, &env_map, &mut temps)?;
            (prog, args, Vec::new())
        }
        "swiftc" => {
            let mut has_target = false;
            let mut has_sdk = false;
            let mut eff_sdk = strip_verbatim_prefix_str(&cfg.sdk_path);
            let mut prev_sdk = false;
            for tok in user_args {
                if prev_sdk {
                    eff_sdk = strip_verbatim_prefix_str(tok);
                    prev_sdk = false;
                    continue;
                }
                if tok == "-target" || tok == "--target" || tok.starts_with("-target=") {
                    has_target = true;
                } else if tok == "-sdk" || tok == "--sdk" {
                    has_sdk = true;
                    prev_sdk = true;
                } else if let Some(v) = tok
                    .strip_prefix("-sdk=")
                    .or_else(|| tok.strip_prefix("--sdk="))
                {
                    has_sdk = true;
                    eff_sdk = strip_verbatim_prefix_str(v);
                }
            }
            let mut payload = Vec::new();
            if !has_target && !cfg.default_target.is_empty() {
                payload.push("-target".to_string());
                payload.push(cfg.default_target.clone());
            }
            if !has_sdk && !cfg.sdk_path.is_empty() {
                payload.push("-sdk".to_string());
                payload.push(cfg.sdk_path.clone());
            }
            payload.extend(cfg.base_flags.iter().cloned());
            if !eff_sdk.is_empty() {
                payload.push("-Xclang-linker".to_string());
                payload.push("-isysroot".to_string());
                payload.push("-Xclang-linker".to_string());
                payload.push(eff_sdk.clone());
            }
            payload.extend(user_args.iter().cloned());
            let args = maybe_spill_rsp(&cfg.swiftc_exe, &[], payload, &env_map, &mut temps)?;
            (
                cfg.swiftc_exe.clone(),
                args,
                vec![("SDKROOT".to_string(), eff_sdk)],
            )
        }
        "exec" => {
            let mut args = cfg.prefix_args.clone();
            args.extend(user_args.iter().cloned());
            let extra: Vec<(String, String)> =
                cfg.env.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
            (cfg.executable.clone(), args, extra)
        }
        other => return Err(format!("Unsupported driver mode: {other:?}")),
    };

    if env_map
        .get("APPLE_CROSS_DRIVER_DRY_RUN")
        .map(|s| s.trim())
        == Some("1")
    {
        let out = DryRunOutput {
            ok: true,
            stem: stem.to_string(),
            mode: cfg.mode.clone(),
            program,
            args: final_args,
        };
        println!(
            "{}",
            serde_json::to_string(&out).unwrap_or_else(|_| r#"{"ok":true}"#.to_string())
        );
        return Ok(0);
    }

    let mut cmd = Command::new(&program);
    cmd.args(&final_args);
    if wsl {
        if let Some(p) = env_map.get("PATH") {
            cmd.env("PATH", p);
        
        }
    }
    if env::var("LD_PRELOAD")
        .is_ok_and(|v| v.contains("libtermux-exec"))
    {
        cmd.env_remove("LD_PRELOAD");
    }
    // On HarmonyOS / Harmonybrew hosts, prepend opt/llvm/lib & musl-compat to LD_LIBRARY_PATH
    let hb_paths = discover_harmonybrew_paths_with(&env_map);
    if is_harmonyos_environment_with(&env_map) || !hb_paths.lib_dirs.is_empty() {
        let base_ld = extra_env
            .iter()
            .rev()
            .find(|(k, _)| k == "LD_LIBRARY_PATH")
            .map(|(_, v)| v.as_str())
            .or_else(|| env_map.get("LD_LIBRARY_PATH").map(|s| s.as_str()));
        if let Some(merged_ld) = prepend_ld_library_path(base_ld, &hb_paths.lib_dirs) {
            cmd.env("LD_LIBRARY_PATH", merged_ld);
        }
    }
    for (k, v) in extra_env {
        if k == "LD_LIBRARY_PATH" && (is_harmonyos_environment_with(&env_map) || !hb_paths.lib_dirs.is_empty()) {
            continue;
        }
        cmd.env(k, v);
    }

    // On Unix with no temp files to clean up, exec() directly for zero extra wait overhead.
    #[cfg(unix)]
    if temps.files.is_empty() {
        use std::os::unix::process::CommandExt;
        let err = cmd.exec();
        return Err(format!("Failed executing {program}: {err}"));
    }

    let status = cmd
        .status()
        .map_err(|e| format!("Failed spawning {program}: {e}"))?;
    Ok(status.code().unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_minimal_macho_obj_with_symbol(sym_name: &str) -> Vec<u8> {
        let mut strtab = Vec::new();
        strtab.push(0u8);
        let strx = strtab.len() as u32;
        strtab.extend_from_slice(sym_name.as_bytes());
        strtab.push(0u8);

        let symoff = 32 + 24;
        let stroff = symoff + 16;
        let mut obj = Vec::new();
        // mach_header_64 (MH_OBJECT = 1, 1 load command LC_SYMTAB)
        obj.extend_from_slice(&0xFEED_FACFu32.to_le_bytes());
        obj.extend_from_slice(&0x0100_000Cu32.to_le_bytes());
        obj.extend_from_slice(&0u32.to_le_bytes());
        obj.extend_from_slice(&1u32.to_le_bytes());
        obj.extend_from_slice(&1u32.to_le_bytes());
        obj.extend_from_slice(&24u32.to_le_bytes());
        obj.extend_from_slice(&0u32.to_le_bytes());
        obj.extend_from_slice(&0u32.to_le_bytes());
        // LC_SYMTAB (cmd=2, cmdsize=24)
        obj.extend_from_slice(&2u32.to_le_bytes());
        obj.extend_from_slice(&24u32.to_le_bytes());
        obj.extend_from_slice(&(symoff as u32).to_le_bytes());
        obj.extend_from_slice(&1u32.to_le_bytes());
        obj.extend_from_slice(&(stroff as u32).to_le_bytes());
        obj.extend_from_slice(&(strtab.len() as u32).to_le_bytes());
        // nlist_64: n_strx, n_type=0x0F (N_EXT|N_SECT), n_sect=1, n_desc=0, n_value=0
        obj.extend_from_slice(&strx.to_le_bytes());
        obj.push(0x0F);
        obj.push(1);
        obj.extend_from_slice(&0u16.to_le_bytes());
        obj.extend_from_slice(&0u64.to_le_bytes());
        obj.extend_from_slice(&strtab);
        obj
    }

    fn build_ar_archive(member_name: &str, body: &[u8]) -> Vec<u8> {
        let mut out = b"!<arch>\n".to_vec();
        let hdr = format!(
            "{:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n",
            member_name,
            0,
            0,
            0,
            100644,
            body.len()
        );
        assert_eq!(hdr.len(), 60);
        out.extend_from_slice(hdr.as_bytes());
        out.extend_from_slice(body);
        if body.len() % 2 == 1 {
            out.push(b'\n');
        }
        out
    }

    #[test]
    fn windows_rsp_roundtrip_and_f25_filter_and_f23_bridge_and_rust_weakener() {
        // 1. Windows backslash escaping roundtrip
        let raw_win = r"-LD:\a\_temp\iPhoneOS.sdk\usr\lib";
        let formatted = format_response_token(raw_win);
        assert_eq!(formatted, r#""-LD:\\a\\_temp\\iPhoneOS.sdk\\usr\\lib""#);
        assert_eq!(split_response_tokens(&formatted), vec![raw_win.to_string()]);

        // 2. Full ld64-wrapper F25 + F23 + multi-Rust staticlib N_WEAK_DEF test
        let tmp = make_temp_path("driver-unit-", "");
        fs::create_dir_all(&tmp).unwrap();
        let sdk = tmp.join("iPhoneOS.sdk");
        fs::create_dir_all(sdk.join("usr/lib")).unwrap();
        fs::create_dir_all(sdk.join("System/Library/Frameworks")).unwrap();

        let bridge_o = tmp.join("apple_cross_scene_bridge_ios.o");
        fs::write(&bridge_o, b"OBJ").unwrap();

        let ar1 = tmp.join("libcrate_a.a");
        let ar2 = tmp.join("libcrate_b.a");
        let obj1 = build_minimal_macho_obj_with_symbol("_rust_eh_personality");
        let obj2 = build_minimal_macho_obj_with_symbol("_rust_eh_personality");
        fs::write(&ar1, build_ar_archive("a.o", &obj1)).unwrap();
        fs::write(&ar2, build_ar_archive("b.o", &obj2)).unwrap();

        let rsp = tmp.join("args.rsp");
        fs::write(
            &rsp,
            "-framework\nApplicationServices\n-weak_framework\nAppKit\n-framework\nUIKit\n",
        )
        .unwrap();

        let cfg = DriverConfig {
            mode: "ld64-wrapper".to_string(),
            iphoneos_sdk: sdk.to_string_lossy().into_owned(),
            ios_scene_bridge_obj: bridge_o.to_string_lossy().into_owned(),
            ..Default::default()
        };
        let env_map = HashMap::new();
        let mut temps = TempGuard::new();
        let raw_args = vec![
            "-arch".to_string(),
            "arm64".to_string(),
            "-platform_version".to_string(),
            "ios".to_string(),
            "16.0".to_string(),
            "18.0".to_string(),
            format!("@{}", rsp.display()),
            ar1.to_string_lossy().into_owned(),
            ar2.to_string_lossy().into_owned(),
        ];

        let (rewritten, _ctx) =
            build_ld64_wrapper_args(&raw_args, &cfg, &env_map, &mut temps).unwrap();
        let flat = collect_all_tokens_for_inspection(&rewritten);

        // F25 assertions
        assert!(!flat.contains(&"ApplicationServices".to_string()));
        assert!(!flat.contains(&"AppKit".to_string()));
        assert!(flat.contains(&"CoreGraphics".to_string()));
        assert!(flat.contains(&"CoreText".to_string()));
        assert!(flat.contains(&"ImageIO".to_string()));
        assert!(flat.contains(&"-dead_strip_dylibs".to_string()));

        // F23 scene bridge assertions
        assert!(flat.contains(&bridge_o.to_string_lossy().into_owned()));
        assert!(flat.contains(&"_OBJC_CLASS_$___AppleCrossSceneBridgeDelegate".to_string()));

        // Multi-Rust staticlib N_WEAK_DEF assertions
        let weak_a_paths: Vec<&String> = rewritten
            .iter()
            .filter(|t| t.contains("ld64-rust-weak-") && t.ends_with(".a"))
            .collect();
        assert_eq!(weak_a_paths.len(), 2);
        let bytes = fs::read(weak_a_paths[0]).unwrap();
        // Verify n_desc has N_WEAK_DEF (0x0080) inside member Mach-O object (at offset 8 + 60 + 32 + 24 + 6)
        let n_desc_off = 8 + 60 + 32 + 24 + 6;
        let n_desc = u16::from_le_bytes(bytes[n_desc_off..n_desc_off + 2].try_into().unwrap());
        assert_ne!(n_desc & 0x0080, 0);

        // 3. Respect -no_dead_strip_inits_and_terms & SwiftUI skips scene bridge & cyclic @rsp fails
        let mut temps2 = TempGuard::new();
        let swiftui_args = vec![
            "-platform_version".to_string(),
            "ios".to_string(),
            "16.0".to_string(),
            "18.0".to_string(),
            "-framework".to_string(),
            "UIKit".to_string(),
            "-framework".to_string(),
            "SwiftUI".to_string(),
            "-no_dead_strip_inits_and_terms".to_string(),
            "main.o".to_string(),
        ];
        let (rw2, _) = build_ld64_wrapper_args(&swiftui_args, &cfg, &env_map, &mut temps2).unwrap();
        assert!(!rw2.contains(&"-dead_strip_dylibs".to_string()));
        assert!(!rw2.contains(&"_OBJC_CLASS_$___AppleCrossSceneBridgeDelegate".to_string()));

        let rsp_a = tmp.join("cyc_a.rsp");
        let rsp_b = tmp.join("cyc_b.rsp");
        fs::write(&rsp_a, format!("@{}\n", rsp_b.display())).unwrap();
        fs::write(&rsp_b, format!("@{}\n", rsp_a.display())).unwrap();
        let cyc_err = build_ld64_wrapper_args(
            &[format!("@{}", rsp_a.display())],
            &cfg,
            &env_map,
            &mut temps2,
        )
        .unwrap_err();
        assert!(cyc_err.contains("Cyclic @responsefile"));

        // 4. Platform flags AND macOS-only frameworks exclusively inside @args.rsp
        let rsp_only = tmp.join("ios_only_in_rsp.rsp");
        fs::write(
            &rsp_only,
            "-arch\narm64\n-platform_version\nios\n16.0\n18.0\n-framework\nApplicationServices\n-framework\nDiskArbitration\n-framework\nUIKit\nmain.o\n",
        )
        .unwrap();
        let mut temps3 = TempGuard::new();
        let (rw_rsp_only, ctx_rsp_only) = build_ld64_wrapper_args(
            &[format!("@{}", rsp_only.display())],
            &cfg,
            &env_map,
            &mut temps3,
        )
        .unwrap();
        assert_eq!(ctx_rsp_only.platform, "ios");
        let flat_rsp_only = collect_all_tokens_for_inspection(&rw_rsp_only);
        assert!(!flat_rsp_only.contains(&"ApplicationServices".to_string()));
        assert!(!flat_rsp_only.contains(&"DiskArbitration".to_string()));
        assert!(flat_rsp_only.contains(&"CoreGraphics".to_string()));
        assert!(flat_rsp_only.contains(&"CoreText".to_string()));
        assert!(flat_rsp_only.contains(&"ImageIO".to_string()));
        assert!(flat_rsp_only.contains(&"-dead_strip_dylibs".to_string()));
        assert!(flat_rsp_only.contains(&bridge_o.to_string_lossy().into_owned()));
        assert!(flat_rsp_only
            .contains(&"_OBJC_CLASS_$___AppleCrossSceneBridgeDelegate".to_string()));

        // 5. N_STAB debug symbol (0x2F = N_STAB | 0x0F) must NOT be modified by weakener
        let mut stab_obj = build_minimal_macho_obj_with_symbol("_rust_eh_personality");
        let stab_type_off = 32 + 24 + 4;
        stab_obj[stab_type_off] = 0x2F;
        assert_eq!(weaken_rust_runtime_dups_in_macho_obj(&mut stab_obj), 0);
        let stab_desc =
            u16::from_le_bytes(stab_obj[32 + 24 + 6..32 + 24 + 8].try_into().unwrap());
        assert_eq!(stab_desc, 0);

        // 6. >24,000-char command line auto-spills to pure-LF @args.rsp and cleans up via TempGuard
        let mut huge_args: Vec<String> = Vec::new();
        for idx in 0..600 {
            huge_args.push(format!(r"-IC:\work\deps\module_{idx:04}\include\headers"));
        }
        let mut temps_spill = TempGuard::new();
        let spilled = maybe_spill_rsp("clang", &[], huge_args.clone(), &env_map, &mut temps_spill)
            .unwrap();
        assert_eq!(spilled.len(), 1);
        assert!(spilled[0].starts_with('@'));
        let rsp_file = PathBuf::from(&spilled[0][1..]);
        assert!(rsp_file.is_file());
        let rsp_bytes = fs::read(&rsp_file).unwrap();
        assert!(!rsp_bytes.contains(&b'\r'), "spilled @rsp must be pure LF");
        let parsed_back = split_response_tokens(std::str::from_utf8(&rsp_bytes).unwrap());
        assert_eq!(parsed_back, huge_args);
        drop(temps_spill);
        assert!(!rsp_file.exists(), "TempGuard must clean up spilled @rsp");

        // 7. F32: DriverConfig JSON and env_or_cfg strip Windows \\?\ and \\?\UNC\ verbatim prefixes
        let raw_manifest = r#"{
            "drivers": {
                "ios-clang": {
                    "mode": "ios-clang",
                    "sdk_path": "\\\\?\\A:\\sdk\\iPhoneOS.sdk",
                    "iphoneos_sdk": "\\\\?\\UNC\\server\\share\\iPhoneOS.sdk"
                }
            }
        }"#;
        let parsed_cfg = parse_driver_json(raw_manifest, "ios-clang").unwrap();
        assert_eq!(parsed_cfg.sdk_path, r"A:\sdk\iPhoneOS.sdk");
        assert_eq!(parsed_cfg.iphoneos_sdk, r"\\server\share\iPhoneOS.sdk");
        let mut env_verbatim = HashMap::new();
        env_verbatim.insert(
            "IPHONEOS_SDKROOT".to_string(),
            r"\\?\A:\sdk\iPhoneOS.sdk".to_string(),
        );
        assert_eq!(
            env_or_cfg(&env_verbatim, &["IPHONEOS_SDKROOT"], ""),
            r"A:\sdk\iPhoneOS.sdk"
        );

        // 8. HarmonyOS split Harmonybrew LLVM 19+ wins over ohos-sdk LLVM 15 placed first in PATH
        let ohos_legacy = tmp.join("ohos-sdk/native/llvm/bin");
        let hb_root = tmp.join("harmonybrew");
        let hb_llvm = hb_root.join("opt/llvm/bin");
        let hb_lld = hb_root.join("opt/lld/bin");
        fs::create_dir_all(&ohos_legacy).unwrap();
        fs::create_dir_all(&hb_llvm).unwrap();
        fs::create_dir_all(&hb_lld).unwrap();
        let exe_ext = if cfg!(windows) { ".exe" } else { "" };
        fs::write(ohos_legacy.join(format!("clang{exe_ext}")), b"old15").unwrap();
        fs::write(ohos_legacy.join(format!("ld64.lld{exe_ext}")), b"old15").unwrap();
        fs::write(hb_llvm.join(format!("clang{exe_ext}")), b"new19").unwrap();
        fs::write(hb_lld.join(format!("ld64.lld{exe_ext}")), b"new19").unwrap();
        let mut env_ohos = HashMap::new();
        env_ohos.insert("APPLE_CROSS_HARMONYOS".to_string(), "1".to_string());
        env_ohos.insert(
            "HARMONYBREW_PREFIX".to_string(),
            hb_root.to_string_lossy().into_owned(),
        );
        env_ohos.insert(
            "PATH".to_string(),
            ohos_legacy.to_string_lossy().into_owned(),
        );
        let found_clang = find_llvm_tool("clang", &env_ohos, false).unwrap();
        assert!(
            found_clang.contains("harmonybrew"),
            "expected Harmonybrew clang over ohos-sdk, got: {found_clang}"
        );
        let (found_lld, lld_extra) =
            find_ld64_lld_command(&DriverConfig::default(), &env_ohos, false).unwrap();
        assert!(
            found_lld.contains("harmonybrew"),
            "expected Harmonybrew ld64.lld over ohos-sdk, got: {found_lld}"
        );
        assert!(lld_extra.is_empty());

        drop(temps3);
        drop(temps2);
        drop(temps);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn f35_promotes_webkit_to_needed_framework_under_dead_strip_dylibs() {
        let tmp = std::env::temp_dir().join(format!(
            "apple-cross-f35-driver-test-{}-{}",
            safe_process_id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let sdk = tmp.join("iPhoneOS.sdk");
        fs::create_dir_all(sdk.join("usr/lib")).unwrap();
        fs::create_dir_all(sdk.join("System/Library/Frameworks")).unwrap();
        let cfg = DriverConfig {
            mode: "ld64-wrapper".to_string(),
            iphoneos_sdk: sdk.to_string_lossy().into_owned(),
            ..Default::default()
        };
        let mut env_map = HashMap::new();
        env_map.insert("APPLE_CROSS_SKIP_SCENE_BRIDGE".to_string(), "1".to_string());

        // 1. iOS (auto-injected -dead_strip_dylibs) with inline + @rsp -framework WebKit
        let rsp_f35 = tmp.join("webkit.rsp");
        fs::write(&rsp_f35, "-framework\nWebKit\n-framework\nFoundation\n").unwrap();
        let mut temps1 = TempGuard::new();
        let (rw_ios, ctx_ios) = build_ld64_wrapper_args(
            &[
                "-arch".to_string(),
                "arm64".to_string(),
                "-platform_version".to_string(),
                "ios".to_string(),
                "16.0".to_string(),
                "18.0".to_string(),
                "-framework".to_string(),
                "WebKit".to_string(),
                "-framework".to_string(),
                "UIKit".to_string(),
                format!("@{}", rsp_f35.display()),
                "main.o".to_string(),
            ],
            &cfg,
            &env_map,
            &mut temps1,
        )
        .unwrap();
        assert_eq!(ctx_ios.platform, "ios");
        let flat_ios = collect_all_tokens_for_inspection(&rw_ios);
        assert!(flat_ios.contains(&"-dead_strip_dylibs".to_string()));
        let pairs_ios: Vec<(&str, &str)> = flat_ios
            .windows(2)
            .map(|w| (w[0].as_str(), w[1].as_str()))
            .collect();
        assert!(pairs_ios.contains(&("-needed_framework", "WebKit")));
        assert!(!pairs_ios.contains(&("-framework", "WebKit")));
        assert!(pairs_ios.contains(&("-framework", "UIKit")));
        assert!(pairs_ios.contains(&("-framework", "Foundation")));

        // 2. macOS WITHOUT -dead_strip_dylibs keeps -framework WebKit untouched
        let mut temps2 = TempGuard::new();
        let (rw_mac_no, _) = build_ld64_wrapper_args(
            &[
                "-arch".to_string(),
                "arm64".to_string(),
                "-platform_version".to_string(),
                "macos".to_string(),
                "14.0".to_string(),
                "15.0".to_string(),
                "-framework".to_string(),
                "WebKit".to_string(),
                "main.o".to_string(),
            ],
            &cfg,
            &env_map,
            &mut temps2,
        )
        .unwrap();
        let pairs_mac_no: Vec<(&str, &str)> = rw_mac_no
            .windows(2)
            .map(|w| (w[0].as_str(), w[1].as_str()))
            .collect();
        assert!(pairs_mac_no.contains(&("-framework", "WebKit")));
        assert!(!pairs_mac_no.contains(&("-needed_framework", "WebKit")));

        // 3. macOS WITH explicit -dead_strip_dylibs promotes -framework WebKit -> -needed_framework WebKit
        let mut temps3 = TempGuard::new();
        let (rw_mac_yes, _) = build_ld64_wrapper_args(
            &[
                "-arch".to_string(),
                "arm64".to_string(),
                "-platform_version".to_string(),
                "macos".to_string(),
                "14.0".to_string(),
                "15.0".to_string(),
                "-dead_strip_dylibs".to_string(),
                "-framework".to_string(),
                "WebKit".to_string(),
                "-framework".to_string(),
                "AppKit".to_string(),
                "main.o".to_string(),
            ],
            &cfg,
            &env_map,
            &mut temps3,
        )
        .unwrap();
        let pairs_mac_yes: Vec<(&str, &str)> = rw_mac_yes
            .windows(2)
            .map(|w| (w[0].as_str(), w[1].as_str()))
            .collect();
        assert!(pairs_mac_yes.contains(&("-needed_framework", "WebKit")));
        assert!(!pairs_mac_yes.contains(&("-framework", "WebKit")));
        assert!(pairs_mac_yes.contains(&("-framework", "AppKit")));

        drop(temps3);
        drop(temps2);
        drop(temps1);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn ld64_parallel_flags_and_arg_dedup_sanitize_non_macho_flags() {
        // 1. Deduplicate repeated -framework / -L / -F preserving first-seen order and strip non-Mach-O flags
        let raw = vec![
            "-L/sdk/usr/lib/".to_string(),
            "-L".to_string(),
            "/sdk/usr/lib".to_string(),
            "-L/extra/lib".to_string(),
            "-F".to_string(),
            "/sdk/Frameworks".to_string(),
            "-F/sdk/Frameworks/".to_string(),
            "-framework".to_string(),
            "Foundation".to_string(),
            "--as-needed".to_string(),
            "--start-group".to_string(),
            "-z".to_string(),
            "relro".to_string(),
            "--gc-sections".to_string(),
            "--version-script=foo.map".to_string(),
            "-soname".to_string(),
            "libdemo.so".to_string(),
            "-framework".to_string(),
            "Foundation".to_string(),
            "-framework".to_string(),
            "UIKit".to_string(),
            "-needed_framework".to_string(),
            "WebKit".to_string(),
            "-framework".to_string(),
            "WebKit".to_string(),
            "--end-group".to_string(),
            "main.o".to_string(),
        ];
        let cleaned = dedup_and_sanitize_linker_args(raw);
        assert_eq!(
            cleaned,
            vec![
                "-L/sdk/usr/lib/",
                "-L/extra/lib",
                "-F",
                "/sdk/Frameworks",
                "-framework",
                "Foundation",
                "-framework",
                "UIKit",
                "-needed_framework",
                "WebKit",
                "main.o",
            ]
        );

        // 2. Inject --threads / --thinlto-jobs when supported, never overriding user-specified values
        let mut args_auto = vec!["-arch".to_string(), "arm64".to_string(), "main.o".to_string()];
        let caps_both = LldParallelCaps {
            supports_threads: true,
            supports_thinlto_jobs: true,
        };
        inject_ld64_parallel_flags(&mut args_auto, caps_both, 8);
        assert!(args_auto.contains(&"--threads=8".to_string()));
        assert!(args_auto.contains(&"--thinlto-jobs=8".to_string()));

        // User already passed --threads=2 and --thinlto-jobs=4 -> must NOT be overridden or duplicated
        let mut args_user = vec![
            "-arch".to_string(),
            "arm64".to_string(),
            "--threads=2".to_string(),
            "--thinlto-jobs=4".to_string(),
            "main.o".to_string(),
        ];
        inject_ld64_parallel_flags(&mut args_user, caps_both, 16);
        assert_eq!(
            args_user.iter().filter(|t| t.starts_with("--threads")).count(),
            1
        );
        assert_eq!(
            args_user
                .iter()
                .filter(|t| t.starts_with("--thinlto-jobs"))
                .count(),
            1
        );
        assert!(args_user.contains(&"--threads=2".to_string()));
        assert!(args_user.contains(&"--thinlto-jobs=4".to_string()));

        // Unsupported linker -> silent no-op
        let mut args_none = vec!["-arch".to_string(), "arm64".to_string(), "main.o".to_string()];
        inject_ld64_parallel_flags(&mut args_none, LldParallelCaps::default(), 8);
        assert!(!args_none.iter().any(|t| t.starts_with("--threads")));
        assert!(!args_none.iter().any(|t| t.starts_with("--thinlto-jobs")));

        // Default thread cap is in [1, 16]
        let def_t = default_lld_threads();
        assert!((1..=16).contains(&def_t));

        // Non-existent linker probes silently to false/false without panicking or erroring
        let missing = probe_ld64_lld_parallel_flags("/nonexistent/ld64.lld", &[]);
        assert_eq!(missing, LldParallelCaps::default());

        // DriverConfig JSON deserialization with optional parallel fields
        let cfg: DriverConfig = serde_json::from_str(
            r#"{"mode":"ld64-wrapper","lld_supports_threads":true,"lld_supports_thinlto_jobs":false,"lld_threads":6}"#,
        )
        .unwrap();
        assert_eq!(
            resolve_lld_parallel_caps(&cfg, "/nonexistent/ld64.lld", &[]),
            LldParallelCaps {
                supports_threads: true,
                supports_thinlto_jobs: false,
            }
        );
        assert_eq!(cfg.lld_threads, Some(6));
    }
}
