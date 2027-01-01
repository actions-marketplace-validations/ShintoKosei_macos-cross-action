// SPDX-License-Identifier: Apache-2.0
//! Hot Path 1: `apple-cross-core synth-sdks`
//!
//! Single-pass in-memory indexing of `MacOSX.sdk` + `System/iOSSupport` +
//! `System/Cryptexes` with `rayon` all-core parallel synthesis of up to 8 Apple
//! SDKs (`schema=39`), F25 `_MACOS_ONLY_FRAMEWORKS` `.tbd`/`Modules` removal,
//! Windows NTFS zero-`ReparsePoint` materialization, and 100% pure-LF `.tbd` writes.

#[cfg(not(target_arch = "wasm32"))]
use core_macho::constants::build_rayon_pool;
use core_macho::constants::{
    build_clean_ddui_swiftinterface, canonicalize_clean, is_macos_only_framework,
    is_prune_entire_macos_only_framework, lex_normalize_path, path_is_within_root,
    resolve_path_with_fallback, resolve_platform_spec, PlatformSpec, ALL_PLATFORM_SPECS,
    CLEAN_DDUI_TBD,
    CLEAN_EAGL_DRAWABLE_H, CLEAN_EAGL_H, CLEAN_GLKVIEWCONTROLLER_H, CLEAN_GLKVIEW_H,
    CLEAN_OPENGLES_AVAIL_H, CLEAN_OPENGLES_BASE_SYMBOLS, CLEAN_OPENGLES_ES1_GLEXT_H,
    CLEAN_OPENGLES_ES1_GL_H, CLEAN_OPENGLES_ES2_GLEXT_H, CLEAN_OPENGLES_ES2_GL_H,
    CLEAN_OPENGLES_ES3_GLEXT_H, CLEAN_OPENGLES_ES3_GL_H, CLEAN_OPENGLES_GLTYPES_H,
    CLEAN_OPENGLES_MODULEMAP, CLEAN_WATCHKIT_H, CLEAN_WATCHKIT_MODULEMAP, CLEAN_WATCHKIT_TBD,
    SYNTHESIS_SCHEMA_VERSION, SYNTH_MARKER_NAME, VISIONOS_REALITYVIEW_TBD_SYMBOLS,
    VISIONOS_SWIFTUI_TBD_SYMBOLS, VISIONOS_UIKIT_CLASSES,
};
use crate::swiftinterface::{retarget_swiftinterface_flags_only, rewrite_swiftinterface_for_ios};
use std::sync::RwLock;
use crate::tbd::{rewrite_private_framework_install_name, rewrite_tbd_for_ios};
use aho_corasick::AhoCorasick;
use memchr::memchr;
#[cfg(not(target_arch = "wasm32"))]
use rayon::prelude::*;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;
use walkdir::WalkDir;

fn include_directive_ac() -> &'static AhoCorasick {
    static AC: OnceLock<AhoCorasick> = OnceLock::new();
    AC.get_or_init(|| AhoCorasick::new(["include", "import"]).expect("valid directive patterns"))
}

#[derive(Debug, Clone)]
pub struct SynthSdksConfig {
    pub macos_sdk: PathBuf,
    pub output_dir: Option<PathBuf>,
    pub sdk_output: Option<PathBuf>,
    pub platforms: Vec<String>,
    pub ios_deploy: String,
    pub watchos_deploy: String,
    pub tvos_deploy: String,
    pub visionos_deploy: String,
    pub deploy_override: Option<String>,
    pub runtime_swift_root: Option<PathBuf>,
    pub flat_override: Option<bool>,
    pub force: bool,
}

#[derive(Debug, Serialize)]
pub struct SingleSdkSummary {
    pub path: String,
    pub os_version: String,
    pub deployment_target: String,
    pub reused: bool,
    pub tbd_written: u64,
    pub swiftinterfaces_written: u64,
    pub files_written: u64,
}

#[derive(Debug, Serialize)]
pub struct SynthSdksReport {
    pub ok: bool,
    pub schema_version: u32,
    pub macos_sdk_version: String,
    pub flat_mode: bool,
    pub elapsed_ms: f64,
    pub sdks: BTreeMap<String, SingleSdkSummary>,
}

#[derive(Debug, Clone)]
enum VirtualEntry {
    FileLinkOrCopy(PathBuf),
    TbdBytes(Arc<Vec<u8>>),
    PatchedBytes(Arc<Vec<u8>>),
    IntraSymlink(PathBuf),
}

struct SharedSourceIndex {
    macos_sdk: PathBuf,
    macos_ver: String,
    opengles_tbd: Arc<String>,
    /// Virtual entries keyed by relative POSIX-like path inside SDK (excluding `usr/include` if symlinked whole)
    entries: Vec<(PathBuf, VirtualEntry)>,
    /// Cached source `.swiftinterface` contents keyed by canonical path
    swiftinterface_cache: HashMap<PathBuf, Arc<String>>,
    /// Whether `usr/include` was indexed into `entries` (always true in flat mode or when `iOSSupport/usr/include` exists)
    usr_include_indexed: bool,
}

fn read_text_lossy(path: &Path) -> std::io::Result<String> {
    let bytes = fs::read(path)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn write_lf_bytes(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if path.symlink_metadata().is_ok() {
        remove_path_any(path)?;
    }
    fs::write(path, bytes)
}

fn write_lf_text(path: &Path, text: &str) -> std::io::Result<()> {
    if text.contains('\r') {
        let cleaned = text.replace("\r\n", "\n").replace('\r', "\n");
        write_lf_bytes(path, cleaned.as_bytes())
    } else {
        write_lf_bytes(path, text.as_bytes())
    }
}

fn remove_path_any(target: &Path) -> std::io::Result<()> {
    let Ok(meta) = fs::symlink_metadata(target) else {
        return Ok(());
    };
    if meta.file_type().is_symlink() {
        if fs::remove_file(target).is_err() {
            let _ = fs::remove_dir(target);
        }
    } else if meta.is_dir() {
        fs::remove_dir_all(target)?;
    } else {
        fs::remove_file(target)?;
    }
    Ok(())
}

fn hardlink_or_copy(src: &Path, dst: &Path) -> std::io::Result<()> {
    if dst.symlink_metadata().is_ok() {
        remove_path_any(dst)?;
    }
    if fs::hard_link(src, dst).is_ok() {
        return Ok(());
    }
    fs::copy(src, dst)?;
    Ok(())
}

#[cfg(unix)]
fn create_symlink_file_or_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    if dst.symlink_metadata().is_ok() {
        remove_path_any(dst)?;
    }
    std::os::unix::fs::symlink(src, dst)
}

#[cfg(not(unix))]
fn create_symlink_file_or_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    // Windows NTFS strictly uses zero-ReparsePoint materialization.
    if src.is_dir() {
        copy_dir_flat(src, dst)
    } else {
        hardlink_or_copy(src, dst)
    }
}

fn copy_dir_flat(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in WalkDir::new(src).follow_links(true) {
        let Ok(ent) = entry else { continue };
        let Ok(rel) = ent.path().strip_prefix(src) else {
            continue;
        };
        if rel.as_os_str().is_empty() {
            continue;
        }
        let target = dst.join(rel);
        if ent.file_type().is_dir() {
            fs::create_dir_all(&target)?;
        } else if ent.file_type().is_file() {
            if let Some(p) = target.parent() {
                fs::create_dir_all(p)?;
            }
            hardlink_or_copy(ent.path(), &target)?;
        }
    }
    Ok(())
}

pub fn detect_flat_mode(override_opt: Option<bool>, probe_dir: Option<&Path>) -> bool {
    if let Some(v) = override_opt {
        return v;
    }
    if cfg!(windows) || cfg!(target_arch = "wasm32") {
        return true;
    }
    if let Ok(raw) = std::env::var("APPLE_CROSS_FLAT_SDK") {
        let low = raw.trim().to_ascii_lowercase();
        if matches!(low.as_str(), "1" | "true" | "yes" | "on") {
            return true;
        }
    }
    #[cfg(unix)]
    {
        let base = probe_dir
            .filter(|p| p.exists())
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let probe = base.join(format!(
            ".apple-cross-symprobe-{}",
            core_macho::constants::safe_process_id()
        ));
        let ok = std::os::unix::fs::symlink("symprobe_target", &probe).is_ok();
        let _ = fs::remove_file(&probe);
        !ok
    }
    #[cfg(not(unix))]
    {
        let _ = probe_dir;
        true
    }
}

fn read_macos_sdk_version(macos_sdk: &Path) -> String {
    let settings = macos_sdk.join("SDKSettings.json");
    if settings.is_file() {
        if let Ok(raw) = fs::read_to_string(&settings) {
            if let Ok(val) = serde_json::from_str::<Value>(&raw) {
                if let Some(v) = val.get("Version").and_then(|x| x.as_str()) {
                    let trimmed = v.trim();
                    if !trimmed.is_empty() {
                        return trimmed.to_string();
                    }
                
                }
            }
        }
    }
    if let Some(name) = macos_sdk.file_name().and_then(|s| s.to_str()) {
        if let Some(rest) = name.strip_prefix("MacOSX") {
            if let Some(ver) = rest.strip_suffix(".sdk") {
                if !ver.is_empty() && ver
                        .bytes()
                        .all(|b| b.is_ascii_digit() || b == b'.') {
                    return ver.to_string();
                
                }
            }
        }
    }
    "15.0".to_string()
}

pub fn derive_os_version(macos_version: &str, llvm_sys: &str) -> String {
    let parts: Vec<&str> = macos_version
        .trim()
        .split('.')
        .filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        .collect();
    if parts.is_empty() {
        return match llvm_sys {
            "xros" => "2.0",
            "watchos" => "11.0",
            _ => "18.0",
        }
        .to_string();
    }
    let major: u32 = parts[0].parse().unwrap_or(15);
    let minor = parts.get(1).copied().unwrap_or("0");
    if major >= 26 {
        return format!("{major}.{minor}");
    }
    if llvm_sys == "watchos" {
        return if major >= 14 {
            format!("{}.{minor}", (major - 4).max(10))
        } else {
            "10.0".to_string()
        };
    }
    if llvm_sys == "xros" {
        return if major >= 14 {
            format!("{}.{minor}", (major - 13).max(1))
        } else {
            "2.0".to_string()
        };
    }
    if major >= 11 {
        return format!("{}.{minor}", major + 3);
    }
    "18.0".to_string()
}

fn render_clean_opengles_tbd(src_sdk: &Path) -> String {
    let mut syms: BTreeSet<String> = CLEAN_OPENGLES_BASE_SYMBOLS
        .iter()
        .map(|s| s.to_string())
        .collect();
    for rel in [
        "System/Library/Frameworks/OpenGL.framework/Versions/A/Libraries/libGL.tbd",
        "System/Library/Frameworks/OpenGL.framework/Libraries/libGL.tbd",
    ] {
        let gl_tbd = src_sdk.join(rel);
        if gl_tbd.is_file() {
            if let Ok(txt) = read_text_lossy(&gl_tbd) {
                let bytes = txt.as_bytes();
                let mut i = 0;
                while i + 3 <= bytes.len() {
                    if &bytes[i..i + 3] == b"_gl"
                        && (i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'))
                    {
                        let mut end = i + 3;
                        while end < bytes.len()
                            && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_')
                        {
                            end += 1;
                        }
                        if end > i + 3 {
                            syms.insert(txt[i..end].to_string());
                        }
                        i = end;
                    } else {
                        i += 1;
                    }
                }
            }
            break;
        }
    }
    let sym_list = syms.into_iter().collect::<Vec<_>>().join(", ");
    let tgts = "arm64-ios, arm64e-ios, arm64-ios-simulator, x86_64-ios-simulator, \
                arm64-watchos, arm64e-watchos, arm64-watchos-simulator, x86_64-watchos-simulator, \
                arm64-tvos, arm64-tvos-simulator, x86_64-tvos-simulator, \
                arm64-xros, arm64-xros-simulator, x86_64-xros-simulator";
    format!(
        "--- !tapi-tbd\n\
         tbd-version:     4\n\
         targets:         [ {tgts} ]\n\
         install-name:    '/System/Library/Frameworks/OpenGLES.framework/OpenGLES'\n\
         exports:\n\
         \x20 - targets:     [ {tgts} ]\n\
         \x20   symbols:     [ {sym_list} ]\n\
         \x20   objc-classes: [ EAGLContext, EAGLSharegroup ]\n\
         ...\n"
    )
}

fn is_cross_tree_symlink(
    src_link: &Path,
    link_target: &Path,
    src_root_canon: &Path,
    sdk_boundary: Option<&Path>,
) -> bool {
    if link_target.is_absolute() {
        return true;
    }
    let s = link_target.to_string_lossy();
    if s.contains("Cryptexes") || s.contains("iOSSupport") {
        return true;
    }
    let Some(parent) = src_link.parent() else {
        return true;
    };
    match resolve_path_with_fallback(&parent.join(link_target), sdk_boundary) {
        Ok(resolved) => !path_is_within_root(&resolved, src_root_canon),
        Err(_) => true,
    }
}

fn normalize_rel(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        if let Component::Normal(part) = c {
            out.push(part);
        }
    }
    out
}

#[derive(Debug, Clone)]
enum RawVirtualItem {
    File(PathBuf),
    Tbd(PathBuf, Option<String>), // (src_path, optional_private_fw_name)
    IntraSymlink(PathBuf),
}

#[allow(clippy::too_many_arguments)]
fn collect_tree_into_map(
    src_root: &Path,
    rel_prefix: &Path,
    flat_mode: bool,
    prefer_overwrite: bool,
    map: &mut HashMap<PathBuf, RawVirtualItem>,
    priv_fw_name: Option<&str>,
    sdk_boundary: Option<&Path>,
    active_dirs: &mut HashSet<PathBuf>,
) {
    if !src_root.is_dir() {
        return;
    }
    let src_root_canon = resolve_path_with_fallback(src_root, sdk_boundary)
        .unwrap_or_else(|_| lex_normalize_path(src_root));
    let inserted_root = active_dirs.insert(src_root_canon.clone());
    let mut stack: Vec<(PathBuf, PathBuf)> =
        vec![(src_root_canon.clone(), rel_prefix.to_path_buf())];

    while let Some((cur_dir, cur_rel)) = stack.pop() {
        let Ok(read_dir) = fs::read_dir(&cur_dir) else {
            continue;
        };
        let mut dir_entries: Vec<_> = read_dir.filter_map(|e| e.ok()).collect();
        dir_entries.sort_by_key(|e| e.file_name());

        for ent in dir_entries {
            let fname = ent.file_name();
            let src_path = ent.path();
            let dst_rel = normalize_rel(&cur_rel.join(&fname));
            let Ok(meta) = fs::symlink_metadata(&src_path) else {
                continue;
            };
            let is_sym = meta.file_type().is_symlink();

            if is_sym {
                if !prefer_overwrite && map.contains_key(&dst_rel) {
                    continue;
                }
                let Ok(link_target) = fs::read_link(&src_path) else {
                    continue;
                };
                let cross =
                    is_cross_tree_symlink(&src_path, &link_target, &src_root_canon, sdk_boundary);
                if cross || flat_mode {
                    if let Ok(resolved) = resolve_path_with_fallback(&src_path, sdk_boundary) {
                        if resolved.is_dir() {
                            // Guard against both direct ancestor loops (`sub -> ..`) and
                            // indirect mutual symlink directory cycles (`a/x -> b`, `b/y -> a`).
                            if !path_is_within_root(&cur_dir, &resolved)
                                && active_dirs.insert(resolved.clone())
                            {
                                collect_tree_into_map(
                                    &resolved,
                                    &dst_rel,
                                    flat_mode,
                                    prefer_overwrite,
                                    map,
                                    priv_fw_name,
                                    sdk_boundary,
                                    active_dirs,
                                );
                                active_dirs.remove(&resolved);
                            }
                        } else if resolved.is_file() {
                            let is_tbd = fname.to_string_lossy().ends_with(".tbd");
                            let item = if is_tbd {
                                RawVirtualItem::Tbd(resolved, priv_fw_name.map(|s| s.to_string()))
                            } else {
                                RawVirtualItem::File(resolved)
                            };
                            if prefer_overwrite || !map.contains_key(&dst_rel) {
                                map.insert(dst_rel, item);
                            }
                        }
                    }
                } else {
                    map.insert(dst_rel, RawVirtualItem::IntraSymlink(link_target));
                }
            } else if meta.is_dir() {
                stack.push((src_path, dst_rel));
            } else if meta.is_file() {
                if !prefer_overwrite && map.contains_key(&dst_rel) {
                    continue;
                }
                let is_tbd = fname.to_string_lossy().ends_with(".tbd");
                let item = if is_tbd {
                    RawVirtualItem::Tbd(src_path, priv_fw_name.map(|s| s.to_string()))
                } else {
                    RawVirtualItem::File(src_path)
                };
                map.insert(dst_rel, item);
            }
        }
    }

    if inserted_root {
        active_dirs.remove(&src_root_canon);
    }
}

