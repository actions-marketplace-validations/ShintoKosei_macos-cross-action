// SPDX-License-Identifier: Apache-2.0
//! Shared Apple platform specifications, F25 macOS-only framework lists,
//! and clean-room compatibility stubs.

pub const ENGINE_VERSION: &str = "2.1.0";
pub const SYNTHESIS_SCHEMA_VERSION: u32 = 40;
pub const SYNTH_MARKER_NAME: &str = ".macos-cross-ios-synth-v1";

/// Complete 32-framework union of macOS-exclusive frameworks (F25) that must
/// never be linked or expose `.tbd` / `Modules/` inside synthesized mobile/embedded
/// Apple SDKs (29-item Python guard set + Tcl/Tk/TWAIN).
pub const MACOS_ONLY_FRAMEWORKS: &[&str] = &[
    "AppKit",
    "AppleScriptKit",
    "AppleScriptObjC",
    "ApplicationServices",
    "Automator",
    "Carbon",
    "Cocoa",
    "Collaboration",
    "CoreWLAN",
    "DVDPlayback",
    "DiscRecording",
    "DiscRecordingUI",
    "DiskArbitration",
    "ExceptionHandling",
    "FinderSync",
    "GLUT",
    "InputMethodKit",
    "InstallerPlugins",
    "OSAKit",
    "OpenDirectory",
    "PreferencePanes",
    "Quartz",
    "ScreenSaver",
    "ScriptingBridge",
    "SecurityInterface",
    "SecurityUI",
    "ServiceManagement",
    "SyncServices",
    "TWAIN",
    "Tcl",
    "Tk",
    "Virtualization",
];

/// Frameworks whose entire `.framework` directory is removed from mobile SDKs
/// so `#if canImport(AppKit)` / `#if canImport(Cocoa)` evaluates to false.
pub const PRUNE_ENTIRE_MACOS_ONLY_FRAMEWORKS: &[&str] = &[
    "AppKit",
    "Cocoa",
    "Automator",
    "AppleScriptKit",
    "AppleScriptObjC",
    "InstallerPlugins",
    "PreferencePanes",
    "ScreenSaver",
    "ScriptingBridge",
    "SecurityInterface",
    "SecurityUI",
];

pub fn is_macos_only_framework(name: &str) -> bool {
    MACOS_ONLY_FRAMEWORKS.contains(&name) || name.ends_with("_AppKit")
}

pub fn is_prune_entire_macos_only_framework(name: &str) -> bool {
    PRUNE_ENTIRE_MACOS_ONLY_FRAMEWORKS.contains(&name) || name.ends_with("_AppKit")
}

/// Strip Windows Win32 extended-length verbatim path prefixes (`\\?\` and
/// `\\?\UNC\`) so paths written into JSON manifests (`state.json`,
/// `.apple-cross-drivers.json`) or passed to `-isysroot` / `-syslibroot`
/// remain plain Win32/UNC paths accepted by Clang and `ld64.lld` (F32).
///
/// - `\\?\A:\sdk` -> `A:\sdk`
/// - `\\?\UNC\server\share` (case-insensitive `UNC\`) -> `\\server\share`
/// - Device/volume GUID paths like `\\?\Volume{...}\...` are left intact.
pub fn strip_verbatim_prefix_str(s: &str) -> String {
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        let bytes = rest.as_bytes();
        if bytes.len() >= 4 && rest[..4].eq_ignore_ascii_case(r"UNC\") {
            return format!(r"\\{}", &rest[4..]);
        }
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return rest.to_string();
        }
    }
    s.to_string()
}

/// Strip Windows `\\?\` / `\\?\UNC\` verbatim prefix from a `PathBuf` (F32).
pub fn strip_verbatim_prefix(p: std::path::PathBuf) -> std::path::PathBuf {
    if let Some(s) = p.to_str() {
        if s.starts_with(r"\\?\") {
            let stripped = strip_verbatim_prefix_str(s);
            if stripped != s {
                return std::path::PathBuf::from(stripped);
            }
        }
    }
    p
}

/// Return the current process ID on native platforms, or a stable synthetic
/// non-zero ID (`1`) on `wasm32` where `std::process::id()` panics with
/// `no pids on this platform`.
pub fn safe_process_id() -> u32 {
    #[cfg(target_arch = "wasm32")]
    {
        1
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::process::id()
    }
}

/// Maximum number of symbolic links followed while resolving a single path
/// (matches POSIX `SYMLOOP_MAX` / Linux `MAXSYMLINKS`).
pub const MAX_SYMLINK_RESOLVE_DEPTH: usize = 40;

fn split_path_parts(
    p: &std::path::Path,
) -> (Option<std::ffi::OsString>, bool, Vec<std::ffi::OsString>) {
    use std::path::Component;
    let mut prefix: Option<std::ffi::OsString> = None;
    let mut has_root = false;
    let mut parts: Vec<std::ffi::OsString> = Vec::new();
    for c in p.components() {
        match c {
            Component::Prefix(pr) => {
                prefix = Some(pr.as_os_str().to_os_string());
            }
            Component::RootDir => {
                has_root = true;
            }
            Component::CurDir => {}
            Component::ParentDir => {
                parts.push(std::ffi::OsString::from(".."));
            }
            Component::Normal(s) => {
                parts.push(s.to_os_string());
            }
        }
    }
    (prefix, has_root, parts)
}

fn build_normalized_path(
    prefix: &Option<std::ffi::OsString>,
    has_root: bool,
    segments: &[std::ffi::OsString],
) -> std::path::PathBuf {
    let mut out = std::path::PathBuf::new();
    if let Some(pr) = prefix {
        out.push(pr);
    }
    if has_root {
        out.push(std::path::Component::RootDir.as_os_str());
    }
    for seg in segments {
        out.push(seg);
    }
    if out.as_os_str().is_empty() {
        out.push(".");
    }
    out
}

fn eq_path_component(a: &std::ffi::OsStr, b: &std::ffi::OsStr) -> bool {
    #[cfg(windows)]
    {
        a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

fn opt_prefix_eq(a: &Option<std::ffi::OsString>, b: &Option<std::ffi::OsString>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => eq_path_component(x, y),
        (None, None) => true,
        _ => false,
    }
}

fn parts_within_root(
    prefix: &Option<std::ffi::OsString>,
    has_root: bool,
    segs: &[std::ffi::OsString],
    b_prefix: &Option<std::ffi::OsString>,
    b_has_root: bool,
    b_segs: &[std::ffi::OsString],
) -> bool {
    // Relative "." boundary contains any non-escaping relative path
    if b_prefix.is_none() && !b_has_root && b_segs.is_empty() {
        return prefix.is_none() && !has_root && !segs.first().is_some_and(|s| s == "..");
    }
    if has_root != b_has_root || !opt_prefix_eq(prefix, b_prefix) || segs.len() < b_segs.len() {
        return false;
    }
    segs.iter()
        .zip(b_segs.iter())
        .all(|(a, b)| eq_path_component(a, b))
}

fn parts_are_ancestor_prefix_of_root(
    prefix: &Option<std::ffi::OsString>,
    has_root: bool,
    segs: &[std::ffi::OsString],
    b_prefix: &Option<std::ffi::OsString>,
    b_has_root: bool,
    b_segs: &[std::ffi::OsString],
) -> bool {
    if has_root != b_has_root || !opt_prefix_eq(prefix, b_prefix) || segs.len() >= b_segs.len() {
        return false;
    }
    segs.iter()
        .zip(b_segs.iter())
        .all(|(a, b)| eq_path_component(a, b))
}

/// Pure lexical path normalization without filesystem I/O:
/// strips Windows `\\?\` / `\\?\UNC\` verbatim prefixes, removes `.`, and
/// collapses `..` components.
pub fn lex_normalize_path(p: &std::path::Path) -> std::path::PathBuf {
    let clean = strip_verbatim_prefix(p.to_path_buf());
    let (prefix, has_root, parts) = split_path_parts(&clean);
    let mut stack: Vec<std::ffi::OsString> = Vec::with_capacity(parts.len());
    for part in parts {
        if part == ".." {
            if stack.last().is_some_and(|s| s != "..") {
                stack.pop();
            } else if !has_root {
                stack.push(part);
            }
        } else {
            stack.push(part);
        }
    }
    build_normalized_path(&prefix, has_root, &stack)
}

/// Return `true` if `cand` is lexically equal to or inside `root`.
pub fn path_is_within_root(cand: &std::path::Path, root: &std::path::Path) -> bool {
    let c_norm = lex_normalize_path(cand);
    let r_norm = lex_normalize_path(root);
    let (cp, chr, csegs) = split_path_parts(&c_norm);
    let (rp, rhr, rsegs) = split_path_parts(&r_norm);
    parts_within_root(&cp, chr, &csegs, &rp, rhr, &rsegs)
}

/// Pure lexical path normalization + recursive `fs::read_link()` resolution
/// with symlink-cycle protection (`MAX_SYMLINK_RESOLVE_DEPTH`) and optional
/// root-escape boundary enforcement.
///
/// Works reliably on `wasm32-wasip1` (including WASI runtimes where
/// `fs::canonicalize()` returns `Unsupported` or fails on symlinks, and under
/// sandboxed preopens whose ancestor directories above the preopen cannot be
/// stat'd).
pub fn resolve_path_lexically(
    path: &std::path::Path,
    boundary_root: Option<&std::path::Path>,
) -> std::io::Result<std::path::PathBuf> {
    use std::collections::VecDeque;
    use std::ffi::OsString;
    use std::io;

    let clean_in = strip_verbatim_prefix(path.to_path_buf());
    let (mut prefix, mut has_root, init_parts) = split_path_parts(&clean_in);
    let mut segments: Vec<OsString> = Vec::new();
    let mut pending: VecDeque<OsString> = init_parts.into_iter().collect();

    let bound_parts = boundary_root.map(|b| split_path_parts(&lex_normalize_path(b)));
    let mut entered_accessible = false;

    // Fast-forward directly past `boundary_root` when the input already begins
    // with it so WASI sandboxes never attempt to stat inaccessible parent paths
    // above the preopened root (e.g. `/private/var/mobile/...` in iOS sandboxes).
    if let Some((ref bp, bhr, ref bsegs)) = bound_parts {
        if has_root == bhr
            && opt_prefix_eq(&prefix, bp)
            && !bsegs.is_empty()
            && pending.len() >= bsegs.len()
            && pending
                .iter()
                .take(bsegs.len())
                .zip(bsegs.iter())
                .all(|(a, b)| eq_path_component(a, b))
        {
            for _ in 0..bsegs.len() {
                if let Some(seg) = pending.pop_front() {
                    segments.push(seg);
                }
            }
            entered_accessible = true;
        }
    }

    let mut symlinks_followed: usize = 0;

    while let Some(comp) = pending.pop_front() {
        if comp == "." {
            continue;
        }
        if comp == ".." {
            if segments.last().is_some_and(|s| s != "..") {
                segments.pop();
            } else if !has_root {
                segments.push(OsString::from(".."));
            }
            continue;
        }

        segments.push(comp);
        if let Some((ref bp, bhr, ref bsegs)) = bound_parts {
            let inside = parts_within_root(&prefix, has_root, &segments, bp, bhr, bsegs);
            let ancestor_of_bound =
                parts_are_ancestor_prefix_of_root(&prefix, has_root, &segments, bp, bhr, bsegs);
            if !inside && !ancestor_of_bound {
                let bad = build_normalized_path(&prefix, has_root, &segments);
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!(
                        "symlink or path escapes boundary root: {} outside {}",
                        bad.display(),
                        build_normalized_path(bp, bhr, bsegs).display()
                    ),
                ));
            }
        }

        let candidate = build_normalized_path(&prefix, has_root, &segments);
        match std::fs::symlink_metadata(&candidate) {
            Ok(meta) => {
                entered_accessible = true;
                if meta.file_type().is_symlink() {
                    if let Some((ref bp, bhr, ref bsegs)) = bound_parts {
                        if !parts_within_root(&prefix, has_root, &segments, bp, bhr, bsegs) {
                            return Err(io::Error::new(
                                io::ErrorKind::PermissionDenied,
                                format!(
                                    "symlink escapes boundary root: {} outside {}",
                                    candidate.display(),
                                    build_normalized_path(bp, bhr, bsegs).display()
                                ),
                            ));
                        }
                    }

                    symlinks_followed += 1;
                    if symlinks_followed > MAX_SYMLINK_RESOLVE_DEPTH {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidInput,
                            format!(
                                "too many levels of symbolic links while resolving {}",
                                path.display()
                            ),
                        ));
                    }

                    let target = strip_verbatim_prefix(std::fs::read_link(&candidate)?);
                    // Pop the symlink component itself; target resolves relative to its parent.
                    segments.pop();

                    let (tp, thr, tparts) = split_path_parts(&target);
                    if tp.is_some() || thr {
                        prefix = tp;
                        has_root = thr;
                        segments.clear();
                        for part in tparts.into_iter().rev() {
                            pending.push_front(part);
                        }
                        if let Some((ref bp, bhr, ref bsegs)) = bound_parts {
                            if has_root == bhr
                                && opt_prefix_eq(&prefix, bp)
                                && !bsegs.is_empty()
                                && pending.len() >= bsegs.len()
                                && pending
                                    .iter()
                                    .take(bsegs.len())
                                    .zip(bsegs.iter())
                                    .all(|(a, b)| eq_path_component(a, b))
                            {
                                for _ in 0..bsegs.len() {
                                    if let Some(seg) = pending.pop_front() {
                                        segments.push(seg);
                                    }
                                }
                            } else {
                                return Err(io::Error::new(
                                    io::ErrorKind::PermissionDenied,
                                    format!(
                                        "absolute symlink target escapes boundary root: {} -> {}",
                                        candidate.display(),
                                        target.display()
                                    ),
                                ));
                            }
                        }
                    } else {
                        for part in tparts.into_iter().rev() {
                            pending.push_front(part);
                        }
                    }
                }
            }
            Err(e) => {
                // Before we enter an accessible preopen root on WASI, parent
                // prefixes (e.g. `/work` when `/work/sub/dir` is preopened) may
                // return NotFound/PermissionDenied even though deeper paths work.
                if !entered_accessible && !pending.is_empty() {
                    continue;
                }
                return Err(e);
            }
        }
    }

    let final_path = build_normalized_path(&prefix, has_root, &segments);
    if let Some((ref bp, bhr, ref bsegs)) = bound_parts {
        if !parts_within_root(&prefix, has_root, &segments, bp, bhr, bsegs) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!(
                    "resolved path escapes boundary root: {} outside {}",
                    final_path.display(),
                    build_normalized_path(bp, bhr, bsegs).display()
                ),
            ));
        }
    }
    let _ = std::fs::symlink_metadata(&final_path)?;
    Ok(final_path)
}

/// Canonicalize a path with automatic WASI / `ErrorKind::Unsupported` fallback
/// to pure lexical normalization + recursive `fs::read_link()` resolution.
pub fn resolve_path_with_fallback(
    path: &std::path::Path,
    boundary_root: Option<&std::path::Path>,
) -> std::io::Result<std::path::PathBuf> {
    #[cfg(target_arch = "wasm32")]
    {
        resolve_path_lexically(path, boundary_root)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        match std::fs::canonicalize(path) {
            Ok(canon) => Ok(strip_verbatim_prefix(canon)),
            Err(e) if e.kind() == std::io::ErrorKind::Unsupported => {
                resolve_path_lexically(path, boundary_root)
            }
            Err(e) => Err(e),
        }
    }
}

/// Canonicalize a path when possible while stripping any Windows `\\?\`
/// verbatim prefix so returned SDK/manifest paths never break Windows Clang
/// `-isysroot` header resolution (F32).
pub fn canonicalize_clean(p: &std::path::Path) -> std::path::PathBuf {
    let canon = resolve_path_with_fallback(p, None).unwrap_or_else(|_| lex_normalize_path(p));
    strip_verbatim_prefix(canon)
}

/// 8 MiB worker thread stack size for all `rayon` pools so HarmonyOS `musl`
/// (128 KiB default pthread stack) never overflows during deep directory walks
/// or 86k+ `.tbd` / `.swiftinterface` synthesis.
pub const RAYON_WORKER_STACK_SIZE: usize = 8 * 1024 * 1024;

/// Build a dedicated local `rayon::ThreadPool` with an 8 MiB worker stack.
#[cfg(not(target_arch = "wasm32"))]
pub fn build_rayon_pool(
    num_threads: Option<usize>,
) -> Result<rayon::ThreadPool, rayon::ThreadPoolBuildError> {
    let mut builder = rayon::ThreadPoolBuilder::new().stack_size(RAYON_WORKER_STACK_SIZE);
    let eff_threads = num_threads.or_else(|| {
        std::env::var("RAYON_NUM_THREADS")
            .ok()
            .and_then(|s| s.trim().parse::<usize>().ok())
            .filter(|&n| n > 0)
    });
    if let Some(n) = eff_threads {
        if n > 0 {
            builder = builder.num_threads(n);
        }
    }
    builder.build()
}

/// Initialize the global `rayon` thread pool with an 8 MiB worker stack.
/// Safe to call multiple times (subsequent calls are no-ops if already initialized).
#[cfg(not(target_arch = "wasm32"))]
pub fn init_rayon_global_pool(num_threads: Option<usize>) {
    let mut builder = rayon::ThreadPoolBuilder::new().stack_size(RAYON_WORKER_STACK_SIZE);
    if let Some(n) = num_threads {
        if n > 0 {
            builder = builder.num_threads(n);
        }
    }
    let _ = builder.build_global();
}

#[cfg(target_arch = "wasm32")]
pub fn init_rayon_global_pool(_num_threads: Option<usize>) {}

/// Return true if a `uname -s` kernel name indicates HarmonyOS / OpenHarmony.
pub fn is_harmonyos_uname(uname_s: &str) -> bool {
    let lower = uname_s.trim().to_ascii_lowercase();
    lower == "harmonyos" || lower == "openharmony"
}

#[cfg(unix)]
fn host_uname_is_harmonyos() -> bool {
    static CACHED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CACHED.get_or_init(|| {
        let Ok(out) = std::process::Command::new("uname").arg("-s").output() else {
            return false;
        };
        if !out.status.success() {
            return false;
        }
        is_harmonyos_uname(&String::from_utf8_lossy(&out.stdout))
    })
}

#[cfg(not(unix))]
fn host_uname_is_harmonyos() -> bool {
    false
}

/// Detect whether the current host is HarmonyOS 7 / OpenHarmony (`ohos-musl`),
/// checking `APPLE_CROSS_HARMONYOS`, `/storage/Users/currentUser/.harmonybrew`,
/// `/system/etc/param`, and `uname -s` (`HarmonyOS` / `OpenHarmony`).
pub fn is_harmonyos_environment_with(env_map: &std::collections::HashMap<String, String>) -> bool {
    if let Some(raw) = env_map.get("APPLE_CROSS_HARMONYOS") {
        let v = raw.trim().to_ascii_lowercase();
        if matches!(v.as_str(), "1" | "true" | "yes" | "on") {
            return true;
        }
        if matches!(v.as_str(), "0" | "false" | "no" | "off") {
            return false;
        }
    }
    #[cfg(unix)]
    {
        if std::path::Path::new("/storage/Users/currentUser/.harmonybrew").exists()
            || std::path::Path::new("/system/etc/param").exists()
        {
            return true;
        }
        if host_uname_is_harmonyos() {
            return true;
        }
    }
    let _ = host_uname_is_harmonyos;
    false
}

/// Convenience wrapper for `is_harmonyos_environment_with` using process env.
pub fn is_harmonyos_environment() -> bool {
    let env_map: std::collections::HashMap<String, String> = std::env::vars().collect();
    is_harmonyos_environment_with(&env_map)
}

/// Return true if a tool path belongs to an older `ohos-sdk` LLVM 15 bundle
/// so Harmonybrew LLVM 19+ (`opt/llvm/bin`, `opt/lld/bin`, `bin`) is preferred.
pub fn is_ohos_sdk_legacy_llvm_path(p: &std::path::Path) -> bool {
    let s = p.to_string_lossy().to_ascii_lowercase().replace('\\', "/");
    s.contains("ohos-sdk")
        || s.contains("/native/llvm/")
        || s.contains("/llvm-15/")
        || s.contains("/llvm@15/")
}

#[derive(Debug, Clone, Default)]
pub struct HarmonybrewPaths {
    pub roots: Vec<std::path::PathBuf>,
    pub bin_dirs: Vec<std::path::PathBuf>,
    pub lib_dirs: Vec<std::path::PathBuf>,
}

fn push_unique_dir(dst: &mut Vec<std::path::PathBuf>, cand: std::path::PathBuf) {
    if cand.is_dir() && !dst.contains(&cand) {
        dst.push(cand);
    }
}

