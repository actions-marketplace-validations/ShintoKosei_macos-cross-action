# SPDX-License-Identifier: Apache-2.0
"""Full recursive SwiftPM `Package.resolved` + `swift package dump-package` DAG builder for `.xcodeproj`.

Resolves and cross-compiles multi-package, multi-target SwiftPM dependency graphs (pure Swift,
C/C++/Objective-C with synthesized Clang umbrella `module.modulemap`, `systemLibrary` modulemaps,
SwiftPM `Bundle.module` resource bundles, and `.binaryTarget` `.xcframework` / `.xcframework.zip`
artifacts) directly for all 5 Apple OS families (`ios`, `macos`, `watchos`, `tvos`, `visionos`).
"""

from __future__ import annotations

from src import setup_tools

import concurrent.futures
import hashlib
import json
import os
import plistlib
import re
import shutil
import stat
import subprocess
import tempfile
import urllib.request
import zipfile
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from src.common import log_info, log_warn, run_cmd, which_linux_tool
from src.host_adapter import is_flat_sdk_requested
from src.xcframework_resolver import resolve_xcframework_slice

_SWIFT_EXTS = frozenset({".swift"})
_C_EXTS = frozenset({".c", ".m", ".s", ".S"})
_CXX_EXTS = frozenset({".cc", ".cpp", ".cxx", ".mm"})

_SWIFT_BUNDLE_MODULE_RE = re.compile(r"\bBundle\.module\b|\bbundle\s*:\s*\.module\b")
_IMPLICIT_SPM_RESOURCE_DIR_EXTS = frozenset({".lproj", ".xcassets", ".xcdatamodeld"})
_IMPLICIT_SPM_RESOURCE_FILE_EXTS = frozenset({".xcstrings", ".storyboard", ".xib"})
_IMPLICIT_SPM_LOOSE_STRING_EXTS = frozenset({".strings", ".stringsdict"})
_PRESERVED_BUNDLE_DIR_EXTS = frozenset({".bundle", ".xcdatamodeld", ".mlmodelc", ".mlpackage"})
_SHARED_SPM_CACHE_SCHEMA = 2

_CRAWLER_UA = (
    "Mozilla/5.0 (compatible; Google-Agent; "
    "+https://developers.google.com/crawling/docs/crawlers-fetchers/google-agent)"
)


@dataclass
class SpmBuildArtifacts:
    """Outputs produced by building a target's SwiftPM product dependency closure."""

    static_archives: list[Path] = field(default_factory=list)
    dynamic_frameworks: list[Path] = field(default_factory=list)
    include_dirs: list[Path] = field(default_factory=list)
    modulemap_files: list[Path] = field(default_factory=list)
    framework_search_dirs: list[Path] = field(default_factory=list)
    linked_frameworks: list[str] = field(default_factory=list)
    linked_libraries: list[str] = field(default_factory=list)
    resource_bundles: list[Path] = field(default_factory=list)
    swift_objc_include_dirs: list[Path] = field(default_factory=list)
    swift_objc_modulemaps: list[Path] = field(default_factory=list)
    macro_plugin_executables: list[str] = field(default_factory=list)
    min_deployment_targets: dict[str, str] = field(default_factory=dict)


def _parse_deploy_version_tuple(version: str) -> tuple[int, ...]:
    nums = [int(p) for p in re.findall(r"\d+", str(version or ""))]
    return tuple(nums) if nums else (0,)


def max_deployment_target(a: str, b: str) -> str:
    """Return the higher Apple OS deployment target string between `a` and `b`."""
    sa = str(a or "").strip()
    sb = str(b or "").strip()
    if not sa:
        return sb
    if not sb:
        return sa
    return sb if _parse_deploy_version_tuple(sb) > _parse_deploy_version_tuple(sa) else sa


def resolve_manifest_platform_deployment_target(
    manifest: dict[str, Any],
    platform: str,
    root_deploy: str,
) -> str:
    """Compute F29 upward deployment floor: `max(root_deploy, pkg_manifest_platform_deploy)`."""
    norm_plat = platform.strip().lower()
    aliases = {
        "ios": {"ios", "iphoneos"},
        "macos": {"macos", "macosx"},
        "watchos": {"watchos"},
        "tvos": {"tvos", "appletvos"},
        "visionos": {"visionos", "xros"},
        "xros": {"visionos", "xros"},
    }.get(norm_plat, {norm_plat})

    eff = root_deploy.strip()
    for entry in manifest.get("platforms") or []:
        if not isinstance(entry, dict):
            continue
        pname = str(entry.get("platformName") or entry.get("name") or "").strip().lower()
        pver = str(entry.get("version") or "").strip()
        if pname in aliases and pver:
            eff = max_deployment_target(eff, pver)
    return eff


def _norm_repo_key(url_or_ident: str) -> str:
    s = url_or_ident.strip().rstrip("/")
    if s.lower().endswith(".git"):
        s = s[:-4]
    return s.lower()


def _repo_identity(url_or_ident: str) -> str:
    norm = _norm_repo_key(url_or_ident)
    return Path(norm).name if "/" in norm else norm