fn parse_fw_angle_include(line: &str) -> Option<(&str, &str)> {
    let bytes = line.as_bytes();
    if memchr(b'#', bytes).is_none() || memchr(b'<', bytes).is_none() {
        return None;
    }
    let t = line.trim_start();
    let after_hash = t.strip_prefix('#')?.trim_start();
    let after_kw = after_hash
        .strip_prefix("include")
        .or_else(|| after_hash.strip_prefix("import"))?;
    let after_ws = after_kw.trim_start();
    let after_lt = after_ws.strip_prefix('<')?;
    let gt = memchr(b'>', after_lt.as_bytes())?;
    let inner = &after_lt[..gt];
    let slash = memchr(b'/', inner.as_bytes())?;
    let pkg = &inner[..slash];
    let sub = &inner[slash + 1..];
    if pkg.is_empty()
        || sub.is_empty()
        || !pkg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return None;
    }
    Some((pkg, sub))
}

fn build_shared_source_index(macos_sdk: &Path, flat_mode: bool) -> Result<SharedSourceIndex, String> {
    let src_sdk = resolve_path_with_fallback(macos_sdk, None)
        .map_err(|e| format!("MacOSX.sdk directory not found ({}): {e}", macos_sdk.display()))?;
    if !src_sdk.is_dir() {
        return Err(format!("MacOSX.sdk is not a directory: {}", src_sdk.display()));
    }

    let macos_ver = read_macos_sdk_version(&src_sdk);
    let opengles_tbd = Arc::new(render_clean_opengles_tbd(&src_sdk));
    let ios_support = src_sdk.join("System").join("iOSSupport");

    let mut raw_map: HashMap<PathBuf, RawVirtualItem> = HashMap::with_capacity(65536);
    let mut active_dirs: HashSet<PathBuf> = HashSet::new();

    // 1. usr/include
    let src_inc = src_sdk.join("usr").join("include");
    let sup_inc = ios_support.join("usr").join("include");
    let usr_include_indexed = flat_mode || sup_inc.is_dir();
    if usr_include_indexed && src_inc.is_dir() {
        collect_tree_into_map(
            &src_inc,
            Path::new("usr/include"),
            flat_mode,
            false,
            &mut raw_map,
            None,
            Some(&src_sdk),
            &mut active_dirs,
        );
        if sup_inc.is_dir() {
            collect_tree_into_map(
                &sup_inc,
                Path::new("usr/include"),
                flat_mode,
                true,
                &mut raw_map,
                None,
                Some(&src_sdk),
                &mut active_dirs,
            );
        }
    }

    // 2. Base MacOSX.sdk subtrees
    let rel_subtrees = [
        Path::new("usr/lib"),
        Path::new("System/Library/Frameworks"),
        Path::new("System/Library/PrivateFrameworks"),
        Path::new("System/Library/SubFrameworks"),
    ];
    for rel in rel_subtrees {
        collect_tree_into_map(
            &src_sdk.join(rel),
            rel,
            flat_mode,
            false,
            &mut raw_map,
            None,
            Some(&src_sdk),
            &mut active_dirs,
        );
    }

    // 3. Overlay System/iOSSupport with prefer_overwrite = true
    for rel in rel_subtrees {
        collect_tree_into_map(
            &ios_support.join(rel),
            rel,
            flat_mode,
            true,
            &mut raw_map,
            None,
            Some(&src_sdk),
            &mut active_dirs,
        );
    }

    // 3b. Bridge Cryptex nested frameworks into PrivateFrameworks
    let search_bases = [
        src_sdk.join("System/Cryptexes/OS/System/iOSSupport/System/Library/Frameworks"),
        src_sdk.join("System/Cryptexes/OS/System/Library/Frameworks"),
        src_sdk.join("System/Library/Frameworks"),
    ];
    let mut bridged_priv_fws: HashSet<String> = HashSet::new();
    // Mark already-present PrivateFrameworks
    for key in raw_map.keys() {
        let comps: Vec<_> = key.components().collect();
        if comps.len() >= 4 && comps[0].as_os_str() == "System" && comps[1].as_os_str() == "Library" && comps[2].as_os_str() == "PrivateFrameworks" {
            if let Some(s) = comps[3].as_os_str().to_str() {
                bridged_priv_fws.insert(s.to_string());
            
            }
        }
    }
    for base in search_bases {
        if !base.is_dir() {
            continue;
        }
        let Ok(fws) = fs::read_dir(&base) else {
            continue;
        };
        let mut fw_paths: Vec<PathBuf> = fws
            .filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| {
                p.file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|n| n.ends_with(".framework"))
            })
            .collect();
        fw_paths.sort();

        for fw in fw_paths {
            let mut nested_dirs: Vec<PathBuf> = Vec::new();
            let direct_fw = fw.join("Frameworks");
            if direct_fw.is_dir() {
                if let Ok(rd) = fs::read_dir(&direct_fw) {
                    for e in rd.filter_map(|x| x.ok()) {
                        let p = e.path();
                        if p.is_dir()
                            && p.file_name()
                                .and_then(|s| s.to_str())
                                .is_some_and(|n| n.ends_with(".framework"))
                        {
                            nested_dirs.push(p);
                        }
                    }
                
                }
            }
            let versions_dir = fw.join("Versions");
            if versions_dir.is_dir() {
                if let Ok(vrd) = fs::read_dir(&versions_dir) {
                    for ve in vrd.filter_map(|x| x.ok()) {
                        let sub = ve.path().join("Frameworks");
                        if sub.is_dir() {
                            if let Ok(srd) = fs::read_dir(&sub) {
                                for se in srd.filter_map(|x| x.ok()) {
                                    let p = se.path();
                                    if p.is_dir()
                                        && p.file_name()
                                            .and_then(|s| s.to_str())
                                            .is_some_and(|n| n.ends_with(".framework"))
                                    {
                                        nested_dirs.push(p);
                                    }
                                }
                            
                            }
                        }
                    }
                
                }
            }
            nested_dirs.sort();
            for nested in nested_dirs {
                let Some(fw_dir_name) = nested.file_name().and_then(|s| s.to_str()) else {
                    continue;
                };
                if !bridged_priv_fws.insert(fw_dir_name.to_string()) {
                    continue;
                }
                let fw_stem = fw_dir_name.trim_end_matches(".framework");
                if let Ok(canon_nested) = resolve_path_with_fallback(&nested, Some(&src_sdk)) {
                    let dst_rel = PathBuf::from("System/Library/PrivateFrameworks").join(fw_dir_name);
                    collect_tree_into_map(
                        &canon_nested,
                        &dst_rel,
                        flat_mode,
                        false,
                        &mut raw_map,
                        Some(fw_stem),
                        Some(&src_sdk),
                        &mut active_dirs,
                    );
                    // Ensure top-level <Name>.tbd exists in PrivateFrameworks/<Name>.framework/<Name>.tbd
                    let top_tbd_rel = dst_rel.join(format!("{fw_stem}.tbd"));
                    if !raw_map.contains_key(&top_tbd_rel) {
                        if let Ok(vrd) = fs::read_dir(canon_nested.join("Versions")) {
                            let mut v_paths: Vec<_> =
                                vrd.filter_map(|e| e.ok().map(|x| x.path())).collect();
                            v_paths.sort();
                            for vp in v_paths {
                                let cand = vp.join(format!("{fw_stem}.tbd"));
                                if cand.is_file() {
                                    raw_map.insert(
                                        top_tbd_rel,
                                        RawVirtualItem::Tbd(cand, Some(fw_stem.to_string())),
                                    );
                                    break;
                                }
                            }
                        
                        }
                    }
                }
            }
        }
    }

    // Parallel single-pass TBD rewriting across all unique source `.tbd` files!
    let mut unique_tbds: HashMap<(PathBuf, Option<String>), ()> = HashMap::new();
    let mut unique_swiftifaces: HashSet<PathBuf> = HashSet::new();
    for item in raw_map.values() {
        match item {
            RawVirtualItem::Tbd(p, pfw) => {
                unique_tbds.insert((p.clone(), pfw.clone()), ());
            }
            RawVirtualItem::File(p) => {
                if p.extension().and_then(|s| s.to_str()) == Some("swiftinterface") {
                    unique_swiftifaces.insert(p.clone());
                }
            }
            RawVirtualItem::IntraSymlink(_) => {}
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    let tbd_iter = unique_tbds.into_par_iter();
    #[cfg(target_arch = "wasm32")]
    let tbd_iter = unique_tbds.into_iter();
    let rewritten_tbds: HashMap<(PathBuf, Option<String>), Arc<Vec<u8>>> = tbd_iter
        .filter_map(|((path, pfw), _)| {
            let raw = read_text_lossy(&path).ok()?;
            let mut rewritten = rewrite_tbd_for_ios(&raw);
            if let Some(ref fw_name) = pfw {
                rewritten = rewrite_private_framework_install_name(&rewritten, fw_name);
            }
            Some(((path, pfw), Arc::new(rewritten.into_bytes())))
        })
        .collect();

    #[cfg(not(target_arch = "wasm32"))]
    let swift_iter = unique_swiftifaces.into_par_iter();
    #[cfg(target_arch = "wasm32")]
    let swift_iter = unique_swiftifaces.into_iter();
    let by_src_swift: HashMap<PathBuf, Arc<String>> = swift_iter
        .filter_map(|path| {
            let raw = read_text_lossy(&path).ok()?;
            Some((path, Arc::new(raw)))
        })
        .collect();
    // Key swiftinterface_cache by SDK-relative path (`rel_p`) so every synthesized target SDK
    // (`iPhoneOS.sdk`, `iPhoneSimulator.sdk`, etc.) hits in-memory `Arc<String>` with 0 disk re-reads!
    let mut swiftinterface_cache: HashMap<PathBuf, Arc<String>> =
        HashMap::with_capacity(by_src_swift.len() * 2);
    for (rel_p, item) in &raw_map {
        if let RawVirtualItem::File(src_p) = item {
            if let Some(arc) = by_src_swift.get(src_p) {
                swiftinterface_cache.insert(rel_p.clone(), Arc::clone(arc));
            }
        }
    }
    for (src_p, arc) in by_src_swift {
        swiftinterface_cache.insert(src_p, arc);
    }

    // Build header existence index once in memory for `_guard_missing_clt_framework_includes`!
    let mut known_fws: HashSet<String> = HashSet::new();
    let mut existing_headers: HashSet<(String, String)> = HashSet::new();
    // Seed OpenGLES & GLKit clean-room headers
    known_fws.insert("OpenGLES".to_string());
    for h in [
        "EAGL.h",
        "EAGLDrawable.h",
        "gltypes.h",
        "OpenGLESAvailability.h",
        "ES1/gl.h",
        "ES1/glext.h",
        "ES2/gl.h",
        "ES2/glext.h",
        "ES3/gl.h",
        "ES3/glext.h",
    ] {
        existing_headers.insert(("OpenGLES".to_string(), h.to_string()));
    }
    for h in ["GLKView.h", "GLKViewController.h"] {
        existing_headers.insert(("GLKit".to_string(), h.to_string()));
    }

    for rel in raw_map.keys() {
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        for root_prefix in [
            "System/Library/Frameworks/",
            "System/Library/SubFrameworks/",
            "System/Library/PrivateFrameworks/",
        ] {
            if let Some(rest) = rel_str.strip_prefix(root_prefix) {
                if let Some(fw_end) = rest.find(".framework/") {
                    let fw_name = &rest[..fw_end];
                    known_fws.insert(fw_name.to_string());
                    let inside = &rest[fw_end + ".framework/".len()..];
                    for hp in ["Headers/", "PrivateHeaders/"] {
                        if let Some(sub) = inside.strip_prefix(hp) {
                            existing_headers.insert((fw_name.to_string(), sub.to_string()));
                        } else {
                            if let Some(v_rest) = inside.strip_prefix("Versions/") {                            if let Some(v_slash) = v_rest.find('/') {
                                let v_inside = &v_rest[v_slash + 1..];
                                if let Some(sub) = v_inside.strip_prefix(hp) {
                                    existing_headers.insert((fw_name.to_string(), sub.to_string()));
                                }
                            
                            }
                            }
                        }
                    }
                
                }
            }
        }
        if let Some(rest) = rel_str.strip_prefix("usr/include/") {
            if let Some(slash) = rest.find('/') {
                existing_headers.insert((rest[..slash].to_string(), rest[slash + 1..].to_string()));
            
            }
        }
    }
    if !usr_include_indexed && src_inc.is_dir() {
        for ent in WalkDir::new(&src_inc).max_depth(3).follow_links(false) {
            let Ok(e) = ent else { continue };
            if e.file_type().is_file() {
                if let Ok(rel) = e.path().strip_prefix(&src_inc) {
                    let rel_s = rel.to_string_lossy().replace('\\', "/");
                    if let Some(slash) = rel_s.find('/') {
                        existing_headers
                            .insert((rel_s[..slash].to_string(), rel_s[slash + 1..].to_string()));
                    }
                
                }
            }
        }
    }

    // Collect candidate `.h` files under Frameworks/ & SubFrameworks/ to guard missing CLT includes ONCE!
    let header_candidates: Vec<(PathBuf, PathBuf)> = raw_map
        .iter()
        .filter_map(|(rel, item)| {
            let RawVirtualItem::File(src_p) = item else {
                return None;
            };
            if rel.extension().and_then(|s| s.to_str()) != Some("h") {
                return None;
            }
            let rel_s = rel.to_string_lossy().replace('\\', "/");
            let under_fw = rel_s.starts_with("System/Library/Frameworks/")
                || rel_s.starts_with("System/Library/SubFrameworks/");
            if !under_fw || rel_s.contains("/Kernel.framework/") || !rel_s.contains("/Headers/") {
                return None;
            }
            Some((rel.clone(), src_p.clone()))
        })
        .collect();

    #[cfg(not(target_arch = "wasm32"))]
    let hdr_iter = header_candidates.into_par_iter();
    #[cfg(target_arch = "wasm32")]
    let hdr_iter = header_candidates.into_iter();
    let guarded_headers: HashMap<PathBuf, Arc<Vec<u8>>> = hdr_iter
        .filter_map(|(rel, src_p)| {
            let raw = read_text_lossy(&src_p).ok()?;
            let rb = raw.as_bytes();
            if memchr(b'<', rb).is_none()
                || memchr(b'#', rb).is_none()
                || !include_directive_ac().is_match(rb)
            {
                return None;
            }
            let norm = if raw.contains('\r') {
                raw.replace("\r\n", "\n").replace('\r', "\n")
            } else {
                raw
            };
            let lines: Vec<&str> = norm.lines().collect();
            let mut changed = false;
            let mut new_lines: Vec<String> = Vec::with_capacity(lines.len() + 4);
            for (idx, &ln) in lines.iter().enumerate() {
                if let Some((pkg, sub)) = parse_fw_angle_include(ln) {
                    if known_fws.contains(pkg) && !existing_headers.contains(&(pkg.to_string(), sub.to_string())) {
                        let prev = if idx > 0 { lines[idx - 1].trim() } else { "" };
                        let guard = format!("__has_include(<{pkg}/{sub}>)");
                        if !prev.contains(&guard) {
                            new_lines.push(format!("#if {guard}"));
                            new_lines.push(ln.to_string());
                            new_lines.push("#endif".to_string());
                            changed = true;
                            continue;
                        }
                    
                    }
                }
                new_lines.push(ln.to_string());
            }
            if changed {
                let mut out = new_lines.join("\n");
                out.push('\n');
                Some((rel, Arc::new(out.into_bytes())))
            } else {
                None
            }
        })
        .collect();

    let mut raw_entries: Vec<(PathBuf, VirtualEntry)> = Vec::with_capacity(raw_map.len());
    for (rel, item) in raw_map {
        if let Some(patched) = guarded_headers.get(&rel) {
            raw_entries.push((rel, VirtualEntry::PatchedBytes(Arc::clone(patched))));
            continue;
        }
        match item {
            RawVirtualItem::Tbd(p, pfw) => {
                if let Some(bytes) = rewritten_tbds.get(&(p, pfw)) {
                    raw_entries.push((rel, VirtualEntry::TbdBytes(Arc::clone(bytes))));
                }
            }
            RawVirtualItem::File(p) => {
                raw_entries.push((rel, VirtualEntry::FileLinkOrCopy(p)));
            }
            RawVirtualItem::IntraSymlink(target) => {
                raw_entries.push((rel, VirtualEntry::IntraSymlink(target)));
            }
        }
    }

    // Subtree VFS Coalescing (`!flat_mode`): collapse pure unmodified `Headers/` & `PrivateHeaders/`
    // directories into a single directory symlink (just like `usr/include`), cutting ~14,000 per-SDK
    // file symlinks + thousands of `mkdir` syscalls down to ~400 directory symlinks!
    let mut entries: Vec<(PathBuf, VirtualEntry)> = if !flat_mode {
        fn find_coalesceable_hdr_root(rel: &Path) -> Option<(PathBuf, PathBuf)> {
            let comps: Vec<_> = rel.components().collect();
            if comps.len() < 6 {
                return None;
            }
            // Match System/Library/{Frameworks,PrivateFrameworks,SubFrameworks}/<Fw>.framework/[Versions/<V>/]{Headers,PrivateHeaders}/<rest...>
            if comps[0].as_os_str() != "System" || comps[1].as_os_str() != "Library" {
                return None;
            }
            let fw_comp = comps[3].as_os_str().to_str()?;
            let fw_stem = fw_comp.strip_suffix(".framework")?;
            // Skip frameworks whose headers or structure may be post-patched or umbrella-bridged
            if matches!(
                fw_stem,
                "UIKit"
                    | "UIKitCore"
                    | "CoreMotion"
                    | "AVKit"
                    | "WatchConnectivity"
                    | "WatchKit"
                    | "OpenGLES"
                    | "GLKit"
                    | "DeviceDiscoveryUI"
                    | "ApplicationServices"
                    | "Carbon"
                    | "CoreServices"
                    | "Quartz"
            ) || is_macos_only_framework(fw_stem)
            {
                return None;
            }
            for (idx, c) in comps.iter().enumerate().skip(4) {
                let s = c.as_os_str().to_str()?;
                if (s == "Headers" || s == "PrivateHeaders") && idx + 1 < comps.len() {
                    let hdr_root: PathBuf = comps[..=idx].iter().map(|x| x.as_os_str()).collect();
                    let sub_rel: PathBuf = comps[idx + 1..].iter().map(|x| x.as_os_str()).collect();
                    return Some((hdr_root, sub_rel));
                }
            }
            None
        }

        // Group indices by candidate `hdr_root`
        let mut hdr_groups: HashMap<PathBuf, Vec<(usize, PathBuf)>> = HashMap::new();
        for (idx, (rel, _)) in raw_entries.iter().enumerate() {
            if let Some((hdr_root, sub_rel)) = find_coalesceable_hdr_root(rel) {
                hdr_groups.entry(hdr_root).or_default().push((idx, sub_rel));
            }
        }

        let mut coalesced_remove: HashSet<usize> = HashSet::new();
        let mut coalesced_dirs: Vec<(PathBuf, VirtualEntry)> = Vec::new();

        for (hdr_root, members) in hdr_groups {
            if members.len() < 2 {
                continue;
            }
            let mut common_src: Option<PathBuf> = None;
            let mut all_pure = true;
            for &(m_idx, ref sub_rel) in &members {
                let VirtualEntry::FileLinkOrCopy(ref src_p) = raw_entries[m_idx].1 else {
                    all_pure = false;
                    break;
                };
                // Strip `sub_rel` components from the end of `src_p`
                let sub_cnt = sub_rel.components().count();
                let src_comps: Vec<_> = src_p.components().collect();
                if src_comps.len() <= sub_cnt {
                    all_pure = false;
                    break;
                }
                let tail_matches = src_comps[src_comps.len() - sub_cnt..]
                    .iter()
                    .zip(sub_rel.components())
                    .all(|(a, b)| a.as_os_str() == b.as_os_str());
                if !tail_matches {
                    all_pure = false;
                    break;
                }
                let cand_base: PathBuf = src_comps[..src_comps.len() - sub_cnt]
                    .iter()
                    .collect();
                match &common_src {
                    None => common_src = Some(cand_base),
                    Some(prev) if prev == &cand_base => {}
                    Some(_) => {
                        all_pure = false;
                        break;
                    }
                }
            }
            if !all_pure {
                continue;
            }
            let Some(src_dir) = common_src else {
                continue;
            };
            // Confirm `src_dir` on disk has the exact same file/symlink leaf count (no extra files or broken symlinks)
            let mut disk_leaves = 0usize;
            let mut has_dir_symlink = false;
            for ent in WalkDir::new(&src_dir).follow_links(false).into_iter().flatten() {
                if ent.depth() == 0 {
                    continue;
                }
                if ent.path_is_symlink() {
                    if ent.path().is_dir() || !ent.path().exists() {
                        has_dir_symlink = true;
                        break;
                    }
                    disk_leaves += 1;
                } else if ent.file_type().is_file() {
                    disk_leaves += 1;
                }
            }
            if !has_dir_symlink && disk_leaves == members.len() {
                for &(m_idx, _) in &members {
                    coalesced_remove.insert(m_idx);
                }
                coalesced_dirs.push((hdr_root, VirtualEntry::FileLinkOrCopy(src_dir)));
            }
        }

        let mut out_vec: Vec<(PathBuf, VirtualEntry)> =
            Vec::with_capacity(raw_entries.len() - coalesced_remove.len() + coalesced_dirs.len());
        for (idx, item) in raw_entries.into_iter().enumerate() {
            if !coalesced_remove.contains(&idx) {
                out_vec.push(item);
            }
        }
        out_vec.extend(coalesced_dirs);
        out_vec
    } else {
        raw_entries
    };
    entries.sort_by(|a, b| a.0.cmp(&b.0));

    Ok(SharedSourceIndex {
        macos_sdk: src_sdk,
        macos_ver,
        opengles_tbd,
        entries,
        swiftinterface_cache,
        usr_include_indexed,
    })
}

fn should_skip_entry_for_platform(rel: &Path, spec: &PlatformSpec) -> bool {
    let comps: Vec<&str> = rel
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => s.to_str(),
            _ => None,
        })
        .collect();

    if comps.len() >= 4 && comps[0] == "System" && comps[1] == "Library" && matches!(
            comps[2],
            "Frameworks" | "SubFrameworks" | "PrivateFrameworks"
        ) {
        if let Some(fw_stem) = comps[3].strip_suffix(".framework") {
            if is_prune_entire_macos_only_framework(fw_stem) {
                return true;
            }
            // F25: Strip all .tbd and Modules/ inside any _MACOS_ONLY_FRAMEWORKS
            if is_macos_only_framework(fw_stem) {
                if comps.contains(&"Modules") {
                    return true;
                }
                if comps.last().is_some_and(|c| c.ends_with(".tbd")) {
                    return true;
                }
            }
            if matches!(spec.llvm_sys, "watchos" | "tvos") {
                let omit = (spec.llvm_sys == "watchos"
                    && matches!(fw_stem, "FileProvider" | "AVKit" | "_AVKit_SwiftUI"))
                    || (spec.llvm_sys == "tvos" && fw_stem == "FileProvider");
                if omit
                    && comps.iter().any(|&c| {
                        c == format!("{fw_stem}.swiftmodule")
                            || c == format!("{fw_stem}.swiftcrossimport")
                    })
                {
                    return true;
                }
            }
        
        }
    }

    if comps.len() >= 4 && comps[0] == "usr" && comps[1] == "lib" && comps[2] == "swift" {
        let leaf = comps[3];
        if leaf == "AppKit.swiftmodule"
            || leaf.ends_with("_AppKit.swiftmodule")
            || leaf == "libswiftAppKit.tbd"
        {
            return true;
        }
        if let Some(mod_stem) = leaf.strip_suffix(".swiftmodule") {
            if is_macos_only_framework(mod_stem) {
                return true;
            
            }
        }
        if let Some(rest) = leaf.strip_prefix("libswift") {
            if let Some(fw_stem) = rest.strip_suffix(".tbd") {
                if is_macos_only_framework(fw_stem) {
                    return true;
                
                }
            }
        }
    }

    false
}