/// Discover Harmonybrew roots, split `llvm` + `lld` binary directories, and
/// runtime shared-library directories (`opt/llvm/lib`, `musl-compat`, `lib`).
pub fn discover_harmonybrew_paths_with(
    env_map: &std::collections::HashMap<String, String>,
) -> HarmonybrewPaths {
    let mut result = HarmonybrewPaths::default();
    let mut candidate_roots: Vec<std::path::PathBuf> = Vec::new();

    if let Some(prefix) = env_map.get("HARMONYBREW_PREFIX") {
        let trimmed = prefix.trim();
        if !trimmed.is_empty() {
            candidate_roots.push(std::path::PathBuf::from(trimmed));
        }
    }
    candidate_roots.push(std::path::PathBuf::from(
        "/storage/Users/currentUser/.harmonybrew",
    ));
    if let Some(home) = env_map.get("HOME").or_else(|| env_map.get("USERPROFILE")) {
        let trimmed = home.trim();
        if !trimmed.is_empty() {
            candidate_roots.push(std::path::Path::new(trimmed).join(".harmonybrew"));
        }
    }

    for root in candidate_roots {
        if !root.is_dir() || result.roots.contains(&root) {
            continue;
        }
        result.roots.push(root.clone());

        // Prefer explicit versioned LLVM 21/20/19/18 installs under opt/llvm@*
        let opt_dir = root.join("opt");
        if let Ok(rd) = std::fs::read_dir(&opt_dir) {
            let mut ver_bins: Vec<(u32, std::path::PathBuf)> = Vec::new();
            let mut ver_libs: Vec<(u32, std::path::PathBuf)> = Vec::new();
            for entry in rd.filter_map(|e| e.ok()) {
                let name = entry.file_name();
                let Some(ns) = name.to_str() else {
                    continue;
                };
                if let Some(ver_str) = ns
                    .strip_prefix("llvm@")
                    .or_else(|| ns.strip_prefix("lld@"))
                {
                    if let Ok(ver_num) = ver_str.parse::<u32>() {
                        if ver_num >= 18 {
                            let bdir = entry.path().join("bin");
                            if bdir.is_dir() {
                                ver_bins.push((ver_num, bdir));
                            }
                            let ldir = entry.path().join("lib");
                            if ldir.is_dir() {
                                ver_libs.push((ver_num, ldir));
                            }
                        }
                    }
                }
            }
            ver_bins.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            for (_, b) in ver_bins {
                push_unique_dir(&mut result.bin_dirs, b);
            }
            ver_libs.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            for (_, l) in ver_libs {
                push_unique_dir(&mut result.lib_dirs, l);
            }
        }

        // Standard split Harmonybrew layout: opt/llvm/bin + opt/lld/bin + bin
        push_unique_dir(&mut result.bin_dirs, root.join("opt/llvm/bin"));
        push_unique_dir(&mut result.bin_dirs, root.join("opt/lld/bin"));
        push_unique_dir(&mut result.bin_dirs, root.join("bin"));

        // Shared libraries for dynamic musl host tools (opt/llvm/lib + musl-compat)
        push_unique_dir(&mut result.lib_dirs, root.join("opt/llvm/lib"));
        push_unique_dir(&mut result.lib_dirs, root.join("opt/lld/lib"));
        push_unique_dir(&mut result.lib_dirs, root.join("musl-compat"));
        push_unique_dir(&mut result.lib_dirs, root.join("opt/musl-compat/lib"));
        push_unique_dir(&mut result.lib_dirs, root.join("lib"));
    }

    result
}

/// Locate a host tool inside discovered Harmonybrew split `llvm`/`lld`/`bin` dirs.
pub fn find_harmonybrew_tool(
    names: &[&str],
    env_map: &std::collections::HashMap<String, String>,
) -> Option<std::path::PathBuf> {
    let hb = discover_harmonybrew_paths_with(env_map);
    for dir in &hb.bin_dirs {
        for &name in names {
            let cand = dir.join(name);
            if cand.is_file() {
                return Some(cand);
            }
            if cfg!(windows) && !name.to_ascii_lowercase().ends_with(".exe") {
                let exe = dir.join(format!("{name}.exe"));
                if exe.is_file() {
                    return Some(exe);
                }
            }
        }
    }
    None
}