def _load_package_resolved_pins(xproj: Path, project_root: Path) -> dict[str, dict[str, str]]:
    pins_map: dict[str, dict[str, str]] = {}
    for cand in (
        xproj / "project.xcworkspace" / "xcshareddata" / "swiftpm" / "Package.resolved",
        project_root / "Package.resolved",
    ):
        if not cand.is_file():
            continue
        try:
            data = json.loads(cand.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            continue
        pins = data.get("pins") if "pins" in data else (data.get("object", {}).get("pins") or [])
        for pin in pins or []:
            if not isinstance(pin, dict):
                continue
            loc = str(pin.get("location") or pin.get("repositoryURL") or "").strip()
            ident = str(pin.get("identity") or pin.get("package") or "").strip().lower()
            state = pin.get("state") or {}
            rev = str(state.get("revision") or state.get("version") or state.get("branch") or "").strip()
            entry = {"url": loc, "rev": rev, "identity": ident or _repo_identity(loc)}
            if loc:
                pins_map[_norm_repo_key(loc)] = entry
                pins_map[_repo_identity(loc)] = entry
            if ident:
                pins_map[ident] = entry
    return pins_map


def _find_host_swift_cli() -> str:
    hit = which_linux_tool("swift")
    if hit:
        return hit
    if os.name == "nt":
        hit_win = shutil.which("swift.exe")
        if hit_win:
            return hit_win
    # Fallback: locate adjacent to wrapped `ios-arm64-swiftc` or `macos-arm64-swiftc`
    for w in ("ios-arm64-swiftc", "macos-arm64-swiftc"):
        wp = which_linux_tool(w)
        if wp and Path(wp).is_file():
            txt = Path(wp).read_text(encoding="utf-8", errors="ignore")
            m = re.search(r"(/[^\s'\"]+/usr/bin)/swiftc", txt)
            if m and (Path(m.group(1)) / "swift").is_file():
                return str(Path(m.group(1)) / "swift")
    raise RuntimeError("Missing `swift` CLI needed to inspect SwiftPM Package.swift manifests.")


def _resolve_spm_swift_version(manifest: dict[str, Any], swift_flags: list[str]) -> str | None:
    """Derive SwiftPM target `-swift-version` from target settings, package `swiftLanguageModes` /
    `swiftLanguageVersions`, or `toolsVersion._version` (SE-0411 / Swift 6 default for tools >= 6.0)."""
    if "-swift-version" in swift_flags or any(f.startswith("-swift-version=") for f in swift_flags):
        return None
    modes = manifest.get("swiftLanguageModes") or manifest.get("swiftLanguageVersions")
    if isinstance(modes, list) and modes:
        str_modes = {str(m).strip().lstrip("vV") for m in modes if m is not None}
        for cand in ("6", "5", "4.2", "4"):
            if cand in str_modes:
                return cand
    tv_raw = str((manifest.get("toolsVersion") or {}).get("_version") or "5.0.0").strip()
    parts = [int(p) for p in tv_raw.split(".") if p.isdigit()]
    maj = parts[0] if parts else 5
    min_ = parts[1] if len(parts) > 1 else 0
    if maj >= 6:
        return "6"
    if maj == 5:
        return "5"
    if maj == 4 and min_ >= 2:
        return "4.2"
    return "4"


def _condition_matches(cond: Any, *, platform: str, configuration: str) -> bool:
    if not isinstance(cond, dict):
        return True
    plat_names = cond.get("platformNames") or cond.get("platforms")
    if isinstance(plat_names, list) and plat_names:
        norm_plat = "visionos" if platform == "xros" else platform
        allowed = {str(p).lower() for p in plat_names}
        if "xros" in allowed:
            allowed.add("visionos")
        if "visionos" in allowed:
            allowed.add("xros")
        if norm_plat not in allowed:
            return False
    cfg_cond = cond.get("config") or cond.get("configuration")
    if isinstance(cfg_cond, str) and cfg_cond.strip():
        if cfg_cond.strip().lower() != configuration.strip().lower():
            return False
    return True


def _extract_zip_preserving_symlinks(zip_path: Path, extract_root: Path) -> None:
    """Extract a ZIP archive while preserving POSIX symlinks or materializing flat copies on Windows/flat-SDK mode."""
    from src.host_adapter import is_flat_sdk_requested

    extract_root.mkdir(parents=True, exist_ok=True)
    deferred_symlinks: list[tuple[Path, str]] = []
    with zipfile.ZipFile(zip_path, "r") as zf:
        for member in zf.infolist():
            if ".." in Path(member.filename).parts or member.filename.startswith("/"):
                continue
            mode = (member.external_attr >> 16) & 0xFFFF
            if stat.S_ISLNK(mode):
                link_target = zf.read(member).decode("utf-8", errors="surrogateescape").strip()
                dst_link = extract_root / member.filename.rstrip("/")
                dst_link.parent.mkdir(parents=True, exist_ok=True)
                deferred_symlinks.append((dst_link, link_target))
            else:
                zf.extract(member, extract_root)
                if mode & 0o111:
                    extracted_p = extract_root / member.filename
                    if extracted_p.is_file():
                        try:
                            extracted_p.chmod(extracted_p.stat().st_mode | 0o111)
                        except OSError:
                            pass
    allow_symlinks = os.name != "nt" and not is_flat_sdk_requested()
    if allow_symlinks:
        for dst_link, link_target in deferred_symlinks:
            if os.path.lexists(dst_link):
                if dst_link.is_dir() and not dst_link.is_symlink():
                    shutil.rmtree(dst_link)
                else:
                    dst_link.unlink()
            try:
                os.symlink(link_target, dst_link)
                continue
            except (OSError, NotImplementedError):
                pass
            resolved_src = (dst_link.parent / link_target).resolve()
            if resolved_src.is_dir():
                shutil.copytree(resolved_src, dst_link, symlinks=False, dirs_exist_ok=True)
            elif resolved_src.is_file():
                shutil.copy2(resolved_src, dst_link)
    else:
        link_map = {dst.resolve(strict=False): tgt for dst, tgt in deferred_symlinks}
        pending = list(deferred_symlinks)
        for _ in range(4):
            still_pending: list[tuple[Path, str]] = []
            for dst_link, link_target in pending:
                cand = dst_link.parent / link_target
                for _hop in range(6):
                    key = cand.resolve(strict=False)
                    if key in link_map:
                        cand = cand.parent / link_map[key]
                    else:
                        break
                if cand.is_dir():
                    shutil.copytree(cand, dst_link, symlinks=False, dirs_exist_ok=True)
                elif cand.is_file():
                    dst_link.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copy2(cand, dst_link)
                else:
                    still_pending.append((dst_link, link_target))
            pending = still_pending
            if not pending:
                break


def _sha256_path(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest().lower()


def _download_binary_xcframework_zip(url: str, expected_sha256: str, cache_dir: Path, name: str) -> Path:
    from src.common import download_file

    cache_dir.mkdir(parents=True, exist_ok=True)
    extract_root = cache_dir / f"extracted-{name}-{expected_sha256[:12] or 'bin'}"
    existing_xcf = (
        [p for p in extract_root.rglob("*.xcframework") if p.is_dir() and "__MACOSX" not in p.parts]
        if extract_root.is_dir()
        else []
    )
    if existing_xcf:
        return existing_xcf[0]

    url_basename = Path(url.split("?")[0]).name
    zip_candidates = [
        cache_dir / f"{name}-{expected_sha256[:12] or 'bin'}.xcframework.zip",
        cache_dir / f"{name}.xcframework.zip",
        cache_dir / url_basename,
    ]
    zip_path = zip_candidates[0]
    for cand_z in zip_candidates:
        if cand_z.is_file() and (not expected_sha256 or _sha256_path(cand_z) == expected_sha256.lower()):
            zip_path = cand_z
            break
    if not zip_path.is_file() or (expected_sha256 and _sha256_path(zip_path) != expected_sha256.lower()):
        download_file(url, zip_path, expected_sha256=expected_sha256 or '', max_retries=6, timeout=300)

    if extract_root.exists():
        shutil.rmtree(extract_root)
    _extract_zip_preserving_symlinks(zip_path, extract_root)
    found = [p for p in extract_root.rglob("*.xcframework") if p.is_dir() and "__MACOSX" not in p.parts]
    if not found:
        raise RuntimeError(f"No .xcframework directory found inside downloaded archive {zip_path}")
    if os.environ.get("APPLE_CROSS_PRUNE_XCF_ZIPS", "").strip() == "1":
        zip_path.unlink(missing_ok=True)
    return found[0]


def _synthesize_objc_bundle_accessor(pkg_name: str, target_name: str) -> tuple[str, str]:
    bundle_name = f"{pkg_name}_{target_name}"
    fn_ident = re.sub(r"[^A-Za-z0-9_]", "_", f"{bundle_name}_SWIFTPM_MODULE_BUNDLE")
    hdr = (
        "#import <Foundation/Foundation.h>\n"
        "#if __cplusplus\n"
        'extern "C" {\n'
        "#endif\n"
        f"NSBundle* {fn_ident}(void);\n"
        "#if __cplusplus\n"
        "}\n"
        "#endif\n"
        f"#define SWIFTPM_MODULE_BUNDLE {fn_ident}()\n"
    )
    impl = (
        "#import <Foundation/Foundation.h>\n"
        f"@interface _{fn_ident}_Finder : NSObject\n"
        "@end\n"
        f"@implementation _{fn_ident}_Finder\n"
        "@end\n"
        f"NSBundle* {fn_ident}(void) {{\n"
        f'    NSString *bundleName = @"{bundle_name}";\n'
        "    NSArray<NSURL *> *candidates = @[\n"
        "        NSBundle.mainBundle.resourceURL ?: NSBundle.mainBundle.bundleURL,\n"
        f"        [NSBundle bundleForClass:[_{fn_ident}_Finder class]].resourceURL ?: NSBundle.mainBundle.bundleURL,\n"
        "        NSBundle.mainBundle.bundleURL,\n"
        "    ];\n"
        "    for (NSURL *cand in candidates) {\n"
        '        NSURL *bundlePath = [cand URLByAppendingPathComponent:[NSString stringWithFormat:@"%@.bundle", bundleName]];\n'
        "        NSBundle *bundle = [NSBundle bundleWithURL:bundlePath];\n"
        "        if (bundle != nil) { return bundle; }\n"
        "    }\n"
        "    return NSBundle.mainBundle;\n"
        "}\n"
    )
    return (hdr, impl)


def _synthesize_bundle_module_swift(pkg_name: str, target_name: str) -> str:
    bundle_name = f"{pkg_name}_{target_name}"
    return (
        "import Foundation\n"
        "private nonisolated class _AppleCrossBundleFinder {}\n"
        "extension Foundation.Bundle {\n"
        "    nonisolated static let module: Bundle = {\n"
        f'        let bundleName = "{bundle_name}"\n'
        "        let candidates: [URL?] = [\n"
        "            Bundle.main.resourceURL,\n"
        "            Bundle(for: _AppleCrossBundleFinder.self).resourceURL,\n"
        "            Bundle.main.bundleURL,\n"
        "        ]\n"
        "        for cand in candidates {\n"
        '            if let path = cand?.appendingPathComponent(bundleName + ".bundle"),\n'
        "               let bundle = Bundle(url: path) {\n"
        "                return bundle\n"
        "            }\n"
        "        }\n"
        "        return Bundle.main\n"
        "    }()\n"
        "}\n"
    )


def _swift_source_uses_bundle_module(text: str) -> bool:
    """Detect SwiftPM `Bundle.module` or shorthand `bundle: .module` usage in Swift source text."""
    return bool(_SWIFT_BUNDLE_MODULE_RE.search(text))


def _resolve_default_localization(manifest: dict[str, Any]) -> str:
    """Resolve `defaultLocalization` from a SwiftPM dump-package manifest (defaults to `'en'`)."""
    raw = manifest.get("defaultLocalization")
    if isinstance(raw, dict):
        raw = raw.get("tag") or raw.get("_0") or ""
    loc = str(raw or "").strip()
    return loc or "en"


def _path_in_excluded(cand: Path, excluded_abs: set[Path]) -> bool:
    if not excluded_abs:
        return False
    try:
        rc = cand.resolve()
    except OSError:
        rc = cand
    for ex in excluded_abs:
        if rc == ex or ex in rc.parents:
            return True
    return False


def _discover_implicit_spm_resources(
    t_dir: Path,
    *,
    excluded_abs: set[Path] | None = None,
) -> list[Path]:
    """Auto-discover SwiftPM implicit target resources without explicit `resources:` rules.

    Matches SwiftPM conventions while skipping `exclude:` entries and hidden files/directories:
    `*.lproj`, `*.xcassets`, `*.xcstrings`, `*.storyboard`, `*.xib`, `*.xcdatamodeld`, and
    loose `.strings`/`.stringsdict` files outside `*.lproj`.
    """
    if not t_dir.is_dir():
        return []
    root = t_dir.resolve()
    excluded: set[Path] = set()
    for p in excluded_abs or set():
        try:
            excluded.add(p.resolve())
        except OSError:
            excluded.add(p)

    discovered: list[Path] = []
    for cur_str, dirnames, filenames in os.walk(root, followlinks=False):
        dirnames.sort()
        filenames.sort()
        cur = Path(cur_str)

        kept_dirs: list[str] = []
        for dname in dirnames:
            if dname.startswith("."):
                continue
            dpath = (cur / dname).resolve()
            if _path_in_excluded(dpath, excluded):
                continue
            dlow = dname.lower()
            if dlow.endswith(".docc"):
                continue
            if any(dlow.endswith(ext) for ext in _IMPLICIT_SPM_RESOURCE_DIR_EXTS):
                discovered.append(dpath)
                continue
            kept_dirs.append(dname)
        dirnames[:] = kept_dirs

        for fname in filenames:
            if fname.startswith("."):
                continue
            fpath = (cur / fname).resolve()
            if _path_in_excluded(fpath, excluded):
                continue
            ext = fpath.suffix.lower()
            if ext in _IMPLICIT_SPM_RESOURCE_FILE_EXTS:
                discovered.append(fpath)
            elif ext in _IMPLICIT_SPM_LOOSE_STRING_EXTS:
                try:
                    rel_parts = fpath.relative_to(root).parts
                except ValueError:
                    rel_parts = (fname,)
                if not any(part.lower().endswith(".lproj") for part in rel_parts[:-1]):
                    discovered.append(fpath)
    return discovered


def _parse_spm_resource_rule(rr: Any) -> tuple[str, str, str | None] | None:
    """Parse one `swift package dump-package` target resource entry into `(path, kind, localization)`."""
    if not isinstance(rr, dict) or not rr.get("path"):
        return None
    rel_path = str(rr["path"]).strip()
    if not rel_path:
        return None
    rule_raw = rr.get("rule")
    localization: str | None = None
    if isinstance(rule_raw, str):
        kind = "copy" if rule_raw.strip().lower() == "copy" else "process"
    elif isinstance(rule_raw, dict):
        if "copy" in rule_raw:
            kind = "copy"
        else:
            kind = "process"
            proc_cfg = rule_raw.get("process")
            if isinstance(proc_cfg, dict):
                loc_val = str(proc_cfg.get("localization") or "").strip()
                if loc_val:
                    localization = loc_val
    else:
        kind = "process"
    return (rel_path, kind, localization)


def _copy_tree_filtered(
    src_dir: Path,
    dst_dir: Path,
    *,
    excluded_abs: set[Path] | None = None,
) -> int:
    """Copy `src_dir` into `dst_dir` preserving nested subdirectories, skipping hidden/excluded entries."""
    if not src_dir.is_dir():
        return 0
    src_root = src_dir.resolve()
    excluded = {p.resolve() for p in (excluded_abs or set())}
    copied = 0
    dst_dir.mkdir(parents=True, exist_ok=True)
    for cur_str, dirnames, filenames in os.walk(src_root, followlinks=False):
        dirnames.sort()
        filenames.sort()
        cur = Path(cur_str)
        kept: list[str] = []
        for dname in dirnames:
            if dname.startswith("."):
                continue
            dpath = (cur / dname).resolve()
            if _path_in_excluded(dpath, excluded):
                continue
            kept.append(dname)
        dirnames[:] = kept

        rel_dir = cur.relative_to(src_root)
        target_dir = dst_dir if rel_dir == Path(".") else (dst_dir / rel_dir)
        target_dir.mkdir(parents=True, exist_ok=True)
        for fname in filenames:
            if fname.startswith("."):
                continue
            fpath = (cur / fname).resolve()
            if _path_in_excluded(fpath, excluded) or not fpath.is_file():
                continue
            shutil.copy2(fpath, target_dir / fname)
            copied += 1
    return copied


def _write_spm_resource_bundle_info_plist(
    rbundle: Path,
    *,
    pkg_name: str,
    target_name: str,
    default_localization: str = "en",
) -> Path:
    """Write standard `Info.plist` metadata into a SwiftPM `<Pkg>_<Target>.bundle`."""
    bundle_name = f"{pkg_name}_{target_name}"
    eff_loc = str(default_localization or "").strip() or "en"
    safe_pkg_id = re.sub(r"[^A-Za-z0-9-]", "-", pkg_name).strip("-") or "package"
    safe_tgt_id = re.sub(r"[^A-Za-z0-9-]", "-", target_name).strip("-") or "target"
    plist_data = {
        "CFBundleDevelopmentRegion": eff_loc,
        "CFBundleIdentifier": f"{safe_pkg_id}.{safe_tgt_id}.resources",
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundleName": bundle_name,
        "CFBundlePackageType": "BNDL",
    }
    plist_path = rbundle / "Info.plist"
    rbundle.mkdir(parents=True, exist_ok=True)
    plist_path.write_bytes(plistlib.dumps(plist_data, fmt=plistlib.FMT_XML, sort_keys=True))
    return plist_path


def _compile_spm_xcassets_list(
    xcassets_dirs: list[Path],
    rbundle: Path,
    *,
    pkg_name: str,
    target_name: str,
    platform: str,
) -> None:
    """Compile one or more `.xcassets` catalogs into `rbundle / 'Assets.car'` with clear diagnostics."""
    if not xcassets_dirs:
        return
    from src.xcassets_compiler import compile_xcassets

    unique_dirs: list[Path] = []
    seen: set[Path] = set()
    for xcd in xcassets_dirs:
        rx = xcd.resolve()
        if rx not in seen and rx.is_dir():
            seen.add(rx)
            unique_dirs.append(rx)
    if not unique_dirs:
        return

    def _run_one(src_catalog: Path, label: str) -> None:
        try:
            xc_res = compile_xcassets(src_catalog, rbundle, platform=platform)
        except Exception as exc:
            log_warn(f"Failed to compile SwiftPM xcassets {label} for {pkg_name}/{target_name}: {exc}")
            return
        car_p = str((xc_res or {}).get("assets_car_path") or "").strip()
        if car_p and Path(car_p).is_file():
            log_info(f"Compiled SwiftPM xcassets {label} -> {car_p} ({pkg_name}/{target_name})")
        else:
            log_warn(
                f"SwiftPM xcassets {label} for {pkg_name}/{target_name} produced no Assets.car entries "
                "(catalog empty or contains no compilable image/color/data/symbol sets)"
            )

    if len(unique_dirs) == 1:
        _run_one(unique_dirs[0], unique_dirs[0].name)
        return

    with tempfile.TemporaryDirectory(prefix="spm-xcassets-") as tmp_dir:
        merged = Path(tmp_dir) / "Merged.xcassets"
        merged.mkdir(parents=True, exist_ok=True)
        for idx, xcd in enumerate(unique_dirs):
            for child in sorted(xcd.iterdir()):
                if child.name.startswith("."):
                    continue
                if child.is_dir():
                    dst_child = merged / child.name
                    if dst_child.exists():
                        dst_child = merged / f"{idx}_{child.name}"
                    shutil.copytree(child, dst_child, dirs_exist_ok=True)
                elif child.is_file() and child.name == "Contents.json" and not (merged / "Contents.json").exists():
                    shutil.copy2(child, merged / "Contents.json")
        labels = ", ".join(d.name for d in unique_dirs)
        _run_one(merged, f"[{labels}]")


def _stage_spm_resource_bundle(
    rbundle: Path,
    *,
    t_dir: Path,
    pkg_name: str,
    target_name: str,
    res_rules: list[Any],
    implicit_resources: list[Path],
    excluded_abs: set[Path] | None = None,
    default_localization: str = "en",
    platform: str = "macos",
) -> Path:
    """Stage explicit `res_rules` and implicit SwiftPM resources into `rbundle` preserving hierarchy."""
    from src.xcassets_compiler import compile_xcstrings

    if rbundle.exists():
        shutil.rmtree(rbundle)
    rbundle.mkdir(parents=True, exist_ok=True)

    t_root = t_dir.resolve()
    excluded = {p.resolve() for p in (excluded_abs or set())}
    eff_loc = str(default_localization or "").strip() or "en"
    xcassets_dirs: list[Path] = []

    def _stage_xcstrings_file(src_file: Path, fallback_dst: Path) -> None:
        try:
            written = compile_xcstrings(src_file, rbundle)
            if written:
                return
            log_warn(f"SwiftPM xcstrings {src_file.name} ({pkg_name}/{target_name}) produced no .strings outputs; copying raw catalog")
        except Exception as exc:
            log_warn(f"Failed to compile SwiftPM xcstrings {src_file} ({pkg_name}/{target_name}): {exc}; copying raw catalog")
        fallback_dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src_file, fallback_dst)

    def _stage_processed_dir(dir_path: Path) -> None:
        droot = dir_path.resolve()
        dlow = droot.name.lower()
        if dlow.endswith(".lproj"):
            _copy_tree_filtered(droot, rbundle / droot.name, excluded_abs=excluded)
            return
        if dlow.endswith(".xcassets"):
            xcassets_dirs.append(droot)
            return
        if any(dlow.endswith(ext) for ext in _PRESERVED_BUNDLE_DIR_EXTS):
            _copy_tree_filtered(droot, rbundle / droot.name, excluded_abs=excluded)
            return

        for cur_str, dirnames, filenames in os.walk(droot, followlinks=False):
            dirnames.sort()
            filenames.sort()
            cur = Path(cur_str)
            kept: list[str] = []
            for dname in dirnames:
                if dname.startswith("."):
                    continue
                dpath = (cur / dname).resolve()
                if _path_in_excluded(dpath, excluded):
                    continue
                sub_low = dname.lower()
                if sub_low.endswith(".lproj"):
                    _copy_tree_filtered(dpath, rbundle / dname, excluded_abs=excluded)
                    continue
                if sub_low.endswith(".xcassets"):
                    xcassets_dirs.append(dpath)
                    continue
                if any(sub_low.endswith(ext) for ext in _PRESERVED_BUNDLE_DIR_EXTS):
                    rel_bundle = dpath.relative_to(droot)
                    _copy_tree_filtered(dpath, rbundle / rel_bundle, excluded_abs=excluded)
                    continue
                kept.append(dname)
            dirnames[:] = kept

            for fname in filenames:
                if fname.startswith("."):
                    continue
                fpath = (cur / fname).resolve()
                if _path_in_excluded(fpath, excluded) or not fpath.is_file():
                    continue
                rel_file = fpath.relative_to(droot)
                dst_file = rbundle / rel_file
                if fpath.suffix.lower() == ".xcstrings":
                    _stage_xcstrings_file(fpath, dst_file)
                else:
                    dst_file.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copy2(fpath, dst_file)

    # 1. Explicit SwiftPM `resources:` rules (`.copy(...)` and `.process(...)`)
    for rr in res_rules:
        parsed = _parse_spm_resource_rule(rr)
        if parsed is None:
            continue
        rel_p, rule_kind, rule_loc = parsed
        rp = (t_root / rel_p).resolve()
        if not rp.exists() or _path_in_excluded(rp, excluded):
            continue
        if rule_kind == "copy":
            if rp.is_file():
                shutil.copy2(rp, rbundle / rp.name)
            elif rp.is_dir():
                _copy_tree_filtered(rp, rbundle / rp.name, excluded_abs=excluded)
        else:
            if rp.is_dir():
                _stage_processed_dir(rp)
            elif rp.is_file():
                if rp.suffix.lower() == ".xcstrings":
                    _stage_xcstrings_file(rp, rbundle / rp.name)
                elif rule_loc and rule_loc.lower() == "default":
                    dst_loc = rbundle / f"{eff_loc}.lproj" / rp.name
                    dst_loc.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copy2(rp, dst_loc)
                elif rule_loc and rule_loc.lower() == "base":
                    dst_loc = rbundle / "Base.lproj" / rp.name
                    dst_loc.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copy2(rp, dst_loc)
                else:
                    shutil.copy2(rp, rbundle / rp.name)

    # 2. Implicit SwiftPM resources discovered in `t_dir`
    for imp in implicit_resources:
        rp = imp.resolve()
        if not rp.exists() or _path_in_excluded(rp, excluded):
            continue
        if rp.is_dir():
            _stage_processed_dir(rp)
        elif rp.is_file():
            try:
                rel_imp = rp.relative_to(t_root)
            except ValueError:
                rel_imp = Path(rp.name)
            dst_imp = rbundle / rel_imp
            if rp.suffix.lower() == ".xcstrings":
                _stage_xcstrings_file(rp, dst_imp)
            else:
                dst_imp.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(rp, dst_imp)

    # 3. Compile any `.xcassets` catalogs into `rbundle / "Assets.car"`
    _compile_spm_xcassets_list(
        xcassets_dirs,
        rbundle,
        pkg_name=pkg_name,
        target_name=target_name,
        platform=platform,
    )

    # 4. Write standard resource bundle Info.plist
    _write_spm_resource_bundle_info_plist(
        rbundle,
        pkg_name=pkg_name,
        target_name=target_name,
        default_localization=eff_loc,
    )
    return rbundle


_CLEAN_COMPILER_PLUGIN_SWIFT = r"""@_spi(PluginMessage) private import SwiftCompilerPluginMessageHandling
public import SwiftSyntaxMacros

public protocol CompilerPlugin {
    init()
    var providingMacros: [Macro.Type] { get }
}

struct _AppleCrossPluginErr: Error, CustomStringConvertible {
    var description: String
}

struct _AppleCrossMacroAdapter<P: CompilerPlugin>: PluginProvider {
    let plugin: P
    func resolveMacro(moduleName: String, typeName: String) throws -> Macro.Type {
        let wanted = "\(moduleName).\(typeName)"
        for m in plugin.providingMacros {
            if String(reflecting: m) == wanted {
                return m
            }
        }
        throw _AppleCrossPluginErr(description: "Macro '\(wanted)' not found in compiler plugin")
    }
}

extension CompilerPlugin {
    public static func main() throws {
        let conn = try StandardIOMessageConnection()
        let listener = CompilerPluginMessageListener(
            connection: conn,
            provider: _AppleCrossMacroAdapter(plugin: Self())
        )
        try listener.main()
    }
}
"""


def _find_host_swiftc_and_lib_dir() -> tuple[Path, Path] | None:
    """Locate host native `swiftc` (preserving `swiftc` symlink name for driver dispatch)
    and `<usr>/lib/swift/host` directory containing prebuilt `SwiftSyntax`."""
    candidates: list[Path] = []
    hit = which_linux_tool("swiftc") or shutil.which("swiftc")
    if hit:
        candidates.append(Path(os.path.abspath(hit)))
    for entry in os.environ.get("PATH", "").split(os.pathsep):
        if not entry:
            continue
        cand = Path(os.path.abspath(os.path.join(entry, "swiftc.exe" if os.name == "nt" else "swiftc")))
        if cand.is_file() and cand not in candidates:
            candidates.append(cand)
    for sc in candidates:
        try:
            real_sc = sc.resolve()
            head = real_sc.read_bytes()[:4]
        except OSError:
            continue
        if head[:2] == b"#!":
            continue
        host_lib = real_sc.parent.parent / "lib" / "swift" / "host"
        if (host_lib / "SwiftSyntax.swiftmodule").exists():
            return sc, host_lib
    return None


def _build_host_macro_executable(
    *,
    pkg_dir: Path,
    target_name: str,
    tobj: dict[str, Any],
    work_dir: Path,
) -> Path | None:
    found = _find_host_swiftc_and_lib_dir()
    if not found:
        log_warn(f"Host swiftc with prebuilt SwiftSyntax not found; skipping macro plugin {target_name!r}")
        return None
    host_swiftc, host_lib = found
    rel_path = str(tobj.get("path") or f"Sources/{target_name}")
    t_dir = (pkg_dir / rel_path).resolve()
    if not t_dir.is_dir():
        return None
    srcs = sorted(str(p) for p in t_dir.rglob("*.swift") if p.is_file())
    if not srcs:
        return None

    host_env = {
        k: v
        for k, v in os.environ.items()
        if k not in (
            "SDKROOT",
            "CPATH",
            "C_INCLUDE_PATH",
            "CPLUS_INCLUDE_PATH",
            "OBJC_INCLUDE_PATH",
            "CC",
            "CXX",
            "LD",
            "AR",
            "RANLIB",
            "CFLAGS",
            "CXXFLAGS",
            "LDFLAGS",
        )
        and not k.endswith("_DEPLOYMENT_TARGET")
        and not k.endswith("_SDKROOT")
    }
    macro_stage = work_dir / "spm-host-macros"
    macro_stage.mkdir(parents=True, exist_ok=True)
    host_mod_cache = macro_stage / "host-module-cache"
    host_mod_cache.mkdir(parents=True, exist_ok=True)
    cp_mod = macro_stage / "SwiftCompilerPlugin.swiftmodule"
    cp_lib = macro_stage / "libSwiftCompilerPlugin.a"
    if not (cp_mod.is_file() and cp_lib.is_file()):
        cp_src = macro_stage / "CompilerPlugin.swift"
        cp_src.write_text(_CLEAN_COMPILER_PLUGIN_SWIFT, encoding="utf-8", newline="\n")
        run_cmd(
            [
                str(host_swiftc),
                "-module-cache-path", str(host_mod_cache),
                "-I", str(host_lib),
                "-L", str(host_lib),
                "-module-name", "SwiftCompilerPlugin",
                "-parse-as-library",
                "-emit-module", "-emit-module-path", str(cp_mod),
                "-emit-library", "-static", "-o", str(cp_lib),
                str(cp_src),
            ],
            env=host_env,
        )

    safe_mod = re.sub(r"[^A-Za-z0-9_]", "_", target_name)
    exe_suffix = ".exe" if os.name == "nt" else ""
    exe_out = macro_stage / f"{safe_mod}-macro-plugin{exe_suffix}"
    if exe_out.is_file():
        return exe_out

    link_flags: list[str] = []
    if os.name != "nt":
        link_flags.extend(["-Xlinker", "-rpath", "-Xlinker", str(host_lib)])

    host_libs = [
        "SwiftCompilerPlugin",
        "SwiftCompilerPluginMessageHandling",
        "SwiftSyntaxMacroExpansion",
        "SwiftSyntaxMacros",
        "SwiftSyntaxBuilder",
        "SwiftParserDiagnostics",
        "SwiftParser",
        "SwiftOperators",
        "SwiftDiagnostics",
        "SwiftBasicFormat",
        "SwiftSyntax",
    ]
    macro_swift_flags: list[str] = []
    for st in tobj.get("settings") or []:
        if isinstance(st, dict) and str(st.get("tool") or "") == "swift":
            kind = st.get("kind") or {}
            if isinstance(kind, dict):
                if "enableUpcomingFeature" in kind:
                    fv = str(kind["enableUpcomingFeature"].get("_0") or "").strip()
                    if fv:
                        macro_swift_flags.extend(["-enable-upcoming-feature", fv])
                elif "enableExperimentalFeature" in kind:
                    fv = str(kind["enableExperimentalFeature"].get("_0") or "").strip()
                    if fv:
                        macro_swift_flags.extend(["-enable-experimental-feature", fv])

    cmd = [
        str(host_swiftc),
        "-module-cache-path", str(host_mod_cache),
        "-I", str(host_lib),
        "-I", str(macro_stage),
        "-L", str(host_lib),
        "-L", str(macro_stage),
        *[f"-l{lb}" for lb in host_libs],
        *link_flags,
        *macro_swift_flags,
        "-module-name", safe_mod,
        "-parse-as-library",
        *srcs,
        "-o", str(exe_out),
    ]
    run_cmd(cmd, env=host_env)
    return exe_out


class _SpmWorkspaceBuilder:
    def __init__(
        self,
        *,
        xproj: Path,
        project_root: Path,
        work_dir: Path,
        configuration: str,
    ) -> None:
        self.xproj = xproj
        self.project_root = project_root
        self.work_dir = work_dir
        self.configuration = configuration
        self.swift_cli = _find_host_swift_cli()
        self.pins = _load_package_resolved_pins(xproj, project_root)
        env_spm_cache = os.environ.get("APPLE_CROSS_SPM_CACHE_DIR", "").strip()
        self.checkouts_dir = Path(env_spm_cache).resolve() if env_spm_cache else (work_dir / "spm-checkouts")
        self.checkouts_dir.mkdir(parents=True, exist_ok=True)
        env_xcf_cache = os.environ.get("APPLE_CROSS_XCF_CACHE_DIR", "").strip()
        self.xcf_cache_dir = Path(env_xcf_cache).resolve() if env_xcf_cache else (work_dir / "spm-xcframeworks")
        self.xcf_cache_dir.mkdir(parents=True, exist_ok=True)
        self._pkg_dirs: dict[str, Path] = {}
        self._manifests: dict[str, dict[str, Any]] = {}
        self._built_targets: dict[tuple[str, str, str, str], SpmBuildArtifacts] = {}

    def register_local_package(self, ident: str, local_dir: Path) -> None:
        self._pkg_dirs[ident.lower()] = local_dir.resolve()

    def resolve_package_dir(self, ident_or_url: str) -> Path:
        key_norm = _norm_repo_key(ident_or_url)
        ident = _repo_identity(ident_or_url)
        for k in (key_norm, ident):
            if k in self._pkg_dirs:
                return self._pkg_dirs[k]

        # Check pre-populated checkouts directory first (case-insensitive)
        if self.checkouts_dir.is_dir():
            for child in self.checkouts_dir.iterdir():
                if child.is_dir() and child.name.lower() in (ident, key_norm) and (child / "Package.swift").is_file():
                    self._pkg_dirs[ident] = child.resolve()
                    return child.resolve()

        pin = self.pins.get(key_norm) or self.pins.get(ident)
        url = pin["url"] if pin else ident_or_url
        rev = pin.get("rev", "") if pin else ""
        dest = self.checkouts_dir / (ident or "pkg")
        if not (dest / "Package.swift").is_file():
            if dest.exists():
                shutil.rmtree(dest)
            if Path(url).is_dir():
                shutil.copytree(Path(url), dest)
            else:
                dest.mkdir(parents=True, exist_ok=True)
                run_cmd(["git", "init", "-q"], cwd=dest)
                run_cmd(["git", "remote", "add", "origin", url], cwd=dest)
                if rev:
                    res_f = run_cmd(
                        ["git", "-c", f"http.userAgent={_CRAWLER_UA}", "fetch", "--depth", "1", "origin", rev],
                        cwd=dest,
                        check=False,
                        capture_output=True,
                    )
                    if res_f.returncode == 0:
                        run_cmd(["git", "checkout", "-q", "FETCH_HEAD"], cwd=dest)
                    else:
                        shutil.rmtree(dest)
                        run_cmd(
                            ["git", "-c", f"http.userAgent={_CRAWLER_UA}", "clone", "--depth", "1", url, str(dest)]
                        )
                else:
                    shutil.rmtree(dest)
                    run_cmd(["git", "-c", f"http.userAgent={_CRAWLER_UA}", "clone", "--depth", "1", url, str(dest)])
        resolved = dest.resolve()
        self._pkg_dirs[ident] = resolved
        self._pkg_dirs[key_norm] = resolved
        return resolved

    def get_manifest(self, pkg_dir: Path) -> dict[str, Any]:
        key = str(pkg_dir.resolve())
        if key in self._manifests:
            return self._manifests[key]
        cache_json = self.work_dir / "spm-dump-cache" / f"{pkg_dir.name}.json"
        if cache_json.is_file():
            data = json.loads(cache_json.read_text(encoding="utf-8"))
            self._manifests[key] = data
            return data
        host_env = {
            k: v
            for k, v in os.environ.items()
            if k not in ("SDKROOT", "MACOSX_DEPLOYMENT_TARGET", "IPHONEOS_DEPLOYMENT_TARGET")
        }
        res = run_cmd(
            [self.swift_cli, "package", "--package-path", str(pkg_dir), "dump-package"],
            capture_output=True,
            env=host_env,
        )
        data = json.loads(res.stdout)
        cache_json.parent.mkdir(parents=True, exist_ok=True)
        cache_json.write_text(res.stdout, encoding="utf-8")
        self._manifests[key] = data
        return data

    def _resolve_dep_package_dir(self, parent_manifest: dict[str, Any], dep_pkg_ident: str) -> Path:
        want = dep_pkg_ident.strip().lower()
        for dep_entry in parent_manifest.get("dependencies") or []:
            sc_list = dep_entry.get("sourceControl")
            if isinstance(sc_list, list) and sc_list:
                sc = sc_list[0]
                sc_id = str(sc.get("identity") or "").lower()
                sc_legacy_name = str(
                    sc.get("nameForTargetDependencyResolutionOnly") or sc.get("name") or ""
                ).lower()
                loc = sc.get("location") or {}
                remote_list = loc.get("remote") if isinstance(loc, dict) else None
                remote_url = ""
                if isinstance(remote_list, list) and remote_list:
                    r0 = remote_list[0]
                    remote_url = str(r0.get("urlString") if isinstance(r0, dict) else r0)
                if want in (sc_id, sc_legacy_name, _repo_identity(remote_url)):
                    return self.resolve_package_dir(remote_url or want)
            fs_list = dep_entry.get("fileSystem")
            if isinstance(fs_list, list) and fs_list:
                fs = fs_list[0]
                fs_id = str(fs.get("identity") or "").lower()
                fs_legacy_name = str(
                    fs.get("nameForTargetDependencyResolutionOnly") or fs.get("name") or ""
                ).lower()
                fs_path = str(fs.get("path") or "")
                if want in (fs_id, fs_legacy_name) and fs_path:
                    return Path(fs_path).resolve()
        return self.resolve_package_dir(want)

    def build_product(
        self,
        pkg_dir: Path,
        product_name: str,
        *,
        platform: str,
        deployment_target: str,
        arch: str,
        module_dir: Path,
    ) -> SpmBuildArtifacts:
        manifest = self.get_manifest(pkg_dir)
        eff_deploy = resolve_manifest_platform_deployment_target(manifest, platform, deployment_target)
        target_names: list[str] = []
        for prod in manifest.get("products") or []:
            if str(prod.get("name") or "") == product_name:
                target_names.extend(str(t) for t in (prod.get("targets") or []))
                break
        if not target_names:
            # Fallback: target matching product_name directly
            for t in manifest.get("targets") or []:
                if str(t.get("name") or "") == product_name:
                    target_names.append(product_name)
                    break

        combined = SpmBuildArtifacts()
        if eff_deploy:
            combined.min_deployment_targets[platform] = eff_deploy
        for tname in target_names:
            sub = self.build_target(
                pkg_dir,
                tname,
                platform=platform,
                deployment_target=eff_deploy,
                arch=arch,
                module_dir=module_dir,
            )
            _merge_artifacts(combined, sub)
        return combined

    def build_target(
        self,
        pkg_dir: Path,
        target_name: str,
        *,
        platform: str,
        deployment_target: str,
        arch: str,
        module_dir: Path,
    ) -> SpmBuildArtifacts:
        manifest = self.get_manifest(pkg_dir)
        eff_deploy = resolve_manifest_platform_deployment_target(manifest, platform, deployment_target)
        cache_key = (str(pkg_dir.resolve()), target_name, platform, arch, eff_deploy)
        if cache_key in self._built_targets:
            return self._built_targets[cache_key]

        pkg_name = str(manifest.get("name") or pkg_dir.name)
        tobj: dict[str, Any] | None = None
        for t in manifest.get("targets") or []:
            if str(t.get("name") or "") == target_name:
                tobj = t
                break
        if tobj is None:
            empty = SpmBuildArtifacts()
            self._built_targets[cache_key] = empty
            return empty

        ttype = str(tobj.get("type") or "regular")
        out = SpmBuildArtifacts()
        if eff_deploy:
            out.min_deployment_targets[platform] = eff_deploy

        if ttype == "macro":
            exe_p = _build_host_macro_executable(
                pkg_dir=pkg_dir,
                target_name=target_name,
                tobj=tobj,
                work_dir=self.work_dir,
            )
            if exe_p is not None and exe_p.is_file():
                safe_mod = re.sub(r"[^A-Za-z0-9_]", "_", target_name)
                _add_unique(out.macro_plugin_executables, f"{exe_p}#{safe_mod}")
            self._built_targets[cache_key] = out
            return out

        # 1. Build direct dependencies first (topological bottom-up)
        for dep in tobj.get("dependencies") or []:
            if not isinstance(dep, dict):
                continue
            if "byName" in dep:
                bn_name, bn_cond = dep["byName"][0], dep["byName"][1]
                if not _condition_matches(bn_cond, platform=platform, configuration=self.configuration):
                    continue
                is_local_target = any(str(x.get("name") or "") == bn_name for x in (manifest.get("targets") or []))
                if is_local_target:
                    sub = self.build_target(
                        pkg_dir,
                        bn_name,
                        platform=platform,
                        deployment_target=eff_deploy,
                        arch=arch,
                        module_dir=module_dir,
                    )
                else:
                    dep_pkg = self._resolve_dep_package_dir(manifest, bn_name)
                    sub = self.build_product(
                        dep_pkg,
                        bn_name,
                        platform=platform,
                        deployment_target=eff_deploy,
                        arch=arch,
                        module_dir=module_dir,
                    )
                _merge_artifacts(out, sub)
                eff_deploy = max_deployment_target(eff_deploy, sub.min_deployment_targets.get(platform, ""))
                out.min_deployment_targets[platform] = eff_deploy
            elif "target" in dep:
                tn_name, tn_cond = dep["target"][0], dep["target"][1]
                if not _condition_matches(tn_cond, platform=platform, configuration=self.configuration):
                    continue
                sub = self.build_target(
                    pkg_dir,
                    tn_name,
                    platform=platform,
                    deployment_target=eff_deploy,
                    arch=arch,
                    module_dir=module_dir,
                )
                _merge_artifacts(out, sub)
                eff_deploy = max_deployment_target(eff_deploy, sub.min_deployment_targets.get(platform, ""))
                out.min_deployment_targets[platform] = eff_deploy
            elif "product" in dep:
                p_arr = dep["product"]
                p_name = str(p_arr[0])
                p_pkg_ident = str(p_arr[1] or p_name)
                p_cond = p_arr[3] if len(p_arr) > 3 else None
                if not _condition_matches(p_cond, platform=platform, configuration=self.configuration):
                    continue
                dep_pkg = self._resolve_dep_package_dir(manifest, p_pkg_ident)
                sub = self.build_product(
                    dep_pkg,
                    p_name,
                    platform=platform,
                    deployment_target=eff_deploy,
                    arch=arch,
                    module_dir=module_dir,
                )
                _merge_artifacts(out, sub)
                eff_deploy = max_deployment_target(eff_deploy, sub.min_deployment_targets.get(platform, ""))
                out.min_deployment_targets[platform] = eff_deploy

        # 2. Materialize this target
        if ttype == "binary":
            if tobj.get("url"):
                xcf_dir = _download_binary_xcframework_zip(
                    str(tobj["url"]),
                    str(tobj.get("checksum") or ""),
                    self.xcf_cache_dir,
                    target_name,
                )
            else:
                rel_p = str(tobj.get("path") or f"{target_name}.xcframework")
                xcf_dir = (pkg_dir / rel_p).resolve()
            sl = resolve_xcframework_slice(xcf_dir, platform=platform, arch=arch, simulator=False)
            if sl.headers_dir and sl.headers_dir.is_dir():
                _add_unique(out.include_dirs, sl.headers_dir)
                for mm in sorted(sl.headers_dir.rglob("module.modulemap")):
                    _add_unique(out.modulemap_files, mm)
                    _add_unique(out.include_dirs, mm.parent)
            if sl.binary_kind == "static":
                _add_unique(out.static_archives, sl.binary_path)
                if sl.library_path.suffix.lower() == ".framework":
                    _add_unique(out.framework_search_dirs, sl.slice_dir)
                try:
                    raw_ar = sl.binary_path.read_bytes()
                    if b"__ZNSt3__1" in raw_ar or b"___gxx_personality" in raw_ar:
                        _add_unique(out.linked_libraries, "c++")
                except OSError:
                    pass
            elif sl.library_path.suffix.lower() == ".framework":
                _add_unique(out.framework_search_dirs, sl.slice_dir)
                _add_unique(out.linked_frameworks, sl.library_path.stem)
                _add_unique(out.dynamic_frameworks, sl.library_path)
            else:
                _add_unique(out.static_archives, sl.library_path)
            self._built_targets[cache_key] = out
            return out

        rel_tpath = tobj.get("path")
        t_dir = (pkg_dir / str(rel_tpath)).resolve() if rel_tpath else (pkg_dir / "Sources" / target_name).resolve()
        if not t_dir.is_dir() and not rel_tpath and (pkg_dir / "Sources").is_dir():
            subdirs = [d for d in sorted((pkg_dir / "Sources").iterdir()) if d.is_dir()]
            if len(subdirs) == 1:
                t_dir = subdirs[0].resolve()

        if ttype == "system":
            if t_dir.is_dir():
                _add_unique(out.include_dirs, t_dir)
                mm = t_dir / "module.modulemap"
                if mm.is_file():
                    _add_unique(out.modulemap_files, mm)
            self._built_targets[cache_key] = out
            return out

        if ttype != "regular" or not t_dir.is_dir():
            self._built_targets[cache_key] = out
            return out

        # Parse target settings
        c_inc_dirs: list[Path] = []
        c_flags: list[str] = []
        swift_flags: list[str] = []
        for st in tobj.get("settings") or []:
            if not isinstance(st, dict):
                continue
            if not _condition_matches(st.get("condition"), platform=platform, configuration=self.configuration):
                continue
            tool = str(st.get("tool") or "")
            kind = st.get("kind") or {}
            if not isinstance(kind, dict):
                continue
            if tool in ("c", "cxx"):
                if "headerSearchPath" in kind:
                    h_rel = str(kind["headerSearchPath"].get("_0") or "")
                    hp = (t_dir / h_rel).resolve()
                    if hp.is_dir():
                        _add_unique(c_inc_dirs, hp)
                elif "define" in kind:
                    d_val = str(kind["define"].get("_0") or "")
                    if d_val:
                        c_flags.append(f"-D{d_val}")
                elif "unsafeFlags" in kind:
                    c_flags.extend(str(x) for x in (kind["unsafeFlags"].get("_0") or []))
            elif tool == "swift":
                if "define" in kind:
                    d_val = str(kind["define"].get("_0") or "")
                    if d_val:
                        swift_flags.append(f"-D{d_val}")
                elif "enableExperimentalFeature" in kind:
                    f_val = str(kind["enableExperimentalFeature"].get("_0") or "")
                    if f_val:
                        swift_flags.extend(["-enable-experimental-feature", f_val])
                elif "enableUpcomingFeature" in kind:
                    f_val = str(kind["enableUpcomingFeature"].get("_0") or "")
                    if f_val:
                        swift_flags.extend(["-enable-upcoming-feature", f_val])
                elif "swiftLanguageMode" in kind:
                    m_val = str(kind["swiftLanguageMode"].get("_0") or "")
                    if m_val:
                        swift_flags.extend(["-swift-version", m_val])
                elif "defaultIsolation" in kind:
                    iso_val = str(kind["defaultIsolation"].get("_0") or "").strip()
                    if iso_val and iso_val.lower() not in ("nonisolated", "none"):
                        swift_flags.extend(["-default-isolation", iso_val])
                elif "strictMemorySafety" in kind:
                    swift_flags.append("-strict-memory-safety")
                elif "unsafeFlags" in kind:
                    swift_flags.extend(str(x) for x in (kind["unsafeFlags"].get("_0") or []))
            elif tool == "linker":
                if "linkedFramework" in kind:
                    fw_val = str(kind["linkedFramework"].get("_0") or "")
                    if fw_val:
                        _add_unique(out.linked_frameworks, fw_val)
                elif "linkedLibrary" in kind:
                    lib_val = str(kind["linkedLibrary"].get("_0") or "")
                    if lib_val:
                        _add_unique(out.linked_libraries, lib_val)

        # Collect source files respecting `exclude` and `sources`
        target_exclude_abs = {(t_dir / str(ex)).resolve() for ex in (tobj.get("exclude") or [])}
        excluded_abs = set(target_exclude_abs)
        res_rules = tobj.get("resources") or []
        for rr in res_rules:
            if isinstance(rr, dict) and rr.get("path"):
                rp = (t_dir / str(rr["path"])).resolve()
                if rp.exists():
                    excluded_abs.add(rp)

        t_dir_resolved = t_dir.resolve()

        def _is_excluded(cand: Path) -> bool:
            rc = cand.resolve()
            try:
                rel_parts = rc.relative_to(t_dir_resolved).parts
            except ValueError:
                rel_parts = (rc.name,)
            if any(p.startswith(".") for p in rel_parts):
                return True
            for ex in excluded_abs:
                if rc == ex or ex in rc.parents:
                    return True
            for part in rel_parts:
                if part.endswith((".xcassets", ".docc", ".xcdatamodeld", ".bundle", ".lproj")):
                    return True
            return False

        explicit_sources = tobj.get("sources")
        search_roots: list[Path] = []
        if isinstance(explicit_sources, list) and explicit_sources:
            for sp in explicit_sources:
                cand_s = (t_dir / str(sp)).resolve()
                if cand_s.exists():
                    search_roots.append(cand_s)
        else:
            search_roots.append(t_dir)

        swift_files: list[Path] = []
        c_files: list[Path] = []
        cxx_files: list[Path] = []
        for sroot in search_roots:
            items = [sroot] if sroot.is_file() else sorted(sroot.rglob("*"))
            for item in items:
                if not item.is_file() or _is_excluded(item):
                    continue
                ext = item.suffix.lower()
                if ext in _SWIFT_EXTS and item not in swift_files:
                    swift_files.append(item)
                elif ext in _C_EXTS and item not in c_files:
                    c_files.append(item)
                elif ext in _CXX_EXTS and item not in cxx_files:
                    cxx_files.append(item)

        # Resolve publicHeadersPath for Clang / header-only targets
        raw_pub_hdr = tobj.get("publicHeadersPath")
        if raw_pub_hdr is None:
            pub_hdr_dir = t_dir / "include"
        elif str(raw_pub_hdr).strip() in ("", "."):
            pub_hdr_dir = t_dir
        else:
            pub_hdr_dir = (t_dir / str(raw_pub_hdr)).resolve()

        has_clang_headers = (not swift_files) and pub_hdr_dir.is_dir() and any(pub_hdr_dir.rglob("*.h"))
        if c_files or cxx_files or has_clang_headers:
            inc_stage_root = self.work_dir / "spm-include-stage" / f"{pkg_dir.name}_{target_name}"
            mod_inc_dir = inc_stage_root / target_name
            has_nested_mod_dir = pub_hdr_dir.is_dir() and (pub_hdr_dir / target_name).is_dir()
            if has_nested_mod_dir and inc_stage_root.exists():
                shutil.rmtree(inc_stage_root)
            if pub_hdr_dir.is_dir() and not has_nested_mod_dir:
                mod_inc_dir.mkdir(parents=True, exist_ok=True)
                for hfile in sorted(pub_hdr_dir.rglob("*.h")):
                    if _is_excluded(hfile):
                        continue
                    dst_h = mod_inc_dir / hfile.name
                    if not os.path.lexists(dst_h):
                        try:
                            if os.name != "nt" and not is_flat_sdk_requested():
                                os.symlink(hfile.resolve(), dst_h)
                            else:
                                shutil.copy2(hfile, dst_h)
                        except OSError:
                            shutil.copy2(hfile, dst_h)
                sibling_umbrella = pub_hdr_dir.parent / f"{target_name}.h"
                if sibling_umbrella.is_file() and not os.path.lexists(mod_inc_dir / f"{target_name}.h"):
                    shutil.copy2(sibling_umbrella, mod_inc_dir / f"{target_name}.h")
                _add_unique(out.include_dirs, inc_stage_root)

            if pub_hdr_dir.is_dir():
                _add_unique(out.include_dirs, pub_hdr_dir)
            for cid in c_inc_dirs:
                _add_unique(out.include_dirs, cid)

            existing_mm = pub_hdr_dir / "module.modulemap"
            if existing_mm.is_file():
                _add_unique(out.modulemap_files, existing_mm)
            elif (pub_hdr_dir.is_dir() and any(pub_hdr_dir.rglob("*.h"))) or any(mod_inc_dir.rglob("*.h")):
                mm_dir = self.work_dir / "spm-modulemaps" / f"{pkg_dir.name}_{target_name}"
                mm_dir.mkdir(parents=True, exist_ok=True)
                mm_file = mm_dir / "module.modulemap"
                safe_c_mod = re.sub(r"[^A-Za-z0-9_]", "_", target_name)
                if has_nested_mod_dir and any((pub_hdr_dir / target_name).rglob("*.h")):
                    canon_hdr_root = pub_hdr_dir / target_name
                elif pub_hdr_dir.is_dir() and any(pub_hdr_dir.rglob("*.h")):
                    canon_hdr_root = pub_hdr_dir
                else:
                    canon_hdr_root = mod_inc_dir
                canon_hdrs = [h for h in sorted(canon_hdr_root.rglob("*.h")) if not _is_excluded(h)]
                umbrella_hdr = canon_hdr_root / f"{target_name}.h"
                if umbrella_hdr.is_file() and len(canon_hdrs) == 1:
                    mm_body = (
                        f"module {safe_c_mod} {{\n"
                        f'    umbrella header "{umbrella_hdr.as_posix()}"\n'
                        f"    export *\n"
                        f"}}\n"
                    )
                else:
                    mm_body = (
                        f"module {safe_c_mod} {{\n"
                        f'    umbrella "{canon_hdr_root.as_posix()}"\n'
                        f"    export *\n"
                        f"}}\n"
                    )
                mm_file.write_text(mm_body, encoding="utf-8")
                _add_unique(out.modulemap_files, mm_file)

        # Discover implicit SwiftPM resources & stage Bundle.module / SWIFTPM_MODULE_BUNDLE accessor
        default_localization = _resolve_default_localization(manifest)
        implicit_resources = _discover_implicit_spm_resources(t_dir, excluded_abs=excluded_abs)
        has_declared_or_implicit_resources = bool(res_rules) or bool(implicit_resources)
        objc_files = [cf for cf in [*c_files, *cxx_files] if cf.suffix.lower() in (".m", ".mm")]
        needs_swift_bundle = any(
            _swift_source_uses_bundle_module(sf.read_text(encoding="utf-8", errors="ignore"))
            for sf in swift_files
        )
        needs_objc_bundle = any(
            "SWIFTPM_MODULE_BUNDLE" in of.read_text(encoding="utf-8", errors="ignore") for of in objc_files
        )
        has_resource_bundle = has_declared_or_implicit_resources or needs_swift_bundle or needs_objc_bundle
        rbundle: Path | None = None
        if has_resource_bundle:
            gen_dir = self.work_dir / "spm-generated" / f"{pkg_dir.name}_{target_name}"
            gen_dir.mkdir(parents=True, exist_ok=True)
            if swift_files:
                acc_file = gen_dir / "resource_bundle_accessor.swift"
                acc_file.write_text(_synthesize_bundle_module_swift(pkg_name, target_name), encoding="utf-8")
                swift_files.append(acc_file)
            if objc_files and (has_declared_or_implicit_resources or needs_objc_bundle):
                acc_h = gen_dir / "resource_bundle_accessor.h"
                acc_m = gen_dir / "resource_bundle_accessor.m"
                h_txt, m_txt = _synthesize_objc_bundle_accessor(pkg_name, target_name)
                acc_h.write_text(h_txt, encoding="utf-8")
                acc_m.write_text(m_txt, encoding="utf-8")
                c_files.append(acc_m)
                c_flags.extend(["-include", str(acc_h)])

            rbundle = self.work_dir / "spm-resource-bundles" / f"{pkg_name}_{target_name}.bundle"

        # Compile C/C++/ObjC and/or Swift into static archive
        eff_arch = "x86_64" if (platform == "macos" and arch == "x86_64") else "arm64"
        wrapper_prefix_map = {
            "ios": "ios-arm64",
            "macos": ("macos-x64" if eff_arch == "x86_64" else "macos-arm64"),
            "watchos": "watchos-arm64",
            "tvos": "tvos-arm64",
            "visionos": "visionos-arm64",
        }
        w_prefix = wrapper_prefix_map.get(platform, "ios-arm64")
        swiftc = which_linux_tool(f"{w_prefix}-swiftc")
        clang_c = which_linux_tool(f"{w_prefix}-clang")
        clang_cxx = which_linux_tool(f"{w_prefix}-clang++")
        ar_bin = which_linux_tool("llvm-ar") or which_linux_tool("llvm-ar-19") or which_linux_tool("ar")
        if (swift_files or c_files or cxx_files) and not ar_bin:
            raise RuntimeError("Missing llvm-ar / ar for SwiftPM static archive creation")

        safe_pkg = re.sub(r"[^A-Za-z0-9_]", "_", pkg_dir.name)
        safe_tgt = re.sub(r"[^A-Za-z0-9_]", "_", target_name)
        lib_out = self.work_dir / "spm-libs" / f"{platform}-{eff_arch}" / f"libSPM_{safe_pkg}_{safe_tgt}.a"
        lib_out.parent.mkdir(parents=True, exist_ok=True)
        obj_dir = self.work_dir / "spm-objs" / f"{platform}-{eff_arch}" / f"{safe_pkg}_{safe_tgt}"
        obj_dir.mkdir(parents=True, exist_ok=True)

        if cxx_files:
            _add_unique(out.linked_libraries, "c++")
        if c_files or cxx_files:
            sdk_env_map = {
                "ios": "IPHONEOS_SDKROOT",
                "watchos": "WATCHOS_SDKROOT",
                "tvos": "APPLETVOS_SDKROOT",
                "visionos": "XROS_SDKROOT",
                "macos": "MACOSX_SDKROOT",
            }
            sdk_p = os.environ.get(sdk_env_map.get(platform, "SDKROOT"), "") or os.environ.get("SDKROOT", "")
            fw_dir = (Path(sdk_p) / "System/Library/Frameworks") if sdk_p else None
            if fw_dir and fw_dir.is_dir():
                hdr_scan_files = [*c_files, *cxx_files]
                if pub_hdr_dir.is_dir():
                    hdr_scan_files.extend(sorted(pub_hdr_dir.rglob("*.h")))
                for cf in hdr_scan_files:
                    try:
                        ctext = cf.read_text(encoding="utf-8", errors="ignore")
                    except OSError:
                        continue
                    for m_fw in re.finditer(r"^\s*#\s*(?:import|include)\s*<([A-Za-z0-9_]+)/", ctext, re.M):
                        cand_fw = m_fw.group(1)
                        if (fw_dir / f"{cand_fw}.framework").is_dir():
                            _add_unique(out.linked_frameworks, cand_fw)

        swift_objc_root = self.work_dir / "spm-swift-objc" / f"{platform}-{eff_arch}"
        swift_objc_dir = swift_objc_root / safe_tgt
        swift_objc_hdr = swift_objc_dir / f"{safe_tgt}-Swift.h"
        swift_objc_mm = swift_objc_dir / "module.modulemap"

        done_marker = lib_out.with_suffix(".done")
        swift_mod_ok = (not swift_files) or (
            (module_dir / f"{safe_tgt}.swiftmodule").is_file() and swift_objc_mm.is_file()
        )
        rbundle_ok = (rbundle is None) or (rbundle.is_dir() and (rbundle / "Info.plist").is_file())
        if done_marker.is_file() and lib_out.is_file() and swift_mod_ok and rbundle_ok:
            if swift_files and swift_objc_mm.is_file():
                _add_unique(out.swift_objc_include_dirs, swift_objc_root)
                _add_unique(out.swift_objc_include_dirs, swift_objc_dir)
                _add_unique(out.swift_objc_modulemaps, swift_objc_mm)
            if rbundle is not None:
                _add_unique(out.resource_bundles, rbundle)
            _add_unique(out.static_archives, lib_out)
            self._built_targets[cache_key] = out
            return out

        shared_spm_root = resolve_shared_spm_cache_dir()
        shared_unit_dir: Path | None = None
        if shared_spm_root is not None and (swift_files or c_files or cxx_files):
            _inferred_sv_key = _resolve_spm_swift_version(manifest, swift_flags) or "default"
            _swiftc_banner = _get_swiftc_version_banner(swiftc)
            _extra_cache_files = _collect_target_cache_extra_files(
                t_dir=t_dir,
                pub_hdr_dir=pub_hdr_dir,
                out=out,
                c_flags=c_flags,
            )
            _resource_cache_files = _collect_target_cache_resource_files(
                t_dir=t_dir,
                res_rules=res_rules,
                implicit_resources=implicit_resources,
                excluded_abs=target_exclude_abs,
            )
            _u_key = compute_spm_target_cache_key(
                pkg_name=pkg_name,
                target_name=target_name,
                platform=platform,
                arch=eff_arch,
                deployment_target=eff_deploy,
                swift_version=f"{_inferred_sv_key}|{_swiftc_banner}",
                swift_flags=swift_flags,
                c_flags=c_flags,
                source_files=[*swift_files, *c_files, *cxx_files],
                extra_files=_extra_cache_files,
                resource_files=_resource_cache_files,
                resource_root=t_dir,
                resource_rules=res_rules,
                default_localization=default_localization,
            )
            shared_unit_dir = shared_spm_root / f"{safe_pkg}_{safe_tgt}_{platform}_{eff_arch}_{_u_key}"
            with _SharedUnitLock(shared_spm_root / f"{shared_unit_dir.name}.lock"):
                if _restore_from_shared_spm_unit(
                    shared_unit_dir,
                    lib_out=lib_out,
                    module_dir=module_dir,
                    safe_tgt=safe_tgt,
                    swift_files=swift_files,
                    swift_objc_root=swift_objc_root,
                    swift_objc_dir=swift_objc_dir,
                    swift_objc_hdr=swift_objc_hdr,
                    swift_objc_mm=swift_objc_mm,
                    out=out,
                    resource_bundle_dst=rbundle,
                ):
                    log_info(f"Reused shared-spm cached target {pkg_name}/{target_name} ({_u_key[:10]})")
                    self._built_targets[cache_key] = out
                    return out

        if rbundle is not None:
            _stage_spm_resource_bundle(
                rbundle,
                t_dir=t_dir,
                pkg_name=pkg_name,
                target_name=target_name,
                res_rules=res_rules,
                implicit_resources=implicit_resources,
                excluded_abs=target_exclude_abs,
                default_localization=default_localization,
                platform=platform,
            )
            _add_unique(out.resource_bundles, rbundle)

        obj_files: list[Path] = []
        if c_files or cxx_files:
            all_inc = [t_dir, *c_inc_dirs, *out.include_dirs, *out.swift_objc_include_dirs]
            if pub_hdr_dir.is_dir() and pub_hdr_dir not in all_inc:
                all_inc.insert(0, pub_hdr_dir)
            # Make dependency & sibling binaryTarget modulemaps visible, excluding this target's own synthesized modulemap
            own_mm_dir = self.work_dir / "spm-modulemaps" / f"{pkg_dir.name}_{target_name}"
            sibling_mms = [m for m in [*out.modulemap_files, *out.swift_objc_modulemaps] if m.parent != own_mm_dir]
            for sib_t in manifest.get("targets") or []:
                if str(sib_t.get("type") or "") == "binary" and str(sib_t.get("name") or "") != target_name:
                    try:
                        sib_art = self.build_target(
                            pkg_dir,
                            str(sib_t["name"]),
                            platform=platform,
                            deployment_target=deployment_target,
                            arch=arch,
                            module_dir=module_dir,
                        )
                        for sid in sib_art.include_dirs:
                            if sid not in all_inc:
                                all_inc.append(sid)
                        for smm in sib_art.modulemap_files:
                            if smm not in sibling_mms:
                                sibling_mms.append(smm)
                    except Exception:
                        pass

            inc_args = [f"-I{d}" for d in all_inc if d.is_dir()]
            fw_args = [f"-F{fd}" for fd in out.framework_search_dirs if fd.is_dir()]
            mm_args = [f"-fmodule-map-file={mm}" for mm in sibling_mms if mm.is_file()]

            import src.common as _common_mod
            from src.rust_core import plan_and_compile_auto_pch, run_rust_gpu_mega_compile

            all_spm_c = [*c_files, *cxx_files]
            spm_plan: list[tuple[int, Path, str, list[str], Path]] = []
            for idx, src in enumerate(all_spm_c):
                is_cxx = src.suffix.lower() in _CXX_EXTS
                comp = clang_cxx if is_cxx else clang_c
                if not comp:
                    raise RuntimeError(f"Missing {w_prefix}-clang cross-compiler for {src}")
                obj_p = obj_dir / f"c_{idx}_{src.stem}.o"
                u_flags = [
                    "-O2",
                    "-Wno-deprecated-declarations",
                    "-DSWIFT_PACKAGE=1",
                    *inc_args,
                    *fw_args,
                    f"-I{src.parent}",
                    *(c_flags if src.suffix.lower() in (".m", ".mm") else [f for f in c_flags if "resource_bundle_accessor.h" not in f and f != "-include"]),
                ]
                if src.suffix.lower() == ".m":
                    u_flags.extend(["-fobjc-arc", "-fmodules", f"-fmodule-name={safe_tgt}", *mm_args])
                elif src.suffix.lower() == ".mm":
                    u_flags.append("-fobjc-arc")
                if is_cxx:
                    u_flags.append("-std=c++20")
                spm_plan.append((idx, src, comp, u_flags, obj_p))

            max_cc_workers = min(8, os.cpu_count() or 4)
            enable_auto_pch = (run_cmd is _common_mod.run_cmd) or (os.environ.get("APPLE_CROSS_FORCE_AUTO_PCH") == "1")
            spm_gpu_done: set[int] = set()
            if (
                enable_auto_pch
                and eff_arch == "arm64"
                and os.environ.get("APPLE_CROSS_DISABLE_GPU_CC", "").strip() != "1"
            ):
                spm_c_items = [
                    it
                    for it in spm_plan
                    if it[1].suffix.lower() == ".c"
                    and "-include" not in it[3]
                    and not any(f.startswith(("-fsanitize", "-flto", "-x")) for f in it[3])
                ]
                if spm_c_items:
                    mega_tus = [
                        {
                            "input": str(u_src),
                            "output": str(u_out),
                            "include_dirs": [f[2:] for f in u_flags if f.startswith("-I") and len(f) > 2],
                            "defines": [f[2:] for f in u_flags if f.startswith("-D") and len(f) > 2],
                        }
                        for (_, u_src, _, u_flags, u_out) in spm_c_items
                    ]
                    mega_rep = run_rust_gpu_mega_compile(
                        {
                            "platform": platform,
                            "deployment_target": eff_deploy,
                            "gpu_backend": os.environ.get("APPLE_CROSS_GPU_BACKEND", "auto"),
                            "tus": mega_tus,
                        },
                        work_dir=obj_dir,
                        allow_partial=True,
                    )
                    if isinstance(mega_rep, dict):
                        failed_local = {
                            int(pair[0])
                            for pair in mega_rep.get("failed_tus", ())
                            if isinstance(pair, (list, tuple)) and pair
                        }
                        for local_i, (u_idx, _, _, _, u_out) in enumerate(spm_c_items):
                            if local_i not in failed_local and u_out.is_file() and u_out.stat().st_size > 0:
                                spm_gpu_done.add(u_idx)

            remaining_spm_plan = [it for it in spm_plan if it[0] not in spm_gpu_done]
            spm_units: list[dict[str, object]] = [
                {"id": f"spm_{it[0]}", "source": str(it[1]), "compiler": it[2], "args": it[3]}
                for it in remaining_spm_plan
                if it[1].suffix.lower() != ".s"
            ]
            pch_map = plan_and_compile_auto_pch(
                spm_units,
                pch_dir=obj_dir / ".auto-pch",
                compile_runner=run_cmd,
                max_workers=max_cc_workers,
                enabled=enable_auto_pch,
            )

            def _compile_one_c(item: tuple[int, Path, str, list[str], Path]) -> Path:
                idx, src, comp, u_flags, obj_p = item
                pch_file = pch_map.get(f"spm_{idx}")
                if pch_file:
                    try:
                        run_cmd([comp, *u_flags, "-include-pch", pch_file, "-c", str(src), "-o", str(obj_p)])
                        return obj_p
                    except Exception:
                        pass
                cc_cmd = [comp, *u_flags, "-c", str(src), "-o", str(obj_p)]
                try:
                    run_cmd(cc_cmd)
                except Exception:
                    if "-fmodules" in cc_cmd:
                        _cidx = cc_cmd.index("-c") if "-c" in cc_cmd else len(cc_cmd)
                        _retry_cmd = [*cc_cmd[:_cidx], "-include", str(Path(__file__).resolve().parent / "_stdatomic_fmodules_shim.h"), *cc_cmd[_cidx:]]
                        run_cmd(_retry_cmd)
                    else:
                        raise
                return obj_p

            if remaining_spm_plan:
                with concurrent.futures.ThreadPoolExecutor(max_workers=max_cc_workers) as pool:
                    list(pool.map(_compile_one_c, remaining_spm_plan))
            obj_files.extend(it[4] for it in spm_plan)

        if swift_files:
            if not swiftc:
                raise RuntimeError(f"Missing {w_prefix}-swiftc wrapper")
            from src.xcodeproj_builder import _resolve_swift_module_cache
            from src.host_adapter import maybe_spill_response_file

            mod_cache = _resolve_swift_module_cache(platform)
            llvm_sys = "xros" if platform == "visionos" else platform
            triple = f"{eff_arch}-apple-{llvm_sys}{eff_deploy}"
            module_dir.mkdir(parents=True, exist_ok=True)
            swift_objc_dir.mkdir(parents=True, exist_ok=True)
            swift_obj = obj_dir / f"{safe_tgt}_swift.o"

            scmd: list[str] = [
                swiftc,
                "-target",
                triple,
                "-module-name",
                safe_tgt,
                "-package-name",
                pkg_name,
                "-module-cache-path",
                str(mod_cache),
                "-whole-module-optimization",
                "-j",
                str(min(os.cpu_count() or 4, 4)),
                "-O",
                "-DSWIFT_PACKAGE",
                "-suppress-warnings",
                "-parse-as-library",
                *setup_tools.ensure_builtin_macro_plugin_flags(self.work_dir, Path(swiftc)),
                *([arg for mp in out.macro_plugin_executables for arg in ("-Xfrontend", "-load-plugin-executable", "-Xfrontend", mp)]),
                "-emit-module",
                "-emit-module-path",
                str(module_dir / f"{safe_tgt}.swiftmodule"),
                "-emit-objc-header",
                "-emit-objc-header-path",
                str(swift_objc_hdr),
                "-I",
                str(module_dir),
            ]
            for inc_d in out.include_dirs:
                if inc_d.is_dir():
                    scmd.extend(["-I", str(inc_d), "-Xcc", f"-I{inc_d}"])
            for mm_f in out.modulemap_files:
                if mm_f.is_file():
                    scmd.extend(["-Xcc", f"-fmodule-map-file={mm_f}"])
            for fd in out.framework_search_dirs:
                if fd.is_dir():
                    scmd.extend(["-F", str(fd)])
            inferred_sv = _resolve_spm_swift_version(manifest, swift_flags)
            if inferred_sv:
                scmd.extend(["-swift-version", inferred_sv])
            scmd.extend(swift_flags)
            scmd.extend(["-c", *(str(sf) for sf in swift_files), "-o", str(swift_obj)])

            log_info(f"Compiling SwiftPM target {pkg_name}/{target_name} ({platform}-{eff_arch}, {len(swift_files)} Swift)...")
            sdk_env_lookup = {
                "ios": "IPHONEOS_SDKROOT",
                "watchos": "WATCHOS_SDKROOT",
                "tvos": "APPLETVOS_SDKROOT",
                "visionos": "XROS_SDKROOT",
                "macos": "MACOSX_SDKROOT",
            }
            child_env = dict(os.environ)
            tsdk = os.environ.get(sdk_env_lookup.get(platform, "SDKROOT"), "")
            if tsdk:
                child_env["SDKROOT"] = tsdk
            spilled, rsp = maybe_spill_response_file(scmd, rsp_dir=self.work_dir, prefix=f"spm-{safe_tgt}-")
            try:
                run_cmd(spilled, env=child_env)
            finally:
                if rsp is not None:
                    rsp.unlink(missing_ok=True)
            if not swift_objc_hdr.is_file():
                swift_objc_hdr.write_text(f"// Empty generated ObjC header for {safe_tgt}\n", encoding="utf-8")
            swift_objc_mm.write_text(
                f"module {safe_tgt} {{\n"
                f'    header "{swift_objc_hdr.as_posix()}"\n'
                f"    export *\n"
                f"}}\n",
                encoding="utf-8",
            )
            _add_unique(out.swift_objc_include_dirs, swift_objc_root)
            _add_unique(out.swift_objc_include_dirs, swift_objc_dir)
            _add_unique(out.swift_objc_modulemaps, swift_objc_mm)
            obj_files.append(swift_obj)

        if obj_files:
            if lib_out.exists():
                lib_out.unlink()
            run_cmd([ar_bin, "rcs", str(lib_out), *(str(o) for o in obj_files)])
            _add_unique(out.static_archives, lib_out)
            (lib_out.with_suffix(".done")).write_text("ok\n", encoding="utf-8")
            if shared_spm_root is not None and shared_unit_dir is not None:
                with _SharedUnitLock(shared_spm_root / f"{shared_unit_dir.name}.lock"):
                    _save_to_shared_spm_unit(
                        shared_unit_dir,
                        lib_out=lib_out,
                        module_dir=module_dir,
                        safe_tgt=safe_tgt,
                        swift_files=swift_files,
                        swift_objc_hdr=swift_objc_hdr,
                        resource_bundle=rbundle,
                    )

        self._built_targets[cache_key] = out
        return out


def _add_unique(lst: list[Any], item: Any) -> None:
    if item not in lst:
        lst.append(item)


def _merge_artifacts(dst: SpmBuildArtifacts, src: SpmBuildArtifacts) -> None:
    for p in src.static_archives:
        _add_unique(dst.static_archives, p)
    for p in src.dynamic_frameworks:
        _add_unique(dst.dynamic_frameworks, p)
    for p in src.include_dirs:
        _add_unique(dst.include_dirs, p)
    for p in src.modulemap_files:
        _add_unique(dst.modulemap_files, p)
    for p in src.framework_search_dirs:
        _add_unique(dst.framework_search_dirs, p)
    for s in src.linked_frameworks:
        _add_unique(dst.linked_frameworks, s)
    for s in src.linked_libraries:
        _add_unique(dst.linked_libraries, s)
    for plat_k, dep_v in src.min_deployment_targets.items():
        dst.min_deployment_targets[plat_k] = max_deployment_target(
            dst.min_deployment_targets.get(plat_k, ""),
            dep_v,
        )
    for p in src.resource_bundles:
        _add_unique(dst.resource_bundles, p)
    for p in src.swift_objc_include_dirs:
        _add_unique(dst.swift_objc_include_dirs, p)
    for p in src.swift_objc_modulemaps:
        _add_unique(dst.swift_objc_modulemaps, p)
    for s in src.macro_plugin_executables:
        _add_unique(dst.macro_plugin_executables, s)


# ---------------------------------------------------------------------------
# Cross-Project Shared SwiftPM Build Pool (`shared-spm/`) + LRU Cache GC
# ---------------------------------------------------------------------------


def resolve_shared_spm_cache_dir(environ: dict[str, str] | None = None) -> Path | None:
    """Resolve cross-workspace `shared-spm/` pool dir (never WSL /mnt/* or Android FUSE /sdcard)."""
    env = os.environ if environ is None else environ
    if env.get("APPLE_CROSS_DISABLE_SHARED_SPM", "").strip().lower() in ("1", "true", "yes", "on"):
        return None
    from src.host_adapter import is_android_fuse_path

    default_dir = Path.home() / ".cache" / "macos-cross-action" / "shared-spm"
    explicit = env.get("APPLE_CROSS_SHARED_SPM_DIR", "").strip()
    cand = Path(explicit) if explicit else default_dir
    if is_android_fuse_path(cand) or cand.as_posix().startswith("/mnt/"):
        cand = default_dir
    try:
        cand.mkdir(parents=True, exist_ok=True)
        return cand
    except OSError:
        return None


class _SharedUnitLock:
    """Fine-grained cross-process OS file lock (`flock` / `msvcrt`) matching `apple-cross-core cache-gc`."""

    def __init__(self, lock_path: Path) -> None:
        self.lock_path = lock_path
        self._fh: Any = None

    def __enter__(self) -> "_SharedUnitLock":
        self.lock_path.parent.mkdir(parents=True, exist_ok=True)
        self._fh = open(self.lock_path, "a+b")
        try:
            if os.name == "nt":
                import msvcrt

                self._fh.seek(0)
                msvcrt.locking(self._fh.fileno(), msvcrt.LK_LOCK, 1)
            else:
                import fcntl

                fcntl.flock(self._fh.fileno(), fcntl.LOCK_EX)
            self._fh.seek(0)
            self._fh.truncate()
            self._fh.write(f"{os.getpid()}\n".encode("ascii"))
            self._fh.flush()
        except OSError:
            pass
        return self

    def __exit__(self, *_exc: object) -> None:
        if self._fh is not None:
            try:
                if os.name == "nt":
                    import msvcrt

                    self._fh.seek(0)
                    msvcrt.locking(self._fh.fileno(), msvcrt.LK_UNLCK, 1)
                else:
                    import fcntl

                    fcntl.flock(self._fh.fileno(), fcntl.LOCK_UN)
            except OSError:
                pass
            try:
                self._fh.close()
            except OSError:
                pass
            self._fh = None
        try:
            self.lock_path.unlink(missing_ok=True)
        except OSError:
            pass


_SWIFTC_VERSION_CACHE: dict[str, str] = {}
_HEADER_CACHE_EXTS = frozenset({".h", ".hpp", ".hh", ".hxx", ".inc", ".def", ".modulemap"})


def _get_swiftc_version_banner(swiftc_path: str | None) -> str:
    """Return cached first non-empty line of `<swiftc> --version` for deterministic cache keys."""
    if not swiftc_path:
        return ""
    key = str(swiftc_path)
    cached = _SWIFTC_VERSION_CACHE.get(key)
    if cached is not None:
        return cached
    banner = Path(key).name
    try:
        proc = subprocess.run(
            [key, "--version"],
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=15,
            check=False,
        )
        for ln in (proc.stdout or proc.stderr or "").splitlines():
            s = ln.strip()
            if s:
                banner = s
                break
    except Exception:
        pass
    _SWIFTC_VERSION_CACHE[key] = banner
    return banner


def _collect_target_cache_extra_files(
    *,
    t_dir: Path,
    pub_hdr_dir: Path,
    out: "_SpmBuildArtifacts",
    c_flags: list[str],
) -> list[Path]:
    """Collect target headers, modulemaps, and -include inputs for shared-spm cache hashing."""
    extras: list[Path] = []
    seen: set[Path] = set()

    def _add(p: Path) -> None:
        if not p.is_file():
            return
        try:
            rp = p.resolve()
        except OSError:
            rp = p
        if rp not in seen:
            seen.add(rp)
            extras.append(rp)

    for root in (t_dir, pub_hdr_dir):
        if not root.is_dir():
            continue
        for cand in sorted(root.rglob("*")):
            if not cand.is_file():
                continue
            try:
                rel_parts = cand.relative_to(root).parts
            except ValueError:
                rel_parts = cand.parts
            if any(part.startswith(".") for part in rel_parts):
                continue
            if cand.suffix.lower() in _HEADER_CACHE_EXTS or cand.name == "module.modulemap":
                _add(cand)

    for mm in (*out.modulemap_files, *out.swift_objc_modulemaps):
        _add(mm)

    for idx, flag in enumerate(c_flags):
        if flag == "-include" and idx + 1 < len(c_flags):
            _add(Path(c_flags[idx + 1]))

    return extras


def _collect_target_cache_resource_files(
    *,
    t_dir: Path,
    res_rules: list[Any],
    implicit_resources: list[Path],
    excluded_abs: set[Path] | None = None,
) -> list[Path]:
    """Collect all explicit and implicit SwiftPM resource input files for shared-spm cache hashing."""
    t_root = t_dir.resolve()
    excluded = {p.resolve() for p in (excluded_abs or set())}
    collected: list[Path] = []
    seen: set[Path] = set()

    def _add_file(fp: Path) -> None:
        if not fp.is_file():
            return
        rp = fp.resolve()
        if _path_in_excluded(rp, excluded) or rp in seen:
            return
        seen.add(rp)
        collected.append(rp)

    def _add_entry(entry: Path) -> None:
        if not entry.exists():
            return
        rp = entry.resolve()
        if _path_in_excluded(rp, excluded):
            return
        if rp.is_file():
            _add_file(rp)
            return
        if rp.is_dir():
            for cur_str, dirnames, filenames in os.walk(rp, followlinks=False):
                dirnames.sort()
                filenames.sort()
                cur = Path(cur_str)
                dirnames[:] = [
                    d for d in dirnames
                    if not d.startswith(".") and not _path_in_excluded((cur / d).resolve(), excluded)
                ]
                for fn in filenames:
                    if not fn.startswith("."):
                        _add_file(cur / fn)

    for rr in res_rules:
        parsed = _parse_spm_resource_rule(rr)
        if parsed is not None:
            _add_entry(t_root / parsed[0])
    for imp in implicit_resources:
        _add_entry(imp)
    return sorted(collected, key=lambda p: p.as_posix())


def compute_spm_target_cache_key(
    *,
    pkg_name: str,
    target_name: str,
    platform: str,
    arch: str,
    deployment_target: str,
    swift_version: str,
    swift_flags: list[str],
    c_flags: list[str],
    source_files: list[Path],
    extra_files: list[Path] | None = None,
    resource_files: list[Path] | None = None,
    resource_root: Path | None = None,
    resource_rules: list[Any] | None = None,
    default_localization: str = "",
) -> str:
    """Compute a deterministic content + toolchain + flags + resources SHA-256 cache key for an SPM target."""
    h = hashlib.sha256()
    meta = json.dumps(
        {
            "cache_schema": _SHARED_SPM_CACHE_SCHEMA,
            "pkg": pkg_name,
            "target": target_name,
            "platform": platform,
            "arch": arch,
            "deploy": deployment_target,
            "swift_version": swift_version,
            "swift_flags": sorted(swift_flags),
            "c_flags": sorted(c_flags),
            "default_localization": str(default_localization or ""),
            "resource_rules": resource_rules or [],
        },
        sort_keys=True,
    )
    h.update(meta.encode("utf-8") + b"\x00")
    all_files = sorted({p.resolve() for p in [*source_files, *(extra_files or [])] if p.is_file()}, key=lambda x: x.as_posix())
    for fp in all_files:
        h.update(f"{fp.parent.name}/{fp.name}".encode("utf-8") + b"\x00")
        try:
            h.update(fp.read_bytes())
        except OSError:
            pass
        h.update(b"\x00")

    res_root_resolved = resource_root.resolve() if resource_root is not None else None
    all_res = sorted({p.resolve() for p in (resource_files or []) if p.is_file()}, key=lambda x: x.as_posix())
    for rfp in all_res:
        if res_root_resolved is not None:
            try:
                rel_key = rfp.relative_to(res_root_resolved).as_posix()
            except ValueError:
                rel_key = f"{rfp.parent.name}/{rfp.name}"
        else:
            rel_key = f"{rfp.parent.name}/{rfp.name}"
        h.update(b"RES\x00" + rel_key.encode("utf-8") + b"\x00")
        try:
            h.update(rfp.read_bytes())
        except OSError:
            pass
        h.update(b"\x00")
    return h.hexdigest()[:24]


def _dir_size_bytes(path: Path) -> int:
    total = 0
    if not path.exists():
        return 0
    for cur_str, _dirs, files in os.walk(path, followlinks=False):
        cur = Path(cur_str)
        for fn in files:
            try:
                total += (cur / fn).stat().st_size
            except OSError:
                pass
    return total


def _is_pid_alive(pid: int) -> bool:
    """Check process liveness safely on Windows (OpenProcess/GetExitCodeProcess) and POSIX."""
    if pid <= 0:
        return False
    if pid == os.getpid():
        return True
    if os.name == "nt":
        import ctypes
        from ctypes import wintypes

        PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
        STILL_ACTIVE = 259
        kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
        kernel32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
        kernel32.OpenProcess.restype = wintypes.HANDLE
        kernel32.GetExitCodeProcess.argtypes = [wintypes.HANDLE, ctypes.POINTER(wintypes.DWORD)]
        kernel32.GetExitCodeProcess.restype = wintypes.BOOL
        kernel32.CloseHandle.argtypes = [wintypes.HANDLE]
        kernel32.CloseHandle.restype = wintypes.BOOL

        handle = kernel32.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, int(pid))
        if not handle:
            # ERROR_ACCESS_DENIED (5) indicates the process exists under another security context
            return ctypes.get_last_error() == 5
        try:
            exit_code = wintypes.DWORD(0)
            if kernel32.GetExitCodeProcess(handle, ctypes.byref(exit_code)):
                return int(exit_code.value) == STILL_ACTIVE
            return False
        finally:
            kernel32.CloseHandle(handle)
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        return True
    except OSError:
        return False