fn inject_opengles_stub(sdk_dir: &Path, opengles_tbd: &str) -> std::io::Result<()> {
    let fw = sdk_dir.join("System/Library/Frameworks/OpenGLES.framework");
    let hdrs = fw.join("Headers");
    fs::create_dir_all(hdrs.join("ES1"))?;
    fs::create_dir_all(hdrs.join("ES2"))?;
    fs::create_dir_all(hdrs.join("ES3"))?;
    fs::create_dir_all(fw.join("Modules"))?;
    write_lf_text(&hdrs.join("EAGL.h"), CLEAN_EAGL_H)?;
    write_lf_text(&hdrs.join("EAGLDrawable.h"), CLEAN_EAGL_DRAWABLE_H)?;
    write_lf_text(&hdrs.join("gltypes.h"), CLEAN_OPENGLES_GLTYPES_H)?;
    write_lf_text(&hdrs.join("OpenGLESAvailability.h"), CLEAN_OPENGLES_AVAIL_H)?;
    write_lf_text(&hdrs.join("ES1/gl.h"), CLEAN_OPENGLES_ES1_GL_H)?;
    write_lf_text(&hdrs.join("ES1/glext.h"), CLEAN_OPENGLES_ES1_GLEXT_H)?;
    write_lf_text(&hdrs.join("ES2/gl.h"), CLEAN_OPENGLES_ES2_GL_H)?;
    write_lf_text(&hdrs.join("ES2/glext.h"), CLEAN_OPENGLES_ES2_GLEXT_H)?;
    write_lf_text(&hdrs.join("ES3/gl.h"), CLEAN_OPENGLES_ES3_GL_H)?;
    write_lf_text(&hdrs.join("ES3/glext.h"), CLEAN_OPENGLES_ES3_GLEXT_H)?;
    write_lf_text(
        &fw.join("Modules/module.modulemap"),
        CLEAN_OPENGLES_MODULEMAP,
    )?;
    write_lf_text(&fw.join("OpenGLES.tbd"), opengles_tbd)?;
    Ok(())
}

fn inject_glkit_ios_views_stub(sdk_dir: &Path, llvm_sys: &str) -> std::io::Result<()> {
    if !matches!(llvm_sys, "ios" | "tvos") {
        return Ok(());
    }
    let fw = sdk_dir.join("System/Library/Frameworks/GLKit.framework");
    if !fw.is_dir() {
        return Ok(());
    }
    let ver_hdrs = fw.join("Versions/A/Headers");
    let hdrs = if ver_hdrs.is_dir() {
        ver_hdrs
    } else {
        fw.join("Headers")
    };
    fs::create_dir_all(&hdrs)?;
    let top_hdrs = fw.join("Headers");
    for (name, body) in [
        ("GLKView.h", CLEAN_GLKVIEW_H),
        ("GLKViewController.h", CLEAN_GLKVIEWCONTROLLER_H),
    ] {
        let dst = hdrs.join(name);
        if !dst.is_file() {
            write_lf_text(&dst, body)?;
        }
        if top_hdrs.is_dir()
            && !fs::symlink_metadata(&top_hdrs)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false)
            && !top_hdrs.join(name).exists()
        {
            write_lf_text(&top_hdrs.join(name), body)?;
        }
    }
    for cand in [fw.join("Versions/A/GLKit.tbd"), fw.join("GLKit.tbd")] {
        if cand.is_file() && !fs::symlink_metadata(&cand)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false) {
            if let Ok(txt) = read_text_lossy(&cand) {
                if !txt.contains("GLKView,") && !txt.contains("GLKView ") && txt.contains("objc-classes:") {
                    let updated = txt.replacen(
                        "objc-classes:    [ ",
                        "objc-classes:    [ GLKView, GLKViewController, ",
                        1,
                    );
                    if updated != txt {
                        write_lf_text(&cand, &updated)?;
                    }
                
                }
            }
        }
    }
    Ok(())
}

fn patch_uikit_uidevice_geometry_import(sdk_dir: &Path) -> std::io::Result<()> {
    for rel in [
        "System/Library/Frameworks/UIKit.framework/Headers/UIDevice.h",
        "System/Library/Frameworks/UIKit.framework/Versions/A/Headers/UIDevice.h",
    ] {
        let hp = sdk_dir.join(rel);
        if !hp.is_file() {
            continue;
        }
        let Ok(raw) = read_text_lossy(&hp) else {
            continue;
        };
        if raw.contains("<UIKit/UIGeometry.h>") || !raw.contains("#import <UIKit/UIOrientation.h>") {
            continue;
        }
        let patched = raw.replacen(
            "#import <UIKit/UIOrientation.h>",
            "#import <UIKit/UIOrientation.h>\n#import <UIKit/UIGeometry.h>",
            1,
        );
        write_lf_text(&hp, &patched)?;
    }
    Ok(())
}

fn inject_devicediscoveryui_stub(
    sdk_dir: &Path,
    spec: &PlatformSpec,
    os_ver: &str,
) -> std::io::Result<()> {
    if !matches!(spec.llvm_sys, "ios" | "tvos") {
        return Ok(());
    }
    let fw = sdk_dir.join("System/Library/Frameworks/DeviceDiscoveryUI.framework");
    let mod_dir = fw.join("Modules/DeviceDiscoveryUI.swiftmodule");
    let env_sfx = if spec.is_sim { "-simulator" } else { "" };
    if mod_dir
        .join(format!("arm64-apple-{}{env_sfx}.swiftinterface", spec.llvm_sys))
        .is_file()
    {
        return Ok(());
    }
    fs::create_dir_all(&mod_dir)?;
    write_lf_text(&fw.join("DeviceDiscoveryUI.tbd"), CLEAN_DDUI_TBD)?;
    let arches: &[&str] = if spec.is_sim {
        &["arm64", "x86_64"]
    } else {
        &["arm64", "arm64e"]
    };
    for &a in arches {
        let triple = format!("{a}-apple-{}{os_ver}{env_sfx}", spec.llvm_sys);
        let iface_name = format!("{a}-apple-{}{env_sfx}.swiftinterface", spec.llvm_sys);
        write_lf_text(
            &mod_dir.join(iface_name),
            &build_clean_ddui_swiftinterface(&triple),
        )?;
    }
    Ok(())
}

fn inject_watchkit_stub(sdk_dir: &Path, llvm_sys: &str) -> std::io::Result<()> {
    if llvm_sys != "watchos" {
        return Ok(());
    }
    let fw = sdk_dir.join("System/Library/Frameworks/WatchKit.framework");
    let hdrs = fw.join("Headers");
    let mods = fw.join("Modules");
    fs::create_dir_all(&hdrs)?;
    fs::create_dir_all(&mods)?;
    write_lf_text(&hdrs.join("WatchKit.h"), CLEAN_WATCHKIT_H)?;
    write_lf_text(&mods.join("module.modulemap"), CLEAN_WATCHKIT_MODULEMAP)?;
    write_lf_text(&fw.join("WatchKit.tbd"), CLEAN_WATCHKIT_TBD)?;
    Ok(())
}