/// Prepend `lib_dirs` to an existing `LD_LIBRARY_PATH` value, deduplicating entries.
pub fn prepend_ld_library_path(
    existing: Option<&str>,
    lib_dirs: &[std::path::PathBuf],
) -> Option<String> {
    if lib_dirs.is_empty() {
        return existing.map(|s| s.to_string());
    }
    let sep = if cfg!(windows) { ';' } else { ':' };
    let mut ordered: Vec<String> = Vec::new();
    for d in lib_dirs {
        let s = d.to_string_lossy().into_owned();
        if !s.is_empty() && !ordered.contains(&s) {
            ordered.push(s);
        }
    }
    if let Some(raw) = existing {
        for part in raw.split(sep) {
            let trimmed = part.trim();
            if !trimmed.is_empty() && !ordered.iter().any(|x| x == trimmed) {
                ordered.push(trimmed.to_string());
            }
        }
    }
    if ordered.is_empty() {
        None
    } else {
        Some(ordered.join(&sep.to_string()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformSpec {
    pub sdk_dir_name: &'static str,
    pub plat_name: &'static str,
    pub llvm_sys: &'static str,
    pub is_sim: bool,
    pub avail_os: &'static str,
    pub default_deploy: &'static str,
    pub min_deploy: &'static str,
    pub deploy_key: &'static str,
    pub display_prefix: &'static str,
}

pub const ALL_PLATFORM_SPECS: &[PlatformSpec] = &[
    PlatformSpec {
        sdk_dir_name: "iPhoneOS.sdk",
        plat_name: "iphoneos",
        llvm_sys: "ios",
        is_sim: false,
        avail_os: "iOS",
        default_deploy: "16.0",
        min_deploy: "15.0",
        deploy_key: "IPHONEOS_DEPLOYMENT_TARGET",
        display_prefix: "iOS",
    },
    PlatformSpec {
        sdk_dir_name: "iPhoneSimulator.sdk",
        plat_name: "iphonesimulator",
        llvm_sys: "ios",
        is_sim: true,
        avail_os: "iOS",
        default_deploy: "16.0",
        min_deploy: "15.0",
        deploy_key: "IPHONEOS_DEPLOYMENT_TARGET",
        display_prefix: "Simulator - iOS",
    },
    PlatformSpec {
        sdk_dir_name: "WatchOS.sdk",
        plat_name: "watchos",
        llvm_sys: "watchos",
        is_sim: false,
        avail_os: "watchOS",
        default_deploy: "10.0",
        min_deploy: "9.0",
        deploy_key: "WATCHOS_DEPLOYMENT_TARGET",
        display_prefix: "watchOS",
    },
    PlatformSpec {
        sdk_dir_name: "WatchSimulator.sdk",
        plat_name: "watchsimulator",
        llvm_sys: "watchos",
        is_sim: true,
        avail_os: "watchOS",
        default_deploy: "10.0",
        min_deploy: "9.0",
        deploy_key: "WATCHOS_DEPLOYMENT_TARGET",
        display_prefix: "Simulator - watchOS",
    },
    PlatformSpec {
        sdk_dir_name: "AppleTVOS.sdk",
        plat_name: "appletvos",
        llvm_sys: "tvos",
        is_sim: false,
        avail_os: "tvOS",
        default_deploy: "17.0",
        min_deploy: "15.0",
        deploy_key: "TVOS_DEPLOYMENT_TARGET",
        display_prefix: "tvOS",
    },
    PlatformSpec {
        sdk_dir_name: "AppleTVSimulator.sdk",
        plat_name: "appletvsimulator",
        llvm_sys: "tvos",
        is_sim: true,
        avail_os: "tvOS",
        default_deploy: "17.0",
        min_deploy: "15.0",
        deploy_key: "TVOS_DEPLOYMENT_TARGET",
        display_prefix: "Simulator - tvOS",
    },
    PlatformSpec {
        sdk_dir_name: "XROS.sdk",
        plat_name: "xros",
        llvm_sys: "xros",
        is_sim: false,
        avail_os: "visionOS",
        default_deploy: "2.0",
        min_deploy: "1.0",
        deploy_key: "XROS_DEPLOYMENT_TARGET",
        display_prefix: "visionOS",
    },
    PlatformSpec {
        sdk_dir_name: "XRSimulator.sdk",
        plat_name: "xrsimulator",
        llvm_sys: "xros",
        is_sim: true,
        avail_os: "visionOS",
        default_deploy: "2.0",
        min_deploy: "1.0",
        deploy_key: "XROS_DEPLOYMENT_TARGET",
        display_prefix: "Simulator - visionOS",
    },
];

pub fn resolve_platform_spec(raw: &str) -> Result<&'static PlatformSpec, String> {
    let lower = raw.trim().to_ascii_lowercase();
    let canonical = match lower.as_str() {
        "ios" => "iphoneos",
        "iossimulator" | "ios-simulator" | "ios_simulator" => "iphonesimulator",
        "watchos-simulator" | "watchos_simulator" => "watchsimulator",
        "tvos" => "appletvos",
        "tvossimulator" | "tvos-simulator" | "tvos_simulator" => "appletvsimulator",
        "visionos" => "xros",
        "visionossimulator" | "visionos-simulator" | "xros-simulator" | "xros_simulator" => {
            "xrsimulator"
        }
        other => other,
    };
    ALL_PLATFORM_SPECS
        .iter()
        .find(|s| s.plat_name == canonical)
        .ok_or_else(|| format!("Unsupported Apple SDK synthesis platform: {raw:?}"))
}

pub const VISIONOS_SWIFTUI_TBD_SYMBOLS: &[&str] = &[
    "_$s7SwiftUI11UnitPoint3DV2eeoiySbAC_ACtFZ",
    "_$s7SwiftUI11UnitPoint3DV4hash4intoys6HasherVz_tF",
    "_$s7SwiftUI11UnitPoint3DV9hashValueSivg",
    "_$s7SwiftUI11UnitPoint3DV9hashValueSivpMV",
    "_$s7SwiftUI11UnitPoint3DVMa",
    "_$s7SwiftUI11UnitPoint3DVMn",
    "_$s7SwiftUI11UnitPoint3DVN",
    "_$s7SwiftUI11UnitPoint3DVSHAAMc",
    "_$s7SwiftUI11UnitPoint3DVSHAAWP",
    "_$s7SwiftUI11UnitPoint3DVSQAAMc",
    "_$s7SwiftUI11UnitPoint3DVSQAAWP",
    "_$s7SwiftUI18PreviewWindowStyleV2eeoiySbAC_ACtFZ",
    "_$s7SwiftUI18PreviewWindowStyleVMa",
    "_$s7SwiftUI18PreviewWindowStyleVMn",
    "_$s7SwiftUI18PreviewWindowStyleVN",
    "_$s7SwiftUI18PreviewWindowStyleVSQAAMc",
    "_$s7SwiftUI18PreviewWindowStyleVSQAAWP",
    "_$s7SwiftUI21VolumetricWindowStyleVAA0dE0AAMc",
    "_$s7SwiftUI21VolumetricWindowStyleVAA0dE0AAWP",
    "_$s7SwiftUI21VolumetricWindowStyleVMa",
    "_$s7SwiftUI21VolumetricWindowStyleVMn",
    "_$s7SwiftUI21VolumetricWindowStyleVN",
    "_$s7SwiftUI26GlassBackgroundDisplayModeV2eeoiySbAC_ACtFZ",
    "_$s7SwiftUI26GlassBackgroundDisplayModeVMa",
    "_$s7SwiftUI26GlassBackgroundDisplayModeVMn",
    "_$s7SwiftUI26GlassBackgroundDisplayModeVN",
    "_$s7SwiftUI26GlassBackgroundDisplayModeVSQAAMc",
    "_$s7SwiftUI26GlassBackgroundDisplayModeVSQAAWP",
    "_$s7SwiftUI24PhysicalMetricsConverterVMa",
    "_$s7SwiftUI24PhysicalMetricsConverterVMn",
    "_$s7SwiftUI24PhysicalMetricsConverterVN",
    "_$s7SwiftUI15RotateGesture3DV5ValueV2eeoiySbAE_AEtFZ",
    "_$s7SwiftUI15RotateGesture3DV5ValueVMa",
    "_$s7SwiftUI15RotateGesture3DV5ValueVMn",
    "_$s7SwiftUI15RotateGesture3DV5ValueVN",
    "_$s7SwiftUI15RotateGesture3DV5ValueVSQAAMc",
    "_$s7SwiftUI15RotateGesture3DV5ValueVSQAAWP",
    "_$s7SwiftUI15RotateGesture3DVAA7GestureAAMc",
    "_$s7SwiftUI15RotateGesture3DVAA7GestureAAWP",
    "_$s7SwiftUI15RotateGesture3DVMa",
    "_$s7SwiftUI15RotateGesture3DVMn",
    "_$s7SwiftUI15RotateGesture3DVN",
    "_$s7SwiftUI16MagnifyGesture3DV5ValueV2eeoiySbAE_AEtFZ",
    "_$s7SwiftUI16MagnifyGesture3DV5ValueVMa",
    "_$s7SwiftUI16MagnifyGesture3DV5ValueVMn",
    "_$s7SwiftUI16MagnifyGesture3DV5ValueVN",
    "_$s7SwiftUI16MagnifyGesture3DV5ValueVSQAAMc",
    "_$s7SwiftUI16MagnifyGesture3DV5ValueVSQAAWP",
    "_$s7SwiftUI16MagnifyGesture3DVAA7GestureAAMc",
    "_$s7SwiftUI16MagnifyGesture3DVAA7GestureAAWP",
    "_$s7SwiftUI16MagnifyGesture3DVMa",
    "_$s7SwiftUI16MagnifyGesture3DVMn",
    "_$s7SwiftUI16MagnifyGesture3DVN",
];

pub const VISIONOS_REALITYVIEW_TBD_SYMBOLS: &[&str] = &[
    "_$s19_RealityKit_SwiftUI0A11ViewContentV02arE12DebugOptions0aB06ARViewC0iJ0VvM",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV02arE12DebugOptions0aB06ARViewC0iJ0Vvg",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV02arE12DebugOptions0aB06ARViewC0iJ0VvpMV",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV02arE12DebugOptions0aB06ARViewC0iJ0Vvs",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV11environmentAA0aE11EnvironmentVvM",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV11environmentAA0aE11EnvironmentVvg",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV11environmentAA0aE11EnvironmentVvpMV",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV11environmentAA0aE11EnvironmentVvs",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV12cameraTarget0aB06EntityCSgvM",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV12cameraTarget0aB06EntityCSgvg",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV12cameraTarget0aB06EntityCSgvpMV",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV12cameraTarget0aB06EntityCSgvs",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV13audioListener0aB06EntityCSgvM",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV13audioListener0aB06EntityCSgvg",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV13audioListener0aB06EntityCSgvpMV",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV13audioListener0aB06EntityCSgvs",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV14getLayerHandles6UInt32VyF",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV16renderingEffectsAA0ae9RenderingI0VvM",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV16renderingEffectsAA0ae9RenderingI0Vvg",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV16renderingEffectsAA0ae9RenderingI0VvpMV",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV16renderingEffectsAA0ae9RenderingI0Vvs",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV17displayTargetCubeSbvM",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV17displayTargetCubeSbvg",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV17displayTargetCubeSbvpMV",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV17displayTargetCubeSbvs",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV22_proto_debugOptions_v10aB06ARViewC05DebugJ0VvM",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV22_proto_debugOptions_v10aB06ARViewC05DebugJ0Vvg",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV22_proto_debugOptions_v10aB06ARViewC05DebugJ0VvpMV",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV22_proto_debugOptions_v10aB06ARViewC05DebugJ0Vvs",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV3ray7through2in2tos5SIMD3VySfG6origin_AJ9directiontSgSo7CGPointV_xq_t0cD023CoordinateSpaceProtocolRz0A10Foundation0apQ0R_r0_lF",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV4BodyV4bodyQrvg",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV4BodyV4bodyQrvpMV",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV4BodyV4bodyQrvpQOMQ",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV4BodyVMa",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV4BodyVMn",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV4BodyVy_xG0cD00E0AAMc",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV6cameraAA0aeF0VvM",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV6cameraAA0aeF0Vvg",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV6cameraAA0aeF0VvpMV",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV6cameraAA0aeF0Vvs",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV6entity2at2in0aB06EntityCSgSo7CGPointV_xt0cD023CoordinateSpaceProtocolRzlF",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV7animate4body10completionyyyXE_yycSgtF",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV7hitTest5point2in5query4maskSay0aB016CollisionCastHitVGSo7CGPointV_xAI0nO9QueryTypeOAI0N5GroupVt0cD023CoordinateSpaceProtocolRzlF",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV7project5point2toSo7CGPointVSgs5SIMD3VySfG_xt0cD023CoordinateSpaceProtocolRzlF",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV8entities2at2inSay0aB06EntityCGSo7CGPointV_xt0cD023CoordinateSpaceProtocolRzlF",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV8entitiesAA0aE16EntityCollectionVvM",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV8entitiesAA0aE16EntityCollectionVvg",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV8entitiesAA0aE16EntityCollectionVvpMV",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV8entitiesAA0aE16EntityCollectionVvs",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV8snapshot9saveToHDR10completionySb_ySo7UIImageCSgctF",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV9subscribe2to2on13componentType_0A10Foundation17EventSubscriptionVxm_0aB00N6Source_pSgAK9Component_pXpSgyxctAK0N0RzlF",
    "_$s19_RealityKit_SwiftUI0A11ViewContentV9unproject_4from2to9ontoPlanes5SIMD3VySfGSgSo7CGPointV_xq_So13simd_float4x4at0cD023CoordinateSpaceProtocolRz0A10Foundation0aqR0R_r0_lF",
    "_$s19_RealityKit_SwiftUI0A11ViewContentVAA0A25CoordinateSpaceProjectingAAMc",
    "_$s19_RealityKit_SwiftUI0A11ViewContentVAA0A25CoordinateSpaceProjectingAAWP",
    "_$s19_RealityKit_SwiftUI0A11ViewContentVAA0aeF8ProtocolAAMc",
    "_$s19_RealityKit_SwiftUI0A11ViewContentVAA0aeF8ProtocolAAWP",
    "_$s19_RealityKit_SwiftUI0A11ViewContentVAA0aeG8ProtocolAAMc",
    "_$s19_RealityKit_SwiftUI0A11ViewContentVAA0aeG8ProtocolAAWP",
    "_$s19_RealityKit_SwiftUI0A11ViewContentVMa",
    "_$s19_RealityKit_SwiftUI0A11ViewContentVMn",
    "_$s19_RealityKit_SwiftUI0A11ViewContentVN",
    "_$s19_RealityKit_SwiftUI0A19ViewContentProtocolPAAE3addyy0aB06EntityCF",
    "_$s19_RealityKit_SwiftUI0A22ViewDefaultPlaceholderVMn",
    "_$s19_RealityKit_SwiftUI0A4ViewV4make6update11placeholderACyAA0aE7ContentV4BodyVy_qd__GGyAHzYaYbScMYcc_yAHzScMYccSgqd__yXEtcAKRsz0cD00E0Rd__lufC",
    "_$s19_RealityKit_SwiftUI0A4ViewV4make6updateACyAA0aE7ContentV4BodyVy_AA0aE18DefaultPlaceholderVGGyAGzYaYbScMYcc_yAGzScMYccSgtcALRszrlufC",
    "_$s19_RealityKit_SwiftUI0A4ViewVMn",
    "_$s19_RealityKit_SwiftUI0A4ViewVyxG0cD00E0AAMc",
];

pub const VISIONOS_UIKIT_CLASSES: &[&str] = &[
    "UIAcceleration",
    "UIAccelerometer",
    "UIConversationContext",
    "UIConversationEntry",
    "UILookToScrollInteraction",
    "UIMailConversationContext",
    "UIMailConversationEntry",
    "UIMessageConversationContext",
    "UIMessageConversationEntry",
    "UISmartReplySuggestion",
    "UIWindowSceneGeometryPreferencesVision",
    "UIWindowScenePushPlacement",
    "UIWindowSceneReplacePlacement",
];

pub const CLEAN_EAGL_H: &str = "\
#ifndef __OPENGLES_EAGL_H__
#define __OPENGLES_EAGL_H__

#import <Foundation/Foundation.h>

NS_ASSUME_NONNULL_BEGIN

typedef NS_ENUM(NSUInteger, EAGLRenderingAPI) {
    kEAGLRenderingAPIOpenGLES1 = 1,
    kEAGLRenderingAPIOpenGLES2 = 2,
    kEAGLRenderingAPIOpenGLES3 = 3
};

@interface EAGLSharegroup : NSObject
@property (nullable, copy, nonatomic) NSString *debugLabel;
@end

@interface EAGLContext : NSObject
- (nullable instancetype)initWithAPI:(EAGLRenderingAPI)api;
- (nullable instancetype)initWithAPI:(EAGLRenderingAPI)api sharegroup:(EAGLSharegroup *)sharegroup;
+ (BOOL)setCurrentContext:(nullable EAGLContext *)context;
+ (nullable EAGLContext *)currentContext;
@property (readonly) EAGLRenderingAPI API;
@property (nonnull, readonly) EAGLSharegroup *sharegroup;
@property (nullable, copy, nonatomic) NSString *debugLabel;
@property (getter=isMultiThreaded, nonatomic) BOOL multiThreaded;
@end

NS_ASSUME_NONNULL_END

#endif /* __OPENGLES_EAGL_H__ */
";

pub const CLEAN_EAGL_DRAWABLE_H: &str = "\
#ifndef __OPENGLES_EAGL_DRAWABLE_H__
#define __OPENGLES_EAGL_DRAWABLE_H__

#import <Foundation/Foundation.h>
#import <OpenGLES/EAGL.h>

NS_ASSUME_NONNULL_BEGIN

@protocol EAGLDrawable
@property (nullable, copy) NSDictionary<NSString *, id> *drawableProperties;
@end

FOUNDATION_EXPORT NSString *const kEAGLDrawablePropertyRetainedBacking;
FOUNDATION_EXPORT NSString *const kEAGLDrawablePropertyColorFormat;
FOUNDATION_EXPORT NSString *const kEAGLColorFormatRGBA8;
FOUNDATION_EXPORT NSString *const kEAGLColorFormatRGB565;
FOUNDATION_EXPORT NSString *const kEAGLColorFormatSRGBA8;

@interface EAGLContext (EAGLContextDrawableAdditions)
- (BOOL)renderbufferStorage:(NSUInteger)target fromDrawable:(nullable id<EAGLDrawable>)drawable;
- (BOOL)presentRenderbuffer:(NSUInteger)target;
- (BOOL)presentRenderbuffer:(NSUInteger)target atTime:(CFTimeInterval)presentationTime;
- (BOOL)presentRenderbuffer:(NSUInteger)target afterMinimumDuration:(CFTimeInterval)duration;
@end

NS_ASSUME_NONNULL_END

#endif /* __OPENGLES_EAGL_DRAWABLE_H__ */
";

pub const CLEAN_OPENGLES_MODULEMAP: &str = "\
framework module OpenGLES [system] {
  header \"EAGL.h\"
  header \"EAGLDrawable.h\"
  export *
}
";

pub const CLEAN_OPENGLES_BASE_SYMBOLS: &[&str] = &[
    "_kEAGLColorFormatRGB565",
    "_kEAGLColorFormatRGBA8",
    "_kEAGLColorFormatSRGBA8",
    "_kEAGLDrawablePropertyColorFormat",
    "_kEAGLDrawablePropertyRetainedBacking",
    "_glActiveShaderProgramEXT", "_glActiveTexture", "_glAlphaFunc", "_glAlphaFuncx",
    "_glAttachShader", "_glBeginQuery", "_glBeginQueryEXT", "_glBeginTransformFeedback",
    "_glBindAttribLocation", "_glBindBuffer", "_glBindBufferBase", "_glBindBufferRange",
    "_glBindFramebuffer", "_glBindFramebufferOES", "_glBindProgramPipelineEXT",
    "_glBindRenderbuffer", "_glBindRenderbufferOES", "_glBindSampler", "_glBindTexture",
    "_glBindTransformFeedback", "_glBindVertexArray", "_glBindVertexArrayOES",
    "_glBlendColor", "_glBlendEquation", "_glBlendEquationOES", "_glBlendEquationSeparate",
    "_glBlendEquationSeparateOES", "_glBlendFunc", "_glBlendFuncSeparate",
    "_glBlendFuncSeparateOES", "_glBlitFramebuffer", "_glBufferData", "_glBufferSubData",
    "_glCheckFramebufferStatus", "_glCheckFramebufferStatusOES", "_glClear",
    "_glClearBufferfi", "_glClearBufferfv", "_glClearBufferiv", "_glClearBufferuiv",
    "_glClearColor", "_glClearColorx", "_glClearDepthf", "_glClearDepthx", "_glClearStencil",
    "_glClientActiveTexture", "_glClientWaitSync", "_glClientWaitSyncAPPLE",
    "_glClipPlanef", "_glClipPlanex", "_glColor4f", "_glColor4ub", "_glColor4x",
    "_glColorMask", "_glColorPointer", "_glCompileShader", "_glCompressedTexImage2D",
    "_glCompressedTexImage3D", "_glCompressedTexSubImage2D", "_glCompressedTexSubImage3D",
    "_glCopyTexImage2D", "_glCopyTexSubImage2D", "_glCopyTexSubImage3D",
    "_glCopyTextureLevelsAPPLE", "_glCreateProgram", "_glCreateShader",
    "_glCreateShaderProgramvEXT", "_glCullFace", "_glCurrentPaletteMatrixOES",
    "_glDeleteBuffers", "_glDeleteFramebuffers", "_glDeleteFramebuffersOES",
    "_glDeleteProgram", "_glDeleteProgramPipelinesEXT", "_glDeleteQueries",
    "_glDeleteQueriesEXT", "_glDeleteRenderbuffers", "_glDeleteRenderbuffersOES",
    "_glDeleteSamplers", "_glDeleteShader", "_glDeleteSync", "_glDeleteSyncAPPLE",
    "_glDeleteTextures", "_glDeleteTransformFeedbacks", "_glDeleteVertexArrays",
    "_glDeleteVertexArraysOES", "_glDepthFunc", "_glDepthMask", "_glDepthRangef",
    "_glDepthRangex", "_glDetachShader", "_glDisable", "_glDisableClientState",
    "_glDisableVertexAttribArray", "_glDiscardFramebufferEXT", "_glDrawArrays",
    "_glDrawArraysInstanced", "_glDrawArraysInstancedEXT", "_glDrawBuffers",
    "_glDrawElements", "_glDrawElementsInstanced", "_glDrawElementsInstancedEXT",
    "_glDrawRangeElements", "_glDrawTexfOES", "_glDrawTexfvOES", "_glDrawTexiOES",
    "_glDrawTexivOES", "_glDrawTexsOES", "_glDrawTexsvOES", "_glDrawTexxOES",
    "_glDrawTexxvOES", "_glEnable", "_glEnableClientState", "_glEnableVertexAttribArray",
    "_glEndQuery", "_glEndQueryEXT", "_glEndTransformFeedback", "_glFenceSync",
    "_glFenceSyncAPPLE", "_glFinish", "_glFlush", "_glFlushMappedBufferRange",
    "_glFlushMappedBufferRangeEXT", "_glFogf", "_glFogfv", "_glFogx", "_glFogxv",
    "_glFramebufferRenderbuffer", "_glFramebufferRenderbufferOES",
    "_glFramebufferTexture2D", "_glFramebufferTexture2DOES", "_glFramebufferTextureLayer",
    "_glFrontFace", "_glFrustumf", "_glFrustumx", "_glGenBuffers", "_glGenFramebuffers",
    "_glGenFramebuffersOES", "_glGenProgramPipelinesEXT", "_glGenQueries",
    "_glGenQueriesEXT", "_glGenRenderbuffers", "_glGenRenderbuffersOES", "_glGenSamplers",
    "_glGenTextures", "_glGenTransformFeedbacks", "_glGenVertexArrays",
    "_glGenVertexArraysOES", "_glGenerateMipmap", "_glGenerateMipmapOES",
    "_glGetActiveAttrib", "_glGetActiveUniform", "_glGetActiveUniformBlockName",
    "_glGetActiveUniformBlockiv", "_glGetActiveUniformsiv", "_glGetAttachedShaders",
    "_glGetAttribLocation", "_glGetBooleanv", "_glGetBufferParameteri64v",
    "_glGetBufferParameteriv", "_glGetBufferPointerv", "_glGetBufferPointervOES",
    "_glGetClipPlanef", "_glGetClipPlanex", "_glGetError", "_glGetFixedv", "_glGetFloatv",
    "_glGetFragDataLocation", "_glGetFramebufferAttachmentParameteriv",
    "_glGetFramebufferAttachmentParameterivOES", "_glGetInteger64i_v", "_glGetInteger64v",
    "_glGetInteger64vAPPLE", "_glGetIntegeri_v", "_glGetIntegerv", "_glGetInternalformativ",
    "_glGetLightfv", "_glGetLightxv", "_glGetMaterialfv", "_glGetMaterialxv",
    "_glGetObjectLabelEXT", "_glGetPointerv", "_glGetProgramBinary", "_glGetProgramInfoLog",
    "_glGetProgramPipelineInfoLogEXT", "_glGetProgramPipelineivEXT", "_glGetProgramiv",
    "_glGetQueryObjectuiv", "_glGetQueryObjectuivEXT", "_glGetQueryiv", "_glGetQueryivEXT",
    "_glGetRenderbufferParameteriv", "_glGetRenderbufferParameterivOES",
    "_glGetSamplerParameterfv", "_glGetSamplerParameteriv", "_glGetShaderInfoLog",
    "_glGetShaderPrecisionFormat", "_glGetShaderSource", "_glGetShaderiv", "_glGetString",
    "_glGetStringi", "_glGetSynciv", "_glGetSyncivAPPLE", "_glGetTexEnvfv", "_glGetTexEnviv",
    "_glGetTexEnvxv", "_glGetTexParameterfv", "_glGetTexParameteriv", "_glGetTexParameterxv",
    "_glGetTransformFeedbackVarying", "_glGetUniformBlockIndex", "_glGetUniformIndices",
    "_glGetUniformLocation", "_glGetUniformfv", "_glGetUniformiv", "_glGetUniformuiv",
    "_glGetVertexAttribIiv", "_glGetVertexAttribIuiv", "_glGetVertexAttribPointerv",
    "_glGetVertexAttribfv", "_glGetVertexAttribiv", "_glHint", "_glInsertEventMarkerEXT",
    "_glInvalidateFramebuffer", "_glInvalidateSubFramebuffer", "_glIsBuffer", "_glIsEnabled",
    "_glIsFramebuffer", "_glIsFramebufferOES", "_glIsProgram", "_glIsProgramPipelineEXT",
    "_glIsQuery", "_glIsQueryEXT", "_glIsRenderbuffer", "_glIsRenderbufferOES",
    "_glIsSampler", "_glIsShader", "_glIsSync", "_glIsSyncAPPLE", "_glIsTexture",
    "_glIsTransformFeedback", "_glIsVertexArray", "_glIsVertexArrayOES", "_glLabelObjectEXT",
    "_glLightModelf", "_glLightModelfv", "_glLightModelx", "_glLightModelxv", "_glLightf",
    "_glLightfv", "_glLightx", "_glLightxv", "_glLineWidth", "_glLineWidthx",
    "_glLinkProgram", "_glLoadIdentity", "_glLoadMatrixf", "_glLoadMatrixx",
    "_glLoadPaletteFromModelViewMatrixOES", "_glLogicOp", "_glMapBufferOES",
    "_glMapBufferRange", "_glMapBufferRangeEXT", "_glMaterialf", "_glMaterialfv",
    "_glMaterialx", "_glMaterialxv", "_glMatrixIndexPointerOES", "_glMatrixMode",
    "_glMultMatrixf", "_glMultMatrixx", "_glMultiTexCoord4f", "_glMultiTexCoord4x",
    "_glNormal3f", "_glNormal3x", "_glNormalPointer", "_glOrthof", "_glOrthox",
    "_glPauseTransformFeedback", "_glPixelStorei", "_glPointParameterf",
    "_glPointParameterfv", "_glPointParameterx", "_glPointParameterxv", "_glPointSize",
    "_glPointSizePointerOES", "_glPointSizex", "_glPolygonOffset", "_glPolygonOffsetx",
    "_glPopGroupMarkerEXT", "_glPopMatrix", "_glProgramBinary", "_glProgramParameteri",
    "_glProgramParameteriEXT", "_glProgramUniform1fEXT", "_glProgramUniform1fvEXT",
    "_glProgramUniform1iEXT", "_glProgramUniform1ivEXT", "_glProgramUniform2fEXT",
    "_glProgramUniform2fvEXT", "_glProgramUniform2iEXT", "_glProgramUniform2ivEXT",
    "_glProgramUniform3fEXT", "_glProgramUniform3fvEXT", "_glProgramUniform3iEXT",
    "_glProgramUniform3ivEXT", "_glProgramUniform4fEXT", "_glProgramUniform4fvEXT",
    "_glProgramUniform4iEXT", "_glProgramUniform4ivEXT", "_glProgramUniformMatrix2fvEXT",
    "_glProgramUniformMatrix3fvEXT", "_glProgramUniformMatrix4fvEXT",
    "_glPushGroupMarkerEXT", "_glPushMatrix", "_glQueryMatrixxOES", "_glReadBuffer",
    "_glReadPixels", "_glReleaseShaderCompiler", "_glRenderbufferStorage",
    "_glRenderbufferStorageMultisample", "_glRenderbufferStorageMultisampleAPPLE",
    "_glRenderbufferStorageOES", "_glResolveMultisampleFramebufferAPPLE",
    "_glResumeTransformFeedback", "_glRotatef", "_glRotatex", "_glSampleCoverage",
    "_glSampleCoveragex", "_glSamplerParameterf", "_glSamplerParameterfv",
    "_glSamplerParameteri", "_glSamplerParameteriv", "_glScalef", "_glScalex", "_glScissor",
    "_glShadeModel", "_glShaderBinary", "_glShaderSource", "_glStencilFunc",
    "_glStencilFuncSeparate", "_glStencilMask", "_glStencilMaskSeparate", "_glStencilOp",
    "_glStencilOpSeparate", "_glTexCoordPointer", "_glTexEnvf", "_glTexEnvfv", "_glTexEnvi",
    "_glTexEnviv", "_glTexEnvx", "_glTexEnvxv", "_glTexImage2D", "_glTexImage3D",
    "_glTexParameterf", "_glTexParameterfv", "_glTexParameteri", "_glTexParameteriv",
    "_glTexParameterx", "_glTexParameterxv", "_glTexStorage1DEXT", "_glTexStorage2D",
    "_glTexStorage2DEXT", "_glTexStorage3D", "_glTexStorage3DEXT", "_glTexSubImage2D",
    "_glTexSubImage3D", "_glTransformFeedbackVaryings", "_glTranslatef", "_glTranslatex",
    "_glUniform1f", "_glUniform1fv", "_glUniform1i", "_glUniform1iv", "_glUniform1ui",
    "_glUniform1uiv", "_glUniform2f", "_glUniform2fv", "_glUniform2i", "_glUniform2iv",
    "_glUniform2ui", "_glUniform2uiv", "_glUniform3f", "_glUniform3fv", "_glUniform3i",
    "_glUniform3iv", "_glUniform3ui", "_glUniform3uiv", "_glUniform4f", "_glUniform4fv",
    "_glUniform4i", "_glUniform4iv", "_glUniform4ui", "_glUniform4uiv",
    "_glUniformBlockBinding", "_glUniformMatrix2fv", "_glUniformMatrix2x3fv",
    "_glUniformMatrix2x4fv", "_glUniformMatrix3fv", "_glUniformMatrix3x2fv",
    "_glUniformMatrix3x4fv", "_glUniformMatrix4fv", "_glUniformMatrix4x2fv",
    "_glUniformMatrix4x3fv", "_glUnmapBuffer", "_glUnmapBufferOES", "_glUseProgram",
    "_glUseProgramStagesEXT", "_glValidateProgram", "_glValidateProgramPipelineEXT",
    "_glVertexAttrib1f", "_glVertexAttrib1fv", "_glVertexAttrib2f", "_glVertexAttrib2fv",
    "_glVertexAttrib3f", "_glVertexAttrib3fv", "_glVertexAttrib4f", "_glVertexAttrib4fv",
    "_glVertexAttribDivisor", "_glVertexAttribDivisorEXT", "_glVertexAttribI4i",
    "_glVertexAttribI4iv", "_glVertexAttribI4ui", "_glVertexAttribI4uiv",
    "_glVertexAttribIPointer", "_glVertexAttribPointer", "_glVertexPointer", "_glViewport",
    "_glWaitSync", "_glWaitSyncAPPLE", "_glWeightPointerOES",
];

pub const CLEAN_OPENGLES_GLTYPES_H: &str = "\
#ifndef _APPLE_CROSS_OPENGLES_GLTYPES_H_
#define _APPLE_CROSS_OPENGLES_GLTYPES_H_
#include <stdint.h>
#if __has_include(<OpenGL/gltypes.h>)
#include <OpenGL/gltypes.h>
#else
typedef uint32_t GLenum;
typedef uint8_t GLboolean;
typedef uint32_t GLbitfield;
typedef int8_t GLbyte;
typedef int16_t GLshort;
typedef int32_t GLint;
typedef int32_t GLsizei;
typedef uint8_t GLubyte;
typedef uint16_t GLushort;
typedef uint32_t GLuint;
typedef void GLvoid;
typedef char GLchar;
typedef float GLfloat;
typedef float GLclampf;
typedef int32_t GLfixed;
typedef uint16_t GLhalf;
typedef int64_t GLint64;
typedef uint64_t GLuint64;
typedef struct __GLsync *GLsync;
typedef intptr_t GLintptr;
typedef intptr_t GLsizeiptr;
#endif
typedef int32_t GLclampx;
#ifndef GL_APIENTRY
#define GL_APIENTRY
#endif
#ifndef GL_APIENTRYP
#define GL_APIENTRYP GL_APIENTRY *
#endif
#ifndef GL_APICALL
#define GL_APICALL extern
#endif
#endif
";

pub const CLEAN_OPENGLES_AVAIL_H: &str = "\
#ifndef _APPLE_CROSS_OPENGLES_AVAIL_H_
#define _APPLE_CROSS_OPENGLES_AVAIL_H_
#include <os/availability.h>
#ifndef OPENGLES_DEPRECATED
#define OPENGLES_DEPRECATED(...)
#endif
#endif
";

pub const CLEAN_OPENGLES_ES1_GL_H: &str = "\
#ifndef _APPLE_CROSS_OPENGLES_ES1_GL_H_
#define _APPLE_CROSS_OPENGLES_ES1_GL_H_
#include <OpenGLES/gltypes.h>
#if __has_include(<OpenGL/gl.h>)
#include <OpenGL/gl.h>
#endif
#ifdef __cplusplus
extern \"C\" {
#endif
#define GL_VERSION_ES_CM_1_0 1
#define GL_VERSION_ES_CL_1_0 1
#define GL_VERSION_ES_CM_1_1 1
#define GL_VERSION_ES_CL_1_1 1
#ifndef GL_FALSE
#define GL_FALSE 0
#define GL_TRUE 1
#endif
#ifndef GL_STACK_OVERFLOW
#define GL_STACK_OVERFLOW 0x0503
#endif
#ifndef GL_STACK_UNDERFLOW
#define GL_STACK_UNDERFLOW 0x0504
#endif
#ifndef GL_MODELVIEW
#define GL_MODELVIEW 0x1700
#define GL_PROJECTION 0x1701
#define GL_TEXTURE 0x1702
#endif
#ifndef GL_LUMINANCE
#define GL_LUMINANCE 0x1909
#define GL_LUMINANCE_ALPHA 0x190A
#endif
#ifndef GL_VERTEX_ARRAY
#define GL_VERTEX_ARRAY 0x8074
#define GL_NORMAL_ARRAY 0x8075
#define GL_COLOR_ARRAY 0x8076
#define GL_TEXTURE_COORD_ARRAY 0x8078
#endif
#ifndef GL_MODULATE
#define GL_MODULATE 0x2100
#define GL_DECAL 0x2101
#define GL_TEXTURE_ENV_MODE 0x2200
#define GL_TEXTURE_ENV_COLOR 0x2201
#define GL_TEXTURE_ENV 0x2300
#endif
#ifndef GL_CLAMP_TO_EDGE
#define GL_CLAMP_TO_EDGE 0x812F
#endif
extern void glAlphaFuncx(GLenum func, GLclampx ref);
extern void glClearColorx(GLclampx red, GLclampx green, GLclampx blue, GLclampx alpha);
extern void glClearDepthf(GLclampf depth);
extern void glClearDepthx(GLclampx depth);
extern void glClipPlanef(GLenum plane, const GLfloat *equation);
extern void glClipPlanex(GLenum plane, const GLfixed *equation);
extern void glColor4f(GLfloat red, GLfloat green, GLfloat blue, GLfloat alpha);
extern void glColor4ub(GLubyte red, GLubyte green, GLubyte blue, GLubyte alpha);
extern void glColor4x(GLfixed red, GLfixed green, GLfixed blue, GLfixed alpha);
extern void glColorPointer(GLint size, GLenum type, GLsizei stride, const GLvoid *pointer);
extern void glDepthRangef(GLclampf zNear, GLclampf zFar);
extern void glDepthRangex(GLclampx zNear, GLclampx zFar);
extern void glDisableClientState(GLenum array);
extern void glEnableClientState(GLenum array);
extern void glFogx(GLenum pname, GLfixed param);
extern void glFogxv(GLenum pname, const GLfixed *params);
extern void glFrustumf(GLfloat left, GLfloat right, GLfloat bottom, GLfloat top, GLfloat zNear, GLfloat zFar);
extern void glFrustumx(GLfixed left, GLfixed right, GLfixed bottom, GLfixed top, GLfixed zNear, GLfixed zFar);
extern void glGetClipPlanef(GLenum pname, GLfloat *equation);
extern void glGetClipPlanex(GLenum pname, GLfixed *equation);
extern void glGetFixedv(GLenum pname, GLfixed *params);
extern void glGetLightxv(GLenum light, GLenum pname, GLfixed *params);
extern void glGetMaterialxv(GLenum face, GLenum pname, GLfixed *params);
extern void glGetTexEnvxv(GLenum env, GLenum pname, GLfixed *params);
extern void glGetTexParameterxv(GLenum target, GLenum pname, GLfixed *params);
extern void glLightModelx(GLenum pname, GLfixed param);
extern void glLightModelxv(GLenum pname, const GLfixed *params);
extern void glLightx(GLenum light, GLenum pname, GLfixed param);
extern void glLightxv(GLenum light, GLenum pname, const GLfixed *params);
extern void glLineWidthx(GLfixed width);
extern void glLoadIdentity(void);
extern void glLoadMatrixf(const GLfloat *m);
extern void glLoadMatrixx(const GLfixed *m);
extern void glMaterialx(GLenum face, GLenum pname, GLfixed param);
extern void glMaterialxv(GLenum face, GLenum pname, const GLfixed *params);
extern void glMatrixMode(GLenum mode);
extern void glMultMatrixf(const GLfloat *m);
extern void glMultMatrixx(const GLfixed *m);
extern void glMultiTexCoord4f(GLenum target, GLfloat s, GLfloat t, GLfloat r, GLfloat q);
extern void glMultiTexCoord4x(GLenum target, GLfixed s, GLfixed t, GLfixed r, GLfixed q);
extern void glNormal3f(GLfloat nx, GLfloat ny, GLfloat nz);
extern void glNormal3x(GLfixed nx, GLfixed ny, GLfixed nz);
extern void glNormalPointer(GLenum type, GLsizei stride, const GLvoid *pointer);
extern void glOrthof(GLfloat left, GLfloat right, GLfloat bottom, GLfloat top, GLfloat zNear, GLfloat zFar);
extern void glOrthox(GLfixed left, GLfixed right, GLfixed bottom, GLfixed top, GLfixed zNear, GLfixed zFar);
extern void glPointParameterx(GLenum pname, GLfixed param);
extern void glPointParameterxv(GLenum pname, const GLfixed *params);
extern void glPointSize(GLfloat size);
extern void glPointSizex(GLfixed size);
extern void glPolygonOffsetx(GLfixed factor, GLfixed units);
extern void glPopMatrix(void);
extern void glPushMatrix(void);
extern void glRotatef(GLfloat angle, GLfloat x, GLfloat y, GLfloat z);
extern void glRotatex(GLfixed angle, GLfixed x, GLfixed y, GLfixed z);
extern void glSampleCoveragex(GLclampx value, GLboolean invert);
extern void glScalef(GLfloat x, GLfloat y, GLfloat z);
extern void glScalex(GLfixed x, GLfixed y, GLfixed z);
extern void glShadeModel(GLenum mode);
extern void glTexCoordPointer(GLint size, GLenum type, GLsizei stride, const GLvoid *pointer);
extern void glTexEnvf(GLenum target, GLenum pname, GLfloat param);
extern void glTexEnvfv(GLenum target, GLenum pname, const GLfloat *params);
extern void glTexEnvi(GLenum target, GLenum pname, GLint param);
extern void glTexEnviv(GLenum target, GLenum pname, const GLint *params);
extern void glTexEnvx(GLenum target, GLenum pname, GLfixed param);
extern void glTexEnvxv(GLenum target, GLenum pname, const GLfixed *params);
extern void glTexParameterx(GLenum target, GLenum pname, GLfixed param);
extern void glTexParameterxv(GLenum target, GLenum pname, const GLfixed *params);
extern void glTranslatef(GLfloat x, GLfloat y, GLfloat z);
extern void glTranslatex(GLfixed x, GLfixed y, GLfixed z);
extern void glVertexPointer(GLint size, GLenum type, GLsizei stride, const GLvoid *pointer);
#ifdef __cplusplus
}
#endif
#endif
";

pub const CLEAN_OPENGLES_ES1_GLEXT_H: &str = "\
#ifndef _APPLE_CROSS_OPENGLES_ES1_GLEXT_H_
#define _APPLE_CROSS_OPENGLES_ES1_GLEXT_H_
#include <OpenGLES/ES1/gl.h>
#ifdef __cplusplus
extern \"C\" {
#endif
#define GL_OES_blend_equation_separate 1
#define GL_OES_blend_func_separate 1
#define GL_OES_blend_subtract 1
#define GL_OES_draw_texture 1
#define GL_OES_framebuffer_object 1
#define GL_EXT_blend_minmax 1
#define GL_EXT_texture_format_BGRA8888 1
#ifndef GL_FUNC_ADD_OES
#define GL_FUNC_ADD_OES 0x8006
#define GL_FUNC_SUBTRACT_OES 0x800A
#define GL_FUNC_REVERSE_SUBTRACT_OES 0x800B
#endif
#ifndef GL_MIN_EXT
#define GL_MIN_EXT 0x8007
#define GL_MAX_EXT 0x8008
#endif
#ifndef GL_BGRA_EXT
#define GL_BGRA_EXT 0x80E1
#endif
#ifndef GL_BGRA
#define GL_BGRA 0x80E1
#endif
#ifndef GL_TEXTURE_CROP_RECT_OES
#define GL_TEXTURE_CROP_RECT_OES 0x8B9D
#endif
#ifndef GL_FRAMEBUFFER_OES
#define GL_FRAMEBUFFER_OES 0x8D40
#define GL_RENDERBUFFER_OES 0x8D41
#define GL_RGBA4_OES 0x8056
#define GL_RGB5_A1_OES 0x8057
#define GL_RGB565_OES 0x8D62
#define GL_DEPTH_COMPONENT16_OES 0x81A5
#define GL_DEPTH_COMPONENT24_OES 0x81A6
#define GL_DEPTH24_STENCIL8_OES 0x88F0
#define GL_RENDERBUFFER_WIDTH_OES 0x8D42
#define GL_RENDERBUFFER_HEIGHT_OES 0x8D43
#define GL_RENDERBUFFER_INTERNAL_FORMAT_OES 0x8D44
#define GL_COLOR_ATTACHMENT0_OES 0x8CE0
#define GL_DEPTH_ATTACHMENT_OES 0x8D00
#define GL_STENCIL_ATTACHMENT_OES 0x8D20
#define GL_FRAMEBUFFER_COMPLETE_OES 0x8CD5
#define GL_FRAMEBUFFER_BINDING_OES 0x8CA6
#define GL_RENDERBUFFER_BINDING_OES 0x8CA7
#endif
extern void glBlendEquationOES(GLenum mode);
extern void glBlendEquationSeparateOES(GLenum modeRGB, GLenum modeAlpha);
extern void glBlendFuncSeparateOES(GLenum srcRGB, GLenum dstRGB, GLenum srcAlpha, GLenum dstAlpha);
extern void glDrawTexsOES(GLshort x, GLshort y, GLshort z, GLshort width, GLshort height);
extern void glDrawTexiOES(GLint x, GLint y, GLint z, GLint width, GLint height);
extern void glDrawTexxOES(GLfixed x, GLfixed y, GLfixed z, GLfixed width, GLfixed height);
extern void glDrawTexsvOES(const GLshort *coords);
extern void glDrawTexivOES(const GLint *coords);
extern void glDrawTexxvOES(const GLfixed *coords);
extern void glDrawTexfOES(GLfloat x, GLfloat y, GLfloat z, GLfloat width, GLfloat height);
extern void glDrawTexfvOES(const GLfloat *coords);
extern GLboolean glIsRenderbufferOES(GLuint renderbuffer);
extern void glBindRenderbufferOES(GLenum target, GLuint renderbuffer);
extern void glDeleteRenderbuffersOES(GLsizei n, const GLuint *renderbuffers);
extern void glGenRenderbuffersOES(GLsizei n, GLuint *renderbuffers);
extern void glRenderbufferStorageOES(GLenum target, GLenum internalformat, GLsizei width, GLsizei height);
extern void glGetRenderbufferParameterivOES(GLenum target, GLenum pname, GLint *params);
extern GLboolean glIsFramebufferOES(GLuint framebuffer);
extern void glBindFramebufferOES(GLenum target, GLuint framebuffer);
extern void glDeleteFramebuffersOES(GLsizei n, const GLuint *framebuffers);
extern void glGenFramebuffersOES(GLsizei n, GLuint *framebuffers);
extern GLenum glCheckFramebufferStatusOES(GLenum target);
extern void glFramebufferRenderbufferOES(GLenum target, GLenum attachment, GLenum renderbuffertarget, GLuint renderbuffer);
extern void glFramebufferTexture2DOES(GLenum target, GLenum attachment, GLenum textarget, GLuint texture, GLint level);
extern void glGetFramebufferAttachmentParameterivOES(GLenum target, GLenum attachment, GLenum pname, GLint *params);
extern void glGenerateMipmapOES(GLenum target);
#ifdef __cplusplus
}
#endif
#endif
";