def _is_unit_actively_locked(cache_dir: Path, unit_dir: Path) -> bool:
    for lock_cand in (
        cache_dir / f"{unit_dir.name}.lock",
        cache_dir / f".{unit_dir.name}.lock",
        unit_dir / ".lock",
    ):
        if not lock_cand.is_file():
            continue
        try:
            raw_pid = lock_cand.read_text(encoding="utf-8", errors="ignore").strip()
            if raw_pid.isdigit():
                if _is_pid_alive(int(raw_pid)):
                    return True
        except OSError:
            return True
        try:
            with open(lock_cand, "r+b") as fh:
                if os.name == "nt":
                    import msvcrt

                    try:
                        msvcrt.locking(fh.fileno(), msvcrt.LK_NBLCK, 1)
                        msvcrt.locking(fh.fileno(), msvcrt.LK_UNLCK, 1)
                    except OSError:
                        return True
                else:
                    import fcntl

                    try:
                        fcntl.flock(fh.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
                        fcntl.flock(fh.fileno(), fcntl.LOCK_UN)
                    except OSError:
                        return True
        except OSError:
            return True
    return False


def run_shared_spm_cache_gc(
    cache_dir: str | Path | None = None,
    *,
    max_size_gib: float = 20.0,
    max_size_bytes: int | None = None,
    max_unused_days: float = 7.0,
    max_unused_secs: int | None = None,
    dry_run: bool = False,
) -> dict[str, Any]:
    """Run quantitative LRU + TTL GC on `shared-spm/` (Rust `apple-cross-core cache-gc` with Python fallback)."""
    root = Path(cache_dir) if cache_dir is not None else resolve_shared_spm_cache_dir()
    if root is None or not root.is_dir():
        return {"ok": True, "scanned_units": 0, "evicted_units": 0, "skipped_locked_units": 0, "reclaimed_bytes": 0, "remaining_bytes": 0, "evicted_names": []}

    try:
        from src.rust_core import run_rust_cache_gc

        r_res = run_rust_cache_gc(
            cache_dir=root,
            max_size_gib=max_size_gib,
            max_size_bytes=max_size_bytes,
            max_unused_days=max_unused_days,
            max_unused_secs=max_unused_secs,
            dry_run=dry_run,
        )
        if isinstance(r_res, dict) and r_res.get("ok") is True:
            return r_res
    except Exception:
        pass

    import time as _time

    t0 = _time.perf_counter()
    limit_bytes = int(max_size_bytes) if max_size_bytes is not None else int(max_size_gib * (1024**3))
    limit_secs = int(max_unused_secs) if max_unused_secs is not None else int(max_unused_days * 86400)
    now = _time.time()

    units: list[tuple[float, int, Path]] = []
    skipped_locked = 0
    total_bytes = 0
    for entry in sorted(root.iterdir()):
        if not entry.is_dir() or entry.name.startswith("."):
            continue
        sz = _dir_size_bytes(entry)
        total_bytes += sz
        if _is_unit_actively_locked(root, entry):
            skipped_locked += 1
            continue
        lu = entry / ".last_used"
        if lu.is_file():
            mtime = lu.stat().st_mtime
        else:
            mtime = entry.stat().st_mtime
            for sub in entry.rglob("*"):
                try:
                    mtime = max(mtime, sub.stat().st_mtime)
                except OSError:
                    pass
        units.append((mtime, sz, entry))

    units.sort(key=lambda item: (item[0], item[2].name))
    evicted_names: list[str] = []
    reclaimed = 0
    remaining_candidates: list[tuple[float, int, Path]] = []

    for mtime, sz, udir in units:
        if limit_secs > 0 and (now - mtime) > limit_secs:
            if not dry_run:
                shutil.rmtree(udir, ignore_errors=True)
            evicted_names.append(udir.name)
            reclaimed += sz
            total_bytes -= sz
        else:
            remaining_candidates.append((mtime, sz, udir))

    for _mtime, sz, udir in remaining_candidates:
        if total_bytes <= limit_bytes:
            break
        if not dry_run:
            shutil.rmtree(udir, ignore_errors=True)
        evicted_names.append(udir.name)
        reclaimed += sz
        total_bytes -= sz

    return {
        "ok": True,
        "cache_dir": str(root),
        "dry_run": dry_run,
        "max_size_bytes": limit_bytes,
        "max_unused_secs": limit_secs,
        "scanned_units": len(units) + skipped_locked,
        "evicted_units": len(evicted_names),
        "skipped_locked_units": skipped_locked,
        "reclaimed_bytes": reclaimed,
        "remaining_bytes": max(0, total_bytes),
        "evicted_names": evicted_names,
        "elapsed_ms": round((_time.perf_counter() - t0) * 1000.0, 3),
    }


def _restore_from_shared_spm_unit(
    unit_dir: Path,
    *,
    lib_out: Path,
    module_dir: Path,
    safe_tgt: str,
    swift_files: list[Path],
    swift_objc_root: Path,
    swift_objc_dir: Path,
    swift_objc_hdr: Path,
    swift_objc_mm: Path,
    out: SpmBuildArtifacts,
    resource_bundle_dst: Path | None = None,
) -> bool:
    if not ((unit_dir / ".complete").is_file() and (unit_dir / "lib.a").is_file()):
        return False
    schema_file = unit_dir / ".schema"
    if not schema_file.is_file():
        return False
    try:
        if int(schema_file.read_text(encoding="utf-8").strip()) != _SHARED_SPM_CACHE_SCHEMA:
            return False
    except (OSError, ValueError):
        return False
    if swift_files and not (unit_dir / "swiftmodule" / f"{safe_tgt}.swiftmodule").is_file():
        return False
    cached_rb: Path | None = None
    if resource_bundle_dst is not None:
        cached_rb = unit_dir / "resource-bundle" / resource_bundle_dst.name
        if not (cached_rb.is_dir() and (cached_rb / "Info.plist").is_file()):
            return False
    lib_out.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(unit_dir / "lib.a", lib_out)
    if swift_files:
        module_dir.mkdir(parents=True, exist_ok=True)
        for sf in sorted((unit_dir / "swiftmodule").iterdir()):
            if sf.is_file():
                shutil.copy2(sf, module_dir / sf.name)
        swift_objc_dir.mkdir(parents=True, exist_ok=True)
        cached_hdr = unit_dir / "swift-objc" / f"{safe_tgt}-Swift.h"
        if cached_hdr.is_file():
            shutil.copy2(cached_hdr, swift_objc_hdr)
        else:
            swift_objc_hdr.write_text(f"// Empty generated ObjC header for {safe_tgt}\n", encoding="utf-8")
        swift_objc_mm.write_text(
            f"module {safe_tgt} {{\n"
            f'    header "{swift_objc_hdr.as_posix()}"\n'
            f"    export *\n"
            f"}}\n",
            encoding="utf-8",
        )
        _add_unique(out.swift_objc_include_dirs, swift_objc_root)
        _add_unique(out.swift_objc_include_dirs, swift_objc_dir)
        _add_unique(out.swift_objc_modulemaps, swift_objc_mm)
    if resource_bundle_dst is not None and cached_rb is not None:
        if resource_bundle_dst.exists():
            shutil.rmtree(resource_bundle_dst)
        resource_bundle_dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copytree(cached_rb, resource_bundle_dst, dirs_exist_ok=True)
        _add_unique(out.resource_bundles, resource_bundle_dst)
    (unit_dir / ".last_used").write_text(f"{os.getpid()}\n", encoding="utf-8")
    (lib_out.with_suffix(".done")).write_text("ok\n", encoding="utf-8")
    _add_unique(out.static_archives, lib_out)
    return True


def _save_to_shared_spm_unit(
    unit_dir: Path,
    *,
    lib_out: Path,
    module_dir: Path,
    safe_tgt: str,
    swift_files: list[Path],
    swift_objc_hdr: Path,
    resource_bundle: Path | None = None,
) -> None:
    if not lib_out.is_file():
        return
    unit_dir.mkdir(parents=True, exist_ok=True)
    shutil.copy2(lib_out, unit_dir / "lib.a")
    if swift_files:
        sm_dst = unit_dir / "swiftmodule"
        sm_dst.mkdir(parents=True, exist_ok=True)
        for ext in (".swiftmodule", ".swiftdoc", ".abi.json", ".swiftsourceinfo"):
            cand = module_dir / f"{safe_tgt}{ext}"
            if cand.is_file():
                shutil.copy2(cand, sm_dst / cand.name)
        so_dst = unit_dir / "swift-objc"
        so_dst.mkdir(parents=True, exist_ok=True)
        if swift_objc_hdr.is_file():
            shutil.copy2(swift_objc_hdr, so_dst / swift_objc_hdr.name)
    if resource_bundle is not None and resource_bundle.is_dir():
        rb_root = unit_dir / "resource-bundle"
        rb_dst = rb_root / resource_bundle.name
        if rb_dst.exists():
            shutil.rmtree(rb_dst)
        rb_root.mkdir(parents=True, exist_ok=True)
        shutil.copytree(resource_bundle, rb_dst, dirs_exist_ok=True)
    (unit_dir / ".schema").write_text(f"{_SHARED_SPM_CACHE_SCHEMA}\n", encoding="utf-8", newline="\n")
    (unit_dir / ".last_used").write_text(f"{os.getpid()}\n", encoding="utf-8", newline="\n")
    (unit_dir / ".complete").write_text("ok\n", encoding="utf-8", newline="\n")


def build_xcodeproj_swiftpm_dependencies(
    *,
    objects: dict[str, Any],
    target_obj: dict[str, Any],
    xproj: Path,
    project_root: Path,
    platform: str,
    deployment_target: str,
    arch: str,
    configuration: str,
    work_dir: Path,
    module_dir: Path,
) -> SpmBuildArtifacts:
    """Resolve and compile all `packageProductDependencies` of an Xcode target."""
    dep_ids = target_obj.get("packageProductDependencies") or []
    if not isinstance(dep_ids, list) or not dep_ids:
        return SpmBuildArtifacts()

    builder = _SpmWorkspaceBuilder(
        xproj=xproj,
        project_root=project_root,
        work_dir=work_dir,
        configuration=configuration,
    )

    # Pre-register any local packages declared on PBXProject or conventional Packages/ directories
    local_pkg_dirs: list[Path] = []
    for base_d in (project_root, xproj.parent):
        for conv_sub in ("Packages", "LocalPackages", "Macros"):
            conv_dir = base_d / conv_sub
            if conv_dir.is_dir():
                for sub_pkg in sorted(conv_dir.glob("*/Package.swift")):
                    cand_d = sub_pkg.parent.resolve()
                    if cand_d not in local_pkg_dirs:
                        local_pkg_dirs.append(cand_d)
                        builder.register_local_package(cand_d.name.lower(), cand_d)
    for obj in objects.values():
        if isinstance(obj, dict) and obj.get("isa") == "XCLocalSwiftPackageReference":
            rel = str(obj.get("relativePath") or obj.get("path") or "").strip()
            if rel:
                for base_d in (project_root, xproj.parent):
                    cand = (base_d / rel).resolve()
                    if cand.is_dir() and (cand / "Package.swift").is_file():
                        builder.register_local_package(cand.name.lower(), cand)
                        if cand not in local_pkg_dirs:
                            local_pkg_dirs.append(cand)
                        try:
                            m_loc = builder.get_manifest(cand)
                            m_name = str(m_loc.get("name") or "").strip().lower()
                            if m_name:
                                builder.register_local_package(m_name, cand)
                        except Exception:
                            pass
                        break

    total = SpmBuildArtifacts()
    seen: set[tuple[str, str]] = set()
    for prod_id in dep_ids:
        prod_obj = objects.get(str(prod_id))
        if not isinstance(prod_obj, dict):
            continue
        product_name = str(prod_obj.get("productName") or "").strip()
        if not product_name:
            continue
        pkg_ref_id = str(prod_obj.get("package") or "")
        pkg_ref = objects.get(pkg_ref_id) if pkg_ref_id else None
        pkg_dir: Path | None = None

        if isinstance(pkg_ref, dict):
            isa = str(pkg_ref.get("isa") or "")
            if isa == "XCLocalSwiftPackageReference":
                rel = str(pkg_ref.get("relativePath") or pkg_ref.get("path") or "").strip()
                if rel:
                    for base_d in (project_root, xproj.parent):
                        cand = (base_d / rel).resolve()
                        if cand.is_dir():
                            pkg_dir = cand
                            break
            elif isa == "XCRemoteSwiftPackageReference":
                repo_url = str(pkg_ref.get("repositoryURL") or "").strip()
                if repo_url:
                    pkg_dir = builder.resolve_package_dir(repo_url)
        else:
            # Orphan XCSwiftPackageProductDependency without `package` ref (e.g. duplicate Rist / Srt entry in Moblin):
            # match against another XCSwiftPackageProductDependency with same productName or pins!
            for other in objects.values():
                if (
                    isinstance(other, dict)
                    and other.get("isa") == "XCSwiftPackageProductDependency"
                    and str(other.get("productName") or "") == product_name
                    and other.get("package")
                ):
                    ref2 = objects.get(str(other["package"]))
                    if isinstance(ref2, dict) and ref2.get("repositoryURL"):
                        pkg_dir = builder.resolve_package_dir(str(ref2["repositoryURL"]))
                        break
            if pkg_dir is None and product_name.lower() in builder.pins:
                pkg_dir = builder.resolve_package_dir(product_name.lower())
            if pkg_dir is None:
                for lcand in local_pkg_dirs:
                    try:
                        lm = builder.get_manifest(lcand)
                        if any(str(p.get("name") or "") == product_name for p in (lm.get("products") or [])):
                            pkg_dir = lcand
                            break
                    except Exception:
                        pass

        if pkg_dir is None or not pkg_dir.is_dir():
            log_warn(f"Skipping unresolved SwiftPM product dependency {product_name!r}")
            continue

        dedup_key = (str(pkg_dir), product_name)
        if dedup_key in seen:
            continue
        seen.add(dedup_key)

        art = builder.build_product(
            pkg_dir,
            product_name,
            platform=platform,
            deployment_target=deployment_target,
            arch=arch,
            module_dir=module_dir,
        )
        _merge_artifacts(total, art)

    _sp_root = resolve_shared_spm_cache_dir()
    if _sp_root is not None:
        try:
            run_shared_spm_cache_gc(_sp_root, max_size_gib=20.0, max_unused_days=7.0)
        except Exception:
            pass

    return total