fn materialize_dir_if_symlink(dir_path: &Path, sdk_dir: &Path, flat_mode: bool) -> std::io::Result<()> {
    let mut ancestors = Vec::new();
    let mut cur = dir_path.to_path_buf();
    while cur != sdk_dir && cur.starts_with(sdk_dir) {
        ancestors.push(cur.clone());
        if let Some(p) = cur.parent() {
            cur = p.to_path_buf();
        } else {
            break;
        }
    }
    for anc in ancestors.into_iter().rev() {
        if let Ok(meta) = fs::symlink_metadata(&anc) {
            if meta.file_type().is_symlink() {
                let target_dir = resolve_path_with_fallback(&anc, None)?;
                remove_path_any(&anc)?;
                fs::create_dir_all(&anc)?;
                if let Ok(rd) = fs::read_dir(&target_dir) {
                    for ent in rd.filter_map(|e| e.ok()) {
                        let ch = ent.path();
                        let dst_ch = anc.join(ent.file_name());
                        if !flat_mode
                            && create_symlink_file_or_dir(&ch, &dst_ch).is_ok() {
                                continue;
                            }
                        if ch.is_dir() {
                            copy_dir_flat(&ch, &dst_ch)?;
                        } else if ch.is_file() {
                            hardlink_or_copy(&ch, &dst_ch)?;
                        }
                    }
                }
            
            }
        }
    }
    Ok(())
}

fn fix_visionos_header_availability_and_tbds(
    sdk_dir: &Path,
    llvm_sys: &str,
    flat_mode: bool,
) -> std::io::Result<()> {
    if llvm_sys != "xros" {
        return Ok(());
    }
    for rel in [
        "System/Library/Frameworks/CoreMotion.framework/Headers/CMMovementDisorderManager.h",
        "System/Library/Frameworks/CoreMotion.framework/Versions/A/Headers/CMMovementDisorderManager.h",
    ] {
        let hp = sdk_dir.join(rel);
        if fs::symlink_metadata(&hp).is_err() {
            continue;
        }
        let Ok(resolved) = resolve_path_with_fallback(&hp, None) else {
            continue;
        };
        let Ok(raw) = read_text_lossy(&resolved) else {
            continue;
        };
        let updated = raw.replace(
            "API_UNAVAILABLE(ios, macos, tvos)",
            "API_UNAVAILABLE(ios, macos, tvos, visionos)",
        );
        if updated != raw {
            if let Some(parent) = hp.parent() {
                materialize_dir_if_symlink(parent, sdk_dir, flat_mode)?;
            }
            write_lf_text(&hp, &updated)?;
        }
    }

    for rel in [
        "System/Library/Frameworks/UIKit.framework/Versions/A/UIKit.tbd",
        "System/Library/Frameworks/UIKit.framework/UIKit.tbd",
        "System/Library/PrivateFrameworks/UIKitCore.framework/Versions/A/UIKitCore.tbd",
        "System/Library/PrivateFrameworks/UIKitCore.framework/UIKitCore.tbd",
    ] {
        let tp = sdk_dir.join(rel);
        if tp.is_file() && !fs::symlink_metadata(&tp)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false) {
            if let Ok(ttxt) = read_text_lossy(&tp) {
                let to_add: Vec<&str> = VISIONOS_UIKIT_CLASSES
                    .iter()
                    .copied()
                    .filter(|c| !ttxt.contains(c))
                    .collect();
                if !to_add.is_empty() {
                    if let Some(ridx) = ttxt.rfind("objc-classes:") {
                        if let Some(rel_b) = ttxt[ridx..].find("[ ") {
                            let bidx = ridx + rel_b + 2;
                            let mut patched = String::with_capacity(ttxt.len() + 256);
                            patched.push_str(&ttxt[..bidx]);
                            patched.push_str(&to_add.join(", "));
                            patched.push_str(", ");
                            patched.push_str(&ttxt[bidx..]);
                            write_lf_text(&tp, &patched)?;
                        
                        }
                    }
                }
            
            }
        }
    }

    // Inject visionOS SwiftUI & _RealityKit_SwiftUI TBD symbols
    let sui_tbd = sdk_dir.join("System/Library/Frameworks/SwiftUI.framework/SwiftUI.tbd");
    if sui_tbd.is_file() {
        if let Ok(sui_txt) = read_text_lossy(&sui_tbd) {
            let missing: Vec<String> = VISIONOS_SWIFTUI_TBD_SYMBOLS
                .iter()
                .filter(|&&s| !sui_txt.contains(s))
                .map(|&s| format!("'{s}'"))
                .collect();
            if !missing.is_empty() && sui_txt.contains("symbols:         [ ") {
                let inj = format!("symbols:         [ {}, ", missing.join(", "));
                let updated = sui_txt.replacen("symbols:         [ ", &inj, 1);
                write_lf_text(&sui_tbd, &updated)?;
            }
        
        }
    }
    let rk_tbd = sdk_dir.join(
        "System/Library/Frameworks/_RealityKit_SwiftUI.framework/_RealityKit_SwiftUI.tbd",
    );
    if rk_tbd.is_file() {
        if let Ok(rk_txt) = read_text_lossy(&rk_tbd) {
            let missing: Vec<String> = VISIONOS_REALITYVIEW_TBD_SYMBOLS
                .iter()
                .filter(|&&s| !rk_txt.contains(s))
                .map(|&s| format!("'{s}'"))
                .collect();
            if !missing.is_empty() && rk_txt.contains("symbols:         [ ") {
                let inj = format!("symbols:         [ {}, ", missing.join(", "));
                let updated = rk_txt.replacen("symbols:         [ ", &inj, 1);
                write_lf_text(&rk_tbd, &updated)?;
            }
        
        }
    }
    Ok(())
}

/// F25: Bridge umbrella subframework headers ONLY for `CoreServices` (never `ApplicationServices`).
fn bridge_umbrella_subframework_headers(sdk_dir: &Path, flat_mode: bool) -> std::io::Result<()> {
    let fdir = sdk_dir.join("System/Library/Frameworks");
    if !fdir.is_dir() {
        return Ok(());
    }
    for umbrella_name in ["CoreServices"] {
        let umb = fdir.join(format!("{umbrella_name}.framework"));
        let sub_fws_dir = umb.join("Frameworks");
        let umb_hdrs = umb.join("Headers");
        if !sub_fws_dir.is_dir() || !umb_hdrs.exists() {
            continue;
        }
        materialize_dir_if_symlink(&umb_hdrs, sdk_dir, flat_mode)?;
        let Ok(sub_rd) = fs::read_dir(&sub_fws_dir) else {
            continue;
        };
        let mut sub_fws: Vec<PathBuf> = sub_rd
            .filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| {
                p.file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|n| n.ends_with(".framework"))
            })
            .collect();
        sub_fws.sort();
        for sub_fw in sub_fws {
            let sh_dir = sub_fw.join("Headers");
            if !sh_dir.is_dir() {
                continue;
            }
            let Ok(h_rd) = fs::read_dir(&sh_dir) else {
                continue;
            };
            let mut hfiles: Vec<PathBuf> = h_rd
                .filter_map(|e| e.ok().map(|x| x.path()))
                .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("h"))
                .collect();
            hfiles.sort();
            for hf in hfiles {
                let Some(fname) = hf.file_name() else {
                    continue;
                };
                let dst_hf = umb_hdrs.join(fname);
                if fs::symlink_metadata(&dst_hf).is_ok() {
                    continue;
                }
                let Ok(resolved) = resolve_path_with_fallback(&hf, None) else {
                    continue;
                };
                if !flat_mode
                    && create_symlink_file_or_dir(&resolved, &dst_hf).is_ok() {
                        continue;
                    }
                let _ = hardlink_or_copy(&resolved, &dst_hf);
            }
        }
    }
    Ok(())
}

fn link_subframeworks(sdk_dir: &Path, flat_mode: bool) -> std::io::Result<()> {
    let sub_dir = sdk_dir.join("System/Library/SubFrameworks");
    let fw_dir = sdk_dir.join("System/Library/Frameworks");
    if !sub_dir.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(&fw_dir)?;
    let Ok(rd) = fs::read_dir(&sub_dir) else {
        return Ok(());
    };
    let mut entries: Vec<_> = rd.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry.file_name();
        if !name.to_string_lossy().ends_with(".framework") {
            continue;
        }
        let dst = fw_dir.join(&name);
        if fs::symlink_metadata(&dst).is_ok() {
            continue;
        }
        if !flat_mode {
            let rel_target = Path::new("..").join("SubFrameworks").join(&name);
            if create_symlink_file_or_dir(&rel_target, &dst).is_ok() {
                continue;
            }
        }
        if entry.path().is_dir() {
            copy_dir_flat(&entry.path(), &dst)?;
        }
    }
    Ok(())
}