pub const CLEAN_OPENGLES_ES2_GL_H: &str = "\
#ifndef _APPLE_CROSS_OPENGLES_ES2_GL_H_
#define _APPLE_CROSS_OPENGLES_ES2_GL_H_
#include <OpenGLES/gltypes.h>
#ifdef __cplusplus
extern \"C\" {
#endif
#define GL_ES_VERSION_2_0 1
#define GL_DEPTH_BUFFER_BIT 0x00000100
#define GL_STENCIL_BUFFER_BIT 0x00000400
#define GL_COLOR_BUFFER_BIT 0x00004000
#define GL_FALSE 0
#define GL_TRUE 1
#define GL_NONE 0
#define GL_NO_ERROR 0
#define GL_ZERO 0
#define GL_ONE 1
#define GL_POINTS 0x0000
#define GL_LINES 0x0001
#define GL_LINE_LOOP 0x0002
#define GL_LINE_STRIP 0x0003
#define GL_TRIANGLES 0x0004
#define GL_TRIANGLE_STRIP 0x0005
#define GL_TRIANGLE_FAN 0x0006
#define GL_SRC_COLOR 0x0300
#define GL_ONE_MINUS_SRC_COLOR 0x0301
#define GL_SRC_ALPHA 0x0302
#define GL_ONE_MINUS_SRC_ALPHA 0x0303
#define GL_DST_ALPHA 0x0304
#define GL_ONE_MINUS_DST_ALPHA 0x0305
#define GL_DST_COLOR 0x0306
#define GL_ONE_MINUS_DST_COLOR 0x0307
#define GL_SRC_ALPHA_SATURATE 0x0308
#define GL_FUNC_ADD 0x8006
#define GL_BLEND_EQUATION 0x8009
#define GL_BLEND_EQUATION_RGB 0x8009
#define GL_BLEND_EQUATION_ALPHA 0x883D
#define GL_FUNC_SUBTRACT 0x800A
#define GL_FUNC_REVERSE_SUBTRACT 0x800B
#define GL_BLEND_DST_RGB 0x80C8
#define GL_BLEND_SRC_RGB 0x80C9
#define GL_BLEND_DST_ALPHA 0x80CA
#define GL_BLEND_SRC_ALPHA 0x80CB
#define GL_CONSTANT_COLOR 0x8001
#define GL_ONE_MINUS_CONSTANT_COLOR 0x8002
#define GL_CONSTANT_ALPHA 0x8003
#define GL_ONE_MINUS_CONSTANT_ALPHA 0x8004
#define GL_BLEND_COLOR 0x8005
#define GL_ARRAY_BUFFER 0x8892
#define GL_ELEMENT_ARRAY_BUFFER 0x8893
#define GL_ARRAY_BUFFER_BINDING 0x8894
#define GL_ELEMENT_ARRAY_BUFFER_BINDING 0x8895
#define GL_STREAM_DRAW 0x88E0
#define GL_STATIC_DRAW 0x88E4
#define GL_DYNAMIC_DRAW 0x88E8
#define GL_BUFFER_SIZE 0x8764
#define GL_BUFFER_USAGE 0x8765
#define GL_CURRENT_VERTEX_ATTRIB 0x8626
#define GL_FRONT 0x0404
#define GL_BACK 0x0405
#define GL_FRONT_AND_BACK 0x0408
#define GL_TEXTURE_2D 0x0DE1
#define GL_CULL_FACE 0x0B44
#define GL_BLEND 0x0BE2
#define GL_DITHER 0x0BD0
#define GL_STENCIL_TEST 0x0B90
#define GL_DEPTH_TEST 0x0B71
#define GL_SCISSOR_TEST 0x0C11
#define GL_POLYGON_OFFSET_FILL 0x8037
#define GL_SAMPLE_ALPHA_TO_COVERAGE 0x809E
#define GL_SAMPLE_COVERAGE 0x80A0
#define GL_INVALID_ENUM 0x0500
#define GL_INVALID_VALUE 0x0501
#define GL_INVALID_OPERATION 0x0502
#define GL_OUT_OF_MEMORY 0x0505
#define GL_INVALID_FRAMEBUFFER_OPERATION 0x0506
#define GL_CW 0x0900
#define GL_CCW 0x0901
#define GL_LINE_WIDTH 0x0B21
#define GL_ALIASED_POINT_SIZE_RANGE 0x846D
#define GL_ALIASED_LINE_WIDTH_RANGE 0x846E
#define GL_CULL_FACE_MODE 0x0B45
#define GL_FRONT_FACE 0x0B46
#define GL_DEPTH_RANGE 0x0B70
#define GL_DEPTH_WRITEMASK 0x0B72
#define GL_DEPTH_CLEAR_VALUE 0x0B73
#define GL_DEPTH_FUNC 0x0B74
#define GL_STENCIL_CLEAR_VALUE 0x0B91
#define GL_STENCIL_FUNC 0x0B92
#define GL_STENCIL_FAIL 0x0B94
#define GL_STENCIL_PASS_DEPTH_FAIL 0x0B95
#define GL_STENCIL_PASS_DEPTH_PASS 0x0B96
#define GL_STENCIL_REF 0x0B97
#define GL_STENCIL_VALUE_MASK 0x0B93
#define GL_STENCIL_WRITEMASK 0x0B98
#define GL_STENCIL_BACK_FUNC 0x8800
#define GL_STENCIL_BACK_FAIL 0x8801
#define GL_STENCIL_BACK_PASS_DEPTH_FAIL 0x8802
#define GL_STENCIL_BACK_PASS_DEPTH_PASS 0x8803
#define GL_STENCIL_BACK_REF 0x8CA3
#define GL_STENCIL_BACK_VALUE_MASK 0x8CA4
#define GL_STENCIL_BACK_WRITEMASK 0x8CA5
#define GL_VIEWPORT 0x0BA2
#define GL_SCISSOR_BOX 0x0C10
#define GL_COLOR_CLEAR_VALUE 0x0C22
#define GL_COLOR_WRITEMASK 0x0C23
#define GL_UNPACK_ALIGNMENT 0x0CF5
#define GL_PACK_ALIGNMENT 0x0D05
#define GL_MAX_TEXTURE_SIZE 0x0D33
#define GL_MAX_VIEWPORT_DIMS 0x0D3A
#define GL_SUBPIXEL_BITS 0x0D50
#define GL_RED_BITS 0x0D52
#define GL_GREEN_BITS 0x0D53
#define GL_BLUE_BITS 0x0D54
#define GL_ALPHA_BITS 0x0D55
#define GL_DEPTH_BITS 0x0D56
#define GL_STENCIL_BITS 0x0D57
#define GL_POLYGON_OFFSET_UNITS 0x2A00
#define GL_POLYGON_OFFSET_FACTOR 0x8038
#define GL_TEXTURE_BINDING_2D 0x8069
#define GL_SAMPLE_BUFFERS 0x80A8
#define GL_SAMPLES 0x80A9
#define GL_SAMPLE_COVERAGE_VALUE 0x80AA
#define GL_SAMPLE_COVERAGE_INVERT 0x80AB
#define GL_NUM_COMPRESSED_TEXTURE_FORMATS 0x86A2
#define GL_COMPRESSED_TEXTURE_FORMATS 0x86A3
#define GL_DONT_CARE 0x1100
#define GL_FASTEST 0x1101
#define GL_NICEST 0x1102
#define GL_GENERATE_MIPMAP_HINT 0x8192
#define GL_BYTE 0x1400
#define GL_UNSIGNED_BYTE 0x1401
#define GL_SHORT 0x1402
#define GL_UNSIGNED_SHORT 0x1403
#define GL_INT 0x1404
#define GL_UNSIGNED_INT 0x1405
#define GL_FLOAT 0x1406
#define GL_FIXED 0x140C
#define GL_DEPTH_COMPONENT 0x1902
#define GL_ALPHA 0x1906
#define GL_RGB 0x1907
#define GL_RGBA 0x1908
#define GL_LUMINANCE 0x1909
#define GL_LUMINANCE_ALPHA 0x190A
#define GL_UNSIGNED_SHORT_4_4_4_4 0x8033
#define GL_UNSIGNED_SHORT_5_5_5_1 0x8034
#define GL_UNSIGNED_SHORT_5_6_5 0x8363
#define GL_FRAGMENT_SHADER 0x8B30
#define GL_VERTEX_SHADER 0x8B31
#define GL_MAX_VERTEX_ATTRIBS 0x8869
#define GL_MAX_VERTEX_UNIFORM_VECTORS 0x8DFB
#define GL_MAX_VARYING_VECTORS 0x8DFC
#define GL_MAX_COMBINED_TEXTURE_IMAGE_UNITS 0x8B4D
#define GL_MAX_VERTEX_TEXTURE_IMAGE_UNITS 0x8B4C
#define GL_MAX_TEXTURE_IMAGE_UNITS 0x8872
#define GL_MAX_FRAGMENT_UNIFORM_VECTORS 0x8DFD
#define GL_SHADER_TYPE 0x8B4F
#define GL_DELETE_STATUS 0x8B80
#define GL_LINK_STATUS 0x8B82
#define GL_VALIDATE_STATUS 0x8B83
#define GL_ATTACHED_SHADERS 0x8B85
#define GL_ACTIVE_UNIFORMS 0x8B86
#define GL_ACTIVE_UNIFORM_MAX_LENGTH 0x8B87
#define GL_ACTIVE_ATTRIBUTES 0x8B89
#define GL_ACTIVE_ATTRIBUTE_MAX_LENGTH 0x8B8A
#define GL_SHADING_LANGUAGE_VERSION 0x8B8C
#define GL_CURRENT_PROGRAM 0x8B8D
#define GL_NEVER 0x0200
#define GL_LESS 0x0201
#define GL_EQUAL 0x0202
#define GL_LEQUAL 0x0203
#define GL_GREATER 0x0204
#define GL_NOTEQUAL 0x0205
#define GL_GEQUAL 0x0206
#define GL_ALWAYS 0x0207
#define GL_KEEP 0x1E00
#define GL_REPLACE 0x1E01
#define GL_INCR 0x1E02
#define GL_DECR 0x1E03
#define GL_INVERT 0x150A
#define GL_INCR_WRAP 0x8507
#define GL_DECR_WRAP 0x8508
#define GL_VENDOR 0x1F00
#define GL_RENDERER 0x1F01
#define GL_VERSION 0x1F02
#define GL_EXTENSIONS 0x1F03
#define GL_NEAREST 0x2600
#define GL_LINEAR 0x2601
#define GL_NEAREST_MIPMAP_NEAREST 0x2700
#define GL_LINEAR_MIPMAP_NEAREST 0x2701
#define GL_NEAREST_MIPMAP_LINEAR 0x2702
#define GL_LINEAR_MIPMAP_LINEAR 0x2703
#define GL_TEXTURE_MAG_FILTER 0x2800
#define GL_TEXTURE_MIN_FILTER 0x2801
#define GL_TEXTURE_WRAP_S 0x2802
#define GL_TEXTURE_WRAP_T 0x2803
#define GL_TEXTURE 0x1702
#define GL_TEXTURE_CUBE_MAP 0x8513
#define GL_TEXTURE_BINDING_CUBE_MAP 0x8514
#define GL_TEXTURE_CUBE_MAP_POSITIVE_X 0x8515
#define GL_TEXTURE_CUBE_MAP_NEGATIVE_X 0x8516
#define GL_TEXTURE_CUBE_MAP_POSITIVE_Y 0x8517
#define GL_TEXTURE_CUBE_MAP_NEGATIVE_Y 0x8518
#define GL_TEXTURE_CUBE_MAP_POSITIVE_Z 0x8519
#define GL_TEXTURE_CUBE_MAP_NEGATIVE_Z 0x851A
#define GL_MAX_CUBE_MAP_TEXTURE_SIZE 0x851C
#define GL_TEXTURE0 0x84C0
#define GL_TEXTURE1 0x84C1
#define GL_TEXTURE2 0x84C2
#define GL_TEXTURE3 0x84C3
#define GL_TEXTURE4 0x84C4
#define GL_TEXTURE5 0x84C5
#define GL_TEXTURE6 0x84C6
#define GL_TEXTURE7 0x84C7
#define GL_TEXTURE8 0x84C8
#define GL_TEXTURE9 0x84C9
#define GL_TEXTURE10 0x84CA
#define GL_TEXTURE11 0x84CB
#define GL_TEXTURE12 0x84CC
#define GL_TEXTURE13 0x84CD
#define GL_TEXTURE14 0x84CE
#define GL_TEXTURE15 0x84CF
#define GL_TEXTURE16 0x84D0
#define GL_TEXTURE17 0x84D1
#define GL_TEXTURE18 0x84D2
#define GL_TEXTURE19 0x84D3
#define GL_TEXTURE20 0x84D4
#define GL_TEXTURE21 0x84D5
#define GL_TEXTURE22 0x84D6
#define GL_TEXTURE23 0x84D7
#define GL_TEXTURE24 0x84D8
#define GL_TEXTURE25 0x84D9
#define GL_TEXTURE26 0x84DA
#define GL_TEXTURE27 0x84DB
#define GL_TEXTURE28 0x84DC
#define GL_TEXTURE29 0x84DD
#define GL_TEXTURE30 0x84DE
#define GL_TEXTURE31 0x84DF
#define GL_ACTIVE_TEXTURE 0x84E0
#define GL_REPEAT 0x2901
#define GL_CLAMP_TO_EDGE 0x812F
#define GL_MIRRORED_REPEAT 0x8370
#define GL_FLOAT_VEC2 0x8B50
#define GL_FLOAT_VEC3 0x8B51
#define GL_FLOAT_VEC4 0x8B52
#define GL_INT_VEC2 0x8B53
#define GL_INT_VEC3 0x8B54
#define GL_INT_VEC4 0x8B55
#define GL_BOOL 0x8B56
#define GL_BOOL_VEC2 0x8B57
#define GL_BOOL_VEC3 0x8B58
#define GL_BOOL_VEC4 0x8B59
#define GL_FLOAT_MAT2 0x8B5A
#define GL_FLOAT_MAT3 0x8B5B
#define GL_FLOAT_MAT4 0x8B5C
#define GL_SAMPLER_2D 0x8B5E
#define GL_SAMPLER_CUBE 0x8B60
#define GL_VERTEX_ATTRIB_ARRAY_ENABLED 0x8622
#define GL_VERTEX_ATTRIB_ARRAY_SIZE 0x8623
#define GL_VERTEX_ATTRIB_ARRAY_STRIDE 0x8624
#define GL_VERTEX_ATTRIB_ARRAY_TYPE 0x8625
#define GL_VERTEX_ATTRIB_ARRAY_NORMALIZED 0x886A
#define GL_VERTEX_ATTRIB_ARRAY_POINTER 0x8645
#define GL_VERTEX_ATTRIB_ARRAY_BUFFER_BINDING 0x889F
#define GL_IMPLEMENTATION_COLOR_READ_TYPE 0x8B9A
#define GL_IMPLEMENTATION_COLOR_READ_FORMAT 0x8B9B
#define GL_COMPILE_STATUS 0x8B81
#define GL_INFO_LOG_LENGTH 0x8B84
#define GL_SHADER_SOURCE_LENGTH 0x8B88
#define GL_SHADER_COMPILER 0x8DFA
#define GL_SHADER_BINARY_FORMATS 0x8DF8
#define GL_NUM_SHADER_BINARY_FORMATS 0x8DF9
#define GL_LOW_FLOAT 0x8DF0
#define GL_MEDIUM_FLOAT 0x8DF1
#define GL_HIGH_FLOAT 0x8DF2
#define GL_LOW_INT 0x8DF3
#define GL_MEDIUM_INT 0x8DF4
#define GL_HIGH_INT 0x8DF5
#define GL_FRAMEBUFFER 0x8D40
#define GL_RENDERBUFFER 0x8D41
#define GL_RGBA4 0x8056
#define GL_RGB5_A1 0x8057
#define GL_RGB565 0x8D62
#define GL_DEPTH_COMPONENT16 0x81A5
#define GL_STENCIL_INDEX8 0x8D48
#define GL_RENDERBUFFER_WIDTH 0x8D42
#define GL_RENDERBUFFER_HEIGHT 0x8D43
#define GL_RENDERBUFFER_INTERNAL_FORMAT 0x8D44
#define GL_RENDERBUFFER_RED_SIZE 0x8D50
#define GL_RENDERBUFFER_GREEN_SIZE 0x8D51
#define GL_RENDERBUFFER_BLUE_SIZE 0x8D52
#define GL_RENDERBUFFER_ALPHA_SIZE 0x8D53
#define GL_RENDERBUFFER_DEPTH_SIZE 0x8D54
#define GL_RENDERBUFFER_STENCIL_SIZE 0x8D55
#define GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE 0x8CD0
#define GL_FRAMEBUFFER_ATTACHMENT_OBJECT_NAME 0x8CD1
#define GL_FRAMEBUFFER_ATTACHMENT_TEXTURE_LEVEL 0x8CD2
#define GL_FRAMEBUFFER_ATTACHMENT_TEXTURE_CUBE_MAP_FACE 0x8CD3
#define GL_COLOR_ATTACHMENT0 0x8CE0
#define GL_DEPTH_ATTACHMENT 0x8D00
#define GL_STENCIL_ATTACHMENT 0x8D20
#define GL_FRAMEBUFFER_COMPLETE 0x8CD5
#define GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT 0x8CD6
#define GL_FRAMEBUFFER_INCOMPLETE_MISSING_ATTACHMENT 0x8CD7
#define GL_FRAMEBUFFER_INCOMPLETE_DIMENSIONS 0x8CD9
#define GL_FRAMEBUFFER_UNSUPPORTED 0x8CDD
#define GL_FRAMEBUFFER_BINDING 0x8CA6
#define GL_RENDERBUFFER_BINDING 0x8CA7
#define GL_MAX_RENDERBUFFER_SIZE 0x84E8

extern void glActiveTexture(GLenum texture);
extern void glAttachShader(GLuint program, GLuint shader);
extern void glBindAttribLocation(GLuint program, GLuint index, const GLchar *name);
extern void glBindBuffer(GLenum target, GLuint buffer);
extern void glBindFramebuffer(GLenum target, GLuint framebuffer);
extern void glBindRenderbuffer(GLenum target, GLuint renderbuffer);
extern void glBindTexture(GLenum target, GLuint texture);
extern void glBlendColor(GLfloat red, GLfloat green, GLfloat blue, GLfloat alpha);
extern void glBlendEquation(GLenum mode);
extern void glBlendEquationSeparate(GLenum modeRGB, GLenum modeAlpha);
extern void glBlendFunc(GLenum sfactor, GLenum dfactor);
extern void glBlendFuncSeparate(GLenum srcRGB, GLenum dstRGB, GLenum srcAlpha, GLenum dstAlpha);
extern void glBufferData(GLenum target, GLsizeiptr size, const GLvoid *data, GLenum usage);
extern void glBufferSubData(GLenum target, GLintptr offset, GLsizeiptr size, const GLvoid *data);
extern GLenum glCheckFramebufferStatus(GLenum target);
extern void glClear(GLbitfield mask);
extern void glClearColor(GLclampf red, GLclampf green, GLclampf blue, GLclampf alpha);
extern void glClearDepthf(GLclampf depth);
extern void glClearStencil(GLint s);
extern void glColorMask(GLboolean red, GLboolean green, GLboolean blue, GLboolean alpha);
extern void glCompileShader(GLuint shader);
extern void glCompressedTexImage2D(GLenum target, GLint level, GLenum internalformat, GLsizei width, GLsizei height, GLint border, GLsizei imageSize, const GLvoid *data);
extern void glCompressedTexSubImage2D(GLenum target, GLint level, GLint xoffset, GLint yoffset, GLsizei width, GLsizei height, GLenum format, GLsizei imageSize, const GLvoid *data);
extern void glCopyTexImage2D(GLenum target, GLint level, GLenum internalformat, GLint x, GLint y, GLsizei width, GLsizei height, GLint border);
extern void glCopyTexSubImage2D(GLenum target, GLint level, GLint xoffset, GLint yoffset, GLint x, GLint y, GLsizei width, GLsizei height);
extern GLuint glCreateProgram(void);
extern GLuint glCreateShader(GLenum type);
extern void glCullFace(GLenum mode);
extern void glDeleteBuffers(GLsizei n, const GLuint *buffers);
extern void glDeleteFramebuffers(GLsizei n, const GLuint *framebuffers);
extern void glDeleteProgram(GLuint program);
extern void glDeleteRenderbuffers(GLsizei n, const GLuint *renderbuffers);
extern void glDeleteShader(GLuint shader);
extern void glDeleteTextures(GLsizei n, const GLuint *textures);
extern void glDepthFunc(GLenum func);
extern void glDepthMask(GLboolean flag);
extern void glDepthRangef(GLclampf n, GLclampf f);
extern void glDetachShader(GLuint program, GLuint shader);
extern void glDisable(GLenum cap);
extern void glDisableVertexAttribArray(GLuint index);
extern void glDrawArrays(GLenum mode, GLint first, GLsizei count);
extern void glDrawElements(GLenum mode, GLsizei count, GLenum type, const GLvoid *indices);
extern void glEnable(GLenum cap);
extern void glEnableVertexAttribArray(GLuint index);
extern void glFinish(void);
extern void glFlush(void);
extern void glFramebufferRenderbuffer(GLenum target, GLenum attachment, GLenum renderbuffertarget, GLuint renderbuffer);
extern void glFramebufferTexture2D(GLenum target, GLenum attachment, GLenum textarget, GLuint texture, GLint level);
extern void glFrontFace(GLenum mode);
extern void glGenBuffers(GLsizei n, GLuint *buffers);
extern void glGenerateMipmap(GLenum target);
extern void glGenFramebuffers(GLsizei n, GLuint *framebuffers);
extern void glGenRenderbuffers(GLsizei n, GLuint *renderbuffers);
extern void glGenTextures(GLsizei n, GLuint *textures);
extern void glGetActiveAttrib(GLuint program, GLuint index, GLsizei bufsize, GLsizei *length, GLint *size, GLenum *type, GLchar *name);
extern void glGetActiveUniform(GLuint program, GLuint index, GLsizei bufsize, GLsizei *length, GLint *size, GLenum *type, GLchar *name);
extern void glGetAttachedShaders(GLuint program, GLsizei maxcount, GLsizei *count, GLuint *shaders);
extern GLint glGetAttribLocation(GLuint program, const GLchar *name);
extern void glGetBooleanv(GLenum pname, GLboolean *params);
extern void glGetBufferParameteriv(GLenum target, GLenum pname, GLint *params);
extern GLenum glGetError(void);
extern void glGetFloatv(GLenum pname, GLfloat *params);
extern void glGetFramebufferAttachmentParameteriv(GLenum target, GLenum attachment, GLenum pname, GLint *params);
extern void glGetIntegerv(GLenum pname, GLint *params);
extern void glGetProgramiv(GLuint program, GLenum pname, GLint *params);
extern void glGetProgramInfoLog(GLuint program, GLsizei bufsize, GLsizei *length, GLchar *infolog);
extern void glGetRenderbufferParameteriv(GLenum target, GLenum pname, GLint *params);
extern void glGetShaderiv(GLuint shader, GLenum pname, GLint *params);
extern void glGetShaderInfoLog(GLuint shader, GLsizei bufsize, GLsizei *length, GLchar *infolog);
extern void glGetShaderPrecisionFormat(GLenum shadertype, GLenum precisiontype, GLint *range, GLint *precision);
extern void glGetShaderSource(GLuint shader, GLsizei bufsize, GLsizei *length, GLchar *source);
extern const GLubyte *glGetString(GLenum name);
extern void glGetTexParameterfv(GLenum target, GLenum pname, GLfloat *params);
extern void glGetTexParameteriv(GLenum target, GLenum pname, GLint *params);
extern void glGetUniformfv(GLuint program, GLint location, GLfloat *params);
extern void glGetUniformiv(GLuint program, GLint location, GLint *params);
extern GLint glGetUniformLocation(GLuint program, const GLchar *name);
extern void glGetVertexAttribfv(GLuint index, GLenum pname, GLfloat *params);
extern void glGetVertexAttribiv(GLuint index, GLenum pname, GLint *params);
extern void glGetVertexAttribPointerv(GLuint index, GLenum pname, GLvoid **pointer);
extern void glHint(GLenum target, GLenum mode);
extern GLboolean glIsBuffer(GLuint buffer);
extern GLboolean glIsEnabled(GLenum cap);
extern GLboolean glIsFramebuffer(GLuint framebuffer);
extern GLboolean glIsProgram(GLuint program);
extern GLboolean glIsRenderbuffer(GLuint renderbuffer);
extern GLboolean glIsShader(GLuint shader);
extern GLboolean glIsTexture(GLuint texture);
extern void glLineWidth(GLfloat width);
extern void glLinkProgram(GLuint program);
extern void glPixelStorei(GLenum pname, GLint param);
extern void glPolygonOffset(GLfloat factor, GLfloat units);
extern void glReadPixels(GLint x, GLint y, GLsizei width, GLsizei height, GLenum format, GLenum type, GLvoid *pixels);
extern void glReleaseShaderCompiler(void);
extern void glRenderbufferStorage(GLenum target, GLenum internalformat, GLsizei width, GLsizei height);
extern void glSampleCoverage(GLclampf value, GLboolean invert);
extern void glScissor(GLint x, GLint y, GLsizei width, GLsizei height);
extern void glShaderBinary(GLsizei n, const GLuint *shaders, GLenum binaryformat, const GLvoid *binary, GLsizei length);
extern void glShaderSource(GLuint shader, GLsizei count, const GLchar *const *string, const GLint *length);
extern void glStencilFunc(GLenum func, GLint ref, GLuint mask);
extern void glStencilFuncSeparate(GLenum face, GLenum func, GLint ref, GLuint mask);
extern void glStencilMask(GLuint mask);
extern void glStencilMaskSeparate(GLenum face, GLuint mask);
extern void glStencilOp(GLenum fail, GLenum zfail, GLenum zpass);
extern void glStencilOpSeparate(GLenum face, GLenum fail, GLenum zfail, GLenum zpass);
extern void glTexImage2D(GLenum target, GLint level, GLint internalformat, GLsizei width, GLsizei height, GLint border, GLenum format, GLenum type, const GLvoid *pixels);
extern void glTexParameterf(GLenum target, GLenum pname, GLfloat param);
extern void glTexParameterfv(GLenum target, GLenum pname, const GLfloat *params);
extern void glTexParameteri(GLenum target, GLenum pname, GLint param);
extern void glTexParameteriv(GLenum target, GLenum pname, const GLint *params);
extern void glTexSubImage2D(GLenum target, GLint level, GLint xoffset, GLint yoffset, GLsizei width, GLsizei height, GLenum format, GLenum type, const GLvoid *pixels);
extern void glUniform1f(GLint location, GLfloat x);
extern void glUniform1fv(GLint location, GLsizei count, const GLfloat *v);
extern void glUniform1i(GLint location, GLint x);
extern void glUniform1iv(GLint location, GLsizei count, const GLint *v);
extern void glUniform2f(GLint location, GLfloat x, GLfloat y);
extern void glUniform2fv(GLint location, GLsizei count, const GLfloat *v);
extern void glUniform2i(GLint location, GLint x, GLint y);
extern void glUniform2iv(GLint location, GLsizei count, const GLint *v);
extern void glUniform3f(GLint location, GLfloat x, GLfloat y, GLfloat z);
extern void glUniform3fv(GLint location, GLsizei count, const GLfloat *v);
extern void glUniform3i(GLint location, GLint x, GLint y, GLint z);
extern void glUniform3iv(GLint location, GLsizei count, const GLint *v);
extern void glUniform4f(GLint location, GLfloat x, GLfloat y, GLfloat z, GLfloat w);
extern void glUniform4fv(GLint location, GLsizei count, const GLfloat *v);
extern void glUniform4i(GLint location, GLint x, GLint y, GLint z, GLint w);
extern void glUniform4iv(GLint location, GLsizei count, const GLint *v);
extern void glUniformMatrix2fv(GLint location, GLsizei count, GLboolean transpose, const GLfloat *value);
extern void glUniformMatrix3fv(GLint location, GLsizei count, GLboolean transpose, const GLfloat *value);
extern void glUniformMatrix4fv(GLint location, GLsizei count, GLboolean transpose, const GLfloat *value);
extern void glUseProgram(GLuint program);
extern void glValidateProgram(GLuint program);
extern void glVertexAttrib1f(GLuint indx, GLfloat x);
extern void glVertexAttrib1fv(GLuint indx, const GLfloat *values);
extern void glVertexAttrib2f(GLuint indx, GLfloat x, GLfloat y);
extern void glVertexAttrib2fv(GLuint indx, const GLfloat *values);
extern void glVertexAttrib3f(GLuint indx, GLfloat x, GLfloat y, GLfloat z);
extern void glVertexAttrib3fv(GLuint indx, const GLfloat *values);
extern void glVertexAttrib4f(GLuint indx, GLfloat x, GLfloat y, GLfloat z, GLfloat w);
extern void glVertexAttrib4fv(GLuint indx, const GLfloat *values);
extern void glVertexAttribPointer(GLuint indx, GLint size, GLenum type, GLboolean normalized, GLsizei stride, const GLvoid *ptr);
extern void glViewport(GLint x, GLint y, GLsizei width, GLsizei height);
#ifdef __cplusplus
}
#endif
#endif
";

pub const CLEAN_OPENGLES_ES2_GLEXT_H: &str = "\
#ifndef _APPLE_CROSS_OPENGLES_ES2_GLEXT_H_
#define _APPLE_CROSS_OPENGLES_ES2_GLEXT_H_
#include <OpenGLES/ES2/gl.h>
#ifdef __cplusplus
extern \"C\" {
#endif
#define GL_OES_depth24 1
#define GL_OES_packed_depth_stencil 1
#define GL_OES_rgb8_rgba8 1
#define GL_OES_vertex_array_object 1
#define GL_EXT_blend_minmax 1
#define GL_EXT_debug_label 1
#define GL_EXT_debug_marker 1
#define GL_EXT_discard_framebuffer 1
#define GL_EXT_sRGB 1
#define GL_EXT_texture_format_BGRA8888 1
#define GL_EXT_texture_rg 1
#define GL_APPLE_framebuffer_multisample 1
#ifndef GL_MIN_EXT
#define GL_MIN_EXT 0x8007
#define GL_MAX_EXT 0x8008
#endif
#ifndef GL_BGRA_EXT
#define GL_BGRA_EXT 0x80E1
#endif
#ifndef GL_BGRA
#define GL_BGRA 0x80E1
#endif
#ifndef GL_RGB8_OES
#define GL_RGB8_OES 0x8051
#define GL_RGBA8_OES 0x8058
#endif
#ifndef GL_DEPTH_COMPONENT24_OES
#define GL_DEPTH_COMPONENT24_OES 0x81A6
#define GL_DEPTH_COMPONENT32_OES 0x81A7
#define GL_DEPTH_STENCIL_OES 0x84F9
#define GL_UNSIGNED_INT_24_8_OES 0x84FA
#define GL_DEPTH24_STENCIL8_OES 0x88F0
#endif
#ifndef GL_VERTEX_ARRAY_BINDING_OES
#define GL_VERTEX_ARRAY_BINDING_OES 0x85B5
#endif
#ifndef GL_COLOR_EXT
#define GL_COLOR_EXT 0x1800
#define GL_DEPTH_EXT 0x1801
#define GL_STENCIL_EXT 0x1802
#endif
#ifndef GL_SRGB_EXT
#define GL_SRGB_EXT 0x8C40
#define GL_SRGB_ALPHA_EXT 0x8C42
#define GL_SRGB8_ALPHA8_EXT 0x8C43
#define GL_FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING_EXT 0x8210
#endif
#ifndef GL_RED_EXT
#define GL_RED_EXT 0x1903
#define GL_RG_EXT 0x8227
#define GL_R8_EXT 0x8229
#define GL_RG8_EXT 0x822B
#endif
#ifndef GL_RENDERBUFFER_SAMPLES_APPLE
#define GL_RENDERBUFFER_SAMPLES_APPLE 0x8CAB
#define GL_FRAMEBUFFER_INCOMPLETE_MULTISAMPLE_APPLE 0x8D56
#define GL_MAX_SAMPLES_APPLE 0x8D57
#define GL_READ_FRAMEBUFFER_APPLE 0x8CA8
#define GL_DRAW_FRAMEBUFFER_APPLE 0x8CA9
#define GL_DRAW_FRAMEBUFFER_BINDING_APPLE 0x8CA6
#define GL_READ_FRAMEBUFFER_BINDING_APPLE 0x8CAA
#endif
#ifndef GL_BUFFER_OBJECT_EXT
#define GL_BUFFER_OBJECT_EXT 0x9151
#define GL_SHADER_OBJECT_EXT 0x8B48
#define GL_PROGRAM_OBJECT_EXT 0x8B40
#define GL_VERTEX_ARRAY_OBJECT_EXT 0x9154
#define GL_QUERY_OBJECT_EXT 0x9153
#define GL_PROGRAM_PIPELINE_OBJECT_EXT 0x8A4F
#endif
#ifndef GL_TEXTURE_EXTERNAL_OES
#define GL_TEXTURE_EXTERNAL_OES 0x8D65
#endif
extern void glBindVertexArrayOES(GLuint array);
extern void glDeleteVertexArraysOES(GLsizei n, const GLuint *arrays);
extern void glGenVertexArraysOES(GLsizei n, GLuint *arrays);
extern GLboolean glIsVertexArrayOES(GLuint array);
extern void glDiscardFramebufferEXT(GLenum target, GLsizei numAttachments, const GLenum *attachments);
extern void glLabelObjectEXT(GLenum type, GLuint object, GLsizei length, const GLchar *label);
extern void glGetObjectLabelEXT(GLenum type, GLuint object, GLsizei bufSize, GLsizei *length, GLchar *label);
extern void glInsertEventMarkerEXT(GLsizei length, const GLchar *marker);
extern void glPushGroupMarkerEXT(GLsizei length, const GLchar *marker);
extern void glPopGroupMarkerEXT(void);
extern void glRenderbufferStorageMultisampleAPPLE(GLenum target, GLsizei samples, GLenum internalformat, GLsizei width, GLsizei height);
extern void glResolveMultisampleFramebufferAPPLE(void);
extern void *glMapBufferOES(GLenum target, GLenum access);
extern GLboolean glUnmapBufferOES(GLenum target);
extern void glGetBufferPointervOES(GLenum target, GLenum pname, GLvoid **params);
#ifdef __cplusplus
}
#endif
#endif
";