/// F25 hard cleanup pass: remove entire PRUNE_ENTIRE_MACOS_ONLY_FRAMEWORKS and
/// delete ALL `.tbd` (including `Versions/*/*.tbd`) and `Modules/` (including `Versions/*/Modules`)
/// inside every framework in `MACOS_ONLY_FRAMEWORKS`.
fn enforce_f25_macos_only_framework_cleanup(sdk_dir: &Path, llvm_sys: &str) -> std::io::Result<()> {
    for rel in [
        "System/Library/Frameworks",
        "System/Library/SubFrameworks",
        "System/Library/PrivateFrameworks",
    ] {
        let fdir = sdk_dir.join(rel);
        if !fdir.is_dir() {
            continue;
        }
        let Ok(rd) = fs::read_dir(&fdir) else {
            continue;
        };
        for entry in rd.filter_map(|e| e.ok()) {
            let name = entry.file_name();
            let Some(name_s) = name.to_str() else {
                continue;
            };
            let Some(stem) = name_s.strip_suffix(".framework") else {
                continue;
            };
            let fw_path = entry.path();
            if is_prune_entire_macos_only_framework(stem) {
                let _ = remove_path_any(&fw_path);
                continue;
            }
            if is_macos_only_framework(stem) {
                // Remove Modules & Versions/*/Modules
                let _ = remove_path_any(&fw_path.join("Modules"));
                if let Ok(vrd) = fs::read_dir(fw_path.join("Versions")) {
                    for ve in vrd.filter_map(|e| e.ok()) {
                        let _ = remove_path_any(&ve.path().join("Modules"));
                    }
                }
                // Remove ALL .tbd files anywhere under this macOS-only framework
                let to_remove: Vec<PathBuf> = WalkDir::new(&fw_path)
                    .follow_links(false)
                    .into_iter()
                    .filter_map(|e| e.ok())
                    .filter(|e| {
                        let nm = e.file_name().to_string_lossy();
                        nm.ends_with(".tbd") || nm == "Modules"
                    })
                    .map(|e| e.into_path())
                    .collect();
                for p in to_remove {
                    let _ = remove_path_any(&p);
                }
            }
        }
    }

    let usr_swift = sdk_dir.join("usr/lib/swift");
    if usr_swift.is_dir() {
        if let Ok(rd) = fs::read_dir(&usr_swift) {
            for ent in rd.filter_map(|e| e.ok()) {
                let nm = ent.file_name();
                let s = nm.to_string_lossy();
                let drop_item = s == "AppKit.swiftmodule"
                    || s.ends_with("_AppKit.swiftmodule")
                    || s == "libswiftAppKit.tbd"
                    || s.strip_suffix(".swiftmodule")
                        .is_some_and(is_macos_only_framework)
                    || s.strip_prefix("libswift")
                        .and_then(|r| r.strip_suffix(".tbd"))
                        .is_some_and(is_macos_only_framework);
                if drop_item {
                    let _ = remove_path_any(&ent.path());
                }
            }
        
        }
    }

    if matches!(llvm_sys, "watchos" | "tvos") {
        let omits: &[&str] = if llvm_sys == "watchos" {
            &["FileProvider", "AVKit", "_AVKit_SwiftUI"]
        } else {
            &["FileProvider"]
        };
        for &omit_fw in omits {
            let fw_p = sdk_dir.join(format!("System/Library/Frameworks/{omit_fw}.framework"));
            if fw_p.is_dir() {
                for suf in [".swiftmodule", ".swiftcrossimport"] {
                    let _ = remove_path_any(&fw_p.join(format!("Modules/{omit_fw}{suf}")));
                    if let Ok(vrd) = fs::read_dir(fw_p.join("Versions")) {
                        for ve in vrd.filter_map(|e| e.ok()) {
                            let _ =
                                remove_path_any(&ve.path().join(format!("Modules/{omit_fw}{suf}")));
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn relax_embedded_c_unavailability(
    sdk_dir: &Path,
    llvm_sys: &str,
    flat_mode: bool,
) -> std::io::Result<()> {
    if !matches!(llvm_sys, "watchos" | "tvos") {
        return Ok(());
    }
    let inc = sdk_dir.join("usr/include");
    if inc.exists() || fs::symlink_metadata(&inc).is_ok() {
        materialize_dir_if_symlink(&inc, sdk_dir, flat_mode)?;
        let intro_ver = if llvm_sys == "watchos" { "2.0" } else { "9.0" };
        let avail_int = inc.join("AvailabilityInternal.h");
        if avail_int.exists() {
            if let Ok(resolved) = resolve_path_with_fallback(&avail_int, None) {
                if let Ok(raw) = read_text_lossy(&resolved) {
                    let updated = raw
                        .replace(
                            &format!("{llvm_sys},unavailable"),
                            &format!("{llvm_sys},introduced={intro_ver}"),
                        )
                        .replace(
                            &format!("{llvm_sys},introduced=x,deprecated=y,obsoleted=z"),
                            &format!("{llvm_sys},introduced=x,deprecated=y"),
                        );
                    if updated != raw {
                        write_lf_text(&avail_int, &updated)?;
                    }
                
                }
            }
        }
        let avail_h = inc.join("Availability.h");
        if avail_h.exists() {
            if let Ok(resolved) = resolve_path_with_fallback(&avail_h, None) {
                if let Ok(raw) = read_text_lossy(&resolved) {
                    let updated =
                        raw.replace(&format!("__OS_AVAILABILITY({llvm_sys},unavailable)"), "");
                    if updated != raw {
                        write_lf_text(&avail_h, &updated)?;
                    }
                
                }
            }
        }
    }

    if llvm_sys == "tvos" {
        let utp_h =
            sdk_dir.join("System/Library/Frameworks/UIKit.framework/Headers/UITargetedPreview.h");
        if utp_h.exists() {
            if let Ok(resolved) = resolve_path_with_fallback(&utp_h, None) {
                if let Ok(raw) = read_text_lossy(&resolved) {
                    let upd = raw.replace("tvos(17.0)", "tvos(13.0)");
                    if upd != raw {
                        if let Some(p) = utp_h.parent() {
                            materialize_dir_if_symlink(p, sdk_dir, flat_mode)?;
                        }
                        write_lf_text(&utp_h, &upd)?;
                    }
                
                }
            }
        }
        let avp_add = sdk_dir.join(
            "System/Library/Frameworks/AVKit.framework/Headers/AVPlayerItem+AVKitAdditions.h",
        );
        if avp_add.exists() {
            if let Ok(resolved) = resolve_path_with_fallback(&avp_add, None) {
                if let Ok(raw) = read_text_lossy(&resolved) {
                    let upd = raw
                        .replace(
                            "API_AVAILABLE(ios(12.2), visionos(1.0))",
                            "API_AVAILABLE(ios(12.2), tvos(9.0), visionos(1.0))",
                        )
                        .replace(
                            "API_AVAILABLE(ios(16.0), visionos(1.0))",
                            "API_AVAILABLE(ios(16.0), tvos(9.0), visionos(1.0))",
                        );
                    if let Some(parent) = avp_add.parent() {
                        materialize_dir_if_symlink(parent, sdk_dir, flat_mode)?;
                        if upd != raw {
                            write_lf_text(&avp_add, &upd)?;
                        }
                        let avp_tv_h = parent.join("AVPlayerItem.h");
                        if !avp_tv_h.exists() {
                            write_lf_text(
                                &avp_tv_h,
                                "#import <AVKit/AVPlayerItem+AVKitAdditions.h>\n",
                            )?;
                        }
                    }
                
                }
            }
        }
    }

    let wcs_hdr =
        sdk_dir.join("System/Library/Frameworks/WatchConnectivity.framework/Headers/WCSession.h");
    if wcs_hdr.exists() {
        if let Ok(resolved) = resolve_path_with_fallback(&wcs_hdr, None) {
            if let Ok(raw) = read_text_lossy(&resolved) {
                let target_wcs = "- (void)sessionDidBecomeInactive:(WCSession *)session";
                if raw.contains(target_wcs)
                    && !raw.contains("@optional\n- (void)sessionDidBecomeInactive:")
                {
                    if let Some(p) = wcs_hdr.parent() {
                        materialize_dir_if_symlink(p, sdk_dir, flat_mode)?;
                    }
                    let upd = raw.replacen(target_wcs, &format!("@optional\n{target_wcs}"), 1);
                    write_lf_text(&wcs_hdr, &upd)?;
                }
            
            }
        }
    }
    Ok(())
}

fn prune_duplicate_usr_swiftmodules(sdk_dir: &Path) -> std::io::Result<()> {
    let mut fw_stems: HashSet<String> = HashSet::new();
    for base_rel in ["System/Library/Frameworks", "System/Library/SubFrameworks"] {
        let base = sdk_dir.join(base_rel);
        if !base.is_dir() {
            continue;
        }
        if let Ok(rd) = fs::read_dir(&base) {
            for ent in rd.filter_map(|e| e.ok()) {
                let nm = ent.file_name();
                let Some(ns) = nm.to_str() else { continue };
                let Some(stem) = ns.strip_suffix(".framework") else {
                    continue;
                };
                let fw = ent.path();
                let mut has_mod = fs::symlink_metadata(
                    fw.join(format!("Modules/{stem}.swiftmodule")),
                )
                .is_ok();
                if !has_mod {
                    if let Ok(vrd) = fs::read_dir(fw.join("Versions")) {
                        for ve in vrd.filter_map(|e| e.ok()) {
                            if fs::symlink_metadata(
                                ve.path().join(format!("Modules/{stem}.swiftmodule")),
                            )
                            .is_ok()
                            {
                                has_mod = true;
                                break;
                            }
                        }
                    
                    }
                }
                if has_mod {
                    fw_stems.insert(stem.to_string());
                }
            }
        }
    }
    if fw_stems.is_empty() {
        return Ok(());
    }

    let usr_swift = sdk_dir.join("usr/lib/swift");
    if usr_swift.is_dir() {
        if let Ok(rd) = fs::read_dir(&usr_swift) {
            for ent in rd.filter_map(|e| e.ok()) {
                let nm = ent.file_name();
                if let Some(stem) = nm.to_str().and_then(|s| s.strip_suffix(".swiftmodule")) {
                    if fw_stems.contains(stem) {
                        let _ = remove_path_any(&ent.path());
                    
                    }
                }
            }
        
        }
    }

    let priv_dir = sdk_dir.join("System/Library/PrivateFrameworks");
    if priv_dir.is_dir() {
        let matches: Vec<PathBuf> = WalkDir::new(&priv_dir)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_str()
                    .and_then(|s| s.strip_suffix(".swiftmodule"))
                    .is_some_and(|stem| fw_stems.contains(stem))
            })
            .map(|e| e.into_path())
            .collect();
        for p in matches {
            let _ = remove_path_any(&p);
        }
    }
    Ok(())
}

fn mirror_runtime_swift_support(
    runtime_swift_root: &Path,
    sdk_dir: &Path,
    platform: &str,
    flat_mode: bool,
) -> std::io::Result<()> {
    if !runtime_swift_root.is_dir() {
        return Ok(());
    }
    let rt_root_canon = resolve_path_with_fallback(runtime_swift_root, None)
        .unwrap_or_else(|_| lex_normalize_path(runtime_swift_root));
    let dst_swift = sdk_dir.join("usr/lib/swift");
    fs::create_dir_all(&dst_swift)?;

    let mirror_one = |src: &Path, dst: &Path, overwrite: bool| -> std::io::Result<()> {
        let mut local_map: HashMap<PathBuf, RawVirtualItem> = HashMap::new();
        let mut active_dirs: HashSet<PathBuf> = HashSet::new();
        collect_tree_into_map(
            src,
            Path::new(""),
            flat_mode,
            overwrite,
            &mut local_map,
            None,
            Some(&rt_root_canon),
            &mut active_dirs,
        );
        for (rel, item) in local_map {
            let target = dst.join(&rel);
            if !overwrite && fs::symlink_metadata(&target).is_ok() {
                continue;
            }
            if let Some(p) = target.parent() {
                fs::create_dir_all(p)?;
            }
            match item {
                RawVirtualItem::Tbd(sp, _) => {
                    if let Ok(raw) = read_text_lossy(&sp) {
                        write_lf_text(&target, &rewrite_tbd_for_ios(&raw))?;
                    }
                }
                RawVirtualItem::File(sp) => {
                    if flat_mode {
                        hardlink_or_copy(&sp, &target)?;
                    } else {
                        let _ = create_symlink_file_or_dir(&sp, &target)
                            .or_else(|_| hardlink_or_copy(&sp, &target));
                    }
                }
                RawVirtualItem::IntraSymlink(lt) => {
                    let _ = create_symlink_file_or_dir(&lt, &target);
                }
            }
        }
        Ok(())
    };

    for name in ["shims", "clang", "bridging", "swiftToCxx"] {
        let src_entry = runtime_swift_root.join(name);
        let dst_entry = dst_swift.join(name);
        if src_entry.is_dir() {
            mirror_one(&src_entry, &dst_entry, false)?;
        } else if src_entry.is_file() && fs::symlink_metadata(&dst_entry).is_err() {
            if flat_mode {
                hardlink_or_copy(&src_entry, &dst_entry)?;
            } else {
                let _ = create_symlink_file_or_dir(&src_entry, &dst_entry);
            }
        }
    }

    if let Ok(rd) = fs::read_dir(runtime_swift_root) {
        let mut dirs: Vec<PathBuf> = rd
            .filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| {
                p.is_dir()
                    && p.file_name()
                        .and_then(|s| s.to_str())
                        .is_some_and(|n| n.ends_with(".swiftmodule"))
            })
            .collect();
        dirs.sort();
        for d in dirs {
            if let Some(nm) = d.file_name() {
                mirror_one(&d, &dst_swift.join(nm), false)?;
            }
        }
    }

    let plat_dir = runtime_swift_root.join(platform);
    if plat_dir.is_dir() {
        mirror_one(&plat_dir, &dst_swift, true)?;
    }
    Ok(())
}

fn pick_swiftinterface_source(
    swiftmod_dir: &Path,
    out_arch: &str,
    allow_macos_fallback: bool,
) -> Option<PathBuf> {
    let (macabi_order, macos_order, ios_order): (&[&str], &[&str], &[&str]) = if out_arch == "x86_64"
    {
        (
            &[
                "x86_64-apple-ios-macabi.swiftinterface",
                "arm64-apple-ios-macabi.swiftinterface",
                "arm64e-apple-ios-macabi.swiftinterface",
            ],
            &[
                "x86_64-apple-macos.swiftinterface",
                "arm64-apple-macos.swiftinterface",
            ],
            &[
                "x86_64-apple-ios-simulator.swiftinterface",
                "arm64-apple-ios-simulator.swiftinterface",
                "arm64-apple-ios.swiftinterface",
            ],
        )
    } else {
        (
            &[
                "arm64e-apple-ios-macabi.swiftinterface",
                "arm64-apple-ios-macabi.swiftinterface",
                "arm64e.x1-apple-ios-macabi.swiftinterface",
            ],
            &[
                "arm64e-apple-macos.swiftinterface",
                "arm64-apple-macos.swiftinterface",
                "arm64e.x1-apple-macos.swiftinterface",
            ],
            &[
                "arm64e-apple-ios.swiftinterface",
                "arm64-apple-ios.swiftinterface",
            ],
        )
    };

    for &name in macabi_order {
        let cand = swiftmod_dir.join(name);
        if fs::symlink_metadata(&cand).is_ok() {
            return Some(cand);
        }
    }

    if let Ok(rd) = fs::read_dir(swiftmod_dir) {
        let mut cands: Vec<PathBuf> = rd
            .filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| {
                p.file_name().and_then(|s| s.to_str()).is_some_and(|n| {
                    n.ends_with("-ios-macabi.swiftinterface") && !n.contains(".private.")
                })
            })
            .collect();
        cands.sort();
        if let Some(first) = cands.into_iter().next() {
            return Some(first);
        }
    }

    if allow_macos_fallback {
        for &name in macos_order {
            let cand = swiftmod_dir.join(name);
            if fs::symlink_metadata(&cand).is_ok() {
                return Some(cand);
            }
        }
    }

    for &name in ios_order {
        let cand = swiftmod_dir.join(name);
        if fs::symlink_metadata(&cand).is_ok() {
            return Some(cand);
        }
    }
    None
}

fn framework_stem_for_path(swiftmod_dir: &Path) -> String {
    for anc in swiftmod_dir.ancestors() {
        if let Some(name) = anc.file_name().and_then(|s| s.to_str()) {
            if let Some(stem) = name.strip_suffix(".framework") {
                return stem.to_string();
            
            }
        }
    }
    String::new()
}

type SwiftBodyCacheKey = (PathBuf, &'static str, &'static str, String, String);

fn synthesize_swiftinterfaces_for_sdk(
    sdk_dir: &Path,
    spec: &PlatformSpec,
    os_ver: &str,
    cache: &HashMap<PathBuf, Arc<String>>,
    body_cache: &RwLock<HashMap<SwiftBodyCacheKey, Arc<std::sync::OnceLock<String>>>>,
) -> u64 {
    let targets: Vec<(&str, String)> = if spec.is_sim {
        vec![
            (
                "arm64",
                format!("arm64-apple-{}-simulator.swiftinterface", spec.llvm_sys),
            ),
            (
                "x86_64",
                format!("x86_64-apple-{}-simulator.swiftinterface", spec.llvm_sys),
            ),
        ]
    } else {
        vec![
            (
                "arm64",
                format!("arm64-apple-{}.swiftinterface", spec.llvm_sys),
            ),
            (
                "arm64e",
                format!("arm64e-apple-{}.swiftinterface", spec.llvm_sys),
            ),
        ]
    };

    let keep_names: HashSet<String> = targets.iter().map(|(_, n)| n.clone()).collect();
    let sdk_root = resolve_path_with_fallback(sdk_dir, None)
        .unwrap_or_else(|_| lex_normalize_path(sdk_dir));
    let roots = [
        (sdk_dir.join("System/Library/Frameworks"), false),
        (sdk_dir.join("System/Library/PrivateFrameworks"), false),
        (sdk_dir.join("System/Library/SubFrameworks"), false),
        (sdk_dir.join("usr/lib/swift"), true),
    ];

    let mut swiftmods: Vec<(PathBuf, String, bool)> = Vec::new();
    let mut visited: HashSet<PathBuf> = HashSet::new();

    for (root, in_usr_lib_swift) in roots {
        if !root.is_dir() {
            continue;
        }
        let mut stack = vec![root];
        while let Some(cur) = stack.pop() {
            let Ok(rd) = fs::read_dir(&cur) else {
                continue;
            };
            let mut entries: Vec<_> = rd.filter_map(|e| e.ok()).collect();
            entries.sort_by_key(|e| e.file_name());
            for ent in entries {
                let dname = ent.file_name();
                let cand = ent.path();
                if dname.to_string_lossy().ends_with(".swiftmodule") {
                    let Ok(resolved_mod) = resolve_path_with_fallback(&cand, Some(&sdk_root)) else {
                        continue;
                    };
                    if !resolved_mod.is_dir()
                        || !path_is_within_root(&resolved_mod, &sdk_root)
                        || !visited.insert(resolved_mod.clone())
                    {
                        continue;
                    }
                    let fw_stem = if in_usr_lib_swift {
                        String::new()
                    } else {
                        framework_stem_for_path(&cand)
                    };
                    swiftmods.push((resolved_mod, fw_stem, in_usr_lib_swift));
                } else {
                    if let Ok(meta) = fs::symlink_metadata(&cand) {                    if meta.is_dir() && !meta.file_type().is_symlink() {
                        stack.push(cand);
                    
                    }
                    }
                }
            }
        }
    }

    let written = AtomicU64::new(0);
    #[cfg(not(target_arch = "wasm32"))]
    let sw_iter = swiftmods.par_iter();
    #[cfg(target_arch = "wasm32")]
    let sw_iter = swiftmods.iter();
    sw_iter.for_each(|(resolved_mod, fw_stem, in_usr_lib_swift)| {
        let allow_macos = *in_usr_lib_swift || !is_macos_only_framework(fw_stem);
        // Read needed sources before writing/deleting leftovers (singleflight OnceLock eliminates
        // thundering-herd duplicate AST passes between concurrent Device & Simulator SDK threads!)
        let mut to_write: Vec<(PathBuf, Arc<std::sync::OnceLock<String>>, Option<String>)> =
            Vec::with_capacity(targets.len());
        for (out_arch, out_name) in &targets {
            let Some(src) = pick_swiftinterface_source(resolved_mod, out_arch, allow_macos) else {
                continue;
            };
            let Ok(resolved_src) = resolve_path_with_fallback(&src, None) else {
                continue;
            };
            let rel_src = resolved_src
                .strip_prefix(&sdk_root)
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|_| resolved_src.clone());
            let key: SwiftBodyCacheKey = (
                rel_src.clone(),
                spec.llvm_sys,
                spec.avail_os,
                os_ver.to_string(),
                fw_stem.clone(),
            );
            let cell: Arc<std::sync::OnceLock<String>> = if let Some(existing) = body_cache
                .read()
                .ok()
                .and_then(|g| g.get(&key).cloned())
            {
                existing
            } else if let Ok(mut g) = body_cache.write() {
                Arc::clone(g.entry(key).or_insert_with(|| Arc::new(std::sync::OnceLock::new())))
            } else {
                Arc::new(std::sync::OnceLock::new())
            };

            if cell.get().is_none() {
                let owned_fallback;
                let raw_opt: Option<&str> =
                    if let Some(cached) = cache.get(&rel_src).or_else(|| cache.get(&resolved_src)) {
                        Some(cached.as_str())
                    } else if let Ok(txt) = read_text_lossy(&resolved_src) {
                        owned_fallback = txt;
                        Some(&owned_fallback)
                    } else {
                        None
                    };
                let Some(raw_ref) = raw_opt else {
                    continue;
                };
                let _ = cell.get_or_init(|| {
                    rewrite_swiftinterface_for_ios(
                        raw_ref,
                        "arm64",
                        os_ver,
                        false,
                        "13.0",
                        spec.llvm_sys,
                        spec.avail_os,
                        fw_stem,
                    )
                });
            }
            let Some(canonical_str) = cell.get() else {
                continue;
            };
            let custom = if *out_arch == "arm64" && !spec.is_sim {
                None
            } else {
                Some(retarget_swiftinterface_flags_only(
                    canonical_str.as_str(),
                    out_arch,
                    os_ver,
                    spec.is_sim,
                    "13.0",
                    spec.llvm_sys,
                ))
            };
            to_write.push((resolved_mod.join(out_name), cell, custom));
        }

        for (dst, cell, custom) in to_write {
            let body_str = match custom.as_deref() {
                Some(s) => s,
                None => cell.get().map(|s| s.as_str()).unwrap_or(""),
            };
            let _ = fs::remove_file(&dst);
            if fs::write(&dst, body_str.as_bytes()).is_ok() {
                written.fetch_add(1, Ordering::Relaxed);
            }
        }

        if let Ok(rd) = fs::read_dir(resolved_mod) {
            for ent in rd.filter_map(|e| e.ok()) {
                let lname = ent.file_name().to_string_lossy().into_owned();
                if keep_names.contains(&lname) {
                    continue;
                }
                if lname.ends_with(".swiftinterface") || lname.starts_with("arm64e.x1-") {
                    let _ = remove_path_any(&ent.path());
                }
            }
        }
    });

    written.load(Ordering::Relaxed)
}

fn reexport_coreaudio_in_audio_swiftinterfaces(sdk_dir: &Path) -> u64 {
    let ca_dir = sdk_dir.join("usr/lib/swift/CoreAudio.swiftmodule");
    if !ca_dir.is_dir() {
        return 0;
    }
    let mut patched = 0u64;
    for fw in [
        "AVFAudio",
        "AVFoundation",
        "AudioToolbox",
        "CoreMedia",
        "CoreAudioTypes",
    ] {
        let cands = [
            sdk_dir.join(format!(
                "System/Library/Frameworks/{fw}.framework/Modules/{fw}.swiftmodule"
            )),
            sdk_dir.join(format!(
                "System/Library/PrivateFrameworks/{fw}.framework/Modules/{fw}.swiftmodule"
            )),
            sdk_dir.join(format!("usr/lib/swift/{fw}.swiftmodule")),
        ];
        for sm_dir in cands {
            if !sm_dir.is_dir() {
                continue;
            }
            let Ok(rd) = fs::read_dir(&sm_dir) else {
                continue;
            };
            let mut sifs: Vec<PathBuf> = Vec::new();
            for ent in rd.filter_map(|e| e.ok()) {
                let p = ent.path();
                let lname = ent.file_name().to_string_lossy().into_owned();
                if lname.ends_with(".swiftmodule") {
                    if let Ok(meta) = fs::symlink_metadata(&p) {
                        if meta.is_file() || meta.file_type().is_symlink() {
                            let _ = fs::remove_file(&p);
                        
                        }
                    }
                } else if lname.ends_with(".swiftinterface") {
                    sifs.push(p);
                }
            }
            sifs.sort();
            for sif in sifs {
                let Ok(txt) = read_text_lossy(&sif) else {
                    continue;
                };
                let normalized = txt.replace("\r\n", "\n").replace('\r', "\n");
                if !normalized.contains("@_exported import CoreAudio")
                    && normalized.contains("import Swift\n")
                {
                    let updated = normalized.replacen(
                        "import Swift\n",
                        "import Swift\n@_exported import CoreAudio\n",
                        1,
                    );
                    if write_lf_text(&sif, &updated).is_ok() {
                        patched += 1;
                    }
                }
            }
        }
    }
    patched
}

fn ensure_usr_lib_swift_tbds_rewritten(sdk_dir: &Path) -> u64 {
    let swift_dir = sdk_dir.join("usr/lib/swift");
    if !swift_dir.is_dir() {
        return 0;
    }
    let Ok(rd) = fs::read_dir(&swift_dir) else {
        return 0;
    };
    let mut count = 0u64;
    for ent in rd.filter_map(|e| e.ok()) {
        let nm = ent.file_name();
        let s = nm.to_string_lossy();
        if !s.starts_with("libswift") || !s.ends_with(".tbd") {
            continue;
        }
        let tbd = ent.path();
        let Ok(resolved) = resolve_path_with_fallback(&tbd, None) else {
            continue;
        };
        if !resolved.is_file() {
            continue;
        }
        let Ok(orig) = read_text_lossy(&resolved) else {
            continue;
        };
        let updated = rewrite_tbd_for_ios(&orig);
        if (updated != orig || orig.contains('\r'))
            && write_lf_text(&tbd, &updated).is_ok() {
                count += 1;
            }
    }
    count
}

/// Remove any dangling symlinks left behind after F25 `.tbd`/`Modules`
/// pruning or lazy directory creation (for example `Versions/Current -> A`
/// when `Versions/A/` only contained skipped macOS-only `.tbd` files).
/// Runs up to 4 passes until fixed point so chained symlinks also converge.
fn prune_broken_symlinks(sdk_dir: &Path) -> u64 {
    #[cfg(unix)]
    {
        let mut total_removed = 0u64;
        for _ in 0..4 {
            let broken: Vec<PathBuf> = WalkDir::new(sdk_dir)
                .follow_links(false)
                .into_iter()
                .filter_map(|e| e.ok())
                .filter(|e| e.path_is_symlink() && !e.path().exists())
                .map(|e| e.into_path())
                .collect();
            if broken.is_empty() {
                break;
            }
            let mut pass_removed = 0u64;
            for p in broken {
                if fs::remove_file(&p).is_ok() {
                    pass_removed += 1;
                }
            }
            total_removed += pass_removed;
            if pass_removed == 0 {
                break;
            }
        }
        total_removed
    }
    #[cfg(not(unix))]
    {
        let _ = sdk_dir;
        0
    }
}

fn write_sdk_settings_json(
    sdk_dir: &Path,
    spec: &PlatformSpec,
    os_ver: &str,
    deploy_target: &str,
) -> std::io::Result<()> {
    let archs: Vec<&str> = if spec.is_sim {
        vec!["arm64", "x86_64"]
    } else {
        vec!["arm64", "arm64e"]
    };
    let mut valid_targets: BTreeSet<String> = BTreeSet::new();
    valid_targets.insert(spec.min_deploy.to_string());
    valid_targets.insert(deploy_target.to_string());
    valid_targets.insert(os_ver.to_string());
    let valid_vec: Vec<String> = valid_targets.into_iter().collect();

    let target_cfg = json!({
        "Archs": archs,
        "DefaultDeploymentTarget": deploy_target,
        "LLVMTargetTripleVendor": "apple",
        "LLVMTargetTripleSys": spec.llvm_sys,
        "LLVMTargetTripleEnvironment": if spec.is_sim { "simulator" } else { "" },
        "MinimumDeploymentTarget": spec.min_deploy,
        "MaximumDeploymentTarget": os_ver,
        "ValidDeploymentTargets": valid_vec,
    });

    let mut supported_targets = Map::new();
    supported_targets.insert(spec.plat_name.to_string(), target_cfg);

    let mut default_props = Map::new();
    default_props.insert(
        "PLATFORM_NAME".to_string(),
        Value::String(spec.plat_name.to_string()),
    );
    default_props.insert(
        spec.deploy_key.to_string(),
        Value::String(deploy_target.to_string()),
    );

    let mut settings = Map::new();
    settings.insert(
        "CanonicalName".to_string(),
        Value::String(format!("{}{os_ver}", spec.plat_name)),
    );
    settings.insert(
        "DisplayName".to_string(),
        Value::String(format!("{} {os_ver}", spec.display_prefix)),
    );
    settings.insert("IsBaseSDK".to_string(), Value::String("YES".to_string()));
    settings.insert(
        "MinimalDisplayName".to_string(),
        Value::String(os_ver.to_string()),
    );
    settings.insert(
        "MaximumDeploymentTarget".to_string(),
        Value::String(os_ver.to_string()),
    );
    settings.insert("Version".to_string(), Value::String(os_ver.to_string()));
    settings.insert("DefaultProperties".to_string(), Value::Object(default_props));
    settings.insert(
        "SupportedTargets".to_string(),
        Value::Object(supported_targets),
    );

    if spec.llvm_sys == "watchos" {
        let mut ios_to_w = Map::new();
        let mut w_to_ios = Map::new();
        for (k, v) in [
            ("11.0", "4.0"),
            ("12.0", "5.0"),
            ("13.0", "6.0"),
            ("14.0", "7.0"),
            ("15.0", "8.0"),
            ("16.0", "9.0"),
            ("17.0", "10.0"),
            ("18.0", "11.0"),
            ("26.0", "26.0"),
            ("27.0", "27.0"),
            (os_ver, os_ver),
        ] {
            ios_to_w.insert(k.to_string(), Value::String(v.to_string()));
            w_to_ios.insert(v.to_string(), Value::String(k.to_string()));
        }
        settings.insert(
            "VersionMap".to_string(),
            json!({
                "iOS_watchOS": ios_to_w,
                "watchOS_iOS": w_to_ios,
            }),
        );
    } else if spec.llvm_sys == "tvos" {
        let mut ios_to_tv = Map::new();
        for m in [12, 13, 14, 15, 16, 17, 18, 26, 27] {
            let v = format!("{m}.0");
            ios_to_tv.insert(v.clone(), Value::String(v));
        }
        ios_to_tv.insert(os_ver.to_string(), Value::String(os_ver.to_string()));
        settings.insert(
            "VersionMap".to_string(),
            json!({
                "iOS_tvOS": ios_to_tv,
                "tvOS_iOS": ios_to_tv,
            }),
        );
    } else if spec.llvm_sys == "xros" {
        let mut ios_to_xr = Map::new();
        for (k, v) in [
            ("13.0", "1.0"),
            ("14.0", "1.0"),
            ("15.0", "1.0"),
            ("16.0", "1.0"),
            ("17.0", "1.0"),
            ("17.1", "1.0"),
            ("17.4", "1.1"),
            ("18.0", "2.0"),
            ("26.0", "26.0"),
            ("27.0", "27.0"),
            (os_ver, os_ver),
        ] {
            ios_to_xr.insert(k.to_string(), Value::String(v.to_string()));
        }
        let mut xr_to_ios = Map::new();
        for (k, v) in [
            ("1.0", "17.1"),
            ("1.1", "17.4"),
            ("2.0", "18.0"),
            ("26.0", "26.0"),
            ("27.0", "27.0"),
            (os_ver, os_ver),
        ] {
            xr_to_ios.insert(k.to_string(), Value::String(v.to_string()));
        }
        settings.insert(
            "VersionMap".to_string(),
            json!({
                "iOS_visionOS": ios_to_xr,
                "visionOS_iOS": xr_to_ios,
                "iOS_xrOS": ios_to_xr,
                "xrOS_iOS": xr_to_ios,
            }),
        );
    }

    let mut body = serde_json::to_string_pretty(&Value::Object(settings))
        .map_err(std::io::Error::other)?;
    body.push('\n');
    write_lf_text(&sdk_dir.join("SDKSettings.json"), &body)
}

fn deploy_for_spec(cfg: &SynthSdksConfig, spec: &PlatformSpec) -> String {
    if let Some(ref ov) = cfg.deploy_override {
        if !ov.trim().is_empty() {
            return ov.trim().to_string();
        
        }
    }
    match spec.llvm_sys {
        "ios" => cfg.ios_deploy.clone(),
        "watchos" => cfg.watchos_deploy.clone(),
        "tvos" => cfg.tvos_deploy.clone(),
        "xros" => cfg.visionos_deploy.clone(),
        _ => spec.default_deploy.to_string(),
    }
}

fn ensure_shared_cas_pool(
    root_dir: &Path,
    index: &SharedSourceIndex,
    flat_mode: bool,
    force: bool,
) -> Option<PathBuf> {
    let pool_dir = root_dir.join(".sdk-shared-pool");
    let marker = pool_dir.join(".apple_cross_pool_marker");
    let flat_suffix = if flat_mode { "flat=1\n" } else { "" };
    let expected = format!(
        "schema={SYNTHESIS_SCHEMA_VERSION}\nsource={}\n{flat_suffix}",
        index.macos_ver
    );
    if !force && fs::read_to_string(&marker).map(|s| s == expected).unwrap_or(false) {
        return Some(pool_dir);
    }
    if pool_dir.exists() || fs::symlink_metadata(&pool_dir).is_ok() {
        let _ = remove_path_any(&pool_dir);
    }
    if fs::create_dir_all(&pool_dir).is_err() {
        return None;
    }

    let pool_items: Vec<&(PathBuf, VirtualEntry)> = index
        .entries
        .iter()
        .filter(|(_, e)| matches!(e, VirtualEntry::TbdBytes(_) | VirtualEntry::PatchedBytes(_)))
        .collect();

    let mut parents: BTreeSet<PathBuf> = BTreeSet::new();
    for (rel, _) in &pool_items {
        if let Some(p) = rel.parent() {
            if !p.as_os_str().is_empty() {
                parents.insert(pool_dir.join(p));
            }
        }
    }
    let sorted_parents: Vec<PathBuf> = parents.into_iter().collect();
    let mut leaf_dirs: Vec<&PathBuf> = Vec::with_capacity(sorted_parents.len());
    for i in 0..sorted_parents.len() {
        let is_anc =
            (i + 1 < sorted_parents.len()) && sorted_parents[i + 1].starts_with(&sorted_parents[i]);
        if !is_anc {
            leaf_dirs.push(&sorted_parents[i]);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    leaf_dirs.par_iter().for_each(|d| {
        let _ = fs::create_dir_all(d);
    });
    #[cfg(target_arch = "wasm32")]
    leaf_dirs.iter().for_each(|d| {
        let _ = fs::create_dir_all(d);
    });

    #[cfg(not(target_arch = "wasm32"))]
    let item_iter = pool_items.par_iter();
    #[cfg(target_arch = "wasm32")]
    let item_iter = pool_items.iter();
    item_iter.for_each(|(rel, entry)| {
        let dst = pool_dir.join(rel);
        match entry {
            VirtualEntry::TbdBytes(bytes) | VirtualEntry::PatchedBytes(bytes) => {
                let _ = fs::write(&dst, bytes.as_slice());
            }
            _ => {}
        }
    });

    let _ = write_lf_text(&marker, &expected);
    Some(pool_dir)
}

#[allow(clippy::too_many_arguments)]
fn synthesize_one_sdk(
    index: &SharedSourceIndex,
    shared_pool: Option<&Path>,
    body_cache: &RwLock<HashMap<SwiftBodyCacheKey, Arc<std::sync::OnceLock<String>>>>,
    spec: &PlatformSpec,
    sdk_dir: &Path,
    deploy: &str,
    runtime_swift_root: Option<&Path>,
    flat_mode: bool,
    force: bool,
) -> Result<SingleSdkSummary, String> {
    let os_ver = derive_os_version(&index.macos_ver, spec.llvm_sys);
    let flat_suffix = if flat_mode { "flat=1\n" } else { "" };
    let expected_marker = format!(
        "schema={SYNTHESIS_SCHEMA_VERSION}\nplatform={}\nsource={}\nos_ver={os_ver}\ndeploy={deploy}\n{flat_suffix}",
        spec.plat_name, index.macos_ver
    );
    let marker = sdk_dir.join(SYNTH_MARKER_NAME);

    if !force && marker.is_file() && sdk_dir.join("SDKSettings.json").is_file() {
        if let Ok(cur) = fs::read_to_string(&marker) {
            if cur == expected_marker {
                let ogles_tbd =
                    sdk_dir.join("System/Library/Frameworks/OpenGLES.framework/OpenGLES.tbd");
                let eagl_drw = sdk_dir
                    .join("System/Library/Frameworks/OpenGLES.framework/Headers/EAGLDrawable.h");
                let need_ogles = !ogles_tbd.is_file()
                    || !eagl_drw.is_file()
                    || !read_text_lossy(&ogles_tbd)
                        .unwrap_or_default()
                        .contains("_glBindVertexArrayOES")
                    || !read_text_lossy(&eagl_drw)
                        .unwrap_or_default()
                        .contains("EAGLContextDrawableAdditions");
                if need_ogles {
                    let _ = inject_opengles_stub(sdk_dir, &index.opengles_tbd);
                }
                let _ = inject_glkit_ios_views_stub(sdk_dir, spec.llvm_sys);
                let _ = patch_uikit_uidevice_geometry_import(sdk_dir);
                let _ = fix_visionos_header_availability_and_tbds(sdk_dir, spec.llvm_sys, flat_mode);
                let _ = enforce_f25_macos_only_framework_cleanup(sdk_dir, spec.llvm_sys);
                if !flat_mode {
                    let _ = prune_broken_symlinks(sdk_dir);
                }
                let canon = canonicalize_clean(sdk_dir);
                return Ok(SingleSdkSummary {
                    path: canon.to_string_lossy().into_owned(),
                    os_version: os_ver,
                    deployment_target: deploy.to_string(),
                    reused: true,
                    tbd_written: 0,
                    swiftinterfaces_written: 0,
                    files_written: 0,
                });
            
            }
        }
    }

    if sdk_dir.exists() || fs::symlink_metadata(sdk_dir).is_ok() {
        remove_path_any(sdk_dir)
            .map_err(|e| format!("Failed to clean {}: {e}", sdk_dir.display()))?;
    }
    fs::create_dir_all(sdk_dir)
        .map_err(|e| format!("Failed to create {}: {e}", sdk_dir.display()))?;

    // Handle usr/include symlink fast path on non-flat Unix when iOSSupport has no usr/include
    if !index.usr_include_indexed {
        let src_inc = index.macos_sdk.join("usr/include");
        if src_inc.is_dir() {
            let dst_inc = sdk_dir.join("usr/include");
            if let Some(p) = dst_inc.parent() {
                let _ = fs::create_dir_all(p);
            }
            if create_symlink_file_or_dir(&src_inc, &dst_inc).is_err() {
                let _ = copy_dir_flat(&src_inc, &dst_inc);
            }
        }
    }

    // Filter active entries for this platform and pre-create all unique parent directories
    let active: Vec<&(PathBuf, VirtualEntry)> = index
        .entries
        .iter()
        .filter(|(rel, _)| !should_skip_entry_for_platform(rel, spec))
        .collect();

    let mut parent_set: BTreeSet<PathBuf> = BTreeSet::new();
    for (rel, _) in &active {
        if let Some(p) = rel.parent() {
            if !p.as_os_str().is_empty() {
                parent_set.insert(sdk_dir.join(p));
            }
        }
    }
    // Keep only leaf directories: `create_dir_all` on `a/b/c` automatically creates `a` and `a/b`!
    let sorted_parents: Vec<PathBuf> = parent_set.into_iter().collect();
    let mut leaf_dirs: Vec<&PathBuf> = Vec::with_capacity(sorted_parents.len());
    for i in 0..sorted_parents.len() {
        let is_ancestor_of_next =
            (i + 1 < sorted_parents.len()) && sorted_parents[i + 1].starts_with(&sorted_parents[i]);
        if !is_ancestor_of_next {
            leaf_dirs.push(&sorted_parents[i]);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    leaf_dirs.par_iter().for_each(|dir| {
        let _ = fs::create_dir_all(dir);
    });
    #[cfg(target_arch = "wasm32")]
    leaf_dirs.iter().for_each(|dir| {
        let _ = fs::create_dir_all(dir);
    });

    let tbd_written = AtomicU64::new(0);
    let files_written = AtomicU64::new(0);

    // Parallel file emission on freshly created empty `sdk_dir` (zero redundant `lstat` before write/symlink)
    #[cfg(not(target_arch = "wasm32"))]
    let active_iter = active.par_iter();
    #[cfg(target_arch = "wasm32")]
    let active_iter = active.iter();
    active_iter.for_each(|(rel, entry)| {
        let dst = sdk_dir.join(rel);
        let ok = match entry {
            VirtualEntry::TbdBytes(bytes) => {
                let linked = shared_pool
                    .is_some_and(|pool| fs::hard_link(pool.join(rel), &dst).is_ok());
                if linked || fs::write(&dst, bytes.as_slice()).is_ok() {
                    tbd_written.fetch_add(1, Ordering::Relaxed);
                    true
                } else {
                    false
                }
            }
            VirtualEntry::PatchedBytes(bytes) => {
                let linked = shared_pool
                    .is_some_and(|pool| fs::hard_link(pool.join(rel), &dst).is_ok());
                linked || fs::write(&dst, bytes.as_slice()).is_ok()
            }
            VirtualEntry::FileLinkOrCopy(src) => {
                if flat_mode {
                    fs::hard_link(src, &dst)
                        .or_else(|_| fs::copy(src, &dst).map(|_| ()))
                        .or_else(|_| hardlink_or_copy(src, &dst))
                        .is_ok()
                } else {
                    #[cfg(unix)]
                    {
                        std::os::unix::fs::symlink(src, &dst)
                            .or_else(|_| create_symlink_file_or_dir(src, &dst))
                            .or_else(|_| hardlink_or_copy(src, &dst))
                            .is_ok()
                    }
                    #[cfg(not(unix))]
                    {
                        create_symlink_file_or_dir(src, &dst)
                            .or_else(|_| hardlink_or_copy(src, &dst))
                            .is_ok()
                    }
                }
            }
            VirtualEntry::IntraSymlink(target) => {
                #[cfg(unix)]
                {
                    std::os::unix::fs::symlink(target, &dst)
                        .or_else(|_| create_symlink_file_or_dir(target, &dst))
                        .is_ok()
                }
                #[cfg(not(unix))]
                {
                    create_symlink_file_or_dir(target, &dst).is_ok()
                }
            }
        };
        if ok {
            files_written.fetch_add(1, Ordering::Relaxed);
        }
    });

    if let Some(rt_root) = runtime_swift_root {
        let _ = mirror_runtime_swift_support(rt_root, sdk_dir, spec.plat_name, flat_mode);
    }

    let _ = link_subframeworks(sdk_dir, flat_mode);
    let _ = bridge_umbrella_subframework_headers(sdk_dir, flat_mode);
    let _ = inject_opengles_stub(sdk_dir, &index.opengles_tbd);
    let _ = inject_glkit_ios_views_stub(sdk_dir, spec.llvm_sys);
    let _ = patch_uikit_uidevice_geometry_import(sdk_dir);
    let _ = inject_devicediscoveryui_stub(sdk_dir, spec, &os_ver);
    let _ = inject_watchkit_stub(sdk_dir, spec.llvm_sys);
    let _ = fix_visionos_header_availability_and_tbds(sdk_dir, spec.llvm_sys, flat_mode);
    let _ = enforce_f25_macos_only_framework_cleanup(sdk_dir, spec.llvm_sys);
    let _ = relax_embedded_c_unavailability(sdk_dir, spec.llvm_sys, flat_mode);
    let _ = prune_duplicate_usr_swiftmodules(sdk_dir);

    let swiftinterfaces_written = synthesize_swiftinterfaces_for_sdk(
        sdk_dir,
        spec,
        &os_ver,
        &index.swiftinterface_cache,
        body_cache,
    );
    let _ = reexport_coreaudio_in_audio_swiftinterfaces(sdk_dir);
    let extra_tbds = ensure_usr_lib_swift_tbds_rewritten(sdk_dir);
    tbd_written.fetch_add(extra_tbds, Ordering::Relaxed);
    if !flat_mode {
        let _ = prune_broken_symlinks(sdk_dir);
    }

    let _ = write_lf_text(
        &sdk_dir.join("vfs-overlay.json"),
        "{\n  \"version\": 0,\n  \"case-sensitive\": \"false\",\n  \"roots\": []\n}\n",
    );
    write_sdk_settings_json(sdk_dir, spec, &os_ver, deploy)
        .map_err(|e| format!("Failed writing SDKSettings.json: {e}"))?;
    write_lf_text(&marker, &expected_marker)
        .map_err(|e| format!("Failed writing synthesis marker: {e}"))?;

    let canon = canonicalize_clean(sdk_dir);
    Ok(SingleSdkSummary {
        path: canon.to_string_lossy().into_owned(),
        os_version: os_ver,
        deployment_target: deploy.to_string(),
        reused: false,
        tbd_written: tbd_written.load(Ordering::Relaxed),
        swiftinterfaces_written,
        files_written: files_written.load(Ordering::Relaxed),
    })
}

pub fn run_synth_sdks(cfg: &SynthSdksConfig) -> Result<SynthSdksReport, String> {
    let t0 = Instant::now();

    let mut specs: Vec<&'static PlatformSpec> = Vec::new();
    let mut seen: HashSet<&'static str> = HashSet::new();
    if cfg.platforms.is_empty()
        || (cfg.platforms.len() == 1 && cfg.platforms[0].eq_ignore_ascii_case("all"))
    {
        for s in ALL_PLATFORM_SPECS {
            specs.push(s);
        }
    } else {
        for raw in &cfg.platforms {
            if raw.eq_ignore_ascii_case("all") {
                for s in ALL_PLATFORM_SPECS {
                    if seen.insert(s.plat_name) {
                        specs.push(s);
                    }
                }
            } else {
                let s = resolve_platform_spec(raw)?;
                if seen.insert(s.plat_name) {
                    specs.push(s);
                }
            }
        }
    }

    if specs.is_empty() {
        return Err("No target platforms specified for synth-sdks".to_string());
    }

    if cfg.sdk_output.is_some() && specs.len() != 1 {
        return Err("--sdk-output requires exactly one platform in --platforms".to_string());
    }
    if cfg.sdk_output.is_none() && cfg.output_dir.is_none() {
        return Err("Provide either --output-dir <root> or --sdk-output <dir>".to_string());
    }

    let probe_dir = cfg
        .output_dir
        .as_deref()
        .or_else(|| cfg.sdk_output.as_deref().and_then(|p| p.parent()));
    if let Some(root) = &cfg.output_dir {
        fs::create_dir_all(root)
            .map_err(|e| format!("Failed creating output dir {}: {e}", root.display()))?;
    }

    let flat_mode = detect_flat_mode(cfg.flat_override, probe_dir);

    // Quick check: if every requested SDK is already fresh and !force, avoid indexing MacOSX.sdk at all!
    let macos_ver_quick = read_macos_sdk_version(&cfg.macos_sdk);
    let flat_suffix = if flat_mode { "flat=1\n" } else { "" };
    let all_fresh = !cfg.force
        && specs.iter().all(|spec| {
            let sdk_dir = match (&cfg.sdk_output, &cfg.output_dir) {
                (Some(single), _) => single.clone(),
                (None, Some(root)) => root.join(spec.sdk_dir_name),
                _ => return false,
            };
            let deploy = deploy_for_spec(cfg, spec);
            let os_ver = derive_os_version(&macos_ver_quick, spec.llvm_sys);
            let expected = format!(
                "schema={SYNTHESIS_SCHEMA_VERSION}\nplatform={}\nsource={macos_ver_quick}\nos_ver={os_ver}\ndeploy={deploy}\n{flat_suffix}",
                spec.plat_name
            );
            sdk_dir.join("SDKSettings.json").is_file()
                && fs::read_to_string(sdk_dir.join(SYNTH_MARKER_NAME))
                    .map(|s| s == expected)
                    .unwrap_or(false)
        });

    if all_fresh {
        let mut sdks = BTreeMap::new();
        for spec in &specs {
            let sdk_dir = match (&cfg.sdk_output, &cfg.output_dir) {
                (Some(single), _) => single.clone(),
                (None, Some(root)) => root.join(spec.sdk_dir_name),
                _ => unreachable!(),
            };
            let deploy = deploy_for_spec(cfg, spec);
            let os_ver = derive_os_version(&macos_ver_quick, spec.llvm_sys);
            let canon = canonicalize_clean(&sdk_dir);
            sdks.insert(
                spec.plat_name.to_string(),
                SingleSdkSummary {
                    path: canon.to_string_lossy().into_owned(),
                    os_version: os_ver,
                    deployment_target: deploy,
                    reused: true,
                    tbd_written: 0,
                    swiftinterfaces_written: 0,
                    files_written: 0,
                },
            );
        }
        return Ok(SynthSdksReport {
            ok: true,
            schema_version: SYNTHESIS_SCHEMA_VERSION,
            macos_sdk_version: macos_ver_quick,
            flat_mode,
            elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
            sdks,
        });
    }

    let run_parallel = || -> Result<(String, BTreeMap<String, SingleSdkSummary>), String> {
        let index = build_shared_source_index(&cfg.macos_sdk, flat_mode)?;
        let shared_pool = if specs.len() >= 2 {
            cfg.output_dir
                .as_deref()
                .and_then(|root| ensure_shared_cas_pool(root, &index, flat_mode, cfg.force))
        } else {
            cfg.output_dir.as_deref().and_then(|root| {
                let p = root.join(".sdk-shared-pool");
                if p.join(".apple_cross_pool_marker").is_file() {
                    Some(p)
                } else {
                    None
                }
            })
        };
        let body_cache: RwLock<HashMap<SwiftBodyCacheKey, Arc<std::sync::OnceLock<String>>>> =
            RwLock::new(HashMap::with_capacity(index.swiftinterface_cache.len() * 2));

        #[cfg(not(target_arch = "wasm32"))]
        let spec_iter = specs.par_iter();
        #[cfg(target_arch = "wasm32")]
        let spec_iter = specs.iter();
        let results: Vec<Result<(String, SingleSdkSummary), String>> = spec_iter
            .map(|spec| {
                let sdk_dir = match (&cfg.sdk_output, &cfg.output_dir) {
                    (Some(single), _) => single.clone(),
                    (None, Some(root)) => root.join(spec.sdk_dir_name),
                    _ => unreachable!(),
                };
                let deploy = deploy_for_spec(cfg, spec);
                let summary = synthesize_one_sdk(
                    &index,
                    shared_pool.as_deref(),
                    &body_cache,
                    spec,
                    &sdk_dir,
                    &deploy,
                    cfg.runtime_swift_root.as_deref(),
                    flat_mode,
                    cfg.force,
                )?;
                Ok((spec.plat_name.to_string(), summary))
            })
            .collect();

        let mut sdks = BTreeMap::new();
        for res in results {
            let (k, v) = res?;
            sdks.insert(k, v);
        }
        Ok((index.macos_ver, sdks))
    };

    // Dedicated 8 MiB worker-stack rayon pool for musl / HarmonyOS deep-walk safety
    #[cfg(not(target_arch = "wasm32"))]
    let (macos_sdk_version, sdks) = if let Ok(pool) = build_rayon_pool(None) {
        pool.install(run_parallel)?
    } else {
        run_parallel()?
    };
    #[cfg(target_arch = "wasm32")]
    let (macos_sdk_version, sdks) = run_parallel()?;

    Ok(SynthSdksReport {
        ok: true,
        schema_version: SYNTHESIS_SCHEMA_VERSION,
        macos_sdk_version,
        flat_mode,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
        sdks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_tmp(name: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!(
            "apple-cross-synth-test-{name}-{}-{}",
            core_macho::constants::safe_process_id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&base).unwrap();
        base
    }

    #[test]
    fn synthesizes_all_8_sdks_with_f25_opengles_glkit_uidevice_xros_and_coreaudio() {
        let tmp = unique_tmp("all8");
        let mac_sdk = tmp.join("MacOSX27.3.sdk");
        fs::create_dir_all(mac_sdk.join("usr/include")).unwrap();
        fs::write(mac_sdk.join("usr/include/stdio.h"), "// stdio\n").unwrap();
        fs::write(mac_sdk.join("SDKSettings.json"), r#"{"Version":"27.3"}"#).unwrap();

        // Base Foundation + ApplicationServices (F25!) + AppKit + GLKit + CoreMotion + AVFAudio
        let fw = mac_sdk.join("System/Library/Frameworks");
        fs::create_dir_all(fw.join("Foundation.framework/Headers")).unwrap();
        fs::write(fw.join("Foundation.framework/Headers/Foundation.h"), "// fnd\n").unwrap();
        fs::write(
            fw.join("Foundation.framework/Foundation.tbd"),
            "--- !tapi-tbd\r\ntbd-version: 4\r\ntargets: [ arm64-macos, x86_64-macos ]\r\ninstall-name: '/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation'\r\n...\r\n",
        )
        .unwrap();

        // F25 macOS-only frameworks
        fs::create_dir_all(fw.join("ApplicationServices.framework/Versions/A/Modules")).unwrap();
        fs::create_dir_all(fw.join("ApplicationServices.framework/Headers")).unwrap();
        fs::write(
            fw.join("ApplicationServices.framework/Headers/ApplicationServices.h"),
            "// legacy header\n",
        )
        .unwrap();
        fs::write(
            fw.join("ApplicationServices.framework/ApplicationServices.tbd"),
            "--- !tapi-tbd\ntbd-version: 4\ntargets: [ arm64-macos ]\n...\n",
        )
        .unwrap();
        fs::write(
            fw.join("ApplicationServices.framework/Versions/A/ApplicationServices.tbd"),
            "--- !tapi-tbd\ntbd-version: 4\ntargets: [ arm64-macos ]\n...\n",
        )
        .unwrap();
        fs::write(
            fw.join("ApplicationServices.framework/Versions/A/Modules/module.modulemap"),
            "framework module ApplicationServices {}\n",
        )
        .unwrap();

        fs::create_dir_all(fw.join("AppKit.framework/Headers")).unwrap();
        fs::write(fw.join("AppKit.framework/AppKit.tbd"), "--- !tapi-tbd\n...\n").unwrap();

        // GLKit
        fs::create_dir_all(fw.join("GLKit.framework/Headers")).unwrap();
        fs::write(
            fw.join("GLKit.framework/GLKit.tbd"),
            "--- !tapi-tbd\ntbd-version: 4\ntargets: [ arm64-macos ]\ninstall-name: '/System/Library/Frameworks/GLKit.framework/GLKit'\nexports:\n  - targets: [ arm64-macos ]\n    objc-classes:    [ GLKBaseEffect ]\n...\n",
        )
        .unwrap();

        // CoreMotion CMMovementDisorderManager.h for XROS
        fs::create_dir_all(fw.join("CoreMotion.framework/Headers")).unwrap();
        fs::write(
            fw.join("CoreMotion.framework/Headers/CMMovementDisorderManager.h"),
            "typedef void (^CMMovementDisorderHandler)(NSArray *results) API_UNAVAILABLE(ios, macos, tvos);\n",
        )
        .unwrap();

        // AVFAudio + remaining 4 audio frameworks + CoreAudio.swiftmodule (CoreAudio re-export + binary shadow removal)
        fs::create_dir_all(mac_sdk.join("usr/lib/swift/CoreAudio.swiftmodule")).unwrap();
        fs::write(
            mac_sdk.join("usr/lib/swift/CoreAudio.swiftmodule/arm64-apple-macos.swiftinterface"),
            "// swift-interface-format-version: 1.0\n// swift-module-flags: -target arm64-apple-macos15.0 -O\nimport Swift\n",
        )
        .unwrap();
        for audio_fw in [
            "AVFAudio",
            "AVFoundation",
            "AudioToolbox",
            "CoreMedia",
            "CoreAudioTypes",
        ] {
            let sm_dir = fw.join(format!("{audio_fw}.framework/Modules/{audio_fw}.swiftmodule"));
            fs::create_dir_all(&sm_dir).unwrap();
            fs::write(
                sm_dir.join("arm64-apple-ios-macabi.swiftinterface"),
                "// swift-interface-format-version: 1.0\n// swift-module-flags: -target arm64-apple-ios18.0-macabi -O\nimport Swift\nimport Foundation\n",
            )
            .unwrap();
            // Shadowing binary swiftmodule that must be unlinked
            fs::write(sm_dir.join("arm64-apple-ios.swiftmodule"), b"BINMOD").unwrap();
        }

        // iOSSupport UIKit with UIDevice.h
        let sup_uikit = mac_sdk.join("System/iOSSupport/System/Library/Frameworks/UIKit.framework");
        fs::create_dir_all(sup_uikit.join("Headers")).unwrap();
        fs::write(
            sup_uikit.join("Headers/UIDevice.h"),
            "#import <Foundation/Foundation.h>\n#import <UIKit/UIOrientation.h>\n",
        )
        .unwrap();
        fs::write(
            sup_uikit.join("UIKit.tbd"),
            "--- !tapi-tbd\ntbd-version: 4\ntargets: [ arm64-maccatalyst ]\ninstall-name: '/System/iOSSupport/System/Library/Frameworks/UIKit.framework/Versions/A/UIKit'\nexports:\n  - targets: [ arm64-maccatalyst ]\n    objc-classes:    [ UIView ]\n...\n",
        )
        .unwrap();

        let out_root = tmp.join("synthesized");
        let cfg = SynthSdksConfig {
            macos_sdk: mac_sdk,
            output_dir: Some(out_root.clone()),
            sdk_output: None,
            platforms: vec!["all".to_string()],
            ios_deploy: "16.0".to_string(),
            watchos_deploy: "10.0".to_string(),
            tvos_deploy: "17.0".to_string(),
            visionos_deploy: "2.0".to_string(),
            deploy_override: None,
            runtime_swift_root: None,
            flat_override: Some(true),
            force: true,
        };

        let report = run_synth_sdks(&cfg).unwrap();
        assert!(report.ok);
        assert_eq!(report.schema_version, 40);
        assert_eq!(report.sdks.len(), 8);
        for (plat, s) in &report.sdks {
            assert!(
                !s.path.starts_with(r"\\?\"),
                "F32: cold synth-sdks leaked verbatim prefix for {plat}: {}",
                s.path
            );
        }

        let ios_sdk = out_root.join("iPhoneOS.sdk");
        assert!(ios_sdk.join(SYNTH_MARKER_NAME).is_file());
        assert!(fs::read_to_string(ios_sdk.join(SYNTH_MARKER_NAME))
            .unwrap()
            .contains("schema=40"));

        // F25 assertions: ApplicationServices .tbd and Modules deleted; AppKit gone
        assert!(!ios_sdk
            .join("System/Library/Frameworks/ApplicationServices.framework/ApplicationServices.tbd")
            .exists());
        assert!(!ios_sdk
            .join("System/Library/Frameworks/ApplicationServices.framework/Versions/A/ApplicationServices.tbd")
            .exists());
        assert!(!ios_sdk
            .join("System/Library/Frameworks/ApplicationServices.framework/Versions/A/Modules")
            .exists());
        assert!(!ios_sdk
            .join("System/Library/Frameworks/AppKit.framework")
            .exists());

        // OpenGLES ES1/ES2/ES3 + GLKit + UIDevice.h + AVFAudio CoreAudio + pure LF .tbd
        assert!(ios_sdk
            .join("System/Library/Frameworks/OpenGLES.framework/Headers/ES3/gl.h")
            .is_file());
        assert!(ios_sdk
            .join("System/Library/Frameworks/GLKit.framework/Headers/GLKView.h")
            .is_file());
        let glkit_tbd =
            fs::read_to_string(ios_sdk.join("System/Library/Frameworks/GLKit.framework/GLKit.tbd"))
                .unwrap();
        assert!(glkit_tbd.contains("GLKView, GLKViewController"));
        assert!(!glkit_tbd.contains('\r'));

        let uidevice = fs::read_to_string(
            ios_sdk.join("System/Library/Frameworks/UIKit.framework/Headers/UIDevice.h"),
        )
        .unwrap();
        assert!(uidevice.contains("#import <UIKit/UIGeometry.h>"));

        for audio_fw in [
            "AVFAudio",
            "AVFoundation",
            "AudioToolbox",
            "CoreMedia",
            "CoreAudioTypes",
        ] {
            let sm_dir = ios_sdk.join(format!(
                "System/Library/Frameworks/{audio_fw}.framework/Modules/{audio_fw}.swiftmodule"
            ));
            let iface = fs::read_to_string(sm_dir.join("arm64-apple-ios.swiftinterface")).unwrap();
            assert!(
                iface.contains("@_exported import CoreAudio"),
                "{audio_fw} missing CoreAudio re-export"
            );
            assert!(
                !sm_dir.join("arm64-apple-ios.swiftmodule").exists(),
                "{audio_fw} shadowing binary swiftmodule should be deleted"
            );
        }

        // XROS CMMovementDisorderManager.h & UIKit classes
        let xros_sdk = out_root.join("XROS.sdk");
        let cm_h = fs::read_to_string(
            xros_sdk.join(
                "System/Library/Frameworks/CoreMotion.framework/Headers/CMMovementDisorderManager.h",
            ),
        )
        .unwrap();
        assert!(cm_h.contains("API_UNAVAILABLE(ios, macos, tvos, visionos)"));
        let xr_uikit_tbd =
            fs::read_to_string(xros_sdk.join("System/Library/Frameworks/UIKit.framework/UIKit.tbd"))
                .unwrap();
        assert!(xr_uikit_tbd.contains("UIWindowSceneGeometryPreferencesVision"));

        // Second warm call reuses cached schema=40 SDKs without leaking \\?\ prefix
        let mut warm_cfg = cfg.clone();
        warm_cfg.force = false;
        let warm = run_synth_sdks(&warm_cfg).unwrap();
        assert!(warm.sdks.values().all(|s| s.reused));
        for (plat, s) in &warm.sdks {
            assert!(
                !s.path.starts_with(r"\\?\"),
                "F32: warm synth-sdks leaked verbatim prefix for {plat}: {}",
                s.path
            );
        }

        let _ = fs::remove_dir_all(&tmp);
    }

    #[cfg(unix)]
    #[test]
    fn f25_tbd_only_subframework_leaves_zero_broken_symlinks() {
        use std::os::unix::fs::symlink;

        let tmp = std::env::temp_dir().join(format!(
            "apple-cross-synth-broken-sym-{}",
            core_macho::constants::safe_process_id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        let mac_sdk = tmp.join("MacOSX.sdk");
        let fw = mac_sdk.join("System/Library/Frameworks");
        fs::create_dir_all(&fw).unwrap();
        fs::write(
            mac_sdk.join("SDKSettings.json"),
            r#"{"Version":"15.2","CanonicalName":"macosx15.2"}"#,
        )
        .unwrap();

        // Reproduce macOS-only umbrella subframeworks whose Versions/A contains only a
        // .tbd file (skipped by F25) alongside Versions/Current -> A and top-level symlinks.
        for (umbrella, sub) in [
            ("Carbon", "Ink"),
            ("ApplicationServices", "ColorSyncLegacy"),
        ] {
            let umb_a = fw.join(format!("{umbrella}.framework/Versions/A"));
            let sub_fw = umb_a.join(format!("Frameworks/{sub}.framework"));
            let sub_a = sub_fw.join("Versions/A");
            fs::create_dir_all(&sub_a).unwrap();
            fs::create_dir_all(umb_a.join("Headers")).unwrap();
            fs::write(
                umb_a.join(format!("Headers/{umbrella}.h")),
                "typedef int _dummy;\n",
            )
            .unwrap();
            fs::write(
                sub_a.join(format!("{sub}.tbd")),
                format!(
                    "--- !tapi-tbd\ntbd-version: 4\ntargets: [ arm64-macos ]\ninstall-name: '/System/Library/Frameworks/{umbrella}.framework/Versions/A/Frameworks/{sub}.framework/Versions/A/{sub}'\n...\n"
                ),
            )
            .unwrap();
            symlink("A", sub_fw.join("Versions/Current")).unwrap();
            symlink(
                format!("Versions/Current/{sub}.tbd"),
                sub_fw.join(format!("{sub}.tbd")),
            )
            .unwrap();
            symlink("A", fw.join(format!("{umbrella}.framework/Versions/Current"))).unwrap();
            symlink(
                "Versions/Current/Headers",
                fw.join(format!("{umbrella}.framework/Headers")),
            )
            .unwrap();
        }

        let out_root = tmp.join("out");
        let cfg = SynthSdksConfig {
            macos_sdk: mac_sdk,
            output_dir: Some(out_root.clone()),
            sdk_output: None,
            platforms: vec!["iphoneos".to_string(), "iphonesimulator".to_string()],
            ios_deploy: "16.0".to_string(),
            watchos_deploy: "10.0".to_string(),
            tvos_deploy: "17.0".to_string(),
            visionos_deploy: "2.0".to_string(),
            deploy_override: None,
            runtime_swift_root: None,
            flat_override: Some(false),
            force: true,
        };

        let rep = run_synth_sdks(&cfg).unwrap();
        assert!(rep.ok);
        assert!(!rep.flat_mode);

        for sdk_name in ["iPhoneOS.sdk", "iPhoneSimulator.sdk"] {
            let sdk_dir = out_root.join(sdk_name);
            let broken: Vec<PathBuf> = WalkDir::new(&sdk_dir)
                .follow_links(false)
                .into_iter()
                .filter_map(|e| e.ok())
                .filter(|e| e.path_is_symlink() && !e.path().exists())
                .map(|e| e.into_path())
                .collect();
            assert!(
                broken.is_empty(),
                "{sdk_name} must have zero broken symlinks, found: {broken:?}"
            );
            // Valid header symlinks on the umbrella framework must remain intact
            assert!(
                sdk_dir
                    .join("System/Library/Frameworks/Carbon.framework/Headers/Carbon.h")
                    .is_file()
            );
        }

        let _ = fs::remove_dir_all(&tmp);
    }

    #[cfg(unix)]
    #[test]
    fn flat_mode_materializes_intra_sdk_symlinks_and_guards_cycles() {
        use std::os::unix::fs::symlink;

        let tmp = unique_tmp("flat-symlinks");
        let mac_sdk = tmp.join("MacOSX.sdk");
        let usr_lib = mac_sdk.join("usr/lib");
        let uikit_a = mac_sdk.join("System/Library/Frameworks/UIKit.framework/Versions/A");
        fs::create_dir_all(&usr_lib).unwrap();
        fs::create_dir_all(uikit_a.join("Headers")).unwrap();
        fs::write(
            mac_sdk.join("SDKSettings.json"),
            r#"{"Version":"15.4","CanonicalName":"macosx15.4"}"#,
        )
        .unwrap();

        fs::write(
            usr_lib.join("libSystem.B.tbd"),
            "--- !tapi-tbd\ntbd-version: 4\ntargets: [ arm64-macos ]\ninstall-name: '/usr/lib/libSystem.B.dylib'\n...\n",
        )
        .unwrap();
        symlink("libSystem.B.tbd", usr_lib.join("libSystem.tbd")).unwrap();

        // Chained framework symlinks through Versions/Current -> A
        fs::write(
            uikit_a.join("UIKit.tbd"),
            "--- !tapi-tbd\ntbd-version: 4\ntargets: [ arm64-macos ]\ninstall-name: '/System/Library/Frameworks/UIKit.framework/UIKit'\n...\n",
        )
        .unwrap();
        fs::write(uikit_a.join("Headers/UIKit.h"), "// UIKit header\n").unwrap();
        let uikit_fw = mac_sdk.join("System/Library/Frameworks/UIKit.framework");
        symlink("A", uikit_fw.join("Versions/Current")).unwrap();
        symlink("Versions/Current/UIKit.tbd", uikit_fw.join("UIKit.tbd")).unwrap();
        symlink("Versions/Current/Headers", uikit_fw.join("Headers")).unwrap();

        // Cyclic file symlinks and cyclic directory symlink (must not hang or fail)
        symlink("loop_b.tbd", usr_lib.join("loop_a.tbd")).unwrap();
        symlink("loop_a.tbd", usr_lib.join("loop_b.tbd")).unwrap();
        symlink("..", usr_lib.join("loop_parent")).unwrap();

        // Also test mutual directory symlink cycle (dir_x/to_y -> ../dir_y, dir_y/to_x -> ../dir_x)
        let dir_x = usr_lib.join("dir_x");
        let dir_y = usr_lib.join("dir_y");
        fs::create_dir_all(&dir_x).unwrap();
        fs::create_dir_all(&dir_y).unwrap();
        symlink("../dir_y", dir_x.join("to_y")).unwrap();
        symlink("../dir_x", dir_y.join("to_x")).unwrap();

        let out_root = tmp.join("out");
        let rep = run_synth_sdks(&SynthSdksConfig {
            macos_sdk: mac_sdk.clone(),
            output_dir: Some(out_root.clone()),
            sdk_output: None,
            platforms: vec!["iphoneos".to_string()],
            ios_deploy: "16.0".to_string(),
            watchos_deploy: "10.0".to_string(),
            tvos_deploy: "17.0".to_string(),
            visionos_deploy: "2.0".to_string(),
            deploy_override: None,
            runtime_swift_root: None,
            flat_override: Some(true),
            force: true,
        })
        .unwrap();
        assert!(rep.ok);
        assert!(rep.flat_mode);

        let ios_sdk = out_root.join("iPhoneOS.sdk");
        let lib_sys = ios_sdk.join("usr/lib/libSystem.tbd");
        let uikit_tbd = ios_sdk.join("System/Library/Frameworks/UIKit.framework/UIKit.tbd");
        let uikit_hdr = ios_sdk.join("System/Library/Frameworks/UIKit.framework/Headers/UIKit.h");
        for p in [&lib_sys, &uikit_tbd, &uikit_hdr] {
            let m = fs::symlink_metadata(p).unwrap_or_else(|e| {
                panic!("missing materialized symlink target {}: {e}", p.display())
            });
            assert!(
                m.is_file() && !m.file_type().is_symlink(),
                "expected flat real file at {}",
                p.display()
            );
        }
        let lib_sys_txt = fs::read_to_string(&lib_sys).unwrap();
        assert!(lib_sys_txt.contains("arm64-ios"), "libSystem.tbd not rewritten for iOS");
        assert!(!lib_sys_txt.contains('\r'));
        let uikit_tbd_txt = fs::read_to_string(&uikit_tbd).unwrap();
        assert!(uikit_tbd_txt.contains("arm64-ios"), "UIKit.tbd not rewritten for iOS");
        assert!(!uikit_tbd_txt.contains('\r'));

        let _ = fs::remove_dir_all(&tmp);
    }
}