pub const CLEAN_OPENGLES_ES3_GL_H: &str = "\
#ifndef _APPLE_CROSS_OPENGLES_ES3_GL_H_
#define _APPLE_CROSS_OPENGLES_ES3_GL_H_
#include <OpenGLES/ES2/gl.h>
#ifdef __cplusplus
extern \"C\" {
#endif
#define GL_ES_VERSION_3_0 1
#define GL_READ_BUFFER 0x0C02
#define GL_UNPACK_ROW_LENGTH 0x0CF2
#define GL_UNPACK_SKIP_ROWS 0x0CF3
#define GL_UNPACK_SKIP_PIXELS 0x0CF4
#define GL_PACK_ROW_LENGTH 0x0D02
#define GL_PACK_SKIP_ROWS 0x0D03
#define GL_PACK_SKIP_PIXELS 0x0D04
#define GL_COLOR 0x1800
#define GL_DEPTH 0x1801
#define GL_STENCIL 0x1802
#define GL_RED 0x1903
#define GL_RGB8 0x8051
#define GL_RGBA8 0x8058
#define GL_RGB10_A2 0x8059
#define GL_TEXTURE_BINDING_3D 0x806A
#define GL_TEXTURE_3D 0x806F
#define GL_TEXTURE_WRAP_R 0x8072
#define GL_MAX_3D_TEXTURE_SIZE 0x8073
#define GL_UNSIGNED_INT_2_10_10_10_REV 0x8368
#define GL_MAX_ELEMENTS_VERTICES 0x80E8
#define GL_MAX_ELEMENTS_INDICES 0x80E9
#define GL_TEXTURE_MIN_LOD 0x813A
#define GL_TEXTURE_MAX_LOD 0x813B
#define GL_TEXTURE_BASE_LEVEL 0x813C
#define GL_TEXTURE_MAX_LEVEL 0x813D
#define GL_MIN 0x8007
#define GL_MAX 0x8008
#define GL_DEPTH_COMPONENT24 0x81A6
#define GL_MAX_TEXTURE_LOD_BIAS 0x84FD
#define GL_TEXTURE_COMPARE_MODE 0x884C
#define GL_TEXTURE_COMPARE_FUNC 0x884D
#define GL_CURRENT_QUERY 0x8865
#define GL_QUERY_RESULT 0x8866
#define GL_QUERY_RESULT_AVAILABLE 0x8867
#define GL_BUFFER_MAPPED 0x88BC
#define GL_BUFFER_MAP_POINTER 0x88BD
#define GL_STREAM_READ 0x88E1
#define GL_STREAM_COPY 0x88E2
#define GL_STATIC_READ 0x88E5
#define GL_STATIC_COPY 0x88E6
#define GL_DYNAMIC_READ 0x88E9
#define GL_DYNAMIC_COPY 0x88EA
#define GL_MAX_DRAW_BUFFERS 0x8824
#define GL_DRAW_BUFFER0 0x8825
#define GL_MAX_FRAGMENT_UNIFORM_COMPONENTS 0x8B49
#define GL_MAX_VERTEX_UNIFORM_COMPONENTS 0x8B4A
#define GL_SAMPLER_3D 0x8B5F
#define GL_SAMPLER_2D_SHADOW 0x8B62
#define GL_FRAGMENT_SHADER_DERIVATIVE_HINT 0x8B8B
#define GL_PIXEL_PACK_BUFFER 0x88EB
#define GL_PIXEL_UNPACK_BUFFER 0x88EC
#define GL_PIXEL_PACK_BUFFER_BINDING 0x88ED
#define GL_PIXEL_UNPACK_BUFFER_BINDING 0x88EF
#define GL_FLOAT_MAT2x3 0x8B65
#define GL_FLOAT_MAT2x4 0x8B66
#define GL_FLOAT_MAT3x2 0x8B67
#define GL_FLOAT_MAT3x4 0x8B68
#define GL_FLOAT_MAT4x2 0x8B69
#define GL_FLOAT_MAT4x3 0x8B6A
#define GL_SRGB 0x8C40
#define GL_SRGB8 0x8C41
#define GL_SRGB8_ALPHA8 0x8C43
#define GL_COMPARE_REF_TO_TEXTURE 0x884E
#define GL_MAJOR_VERSION 0x821B
#define GL_MINOR_VERSION 0x821C
#define GL_NUM_EXTENSIONS 0x821D
#define GL_RGBA32F 0x8814
#define GL_RGB32F 0x8815
#define GL_RGBA16F 0x881A
#define GL_RGB16F 0x881B
#define GL_VERTEX_ATTRIB_ARRAY_INTEGER 0x88FD
#define GL_MAX_ARRAY_TEXTURE_LAYERS 0x88FF
#define GL_MIN_PROGRAM_TEXEL_OFFSET 0x8904
#define GL_MAX_PROGRAM_TEXEL_OFFSET 0x8905
#define GL_MAX_VARYING_COMPONENTS 0x8B4B
#define GL_TEXTURE_2D_ARRAY 0x8C1A
#define GL_TEXTURE_BINDING_2D_ARRAY 0x8C1D
#define GL_R11F_G11F_B10F 0x8C3A
#define GL_UNSIGNED_INT_10F_11F_11F_REV 0x8C3B
#define GL_RGB9_E5 0x8C3D
#define GL_UNSIGNED_INT_5_9_9_9_REV 0x8C3E
#define GL_TRANSFORM_FEEDBACK_VARYING_MAX_LENGTH 0x8C76
#define GL_TRANSFORM_FEEDBACK_BUFFER_MODE 0x8C7F
#define GL_MAX_TRANSFORM_FEEDBACK_SEPARATE_COMPONENTS 0x8C80
#define GL_TRANSFORM_FEEDBACK_VARYINGS 0x8C83
#define GL_TRANSFORM_FEEDBACK_BUFFER_START 0x8C84
#define GL_TRANSFORM_FEEDBACK_BUFFER_SIZE 0x8C85
#define GL_TRANSFORM_FEEDBACK_PRIMITIVES_WRITTEN 0x8C88
#define GL_RASTERIZER_DISCARD 0x8C89
#define GL_MAX_TRANSFORM_FEEDBACK_INTERLEAVED_COMPONENTS 0x8C8A
#define GL_MAX_TRANSFORM_FEEDBACK_SEPARATE_ATTRIBS 0x8C8B
#define GL_INTERLEAVED_ATTRIBS 0x8C8C
#define GL_SEPARATE_ATTRIBS 0x8C8D
#define GL_TRANSFORM_FEEDBACK_BUFFER 0x8C8E
#define GL_TRANSFORM_FEEDBACK_BUFFER_BINDING 0x8C8F
#define GL_RGBA32UI 0x8D70
#define GL_RGB32UI 0x8D71
#define GL_RGBA16UI 0x8D76
#define GL_RGB16UI 0x8D77
#define GL_RGBA8UI 0x8D7C
#define GL_RGB8UI 0x8D7D
#define GL_RGBA32I 0x8D82
#define GL_RGB32I 0x8D83
#define GL_RGBA16I 0x8D88
#define GL_RGB16I 0x8D89
#define GL_RGBA8I 0x8D8E
#define GL_RGB8I 0x8D8F
#define GL_RED_INTEGER 0x8D94
#define GL_RGB_INTEGER 0x8D98
#define GL_RGBA_INTEGER 0x8D99
#define GL_SAMPLER_2D_ARRAY 0x8DC1
#define GL_SAMPLER_2D_ARRAY_SHADOW 0x8DC4
#define GL_SAMPLER_CUBE_SHADOW 0x8DC5
#define GL_UNSIGNED_INT_VEC2 0x8DC6
#define GL_UNSIGNED_INT_VEC3 0x8DC7
#define GL_UNSIGNED_INT_VEC4 0x8DC8
#define GL_INT_SAMPLER_2D 0x8DCA
#define GL_INT_SAMPLER_3D 0x8DCB
#define GL_INT_SAMPLER_CUBE 0x8DCC
#define GL_INT_SAMPLER_2D_ARRAY 0x8DCF
#define GL_UNSIGNED_INT_SAMPLER_2D 0x8DD2
#define GL_UNSIGNED_INT_SAMPLER_3D 0x8DD3
#define GL_UNSIGNED_INT_SAMPLER_CUBE 0x8DD4
#define GL_UNSIGNED_INT_SAMPLER_2D_ARRAY 0x8DD7
#define GL_BUFFER_ACCESS_FLAGS 0x911F
#define GL_BUFFER_MAP_LENGTH 0x9120
#define GL_BUFFER_MAP_OFFSET 0x9121
#define GL_DEPTH_COMPONENT32F 0x8CAC
#define GL_DEPTH32F_STENCIL8 0x8CAD
#define GL_FLOAT_32_UNSIGNED_INT_24_8_REV 0x8DAD
#define GL_FRAMEBUFFER_ATTACHMENT_COLOR_ENCODING 0x8210
#define GL_FRAMEBUFFER_ATTACHMENT_COMPONENT_TYPE 0x8211
#define GL_FRAMEBUFFER_ATTACHMENT_RED_SIZE 0x8212
#define GL_FRAMEBUFFER_ATTACHMENT_GREEN_SIZE 0x8213
#define GL_FRAMEBUFFER_ATTACHMENT_BLUE_SIZE 0x8214
#define GL_FRAMEBUFFER_ATTACHMENT_ALPHA_SIZE 0x8215
#define GL_FRAMEBUFFER_ATTACHMENT_DEPTH_SIZE 0x8216
#define GL_FRAMEBUFFER_ATTACHMENT_STENCIL_SIZE 0x8217
#define GL_FRAMEBUFFER_DEFAULT 0x8218
#define GL_FRAMEBUFFER_UNDEFINED 0x8219
#define GL_DEPTH_STENCIL_ATTACHMENT 0x821A
#define GL_DEPTH_STENCIL 0x84F9
#define GL_UNSIGNED_INT_24_8 0x84FA
#define GL_DEPTH24_STENCIL8 0x88F0
#define GL_UNSIGNED_NORMALIZED 0x8C17
#define GL_DRAW_FRAMEBUFFER_BINDING 0x8CA6
#define GL_READ_FRAMEBUFFER 0x8CA8
#define GL_DRAW_FRAMEBUFFER 0x8CA9
#define GL_READ_FRAMEBUFFER_BINDING 0x8CAA
#define GL_RENDERBUFFER_SAMPLES 0x8CAB
#define GL_FRAMEBUFFER_ATTACHMENT_TEXTURE_LAYER 0x8CD4
#define GL_MAX_COLOR_ATTACHMENTS 0x8CDF
#define GL_COLOR_ATTACHMENT1 0x8CE1
#define GL_FRAMEBUFFER_INCOMPLETE_MULTISAMPLE 0x8D56
#define GL_MAX_SAMPLES 0x8D57
#define GL_HALF_FLOAT 0x140B
#define GL_MAP_READ_BIT 0x0001
#define GL_MAP_WRITE_BIT 0x0002
#define GL_MAP_INVALIDATE_RANGE_BIT 0x0004
#define GL_MAP_INVALIDATE_BUFFER_BIT 0x0008
#define GL_MAP_FLUSH_EXPLICIT_BIT 0x0010
#define GL_MAP_UNSYNCHRONIZED_BIT 0x0020
#define GL_RG 0x8227
#define GL_RG_INTEGER 0x8228
#define GL_R8 0x8229
#define GL_RG8 0x822B
#define GL_R16F 0x822D
#define GL_R32F 0x822E
#define GL_RG16F 0x822F
#define GL_RG32F 0x8230
#define GL_R8I 0x8231
#define GL_R8UI 0x8232
#define GL_R16I 0x8233
#define GL_R16UI 0x8234
#define GL_R32I 0x8235
#define GL_R32UI 0x8236
#define GL_RG8I 0x8237
#define GL_RG8UI 0x8238
#define GL_RG16I 0x8239
#define GL_RG16UI 0x823A
#define GL_RG32I 0x823B
#define GL_RG32UI 0x823C
#define GL_VERTEX_ARRAY_BINDING 0x85B5
#define GL_UNIFORM_BUFFER 0x8A11
#define GL_UNIFORM_BUFFER_BINDING 0x8A28
#define GL_SYNC_GPU_COMMANDS_COMPLETE 0x9117
#define GL_ALREADY_SIGNALED 0x911A
#define GL_TIMEOUT_EXPIRED 0x911B
#define GL_CONDITION_SATISFIED 0x911C
#define GL_WAIT_FAILED 0x911D
#define GL_SYNC_FLUSH_COMMANDS_BIT 0x00000001
#define GL_TIMEOUT_IGNORED 0xFFFFFFFFFFFFFFFFull
#define GL_VERTEX_ATTRIB_ARRAY_DIVISOR 0x88FE
#define GL_ANY_SAMPLES_PASSED 0x8C2F
#define GL_ANY_SAMPLES_PASSED_CONSERVATIVE 0x8D6A
#define GL_TRANSFORM_FEEDBACK 0x8E22
#define GL_PROGRAM_BINARY_RETRIEVABLE_HINT 0x8257
#define GL_PROGRAM_BINARY_LENGTH 0x8741
#define GL_NUM_PROGRAM_BINARY_FORMATS 0x87FE
#define GL_PROGRAM_BINARY_FORMATS 0x87FF
#define GL_TEXTURE_IMMUTABLE_FORMAT 0x912F

extern void glReadBuffer(GLenum src);
extern void glDrawRangeElements(GLenum mode, GLuint start, GLuint end, GLsizei count, GLenum type, const GLvoid *indices);
extern void glTexImage3D(GLenum target, GLint level, GLint internalformat, GLsizei width, GLsizei height, GLsizei depth, GLint border, GLenum format, GLenum type, const GLvoid *pixels);
extern void glTexSubImage3D(GLenum target, GLint level, GLint xoffset, GLint yoffset, GLint zoffset, GLsizei width, GLsizei height, GLsizei depth, GLenum format, GLenum type, const GLvoid *pixels);
extern void glCopyTexSubImage3D(GLenum target, GLint level, GLint xoffset, GLint yoffset, GLint zoffset, GLint x, GLint y, GLsizei width, GLsizei height);
extern void glCompressedTexImage3D(GLenum target, GLint level, GLint internalformat, GLsizei width, GLsizei height, GLsizei depth, GLint border, GLsizei imageSize, const GLvoid *data);
extern void glCompressedTexSubImage3D(GLenum target, GLint level, GLint xoffset, GLint yoffset, GLint zoffset, GLsizei width, GLsizei height, GLsizei depth, GLenum format, GLsizei imageSize, const GLvoid *data);
extern void glGenQueries(GLsizei n, GLuint *ids);
extern void glDeleteQueries(GLsizei n, const GLuint *ids);
extern GLboolean glIsQuery(GLuint id);
extern void glBeginQuery(GLenum target, GLuint id);
extern void glEndQuery(GLenum target);
extern void glGetQueryiv(GLenum target, GLenum pname, GLint *params);
extern void glGetQueryObjectuiv(GLuint id, GLenum pname, GLuint *params);
extern GLboolean glUnmapBuffer(GLenum target);
extern void glGetBufferPointerv(GLenum target, GLenum pname, GLvoid **params);
extern void glDrawBuffers(GLsizei n, const GLenum *bufs);
extern void glUniformMatrix2x3fv(GLint location, GLsizei count, GLboolean transpose, const GLfloat *value);
extern void glUniformMatrix3x2fv(GLint location, GLsizei count, GLboolean transpose, const GLfloat *value);
extern void glUniformMatrix2x4fv(GLint location, GLsizei count, GLboolean transpose, const GLfloat *value);
extern void glUniformMatrix4x2fv(GLint location, GLsizei count, GLboolean transpose, const GLfloat *value);
extern void glUniformMatrix3x4fv(GLint location, GLsizei count, GLboolean transpose, const GLfloat *value);
extern void glUniformMatrix4x3fv(GLint location, GLsizei count, GLboolean transpose, const GLfloat *value);
extern void glBlitFramebuffer(GLint srcX0, GLint srcY0, GLint srcX1, GLint srcY1, GLint dstX0, GLint dstY0, GLint dstX1, GLint dstY1, GLbitfield mask, GLenum filter);
extern void glRenderbufferStorageMultisample(GLenum target, GLsizei samples, GLenum internalformat, GLsizei width, GLsizei height);
extern void glFramebufferTextureLayer(GLenum target, GLenum attachment, GLuint texture, GLint level, GLint layer);
extern GLvoid *glMapBufferRange(GLenum target, GLintptr offset, GLsizeiptr length, GLbitfield access);
extern void glFlushMappedBufferRange(GLenum target, GLintptr offset, GLsizeiptr length);
extern void glBindVertexArray(GLuint array);
extern void glDeleteVertexArrays(GLsizei n, const GLuint *arrays);
extern void glGenVertexArrays(GLsizei n, GLuint *arrays);
extern GLboolean glIsVertexArray(GLuint array);
extern void glGetIntegeri_v(GLenum target, GLuint index, GLint *data);
extern void glBeginTransformFeedback(GLenum primitiveMode);
extern void glEndTransformFeedback(void);
extern void glBindBufferRange(GLenum target, GLuint index, GLuint buffer, GLintptr offset, GLsizeiptr size);
extern void glBindBufferBase(GLenum target, GLuint index, GLuint buffer);
extern void glTransformFeedbackVaryings(GLuint program, GLsizei count, const GLchar *const *varyings, GLenum bufferMode);
extern void glGetTransformFeedbackVarying(GLuint program, GLuint index, GLsizei bufSize, GLsizei *length, GLsizei *size, GLenum *type, GLchar *name);
extern void glVertexAttribIPointer(GLuint index, GLint size, GLenum type, GLsizei stride, const GLvoid *pointer);
extern void glGetVertexAttribIiv(GLuint index, GLenum pname, GLint *params);
extern void glGetVertexAttribIuiv(GLuint index, GLenum pname, GLuint *params);
extern void glVertexAttribI4i(GLuint index, GLint x, GLint y, GLint z, GLint w);
extern void glVertexAttribI4ui(GLuint index, GLuint x, GLuint y, GLuint z, GLuint w);
extern void glVertexAttribI4iv(GLuint index, const GLint *v);
extern void glVertexAttribI4uiv(GLuint index, const GLuint *v);
extern void glGetUniformuiv(GLuint program, GLint location, GLuint *params);
extern GLint glGetFragDataLocation(GLuint program, const GLchar *name);
extern void glUniform1ui(GLint location, GLuint v0);
extern void glUniform2ui(GLint location, GLuint v0, GLuint v1);
extern void glUniform3ui(GLint location, GLuint v0, GLuint v1, GLuint v2);
extern void glUniform4ui(GLint location, GLuint v0, GLuint v1, GLuint v2, GLuint v3);
extern void glUniform1uiv(GLint location, GLsizei count, const GLuint *value);
extern void glUniform2uiv(GLint location, GLsizei count, const GLuint *value);
extern void glUniform3uiv(GLint location, GLsizei count, const GLuint *value);
extern void glUniform4uiv(GLint location, GLsizei count, const GLuint *value);
extern void glClearBufferiv(GLenum buffer, GLint drawbuffer, const GLint *value);
extern void glClearBufferuiv(GLenum buffer, GLint drawbuffer, const GLuint *value);
extern void glClearBufferfv(GLenum buffer, GLint drawbuffer, const GLfloat *value);
extern void glClearBufferfi(GLenum buffer, GLint drawbuffer, GLfloat depth, GLint stencil);
extern const GLubyte *glGetStringi(GLenum name, GLuint index);
extern void glCopyBufferSubData(GLenum readTarget, GLenum writeTarget, GLintptr readOffset, GLintptr writeOffset, GLsizeiptr size);
extern void glGetUniformIndices(GLuint program, GLsizei uniformCount, const GLchar *const *uniformNames, GLuint *uniformIndices);
extern void glGetActiveUniformsiv(GLuint program, GLsizei uniformCount, const GLuint *uniformIndices, GLenum pname, GLint *params);
extern GLuint glGetUniformBlockIndex(GLuint program, const GLchar *uniformBlockName);
extern void glGetActiveUniformBlockiv(GLuint program, GLuint uniformBlockIndex, GLenum pname, GLint *params);
extern void glGetActiveUniformBlockName(GLuint program, GLuint uniformBlockIndex, GLsizei bufSize, GLsizei *length, GLchar *uniformBlockName);
extern void glUniformBlockBinding(GLuint program, GLuint uniformBlockIndex, GLuint uniformBlockBinding);
extern void glDrawArraysInstanced(GLenum mode, GLint first, GLsizei count, GLsizei instancecount);
extern void glDrawElementsInstanced(GLenum mode, GLsizei count, GLenum type, const GLvoid *indices, GLsizei instancecount);
extern GLsync glFenceSync(GLenum condition, GLbitfield flags);
extern GLboolean glIsSync(GLsync sync);
extern void glDeleteSync(GLsync sync);
extern GLenum glClientWaitSync(GLsync sync, GLbitfield flags, GLuint64 timeout);
extern void glWaitSync(GLsync sync, GLbitfield flags, GLuint64 timeout);
extern void glGetInteger64v(GLenum pname, GLint64 *data);
extern void glGetSynciv(GLsync sync, GLenum pname, GLsizei bufSize, GLsizei *length, GLint *values);
extern void glGetInteger64i_v(GLenum target, GLuint index, GLint64 *data);
extern void glGetBufferParameteri64v(GLenum target, GLenum pname, GLint64 *params);
extern void glGenSamplers(GLsizei count, GLuint *samplers);
extern void glDeleteSamplers(GLsizei count, const GLuint *samplers);
extern GLboolean glIsSampler(GLuint sampler);
extern void glBindSampler(GLuint unit, GLuint sampler);
extern void glSamplerParameteri(GLuint sampler, GLenum pname, GLint param);
extern void glSamplerParameteriv(GLuint sampler, GLenum pname, const GLint *param);
extern void glSamplerParameterf(GLuint sampler, GLenum pname, GLfloat param);
extern void glSamplerParameterfv(GLuint sampler, GLenum pname, const GLfloat *param);
extern void glGetSamplerParameteriv(GLuint sampler, GLenum pname, GLint *params);
extern void glGetSamplerParameterfv(GLuint sampler, GLenum pname, GLfloat *params);
extern void glVertexAttribDivisor(GLuint index, GLuint divisor);
extern void glBindTransformFeedback(GLenum target, GLuint id);
extern void glDeleteTransformFeedbacks(GLsizei n, const GLuint *ids);
extern void glGenTransformFeedbacks(GLsizei n, GLuint *ids);
extern GLboolean glIsTransformFeedback(GLuint id);
extern void glPauseTransformFeedback(void);
extern void glResumeTransformFeedback(void);
extern void glGetProgramBinary(GLuint program, GLsizei bufSize, GLsizei *length, GLenum *binaryFormat, GLvoid *binary);
extern void glProgramBinary(GLuint program, GLenum binaryFormat, const GLvoid *binary, GLsizei length);
extern void glProgramParameteri(GLuint program, GLenum pname, GLint value);
extern void glInvalidateFramebuffer(GLenum target, GLsizei numAttachments, const GLenum *attachments);
extern void glInvalidateSubFramebuffer(GLenum target, GLsizei numAttachments, const GLenum *attachments, GLint x, GLint y, GLsizei width, GLsizei height);
extern void glTexStorage2D(GLenum target, GLsizei levels, GLenum internalformat, GLsizei width, GLsizei height);
extern void glTexStorage3D(GLenum target, GLsizei levels, GLenum internalformat, GLsizei width, GLsizei height, GLsizei depth);
extern void glGetInternalformativ(GLenum target, GLenum internalformat, GLenum pname, GLsizei bufSize, GLint *params);
#ifdef __cplusplus
}
#endif
#endif
";

pub const CLEAN_OPENGLES_ES3_GLEXT_H: &str = "\
#ifndef _APPLE_CROSS_OPENGLES_ES3_GLEXT_H_
#define _APPLE_CROSS_OPENGLES_ES3_GLEXT_H_
#include <OpenGLES/ES3/gl.h>
#include <OpenGLES/ES2/glext.h>
#endif
";

pub const CLEAN_GLKVIEW_H: &str = "\
#ifndef _APPLE_CROSS_GLKVIEW_H_
#define _APPLE_CROSS_GLKVIEW_H_
#import <Foundation/Foundation.h>
#import <UIKit/UIKit.h>
#import <OpenGLES/EAGL.h>

NS_ASSUME_NONNULL_BEGIN

typedef NS_ENUM(NSInteger, GLKViewDrawableColorFormat) {
    GLKViewDrawableColorFormatRGBA8888 = 0,
    GLKViewDrawableColorFormatRGB565 = 1,
    GLKViewDrawableColorFormatSRGBA8888 = 2,
};

typedef NS_ENUM(NSInteger, GLKViewDrawableDepthFormat) {
    GLKViewDrawableDepthFormatNone = 0,
    GLKViewDrawableDepthFormat16 = 1,
    GLKViewDrawableDepthFormat24 = 2,
};

typedef NS_ENUM(NSInteger, GLKViewDrawableStencilFormat) {
    GLKViewDrawableStencilFormatNone = 0,
    GLKViewDrawableStencilFormat8 = 1,
};

typedef NS_ENUM(NSInteger, GLKViewDrawableMultisample) {
    GLKViewDrawableMultisampleNone = 0,
    GLKViewDrawableMultisample4X = 1,
};

@class GLKView;

@protocol GLKViewDelegate <NSObject>
@required
- (void)glkView:(GLKView *)view drawInRect:(CGRect)rect;
@end

@interface GLKView : UIView <NSCoding>
- (instancetype)initWithFrame:(CGRect)frame context:(EAGLContext *)context;
@property (nullable, nonatomic, assign) IBOutlet id<GLKViewDelegate> delegate;
@property (nonatomic, retain) EAGLContext *context;
@property (nonatomic, readonly) NSInteger drawableWidth;
@property (nonatomic, readonly) NSInteger drawableHeight;
@property (nonatomic) GLKViewDrawableColorFormat drawableColorFormat;
@property (nonatomic) GLKViewDrawableDepthFormat drawableDepthFormat;
@property (nonatomic) GLKViewDrawableStencilFormat drawableStencilFormat;
@property (nonatomic) GLKViewDrawableMultisample drawableMultisample;
- (void)bindDrawable;
- (void)deleteDrawable;
@property (readonly, strong) UIImage *snapshot;
@property (nonatomic) BOOL enableSetNeedsDisplay;
- (void)display;
@end

NS_ASSUME_NONNULL_END
#endif
";

pub const CLEAN_GLKVIEWCONTROLLER_H: &str = "\
#ifndef _APPLE_CROSS_GLKVIEWCONTROLLER_H_
#define _APPLE_CROSS_GLKVIEWCONTROLLER_H_
#import <Foundation/Foundation.h>
#import <UIKit/UIKit.h>
#import <GLKit/GLKView.h>

NS_ASSUME_NONNULL_BEGIN

@class GLKViewController;

@protocol GLKViewControllerDelegate <NSObject>
@required
- (void)glkViewControllerUpdate:(GLKViewController *)controller;
@optional
- (void)glkViewController:(GLKViewController *)controller willPause:(BOOL)pause;
@end

@interface GLKViewController : UIViewController <NSCoding, GLKViewDelegate>
@property (nullable, nonatomic, assign) IBOutlet id<GLKViewControllerDelegate> delegate;
@property (nonatomic) NSInteger preferredFramesPerSecond;
@property (nonatomic, readonly) NSInteger framesPerSecond;
@property (nonatomic, getter=isPaused) BOOL paused;
@property (nonatomic) BOOL pauseOnWillResignActive;
@property (nonatomic) BOOL resumeOnDidBecomeActive;
@property (nonatomic, readonly) NSInteger framesDisplayed;
@property (nonatomic, readonly) NSTimeInterval timeSinceFirstResume;
@property (nonatomic, readonly) NSTimeInterval timeSinceLastResume;
@property (nonatomic, readonly) NSTimeInterval timeSinceLastUpdate;
@property (nonatomic, readonly) NSTimeInterval timeSinceLastDraw;
@end

NS_ASSUME_NONNULL_END
#endif
";

pub const CLEAN_DDUI_TBD: &str = "\
--- !tapi-tbd
tbd-version:     4
targets:         [ arm64-ios, arm64e-ios, arm64-ios-simulator, x86_64-ios-simulator, arm64-tvos, arm64-tvos-simulator, x86_64-tvos-simulator ]
install-name:    '/System/Library/Frameworks/DeviceDiscoveryUI.framework/DeviceDiscoveryUI'
swift-abi-version: 7
exports:
  - targets:     [ arm64-ios, arm64e-ios, arm64-ios-simulator, x86_64-ios-simulator, arm64-tvos, arm64-tvos-simulator, x86_64-tvos-simulator ]
    objc-classes: [ DDDevicePickerViewController ]
...
";

pub fn build_clean_ddui_swiftinterface(target_triple: &str) -> String {
    format!(
        "// swift-interface-format-version: 1.0\n\
         // swift-compiler-version: Swift version 6.4.4 (swift-6.4.4-RELEASE)\n\
         // swift-module-flags: -target {target_triple} -enable-objc-interop -enable-library-evolution -swift-version 5 -O -module-name DeviceDiscoveryUI\n\
         import Foundation\n\
         import Network\n\
         import Swift\n\
         import SwiftUI\n\
         import _Concurrency\n\
         @available(iOS 16.0, tvOS 16.0, *)\n\
         @available(macOS, unavailable)\n\
         @available(watchOS, unavailable)\n\
         @frozen @_Concurrency.MainActor @preconcurrency public struct DevicePicker<Label, Fallback> : SwiftUI.View where Label : SwiftUI.View, Fallback : SwiftUI.View {{\n\
           @usableFromInline internal let _fallback: Fallback\n\
           @_alwaysEmitIntoClient @_Concurrency.MainActor @preconcurrency public init<Provider>(_ browserProvider: Provider, onSelect: @escaping (Provider.Endpoint) -> Swift.Void, @SwiftUI.ViewBuilder label: () -> Label, @SwiftUI.ViewBuilder fallback: () -> Fallback, parameters: (() -> Network.NWParameters)? = nil) where Provider : Network.BrowserProvider {{\n\
             _ = browserProvider\n\
             _ = onSelect\n\
             _ = label()\n\
             _ = parameters\n\
             self._fallback = fallback()\n\
           }}\n\
           @_alwaysEmitIntoClient @_Concurrency.MainActor @preconcurrency public init(_ browseDescriptor: Network.NWBrowser.Descriptor, onSelect: @escaping (Network.NWEndpoint) -> Swift.Void, @SwiftUI.ViewBuilder label: () -> Label, @SwiftUI.ViewBuilder fallback: () -> Fallback, parameters: (() -> Network.NWParameters)? = nil) {{\n\
             _ = browseDescriptor\n\
             _ = onSelect\n\
             _ = label()\n\
             _ = parameters\n\
             self._fallback = fallback()\n\
           }}\n\
           @_alwaysEmitIntoClient @_Concurrency.MainActor @preconcurrency public var body: some SwiftUI.View {{\n\
             get {{ return self._fallback }}\n\
           }}\n\
         }}\n\
         @available(iOS 26.0, tvOS 26.0, *)\n\
         @available(macOS, unavailable)\n\
         @available(watchOS, unavailable)\n\
         @frozen @_Concurrency.MainActor @preconcurrency public struct DevicePairingView<Label, Fallback> : SwiftUI.View where Label : SwiftUI.View, Fallback : SwiftUI.View {{\n\
           @usableFromInline internal let _fallback: Fallback\n\
           @_alwaysEmitIntoClient @_Concurrency.MainActor @preconcurrency public init<Provider>(_ listenerProvider: Provider, @SwiftUI.ViewBuilder label: () -> Label, @SwiftUI.ViewBuilder fallback: () -> Fallback) where Provider : Network.ListenerProvider {{\n\
             _ = listenerProvider\n\
             _ = label()\n\
             self._fallback = fallback()\n\
           }}\n\
           @_alwaysEmitIntoClient @_Concurrency.MainActor @preconcurrency public var body: some SwiftUI.View {{\n\
             get {{ return self._fallback }}\n\
           }}\n\
         }}\n"
    )
}

pub const CLEAN_WATCHKIT_TBD: &str = "\
--- !tapi-tbd
tbd-version:     4
targets:         [ arm64-watchos, arm64e-watchos, arm64-watchos-simulator, x86_64-watchos-simulator ]
install-name:    '/System/Library/Frameworks/WatchKit.framework/WatchKit'
exports:
  - targets:     [ arm64-watchos, arm64e-watchos, arm64-watchos-simulator, x86_64-watchos-simulator ]
    objc-classes: [ WKApplication, WKExtendedRuntimeSession, WKExtension, WKInterfaceDevice ]
...
";

pub const CLEAN_WATCHKIT_MODULEMAP: &str = "\
framework module WatchKit [system] {
  umbrella header \"WatchKit.h\"
  link framework \"WatchKit\"
  export *
  module * { export * }
}
";

pub const CLEAN_WATCHKIT_H: &str = "\
#ifndef _APPLE_CROSS_WATCHKIT_H_
#define _APPLE_CROSS_WATCHKIT_H_
#import <Foundation/Foundation.h>
#import <CoreGraphics/CoreGraphics.h>

NS_ASSUME_NONNULL_BEGIN

typedef NS_ENUM(NSInteger, WKHapticType) {
    WKHapticTypeNotification = 0,
    WKHapticTypeDirectionUp = 1,
    WKHapticTypeDirectionDown = 2,
    WKHapticTypeSuccess = 3,
    WKHapticTypeFailure = 4,
    WKHapticTypeRetry = 5,
    WKHapticTypeStart = 6,
    WKHapticTypeStop = 7,
    WKHapticTypeClick = 8,
    WKHapticTypeNavigationLeftTurn = 9,
    WKHapticTypeNavigationRightTurn = 10,
    WKHapticTypeNavigationGenericManeuver = 11,
    WKHapticTypeUnderwaterDepthPrompt = 12,
    WKHapticTypeUnderwaterDepthCriticalPrompt = 13,
};

typedef NS_ENUM(NSInteger, WKWristLocation) {
    WKWristLocationLeft = 0,
    WKWristLocationRight = 1,
};

typedef NS_ENUM(NSInteger, WKCrownOrientation) {
    WKCrownOrientationLeft = 0,
    WKCrownOrientationRight = 1,
};

@interface WKInterfaceDevice : NSObject
+ (WKInterfaceDevice *)currentDevice NS_SWIFT_NAME(current());
- (void)playHaptic:(WKHapticType)type NS_SWIFT_NAME(play(_:));
@property (nonatomic, readonly) CGRect screenBounds;
@property (nonatomic, readonly) CGFloat screenScale;
@property (nonatomic, readonly, copy) NSString *systemVersion;
@property (nonatomic, readonly, copy) NSString *name;
@property (nonatomic, readonly, copy) NSString *model;
@property (nonatomic, readonly, copy) NSString *localizedModel;
@property (nonatomic, readonly, copy) NSString *systemName;
@property (nonatomic, readonly) WKWristLocation wristLocation;
@property (nonatomic, readonly) WKCrownOrientation crownOrientation;
@property (nonatomic, getter=isBatteryMonitoringEnabled) BOOL batteryMonitoringEnabled;
@property (nonatomic, readonly) float batteryLevel;
@property (nonatomic, readonly) BOOL isWaterLockEnabled;
- (void)enableWaterLock;
@end

@protocol WKApplicationDelegate <NSObject>
@optional
- (void)applicationDidFinishLaunching;
- (void)applicationDidBecomeActive;
- (void)applicationWillResignActive;
- (void)applicationWillEnterForeground;
- (void)applicationDidEnterBackground;
@end

@interface WKApplication : NSObject
+ (WKApplication *)sharedApplication NS_SWIFT_NAME(shared());
@property (nonatomic, weak, nullable) id<WKApplicationDelegate> delegate;
@end

@protocol WKExtensionDelegate <NSObject>
@optional
- (void)applicationDidFinishLaunching;
- (void)applicationDidBecomeActive;
- (void)applicationWillResignActive;
@end

@interface WKExtension : NSObject
+ (WKExtension *)sharedExtension NS_SWIFT_NAME(shared());
@property (nonatomic, weak, nullable) id<WKExtensionDelegate> delegate;
@end

@class WKExtendedRuntimeSession;
@protocol WKExtendedRuntimeSessionDelegate <NSObject>
@optional
- (void)extendedRuntimeSessionDidStart:(WKExtendedRuntimeSession *)extendedRuntimeSession;
- (void)extendedRuntimeSessionWillExpire:(WKExtendedRuntimeSession *)extendedRuntimeSession;
@end

@interface WKExtendedRuntimeSession : NSObject
+ (instancetype)session;
@property (nonatomic, weak, nullable) id<WKExtendedRuntimeSessionDelegate> delegate;
- (void)start;
- (void)invalidate;
@end

NS_ASSUME_NONNULL_END
#endif
";

pub const VISIONOS_REALITYKIT_SWIFTUI_OVERLAY: &str = "\
@available(visionOS 1.0, *)
public struct RealityViewContent : _RealityKit_SwiftUI.RealityViewContentProtocol, Swift.Sendable {
  public typealias Entities = _RealityKit_SwiftUI.RealityViewEntityCollection
  public var entities: _RealityKit_SwiftUI.RealityViewEntityCollection {
    get
    nonmutating set
  }
  public func subscribe<E>(to event: E.Type, on sourceObject: (any RealityFoundation.EventSource)?, componentType: (any RealityFoundation.Component.Type)?, _ handler: @escaping (E) -> Swift.Void) -> RealityFoundation.EventSubscription where E : RealityFoundation.Event
  @_Concurrency.MainActor @preconcurrency public struct Body<Placeholder> : SwiftUICore.View, Swift.Sendable where Placeholder : SwiftUICore.View {
    @_Concurrency.MainActor @preconcurrency public var body: some SwiftUICore.View {
      get
    }
    public typealias Body = SwiftUICore.EmptyView
  }
}

@available(visionOS 1.0, *)
extension _RealityKit_SwiftUI.RealityView {
  nonisolated public init<P>(make: @escaping @_Concurrency.MainActor @Sendable (inout _RealityKit_SwiftUI.RealityViewContent) async -> Swift.Void, update: (@_Concurrency.MainActor (inout _RealityKit_SwiftUI.RealityViewContent) -> Swift.Void)? = nil, @SwiftUICore.ViewBuilder placeholder: () -> P) where Content == _RealityKit_SwiftUI.RealityViewContent.Body<P>, P : SwiftUICore.View
  nonisolated public init(make: @escaping @_Concurrency.MainActor @Sendable (inout _RealityKit_SwiftUI.RealityViewContent) async -> Swift.Void, update: (@_Concurrency.MainActor (inout _RealityKit_SwiftUI.RealityViewContent) -> Swift.Void)? = nil) where Content == _RealityKit_SwiftUI.RealityViewContent.Body<_RealityKit_SwiftUI.RealityViewDefaultPlaceholder>
}
";

pub const VISIONOS_SWIFTUI_SPATIAL_OVERLAY: &str = "\
@available(visionOS 1.0, *)
@frozen public struct UnitPoint3D : Swift.Hashable, Swift.Sendable {
  public var x: CoreFoundation.CGFloat
  public var y: CoreFoundation.CGFloat
  public var z: CoreFoundation.CGFloat
  @_alwaysEmitIntoClient public init(x: CoreFoundation.CGFloat = 0, y: CoreFoundation.CGFloat = 0, z: CoreFoundation.CGFloat = 0) {
    self.x = x
    self.y = y
    self.z = z
  }
  @_alwaysEmitIntoClient public static var zero: SwiftUI.UnitPoint3D { .init(x: 0, y: 0, z: 0) }
  @_alwaysEmitIntoClient public static var center: SwiftUI.UnitPoint3D { .init(x: 0.5, y: 0.5, z: 0.5) }
  @_alwaysEmitIntoClient public static var leading: SwiftUI.UnitPoint3D { .init(x: 0, y: 0.5, z: 0.5) }
  @_alwaysEmitIntoClient public static var trailing: SwiftUI.UnitPoint3D { .init(x: 1, y: 0.5, z: 0.5) }
  @_alwaysEmitIntoClient public static var top: SwiftUI.UnitPoint3D { .init(x: 0.5, y: 0, z: 0.5) }
  @_alwaysEmitIntoClient public static var bottom: SwiftUI.UnitPoint3D { .init(x: 0.5, y: 1, z: 0.5) }
  @_alwaysEmitIntoClient public static var front: SwiftUI.UnitPoint3D { .init(x: 0.5, y: 0.5, z: 0) }
  @_alwaysEmitIntoClient public static var back: SwiftUI.UnitPoint3D { .init(x: 0.5, y: 0.5, z: 1) }
}

@available(visionOS 1.0, *)
@frozen public struct PreviewWindowStyle : Swift.Sendable, Swift.Equatable {
  public let rawValue: Swift.Int
  @_alwaysEmitIntoClient public init(rawValue: Swift.Int = 0) { self.rawValue = rawValue }
  @_alwaysEmitIntoClient public static var automatic: SwiftUI.PreviewWindowStyle { .init(rawValue: 0) }
  @_alwaysEmitIntoClient public static var volumetric: SwiftUI.PreviewWindowStyle { .init(rawValue: 1) }
  @_alwaysEmitIntoClient public static var plain: SwiftUI.PreviewWindowStyle { .init(rawValue: 2) }
}

@available(visionOS 1.0, *)
@freestanding(declaration) public macro Preview(_ name: Swift.String? = nil, windowStyle: SwiftUI.PreviewWindowStyle, traits: DeveloperToolsSupport.PreviewTrait<DeveloperToolsSupport.Preview.ViewTraits>..., @SwiftUICore.ContentBuilder body: @escaping @_Concurrency.MainActor () -> any SwiftUICore.View) = #externalMacro(module: \"PreviewsMacros\", type: \"SwiftUIView\")

@available(visionOS 1.0, *)
@frozen public struct VolumetricWindowStyle : SwiftUI.WindowStyle, Swift.Sendable {
  public typealias _Body = Swift.Never
  @_alwaysEmitIntoClient public init() {}
}

@available(visionOS 1.0, *)
extension SwiftUI.WindowStyle where Self == SwiftUI.VolumetricWindowStyle {
  @_alwaysEmitIntoClient public static var volumetric: SwiftUI.VolumetricWindowStyle { .init() }
}

@available(visionOS 1.0, *)
extension SwiftUI.Scene {
  @_alwaysEmitIntoClient nonisolated public func defaultSize(width: CoreFoundation.CGFloat, height: CoreFoundation.CGFloat, depth: CoreFoundation.CGFloat, in unit: Foundation.UnitLength = .meters) -> some SwiftUI.Scene {
    self.defaultSize(width: width, height: height)
  }
  @_alwaysEmitIntoClient nonisolated public func defaultSize(_ size: Spatial.Size3D, in unit: Foundation.UnitLength = .meters) -> some SwiftUI.Scene {
    self.defaultSize(width: CoreFoundation.CGFloat(size.width), height: CoreFoundation.CGFloat(size.height))
  }
}

@available(visionOS 1.0, *)
@frozen public struct GlassBackgroundDisplayMode : Swift.Sendable, Swift.Equatable {
  public let rawValue: Swift.Int
  @_alwaysEmitIntoClient public init(rawValue: Swift.Int = 0) { self.rawValue = rawValue }
  @_alwaysEmitIntoClient public static var always: SwiftUI.GlassBackgroundDisplayMode { .init(rawValue: 0) }
  @_alwaysEmitIntoClient public static var never: SwiftUI.GlassBackgroundDisplayMode { .init(rawValue: 1) }
  @_alwaysEmitIntoClient public static var implicit: SwiftUI.GlassBackgroundDisplayMode { .init(rawValue: 2) }
}

@available(visionOS 1.0, *)
extension SwiftUICore.View {
  @_alwaysEmitIntoClient nonisolated public func glassBackgroundEffect<S>(in shape: S, displayMode: SwiftUI.GlassBackgroundDisplayMode = .always) -> Self where S : SwiftUICore.Shape {
    self
  }
  @_alwaysEmitIntoClient nonisolated public func glassBackgroundEffect(displayMode: SwiftUI.GlassBackgroundDisplayMode = .always) -> Self {
    self
  }
  @_alwaysEmitIntoClient nonisolated public func offset(z: CoreFoundation.CGFloat) -> Self {
    self
  }
  @_alwaysEmitIntoClient nonisolated public func scaleEffect(x: CoreFoundation.CGFloat = 1.0, y: CoreFoundation.CGFloat = 1.0, z: CoreFoundation.CGFloat = 1.0, anchor: SwiftUI.UnitPoint3D = .center) -> some SwiftUICore.View {
    self.scaleEffect(x: x, y: y)
  }
  @_alwaysEmitIntoClient nonisolated public func scaleEffect(_ s: CoreFoundation.CGFloat, anchor: SwiftUI.UnitPoint3D) -> some SwiftUICore.View {
    self.scaleEffect(s)
  }
  @_alwaysEmitIntoClient nonisolated public func rotation3DEffect(_ rotation: Spatial.Rotation3D, anchor: SwiftUI.UnitPoint3D = .center) -> Self {
    self
  }
}

@available(visionOS 1.0, *)
@frozen public struct PhysicalMetricsConverter : Swift.Sendable {
  @_alwaysEmitIntoClient public init() {}
  @_alwaysEmitIntoClient public func convert(_ value: CoreFoundation.CGFloat, from unit: Foundation.UnitLength) -> CoreFoundation.CGFloat {
    let meters = Foundation.Measurement(value: Swift.Double(value), unit: unit).converted(to: .meters).value
    return CoreFoundation.CGFloat(meters * 1360.0)
  }
  @_alwaysEmitIntoClient public func convert(_ value: CoreFoundation.CGFloat, to unit: Foundation.UnitLength) -> CoreFoundation.CGFloat {
    let converted = Foundation.Measurement(value: Swift.Double(value) / 1360.0, unit: Foundation.UnitLength.meters).converted(to: unit).value
    return CoreFoundation.CGFloat(converted)
  }
}

@available(visionOS 1.0, *)
extension SwiftUICore.EnvironmentValues {
  @_alwaysEmitIntoClient public var physicalMetrics: SwiftUI.PhysicalMetricsConverter {
    get { .init() }
  }
}

@available(visionOS 1.0, *)
extension SwiftUI.DragGesture.Value {
  @_alwaysEmitIntoClient public var translation3D: Spatial.Vector3D {
    Spatial.Vector3D(x: Swift.Double(self.translation.width), y: Swift.Double(self.translation.height), z: 0.0)
  }
  @_alwaysEmitIntoClient public var location3D: Spatial.Point3D {
    Spatial.Point3D(x: Swift.Double(self.location.x), y: Swift.Double(self.location.y), z: 0.0)
  }
  @_alwaysEmitIntoClient public var startLocation3D: Spatial.Point3D {
    Spatial.Point3D(x: Swift.Double(self.startLocation.x), y: Swift.Double(self.startLocation.y), z: 0.0)
  }
}

@available(visionOS 1.0, *)
@frozen public struct RotateGesture3D : SwiftUICore.Gesture, Swift.Sendable {
  @frozen public struct Value : Swift.Equatable, Swift.Sendable {
    public var rotation: Spatial.Rotation3D
    public var startAnchor3D: SwiftUI.UnitPoint3D
    @_alwaysEmitIntoClient public init(rotation: Spatial.Rotation3D = .identity, startAnchor3D: SwiftUI.UnitPoint3D = .center) {
      self.rotation = rotation
      self.startAnchor3D = startAnchor3D
    }
  }
  public var constrainedToAxis: Spatial.RotationAxis3D?
  public var minimumAngleDelta: SwiftUICore.Angle
  @_alwaysEmitIntoClient public init(constrainedToAxis: Spatial.RotationAxis3D? = nil, minimumAngleDelta: SwiftUICore.Angle = .degrees(1)) {
    self.constrainedToAxis = constrainedToAxis
    self.minimumAngleDelta = minimumAngleDelta
  }
  public typealias Body = SwiftUICore._MapGesture<SwiftUI.RotateGesture, SwiftUI.RotateGesture3D.Value>
  @_alwaysEmitIntoClient @_Concurrency.MainActor @preconcurrency public var body: Self.Body {
    let axis = self.constrainedToAxis ?? Spatial.RotationAxis3D.z
    return SwiftUI.RotateGesture(minimumAngleDelta: self.minimumAngleDelta).map { val in
      Value(rotation: Spatial.Rotation3D(angle: Spatial.Angle2D(radians: val.rotation.radians), axis: axis))
    }
  }
}

@available(visionOS 1.0, *)
@frozen public struct MagnifyGesture3D : SwiftUICore.Gesture, Swift.Sendable {
  @frozen public struct Value : Swift.Equatable, Swift.Sendable {
    public var magnification: CoreFoundation.CGFloat
    @_alwaysEmitIntoClient public init(magnification: CoreFoundation.CGFloat = 1.0) {
      self.magnification = magnification
    }
  }
  public var minimumScaleDelta: CoreFoundation.CGFloat
  @_alwaysEmitIntoClient public init(minimumScaleDelta: CoreFoundation.CGFloat = 0.01) {
    self.minimumScaleDelta = minimumScaleDelta
  }
  public typealias Body = SwiftUICore._MapGesture<SwiftUI.MagnifyGesture, SwiftUI.MagnifyGesture3D.Value>
  @_alwaysEmitIntoClient @_Concurrency.MainActor @preconcurrency public var body: Self.Body {
    SwiftUI.MagnifyGesture(minimumScaleDelta: self.minimumScaleDelta).map { val in
      Value(magnification: val.magnification)
    }
  }
}
";

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn f32_strip_verbatim_prefix_handles_drive_unc_and_volume_paths() {
        assert_eq!(
            strip_verbatim_prefix(PathBuf::from(r"\\?\A:\sdk")),
            PathBuf::from(r"A:\sdk")
        );
        assert_eq!(
            strip_verbatim_prefix(PathBuf::from(r"\\?\A:\sdk\iPhoneOS.sdk")),
            PathBuf::from(r"A:\sdk\iPhoneOS.sdk")
        );
        assert_eq!(
            strip_verbatim_prefix(PathBuf::from(r"\\?\UNC\server\share")),
            PathBuf::from(r"\\server\share")
        );
        assert_eq!(
            strip_verbatim_prefix(PathBuf::from(r"\\?\unc\server\share\sdks\iPhoneOS.sdk")),
            PathBuf::from(r"\\server\share\sdks\iPhoneOS.sdk")
        );
        // Volume GUID device paths must remain intact
        let vol = r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}\sdk";
        assert_eq!(strip_verbatim_prefix_str(vol), vol);
        assert_eq!(strip_verbatim_prefix(PathBuf::from(vol)), PathBuf::from(vol));
        // Plain Win32 and POSIX paths remain unchanged
        assert_eq!(
            strip_verbatim_prefix(PathBuf::from(r"A:\sdk\iPhoneOS.sdk")),
            PathBuf::from(r"A:\sdk\iPhoneOS.sdk")
        );
        assert_eq!(
            strip_verbatim_prefix(PathBuf::from("/opt/sdks/iPhoneOS.sdk")),
            PathBuf::from("/opt/sdks/iPhoneOS.sdk")
        );

        // canonicalize_clean on a real directory must never emit a \\?\ prefix
        let tmp = std::env::temp_dir();
        let cleaned = canonicalize_clean(&tmp);
        assert!(
            !cleaned.to_string_lossy().starts_with(r"\\?\"),
            "canonicalize_clean leaked verbatim prefix: {}",
            cleaned.display()
        );
    }

    #[test]
    fn harmonyos_detection_split_harmonybrew_discovery_and_rayon_8mib_pool() {
        use std::collections::HashMap;
        use std::fs;

        assert!(is_harmonyos_uname("HarmonyOS"));
        assert!(is_harmonyos_uname("OpenHarmony"));
        assert!(is_harmonyos_uname("harmonyos\n"));
        assert!(!is_harmonyos_uname("Linux"));
        assert!(!is_harmonyos_uname("Darwin"));

        let mut env_on = HashMap::new();
        env_on.insert("APPLE_CROSS_HARMONYOS".to_string(), "1".to_string());
        assert!(is_harmonyos_environment_with(&env_on));

        let mut env_off = HashMap::new();
        env_off.insert("APPLE_CROSS_HARMONYOS".to_string(), "0".to_string());
        assert!(!is_harmonyos_environment_with(&env_off));

        assert!(is_ohos_sdk_legacy_llvm_path(std::path::Path::new(
            "/opt/ohos-sdk/linux/native/llvm/bin/clang"
        )));
        assert!(!is_ohos_sdk_legacy_llvm_path(std::path::Path::new(
            "/storage/Users/currentUser/.harmonybrew/opt/llvm/bin/clang"
        )));

        // Simulate split Harmonybrew llvm + lld + musl-compat install
        let tmp = std::env::temp_dir().join(format!(
            "apple-cross-hbrew-test-{}",
            safe_process_id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        let llvm_bin = tmp.join("opt/llvm/bin");
        let lld_bin = tmp.join("opt/lld/bin");
        let llvm_lib = tmp.join("opt/llvm/lib");
        let musl_compat = tmp.join("musl-compat");
        fs::create_dir_all(&llvm_bin).unwrap();
        fs::create_dir_all(&lld_bin).unwrap();
        fs::create_dir_all(&llvm_lib).unwrap();
        fs::create_dir_all(&musl_compat).unwrap();
        fs::write(llvm_bin.join("clang"), b"#!/bin/sh\n").unwrap();
        fs::write(llvm_bin.join("llvm-ar"), b"#!/bin/sh\n").unwrap();
        fs::write(llvm_bin.join("llvm-lipo"), b"#!/bin/sh\n").unwrap();
        fs::write(lld_bin.join("ld64.lld"), b"#!/bin/sh\n").unwrap();

        let mut env_hb = HashMap::new();
        env_hb.insert("APPLE_CROSS_HARMONYOS".to_string(), "1".to_string());
        env_hb.insert(
            "HARMONYBREW_PREFIX".to_string(),
            tmp.to_string_lossy().into_owned(),
        );
        let hb = discover_harmonybrew_paths_with(&env_hb);
        assert!(hb.bin_dirs.contains(&llvm_bin));
        assert!(hb.bin_dirs.contains(&lld_bin));
        assert!(hb.lib_dirs.contains(&llvm_lib));
        assert!(hb.lib_dirs.contains(&musl_compat));

        assert_eq!(
            find_harmonybrew_tool(&["clang-19", "clang"], &env_hb),
            Some(llvm_bin.join("clang"))
        );
        assert_eq!(
            find_harmonybrew_tool(&["ld64.lld-19", "ld64.lld"], &env_hb),
            Some(lld_bin.join("ld64.lld"))
        );

        let ld_path = prepend_ld_library_path(Some("/usr/lib"), &hb.lib_dirs).unwrap();
        assert!(ld_path.contains(&llvm_lib.to_string_lossy().into_owned()));
        assert!(ld_path.contains(&musl_compat.to_string_lossy().into_owned()));
        assert!(ld_path.ends_with("/usr/lib"));

        // Verify 8 MiB rayon pool constructs cleanly and executes work
        assert_eq!(RAYON_WORKER_STACK_SIZE, 8 * 1024 * 1024);
        #[cfg(not(target_arch = "wasm32"))]
        {
            let pool = build_rayon_pool(Some(2)).unwrap();
            let sum: usize = pool.install(|| {
                use rayon::prelude::*;
                (1..=100usize).into_par_iter().sum()
            });
            assert_eq!(sum, 5050);
        }

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn safe_process_id_and_lexical_path_normalization_work() {
        use std::path::{Path, PathBuf};

        let pid = safe_process_id();
        assert!(pid > 0, "safe_process_id must be non-zero");
        #[cfg(target_arch = "wasm32")]
        assert_eq!(pid, 1);

        assert_eq!(
            lex_normalize_path(Path::new("/work/MacOSX.sdk/usr/lib/../lib/./libSystem.B.tbd")),
            PathBuf::from("/work/MacOSX.sdk/usr/lib/libSystem.B.tbd")
        );
        assert_eq!(
            lex_normalize_path(Path::new("/../../work/sdk")),
            PathBuf::from("/work/sdk")
        );
        assert_eq!(
            lex_normalize_path(Path::new("a/b/../c/./d")),
            PathBuf::from("a/c/d")
        );
        assert_eq!(
            lex_normalize_path(Path::new("a/..")),
            PathBuf::from(".")
        );
        assert!(path_is_within_root(
            Path::new("/work/MacOSX.sdk/usr/lib/libSystem.B.tbd"),
            Path::new("/work/MacOSX.sdk")
        ));
        assert!(!path_is_within_root(
            Path::new("/work/MacOSX.sdk/usr/lib/../../../../etc/passwd"),
            Path::new("/work/MacOSX.sdk")
        ));
        assert!(!path_is_within_root(
            Path::new("/work/MacOSX.sdk2/usr/lib"),
            Path::new("/work/MacOSX.sdk")
        ));
    }

    #[cfg(unix)]
    #[test]
    fn resolve_path_lexically_handles_chains_cycles_and_escape_guard() {
        use std::fs;
        use std::io::ErrorKind;
        use std::os::unix::fs::symlink;

        let tmp = std::env::temp_dir().join(format!(
            "apple-cross-lex-symlink-test-{}",
            safe_process_id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        let sdk = tmp.join("MacOSX.sdk");
        let usr_lib = sdk.join("usr/lib");
        let fw_a = sdk.join("System/Library/Frameworks/UIKit.framework/Versions/A");
        fs::create_dir_all(&usr_lib).unwrap();
        fs::create_dir_all(fw_a.join("Headers")).unwrap();

        let outside = tmp.join("outside_secret.txt");
        fs::write(&outside, "secret\n").unwrap();

        // 1. Direct relative file symlink
        let sys_b = usr_lib.join("libSystem.B.tbd");
        fs::write(&sys_b, "--- !tapi-tbd\n...\n").unwrap();
        let sys_link = usr_lib.join("libSystem.tbd");
        symlink("libSystem.B.tbd", &sys_link).unwrap();

        // 2. Multi-hop framework symlink traversing intermediate directory symlink
        let uikit_tbd_real = fw_a.join("UIKit.tbd");
        fs::write(&uikit_tbd_real, "--- !tapi-tbd\n...\n").unwrap();
        let fw_root = sdk.join("System/Library/Frameworks/UIKit.framework");
        symlink("A", fw_root.join("Versions/Current")).unwrap();
        let uikit_tbd_link = fw_root.join("UIKit.tbd");
        symlink("Versions/Current/UIKit.tbd", &uikit_tbd_link).unwrap();

        // 3. Cross-subtree relative symlink staying inside MacOSX.sdk
        let cross_dir = sdk.join("System/iOSSupport/System/Library/Frameworks");
        fs::create_dir_all(&cross_dir).unwrap();
        let cross_link = cross_dir.join("UIKit.framework");
        symlink("../../../../../System/Library/Frameworks/UIKit.framework", &cross_link).unwrap();

        // 4. Symlink cycle (mutual + self)
        let loop_a = usr_lib.join("loop_a.tbd");
        let loop_b = usr_lib.join("loop_b.tbd");
        let loop_self = usr_lib.join("loop_self.tbd");
        symlink("loop_b.tbd", &loop_a).unwrap();
        symlink("loop_a.tbd", &loop_b).unwrap();
        symlink("loop_self.tbd", &loop_self).unwrap();

        // 5. Boundary escape symlinks (relative & absolute)
        let esc_rel = usr_lib.join("escape_rel.tbd");
        symlink("../../../outside_secret.txt", &esc_rel).unwrap();
        let esc_abs = usr_lib.join("escape_abs.tbd");
        symlink(&outside, &esc_abs).unwrap();

        // 6. Broken symlink
        let broken = usr_lib.join("broken.tbd");
        symlink("does_not_exist.tbd", &broken).unwrap();

        // 7. Internal absolute symlink staying inside boundary
        let int_abs = usr_lib.join("internal_abs.tbd");
        symlink(&sys_b, &int_abs).unwrap();

        let sdk_real = resolve_path_lexically(&sdk, None).unwrap();
        assert_eq!(
            resolve_path_lexically(&sdk_real.join("usr/lib/libSystem.tbd"), Some(&sdk_real))
                .unwrap(),
            sdk_real.join("usr/lib/libSystem.B.tbd")
        );
        assert_eq!(
            resolve_path_lexically(
                &sdk_real.join("System/Library/Frameworks/UIKit.framework/UIKit.tbd"),
                Some(&sdk_real)
            )
            .unwrap(),
            sdk_real.join("System/Library/Frameworks/UIKit.framework/Versions/A/UIKit.tbd")
        );
        assert_eq!(
            resolve_path_lexically(
                &sdk_real.join("System/iOSSupport/System/Library/Frameworks/UIKit.framework"),
                Some(&sdk_real)
            )
            .unwrap(),
            sdk_real.join("System/Library/Frameworks/UIKit.framework")
        );
        assert_eq!(
            resolve_path_lexically(&sdk_real.join("usr/lib/internal_abs.tbd"), Some(&sdk_real))
                .unwrap(),
            sdk_real.join("usr/lib/libSystem.B.tbd")
        );

        let err_mut =
            resolve_path_lexically(&sdk_real.join("usr/lib/loop_a.tbd"), Some(&sdk_real))
                .unwrap_err();
        assert_eq!(err_mut.kind(), ErrorKind::InvalidInput);
        let err_self =
            resolve_path_lexically(&sdk_real.join("usr/lib/loop_self.tbd"), Some(&sdk_real))
                .unwrap_err();
        assert_eq!(err_self.kind(), ErrorKind::InvalidInput);

        let err_rel =
            resolve_path_lexically(&sdk_real.join("usr/lib/escape_rel.tbd"), Some(&sdk_real))
                .unwrap_err();
        assert_eq!(err_rel.kind(), ErrorKind::PermissionDenied);
        let err_abs =
            resolve_path_lexically(&sdk_real.join("usr/lib/escape_abs.tbd"), Some(&sdk_real))
                .unwrap_err();
        assert_eq!(err_abs.kind(), ErrorKind::PermissionDenied);

        let err_broken =
            resolve_path_lexically(&sdk_real.join("usr/lib/broken.tbd"), Some(&sdk_real))
                .unwrap_err();
        assert_eq!(err_broken.kind(), ErrorKind::NotFound);

        let _ = fs::remove_dir_all(&tmp);
    }
}
