# SPDX-License-Identifier: Apache-2.0
"""Pure-Python .xcodeproj / .xcworkspace / Package.swift direct cross-builder for Linux & WSL2.

Compiles pure SwiftUI / mixed Swift+C/ObjC targets directly using Apple CLT `.swiftinterface`
modules and official swift.org Linux toolchains — with zero Xcode.xip and zero Apple ID secrets.
"""

from __future__ import annotations

from src import setup_tools

import json
import os
import plistlib
import re
import shlex
import shutil
import subprocess
import xml.etree.ElementTree as ET
from collections.abc import Mapping, Sequence
from pathlib import Path
from typing import Any

from src.common import (
    ensure_executable,
    get_bool_input,
    get_input,
    get_work_dir,
    log_error,
    log_info,
    log_warn,
    mask_secret,
    run_cmd,
    set_github_output,
    which_linux_tool,
)
from src.apple_asset_compilers import (
    compile_coredata_asset,
    compile_coreml_asset,
    compile_ib_asset,
    compile_intentdefinition_asset,
    compile_metal_shaders,
)
from src.xcassets_compiler import compile_storyboard_or_xib, compile_xcassets, compile_xcstrings
from src.xcframework_resolver import resolve_xcframework_slice

# All formerly Xcode-only asset types (.storyboard, .xib, .xcdatamodel, .xcdatamodeld, .metal,
# .mlmodel, .mlpackage, .intentdefinition, .xcassets) are now natively compiled in pure Python!
_PROPRIETARY_EXT_TOOLS: dict[str, str] = {".rcproject": "realitytool"}

_SWIFT_EXTS = frozenset({".swift"})
_C_EXTS = frozenset({".c", ".m", ".s", ".S"})
_CXX_EXTS = frozenset({".cc", ".cpp", ".cxx", ".mm"})

_VAR_RE = re.compile(r"\$\(([^)]*)\)|\$\{([^}]*)\}")
_XCCONFIG_INCLUDE_RE = re.compile(r'^\s*#include(\??)\s*(?:"([^"]+)"|<([^>]+)>)\s*$')
_XCCONFIG_ASSIGN_RE = re.compile(r"^\s*([A-Za-z_][A-Za-z0-9_]*)(?:\[([^\]]*)\])?\s*=\s*(.*)$")


class XcodeprojBuildError(RuntimeError):
    """Raised when an Xcode project cannot be parsed or directly compiled on Linux."""


# ---------------------------------------------------------------------------
# OpenStep ASCII Plist Parser (project.pbxproj)
# ---------------------------------------------------------------------------


class _OpenStepParser:
    def __init__(self, text: str) -> None:
        self.text = text
        self.n = len(text)
        self.pos = 0

    def _skip_ws_and_comments(self) -> None:
        text = self.text
        n = self.n
        while self.pos < n:
            ch = text[self.pos]
            if ch in " \t\r\n\f":
                self.pos += 1
            elif ch == "/" and self.pos + 1 < n and text[self.pos + 1] == "/":
                self.pos += 2
                while self.pos < n and text[self.pos] != "\n":
                    self.pos += 1
            elif ch == "/" and self.pos + 1 < n and text[self.pos + 1] == "*":
                end = text.find("*/", self.pos + 2)
                if end == -1:
                    raise XcodeprojBuildError("Unterminated /* comment in project.pbxproj")
                self.pos = end + 2
            else:
                break

    def _parse_quoted(self) -> str:
        self.pos += 1  # consume opening '"'
        out: list[str] = []
        text = self.text
        n = self.n
        while self.pos < n:
            ch = text[self.pos]
            if ch == '"':
                self.pos += 1
                return "".join(out)
            if ch == "\\" and self.pos + 1 < n:
                self.pos += 1
                esc = text[self.pos]
                self.pos += 1
                if esc == "n":
                    out.append("\n")
                elif esc == "r":
                    out.append("\r")
                elif esc == "t":
                    out.append("\t")
                elif esc == "\\":
                    out.append("\\")
                elif esc == '"':
                    out.append('"')
                elif esc == "U" and self.pos + 4 <= n:
                    hex_digits = text[self.pos : self.pos + 4]
                    try:
                        out.append(chr(int(hex_digits, 16)))
                        self.pos += 4
                    except ValueError:
                        out.append("U")
                else:
                    out.append(esc)
                continue
            out.append(ch)
            self.pos += 1
        raise XcodeprojBuildError("Unterminated quoted string in project.pbxproj")

    def _parse_unquoted(self) -> str:
        start = self.pos
        text = self.text
        n = self.n
        while self.pos < n:
            ch = text[self.pos]
            if ch in " \t\r\n\f=;,(){}[]\"<>":
                break
            if ch == "/" and self.pos + 1 < n and text[self.pos + 1] in ("/", "*"):
                break
            self.pos += 1
        if self.pos == start:
            snippet = text[start : start + 24]
            raise XcodeprojBuildError(
                f"Unexpected token at offset {start} in project.pbxproj: {snippet!r}"
            )
        return text[start : self.pos]

    def _parse_string(self) -> str:
        self._skip_ws_and_comments()
        if self.pos >= self.n:
            raise XcodeprojBuildError("Unexpected EOF while reading string in project.pbxproj")
        if self.text[self.pos] == '"':
            return self._parse_quoted()
        return self._parse_unquoted()

    def _parse_data(self) -> bytes:
        self.pos += 1  # '<'
        end = self.text.find(">", self.pos)
        if end == -1:
            raise XcodeprojBuildError("Unterminated <data> token in project.pbxproj")
        hex_str = re.sub(r"\s+", "", self.text[self.pos : end])
        self.pos = end + 1
        try:
            return bytes.fromhex(hex_str)
        except ValueError as exc:
            raise XcodeprojBuildError(f"Invalid hex data in project.pbxproj: {exc}") from exc

    def _parse_array(self) -> list[Any]:
        self.pos += 1  # '('
        items: list[Any] = []
        while True:
            self._skip_ws_and_comments()
            if self.pos >= self.n:
                raise XcodeprojBuildError("Unterminated array '(' in project.pbxproj")
            if self.text[self.pos] == ")":
                self.pos += 1
                return items
            items.append(self.parse_value())
            self._skip_ws_and_comments()
            if self.pos < self.n and self.text[self.pos] == ",":
                self.pos += 1
                continue
            if self.pos < self.n and self.text[self.pos] == ")":
                self.pos += 1
                return items
            raise XcodeprojBuildError(
                f"Expected ',' or ')' in array at offset {self.pos} of project.pbxproj"
            )

    def _parse_dict(self) -> dict[str, Any]:
        self.pos += 1  # '{'
        mapping: dict[str, Any] = {}
        while True:
            self._skip_ws_and_comments()
            if self.pos >= self.n:
                raise XcodeprojBuildError("Unterminated dict '{' in project.pbxproj")
            if self.text[self.pos] == "}":
                self.pos += 1
                return mapping
            key = self._parse_string()
            self._skip_ws_and_comments()
            if self.pos >= self.n or self.text[self.pos] != "=":
                raise XcodeprojBuildError(
                    f"Expected '=' after key {key!r} at offset {self.pos} of project.pbxproj"
                )
            self.pos += 1
            val = self.parse_value()
            self._skip_ws_and_comments()
            if self.pos < self.n and self.text[self.pos] == ";":
                self.pos += 1
            else:
                raise XcodeprojBuildError(
                    f"Expected ';' after value for key {key!r} at offset {self.pos} of project.pbxproj"
                )
            mapping[key] = val

    def parse_value(self) -> Any:
        self._skip_ws_and_comments()
        if self.pos >= self.n:
            raise XcodeprojBuildError("Unexpected EOF in project.pbxproj")
        ch = self.text[self.pos]
        if ch == "{":
            return self._parse_dict()
        if ch == "(":
            return self._parse_array()
        if ch == "<":
            return self._parse_data()
        if ch == '"':
            return self._parse_quoted()
        return self._parse_unquoted()


def parse_pbxproj(content: str | bytes) -> dict[str, Any]:
    """Parse an OpenStep, XML, or binary `project.pbxproj` into a Python dictionary."""
    raw = content.decode("utf-8", errors="replace") if isinstance(content, (bytes, bytearray)) else content
    stripped = raw.lstrip()
    if isinstance(content, (bytes, bytearray)) and content.startswith(b"bplist00"):
        data = plistlib.loads(content)
        if not isinstance(data, dict):
            raise XcodeprojBuildError("Binary project.pbxproj root is not a dictionary")
        return data
    if stripped.startswith("<?xml") or stripped.startswith("<plist"):
        data = plistlib.loads(raw.encode("utf-8"))
        if not isinstance(data, dict):
            raise XcodeprojBuildError("XML project.pbxproj root is not a dictionary")
        return data

    parser = _OpenStepParser(raw)
    result = parser.parse_value()
    if not isinstance(result, dict):
        raise XcodeprojBuildError("OpenStep project.pbxproj root is not a dictionary")
    return result


def _strip_jsonc(raw: str) -> str:
    """Strip `//` and `/* ... */` comments and trailing commas outside JSON string literals."""
    out: list[str] = []
    i = 0
    n = len(raw)
    in_str = False
    while i < n:
        ch = raw[i]
        if in_str:
            out.append(ch)
            if ch == "\\" and i + 1 < n:
                out.append(raw[i + 1])
                i += 2
                continue
            if ch == '"':
                in_str = False
            i += 1
            continue
        if ch == '"':
            in_str = True
            out.append(ch)
            i += 1
            continue
        if ch == "/" and i + 1 < n and raw[i + 1] == "/":
            i += 2
            while i < n and raw[i] != "\n":
                i += 1
            continue
        if ch == "/" and i + 1 < n and raw[i + 1] == "*":
            end = raw.find("*/", i + 2)
            i = n if end == -1 else end + 2
            continue
        if ch == ",":
            j = i + 1
            while j < n:
                if raw[j] in " \t\r\n":
                    j += 1
                elif raw[j] == "/" and j + 1 < n and raw[j + 1] == "/":
                    j += 2
                    while j < n and raw[j] != "\n":
                        j += 1
                elif raw[j] == "/" and j + 1 < n and raw[j + 1] == "*":
                    end_c = raw.find("*/", j + 2)
                    j = n if end_c == -1 else end_c + 2
                else:
                    break
            if j < n and raw[j] in "}]":
                i += 1
                continue
        out.append(ch)
        i += 1
    return "".join(out)


def parse_xcproj_to_pbx(content: str | bytes) -> dict[str, Any]:
    """Parse an Xcode 26+ JSONC `project.xcproj` into a `project.pbxproj`-compatible object graph."""
    raw = content.decode("utf-8", errors="replace") if isinstance(content, (bytes, bytearray)) else content
    try:
        data = json.loads(_strip_jsonc(raw))
    except json.JSONDecodeError as exc:
        raise XcodeprojBuildError(f"Invalid JSONC in project.xcproj: {exc}") from exc
    if not isinstance(data, dict):
        raise XcodeprojBuildError("project.xcproj root is not a JSON object")

    objects: dict[str, Any] = {}
    configs: list[str] = [str(c) for c in (data.get("configurations") or ["Debug", "Release"]) if str(c).strip()]
    if not configs:
        configs = ["Debug", "Release"]
    default_cfg = str(data.get("default-configuration") or configs[0])

    def _make_cfg_list(prefix: str, bs_raw: dict[str, Any] | None) -> str:
        bs_src = bs_raw if isinstance(bs_raw, dict) else {}
        cfg_ids: list[str] = []
        for cname in configs:
            cid = f"{prefix}_CFG_{cname}"
            objects[cid] = {
                "isa": "XCBuildConfiguration",
                "name": cname,
                "buildSettings": dict(bs_src),
            }
            cfg_ids.append(cid)
        list_id = f"{prefix}_CFGLIST"
        objects[list_id] = {
            "isa": "XCConfigurationList",
            "buildConfigurations": cfg_ids,
            "defaultConfigurationName": default_cfg,
        }
        return list_id

    main_group_id = "XCPROJ_MAIN_GROUP"
    main_children: list[str] = []
    objects[main_group_id] = {
        "isa": "PBXGroup",
        "sourceTree": "SOURCE_ROOT",
        "path": "",
        "children": main_children,
    }

    pkg_refs_by_key: dict[str, str] = {}
    pkg_ref_ids: list[str] = []
    for idx, pkg in enumerate(data.get("packages") or []):
        if not isinstance(pkg, dict):
            continue
        pkind = str(pkg.get("kind") or "").strip().lower()
        pid = f"XCPROJ_PKG_{idx}"
        if pkind == "local":
            rel_p = str(pkg.get("path") or "").strip()
            if not rel_p:
                continue
            objects[pid] = {
                "isa": "XCLocalSwiftPackageReference",
                "relativePath": rel_p,
            }
            pkg_ref_ids.append(pid)
            pkg_refs_by_key[Path(rel_p).name.lower()] = pid
            pkg_refs_by_key[rel_p.lower()] = pid
        elif pkind == "remote":
            repo_url = str(pkg.get("repository") or pkg.get("url") or "").strip()
            if not repo_url:
                continue
            objects[pid] = {
                "isa": "XCRemoteSwiftPackageReference",
                "repositoryURL": repo_url,
            }
            pkg_ref_ids.append(pid)
            norm = repo_url.rstrip("/")
            if norm.lower().endswith(".git"):
                norm = norm[:-4]
            ident = Path(norm).name.lower()
            pkg_refs_by_key[ident] = pid
            pkg_refs_by_key[norm.lower()] = pid

    prod_type_map = {
        "application": "com.apple.product-type.application",
        "app-extension": "com.apple.product-type.app-extension",
        "widgetkit-extension": "com.apple.product-type.widgetkit-extension",
        "extensionkit-extension": "com.apple.product-type.extensionkit-extension",
        "framework": "com.apple.product-type.framework",
        "library.static": "com.apple.product-type.library.static",
        "library.dynamic": "com.apple.product-type.library.dynamic",
        "bundle.unit-test": "com.apple.product-type.bundle.unit-test",
        "bundle.ui-testing": "com.apple.product-type.bundle.ui-testing",
    }

    target_id_by_name: dict[str, str] = {}
    phase_ids_by_target: dict[str, dict[str, str]] = {}
    raw_targets = [t for t in (data.get("targets") or []) if isinstance(t, dict) and t.get("name")]

    for idx, rt in enumerate(raw_targets):
        tname = str(rt["name"])
        tid = str(rt.get("id") or f"XCPROJ_TGT_{idx}")
        target_id_by_name[tname] = tid
        raw_pt = rt.get("product-type")
        if not raw_pt and str(rt.get("kind") or "") == "aggregate":
            pt_full = ""
            t_isa = "PBXAggregateTarget"
        else:
            pt_str = str(raw_pt or "")
            pt_full = pt_str if pt_str.startswith("com.apple.") else prod_type_map.get(pt_str, pt_str)
            t_isa = "PBXNativeTarget"

        src_phase = f"{tid}_PHASE_SOURCES"
        res_phase = f"{tid}_PHASE_RESOURCES"
        fw_phase = f"{tid}_PHASE_FRAMEWORKS"
        objects[src_phase] = {"isa": "PBXSourcesBuildPhase", "files": []}
        objects[res_phase] = {"isa": "PBXResourcesBuildPhase", "files": []}
        objects[fw_phase] = {"isa": "PBXFrameworksBuildPhase", "files": []}
        phase_ids_by_target[tname] = {
            "compile-sources": src_phase,
            "resources": res_phase,
            "frameworks": fw_phase,
        }

        pkg_dep_ids: list[str] = []
        seen_pkg_prods: set[tuple[str, str]] = set()

        def _register_pkg_prod(pkg_hint: str, prod_name: str, p_idx: int) -> None:
            if not prod_name:
                return
            key = (pkg_hint.lower(), prod_name)
            if key in seen_pkg_prods:
                return
            seen_pkg_prods.add(key)
            dep_oid = f"{tid}_PKGPROD_{p_idx}_{re.sub(r'[^A-Za-z0-9_]', '_', prod_name)}"
            p_obj: dict[str, Any] = {
                "isa": "XCSwiftPackageProductDependency",
                "productName": prod_name,
            }
            ref_id = pkg_refs_by_key.get(pkg_hint.lower(), "") if pkg_hint else ""
            if ref_id:
                p_obj["package"] = ref_id
            objects[dep_oid] = p_obj
            pkg_dep_ids.append(dep_oid)

        for pm_idx, pm in enumerate(rt.get("package-product-members") or []):
            if isinstance(pm, dict):
                _register_pkg_prod(str(pm.get("package") or ""), str(pm.get("product-name") or ""), pm_idx)

        objects[tid] = {
            "isa": t_isa,
            "name": tname,
            "productName": tname,
            "productType": pt_full,
            "buildConfigurationList": _make_cfg_list(f"TGT_{tid}", rt.get("build-settings")),
            "buildPhases": [src_phase, res_phase, fw_phase],
            "dependencies": [],
            "packageProductDependencies": pkg_dep_ids,
        }

    # Wire target-to-target and target-to-package dependencies
    for rt in raw_targets:
        tname = str(rt["name"])
        tid = target_id_by_name[tname]
        tobj = objects[tid]
        for d_idx, dep_entry in enumerate(rt.get("dependencies") or []):
            if isinstance(dep_entry, str) and dep_entry in target_id_by_name:
                dep_oid = f"{tid}_DEP_{d_idx}"
                objects[dep_oid] = {
                    "isa": "PBXTargetDependency",
                    "target": target_id_by_name[dep_entry],
                }
                tobj["dependencies"].append(dep_oid)
            elif isinstance(dep_entry, dict):
                dkind = str(dep_entry.get("kind") or "").lower()
                if dkind == "package":
                    prod_name = str(dep_entry.get("product-name") or "").strip()
                    pkg_hint = str(dep_entry.get("package") or "").strip()
                    if prod_name:
                        dep_oid = f"{tid}_DEP_PKG_{d_idx}_{re.sub(r'[^A-Za-z0-9_]', '_', prod_name)}"
                        p_obj = {
                            "isa": "XCSwiftPackageProductDependency",
                            "productName": prod_name,
                        }
                        ref_id = pkg_refs_by_key.get(pkg_hint.lower(), "") if pkg_hint else ""
                        if ref_id:
                            p_obj["package"] = ref_id
                        objects[dep_oid] = p_obj
                        tobj["packageProductDependencies"].append(dep_oid)
                elif dep_entry.get("target") in target_id_by_name:
                    dep_oid = f"{tid}_DEP_{d_idx}"
                    objects[dep_oid] = {
                        "isa": "PBXTargetDependency",
                        "target": target_id_by_name[str(dep_entry["target"])],
                    }
                    tobj["dependencies"].append(dep_oid)

    # Walk nested `files` tree and attach PBXFileReference + PBXBuildFile entries
    file_counter = [0]

    def _attach_file(rel_path: str, memberships: list[Any]) -> None:
        if not rel_path or rel_path.startswith("<PRODUCTS>/"):
            return
        file_counter[0] += 1
        fid = f"XCPROJ_FREF_{file_counter[0]}"
        objects[fid] = {
            "isa": "PBXFileReference",
            "sourceTree": "SOURCE_ROOT",
            "path": rel_path,
        }
        main_children.append(fid)
        for m_idx, tm in enumerate(memberships):
            tm_str = tm if isinstance(tm, str) else (str(tm.get("build-phase") or "") if isinstance(tm, dict) else "")
            if "/" not in tm_str:
                continue
            t_part, phase_part = tm_str.split("/", 1)
            phase_map = phase_ids_by_target.get(t_part)
            if not phase_map or phase_part not in phase_map:
                continue
            bf_id = f"XCPROJ_BF_{file_counter[0]}_{m_idx}"
            objects[bf_id] = {"isa": "PBXBuildFile", "fileRef": fid}
            objects[phase_map[phase_part]]["files"].append(bf_id)

    def _walk_files(nodes: list[Any], cur_dir: str) -> None:
        for node in nodes:
            if not isinstance(node, dict):
                continue
            nkind = str(node.get("kind") or "")
            npath = str(node.get("path") or "").strip("/")
            joined = f"{cur_dir}/{npath}".strip("/") if npath else cur_dir
            kids = node.get("children")
            tms = node.get("target-membership") or []
            if nkind == "group":
                if isinstance(kids, list):
                    _walk_files(kids, joined)
            elif nkind == "variant-group":
                if isinstance(kids, list):
                    for child in kids:
                        if isinstance(child, dict) and child.get("path"):
                            c_rel = f"{joined}/{str(child['path']).strip('/')}".strip("/")
                            c_tms = child.get("target-membership") or tms
                            _attach_file(c_rel, c_tms if isinstance(c_tms, list) else [])
            else:
                if joined:
                    _attach_file(joined, tms if isinstance(tms, list) else [])
                if isinstance(kids, list):
                    _walk_files(kids, joined)

    _walk_files(data.get("files") or [], "")

    root_id = "XCPROJ_ROOT_PROJECT"
    objects[root_id] = {
        "isa": "PBXProject",
        "buildConfigurationList": _make_cfg_list("PROJ_ROOT", data.get("build-settings")),
        "mainGroup": main_group_id,
        "targets": [target_id_by_name[str(rt["name"])] for rt in raw_targets if objects[target_id_by_name[str(rt["name"])]]["isa"] == "PBXNativeTarget"],
        "packageReferences": pkg_ref_ids,
    }
    return {"rootObject": root_id, "objects": objects}



# ---------------------------------------------------------------------------
# .xcconfig Parser & Build Setting Expansion
# ---------------------------------------------------------------------------


def _xcconfig_condition_matches(condition: str, *, platform: str, configuration: str) -> bool:
    if not condition.strip():
        return True
    sdk_map = {
        "ios": "iphoneos",
        "macos": "macosx",
        "watchos": "watchos",
        "tvos": "appletvos",
        "visionos": "xros",
    }
    sdk_tag = sdk_map.get(platform, "iphoneos")
    for clause in condition.split(","):
        clause = clause.strip()
        if not clause or "=" not in clause:
            continue
        ckey, cpat = [x.strip() for x in clause.split("=", 1)]
        regex = "^" + re.escape(cpat).replace(r"\*", ".*") + "$"
        if ckey == "sdk":
            if not re.match(regex, sdk_tag, re.IGNORECASE):
                return False
        elif ckey == "config":
            if not re.match(regex, configuration, re.IGNORECASE):
                return False
    return True


def _find_project_relative_file(
    raw_rel: str,
    project_root: Path | None,
    *,
    extra_roots: Sequence[Path] = (),
    group_path_map: dict[str, Path] | None = None,
) -> Path | None:
    """Locate a project-relative `.xcconfig` or `.entitlements` file across group paths & subdirs."""
    cleaned = str(raw_rel or "").strip().strip('"').strip("'")
    if not cleaned:
        return None
    p = Path(cleaned)
    if p.is_absolute() and p.is_file():
        return p.resolve()

    search_roots: list[Path] = [r for r in extra_roots if r is not None]
    if project_root is not None:
        search_roots.append(project_root)

    for root in search_roots:
        cand = (root / cleaned)
        if cand.is_file():
            return cand.resolve()

    norm_suffix = cleaned.replace("\\", "/").lstrip("./")
    if group_path_map:
        for gp in group_path_map.values():
            if not gp.is_file():
                continue
            gp_posix = gp.as_posix()
            if gp_posix.endswith("/" + norm_suffix) or gp.name == norm_suffix:
                return gp.resolve()

    if project_root is not None and project_root.is_dir():
        matches: list[Path] = []
        target_name = Path(norm_suffix).name
        for cand in sorted(project_root.rglob(target_name)):
            if not cand.is_file():
                continue
            if cand.as_posix().endswith("/" + norm_suffix) or cand.name == norm_suffix:
                matches.append(cand.resolve())
        if matches:
            return matches[0]
    return None


def parse_xcconfig(
    path: str | Path,
    *,
    platform: str = "ios",
    configuration: str = "Release",
    project_root: Path | None = None,
    group_path_map: dict[str, Path] | None = None,
    _seen: set[Path] | None = None,
) -> dict[str, str]:
    """Parse an `.xcconfig` file including `#include`/`#include?` (`\"...\"` and `<...>`), `$()` URLs, and conditions."""
    cfg_path = Path(path).resolve()
    seen = set() if _seen is None else _seen
    if cfg_path in seen or not cfg_path.is_file():
        return {}
    seen.add(cfg_path)

    settings: dict[str, str] = {}
    sentinel = "__APPLE_CROSS_EMPTY_VAR__"
    for raw_line in cfg_path.read_text(encoding="utf-8", errors="replace").splitlines():
        protected = raw_line.replace("$()", sentinel).replace("${}", sentinel)
        line = protected.split("//", 1)[0].replace(sentinel, "$()").strip()
        if not line:
            continue
        inc = _XCCONFIG_INCLUDE_RE.match(line)
        if inc:
            inc_rel = (inc.group(2) or inc.group(3) or "").strip()
            inc_path = _find_project_relative_file(
                inc_rel,
                project_root,
                extra_roots=(cfg_path.parent,),
                group_path_map=group_path_map,
            )
            if inc_path is not None and inc_path.is_file():
                settings.update(
                    parse_xcconfig(
                        inc_path,
                        platform=platform,
                        configuration=configuration,
                        project_root=project_root,
                        group_path_map=group_path_map,
                        _seen=seen,
                    )
                )
            continue
        assign = _XCCONFIG_ASSIGN_RE.match(line)
        if not assign:
            continue
        key, condition, val = assign.group(1), assign.group(2) or "", assign.group(3).strip()
        if condition and not _xcconfig_condition_matches(condition, platform=platform, configuration=configuration):
            continue
        if "$(inherited)" in val:
            val = val.replace("$(inherited)", settings.get(key, "")).strip()
        settings[key] = val
    return settings


def _normalize_setting_value(value: Any) -> str:
    if isinstance(value, list):
        return " ".join(str(x) for x in value if str(x).strip())
    if value is None:
        return ""
    return str(value)


def _merge_build_settings(
    base: dict[str, str],
    overlay: dict[str, Any],
    *,
    platform: str = "",
    configuration: str = "",
) -> dict[str, str]:
    merged = dict(base)
    deferred_conditionals: list[tuple[str, str, Any]] = []
    for key, raw_val in overlay.items():
        if "[" in key and key.endswith("]"):
            bkey, cond = key.split("[", 1)
            deferred_conditionals.append((bkey.strip(), cond[:-1].strip(), raw_val))
            continue
        val = _normalize_setting_value(raw_val)
        if "$(inherited)" in val:
            prev = merged.get(key, "")
            val = re.sub(r"\s+", " ", val.replace("$(inherited)", prev)).strip()
        merged[key] = val
    for bkey, cond, raw_val in deferred_conditionals:
        if platform or configuration:
            if not _xcconfig_condition_matches(
                cond,
                platform=platform or "ios",
                configuration=configuration or "Release",
            ):
                continue
        val = _normalize_setting_value(raw_val)
        if "$(inherited)" in val:
            prev = merged.get(bkey, "")
            val = re.sub(r"\s+", " ", val.replace("$(inherited)", prev)).strip()
        merged[bkey] = val
    return merged


def expand_build_setting(
    value: str,
    settings: dict[str, str],
    *,
    depth: int = 0,
    seen: frozenset[str] | None = None,
) -> str:
    """Recursively expand `$(VAR)` and `${VAR}` Xcode build settings with cycle detection."""
    if depth > 12 or "$" not in value:
        return value
    active = frozenset() if seen is None else seen

    def _repl(match: re.Match[str]) -> str:
        name = match.group(1) or match.group(2) or ""
        base_name = name.split(":", 1)[0].strip()
        if not base_name or base_name in active:
            return ""
        if base_name in settings:
            return expand_build_setting(
                settings[base_name],
                settings,
                depth=depth + 1,
                seen=active | {base_name},
            )
        return ""

    expanded = _VAR_RE.sub(_repl, value)
    if expanded != value and "$" in expanded:
        return expand_build_setting(expanded, settings, depth=depth + 1, seen=active)
    return expanded


def _clean_expanded_plist_str(raw: str, expand_env: dict[str, str]) -> str:
    had_leading_var = bool(re.match(r'^\s*(?:\$\([^)]*\)|\$\{[^}]*\})\.', raw))
    out = expand_build_setting(raw, expand_env)
    if _VAR_RE.search(out):
        out = _VAR_RE.sub('', out)
    if had_leading_var and out.startswith('.'):
        out = out.lstrip('.')
    return out


def finalize_info_plist_placeholders(
    plist_data: dict[str, Any],
    expand_env: dict[str, str],
    *,
    default_short_version: str = '1.0',
    default_version: str = '1',
    default_bundle_id: str = '',
) -> dict[str, Any]:
    def _walk(node: Any) -> Any:
        if isinstance(node, str):
            return _clean_expanded_plist_str(node, expand_env)
        if isinstance(node, list):
            return [_walk(x) for x in node]
        if isinstance(node, dict):
            return {k: _walk(v) for k, v in node.items()}
        return node

    cleaned = _walk(plist_data)
    if isinstance(cleaned, dict):
        sv = str(cleaned.get('CFBundleShortVersionString') or '').strip()
        if not sv or _VAR_RE.search(sv):
            cleaned['CFBundleShortVersionString'] = default_short_version
        bv = str(cleaned.get('CFBundleVersion') or '').strip()
        if not bv or _VAR_RE.search(bv):
            cleaned['CFBundleVersion'] = default_version
        if 'CFBundleDevelopmentRegion' in cleaned and not str(cleaned.get('CFBundleDevelopmentRegion') or '').strip():
            cleaned['CFBundleDevelopmentRegion'] = 'en'
        if 'CFBundlePackageType' in cleaned and not str(cleaned.get('CFBundlePackageType') or '').strip():
            cleaned['CFBundlePackageType'] = 'BNDL'
        if default_bundle_id and 'CFBundleIdentifier' in cleaned and not str(cleaned.get('CFBundleIdentifier') or '').strip():
            cleaned['CFBundleIdentifier'] = default_bundle_id
    return cleaned


def sanitize_bundle_info_plists(
    bundle_root: Path,
    expand_env: dict[str, str],
    *,
    default_short_version: str = '1.0',
    default_version: str = '1',
    default_bundle_id: str = '',
) -> list[Path]:
    updated: list[Path] = []
    if not bundle_root.is_dir():
        return updated
    for pl_path in sorted(bundle_root.rglob('Info.plist')):
        if pl_path.is_symlink() or not pl_path.is_file():
            continue
        try:
            raw = pl_path.read_bytes()
            data = plistlib.loads(raw)
        except Exception:
            continue
        if not isinstance(data, dict):
            continue
        parent = pl_path.parent.parent if pl_path.parent.name == "Contents" else pl_path.parent
        local_env = dict(expand_env)
        if parent.suffix.lower() == '.bundle':
            local_env.setdefault('PRODUCT_BUNDLE_PACKAGE_TYPE', 'BNDL')
            if default_bundle_id:
                safe_bn = re.sub(r'[^A-Za-z0-9.-]+', '-', parent.stem).strip('-') or 'resource'
                local_env['PRODUCT_BUNDLE_IDENTIFIER'] = f'{default_bundle_id}.{safe_bn}'
        elif parent.suffix.lower() == '.framework':
            local_env.setdefault('PRODUCT_BUNDLE_PACKAGE_TYPE', 'FMWK')
        elif parent.suffix.lower() == '.appex':
            local_env.setdefault('PRODUCT_BUNDLE_PACKAGE_TYPE', 'XPC!')
        cleaned = finalize_info_plist_placeholders(
            data,
            local_env,
            default_short_version=default_short_version,
            default_version=default_version,
            default_bundle_id=local_env.get('PRODUCT_BUNDLE_IDENTIFIER', default_bundle_id),
        )
        if cleaned != data:
            pl_path.write_bytes(plistlib.dumps(cleaned, fmt=plistlib.FMT_XML, sort_keys=True))
            updated.append(pl_path)
    return updated


# ---------------------------------------------------------------------------
# Workspace, Scheme, Group & Target Resolution
# ---------------------------------------------------------------------------


def _resolve_workspace_project(workspace_path: Path, scheme: str = "") -> Path:
    contents = workspace_path / "contents.xcworkspacedata"
    if not contents.is_file():
        raise XcodeprojBuildError(f"Missing contents.xcworkspacedata in {workspace_path}")
    tree = ET.parse(contents)
    candidates: list[Path] = []
    for elem in tree.iter("FileRef"):
        loc = elem.attrib.get("location", "")
        if loc.startswith("group:"):
            rel = loc[len("group:") :]
        elif loc.startswith("self:"):
            rel = loc[len("self:") :]
        else:
            continue
        p = (workspace_path.parent / rel).resolve()
        if p.suffix == ".xcodeproj" and p.is_dir():
            candidates.append(p)
    if not candidates:
        raise XcodeprojBuildError(f"No .xcodeproj referenced in workspace {workspace_path}")
    if scheme:
        for cand in candidates:
            if cand.stem.lower() == scheme.lower():
                return cand
    return candidates[0]


def _resolve_scheme_target_name(xcodeproj: Path, scheme: str) -> str:
    search_dirs = (
        xcodeproj / "xcshareddata" / "xcschemes",
        xcodeproj / "xcuserdata",
    )
    scheme_files: list[Path] = []
    for sdir in search_dirs:
        if sdir.is_dir():
            scheme_files.extend(sorted(sdir.rglob("*.xcscheme")))
    if not scheme_files:
        return ""
    chosen: Path | None = None
    if scheme:
        for sf in scheme_files:
            if sf.stem.lower() == scheme.lower():
                chosen = sf
                break
    else:
        chosen = scheme_files[0]
    if chosen is None:
        return ""
    try:
        tree = ET.parse(chosen)
        for entry in tree.iter("BuildActionEntry"):
            ref = entry.find("BuildableReference")
            if ref is not None and ref.attrib.get("BlueprintName"):
                return ref.attrib["BlueprintName"].strip()
    except ET.ParseError:
        return ""
    return ""


def _build_group_path_map(objects: dict[str, Any], project_root: Path) -> dict[str, Path]:
    """Map every PBXFileReference / PBXGroup / synchronized-group ID to an absolute Path."""
    resolved: dict[str, Path] = {}

    def _visit(obj_id: str, parent_dir: Path) -> None:
        obj = objects.get(obj_id)
        if not isinstance(obj, dict):
            return
        isa = str(obj.get("isa") or "")
        src_tree = str(obj.get("sourceTree") or "<group>")
        raw_path = str(obj.get("path") or "").strip()

        if src_tree == "<absolute>" and raw_path:
            cur = Path(raw_path)
        elif src_tree in ("SOURCE_ROOT", "PROJECT_DIR"):
            cur = (project_root / raw_path) if raw_path else project_root
        else:
            cur = (parent_dir / raw_path) if raw_path else parent_dir

        resolved[obj_id] = cur.resolve() if cur.exists() else cur
        if isa in ("PBXGroup", "PBXVariantGroup", "XCVersionGroup"):
            for child_id in obj.get("children") or []:
                if isinstance(child_id, str):
                    _visit(child_id, cur)

    root_id = None
    for oid, obj in objects.items():
        if isinstance(obj, dict) and obj.get("isa") == "PBXProject":
            root_id = obj.get("mainGroup")
            break
    if isinstance(root_id, str):
        _visit(root_id, project_root)
    return resolved


def _resolve_build_config(
    objects: dict[str, Any],
    config_list_id: str | None,
    configuration: str,
    *,
    platform: str,
    base_settings: dict[str, str],
    group_path_map: dict[str, Path] | None = None,
) -> dict[str, str]:
    if not config_list_id or config_list_id not in objects:
        return dict(base_settings)
    cfg_list = objects[config_list_id]
    cfg_ids = cfg_list.get("buildConfigurations") or []
    chosen: dict[str, Any] | None = None
    for cid in cfg_ids:
        cfg = objects.get(cid)
        if isinstance(cfg, dict) and str(cfg.get("name") or "").lower() == configuration.lower():
            chosen = cfg
            break
    if chosen is None and cfg_ids:
        first = objects.get(cfg_ids[0])
        if isinstance(first, dict):
            chosen = first
    if chosen is None:
        return dict(base_settings)

    merged = dict(base_settings)
    src_root = Path(merged.get("SRCROOT", "."))
    eff_group_map = (
        group_path_map
        if group_path_map is not None
        else _build_group_path_map(objects, src_root)
    )
    base_ref_id = chosen.get("baseConfigurationReference")
    if isinstance(base_ref_id, str) and base_ref_id in objects:
        cand: Path | None = None
        mapped = eff_group_map.get(base_ref_id)
        if mapped is not None and mapped.is_file():
            cand = mapped.resolve()
        else:
            xccfg_obj = objects[base_ref_id]
            xccfg_path = str(xccfg_obj.get("path") or "").strip() if isinstance(xccfg_obj, dict) else ""
            if xccfg_path:
                cand = _find_project_relative_file(
                    xccfg_path,
                    src_root,
                    group_path_map=eff_group_map,
                )
        if cand is not None and cand.is_file():
            merged = _merge_build_settings(
                merged,
                parse_xcconfig(
                    cand,
                    platform=platform,
                    configuration=configuration,
                    project_root=src_root,
                    group_path_map=eff_group_map,
                ),
            )
    anchor_id = chosen.get("baseConfigurationReferenceAnchor")
    rel_xccfg = str(chosen.get("baseConfigurationReferenceRelativePath") or "").strip()
    if rel_xccfg:
        anchor_dir = src_root
        if isinstance(anchor_id, str):
            mapped_anchor = eff_group_map.get(anchor_id)
            if mapped_anchor is not None:
                anchor_dir = mapped_anchor if mapped_anchor.is_dir() else mapped_anchor.parent
            elif anchor_id in objects:
                a_obj = objects[anchor_id]
                a_rel = str(a_obj.get("path") or "").strip() if isinstance(a_obj, dict) else ""
                if a_rel:
                    anchor_dir = (src_root / a_rel).resolve()
        cand = _find_project_relative_file(
            rel_xccfg,
            src_root,
            extra_roots=(anchor_dir,),
            group_path_map=eff_group_map,
        )
        if cand is not None and cand.is_file():
            merged = _merge_build_settings(
                merged,
                parse_xcconfig(
                    cand,
                    platform=platform,
                    configuration=configuration,
                    project_root=src_root,
                    group_path_map=eff_group_map,
                ),
            )

    bs = chosen.get("buildSettings") or {}
    if isinstance(bs, dict):
        merged = _merge_build_settings(merged, bs, platform=platform, configuration=configuration)

    # F27: Eagerly resolve nested $(VAR) references across xcconfig + pbxproj settings
    # before Info.plist and .entitlements substitution so cross-file variables never blank out.
    for _pass in range(4):
        changed = False
        for k, v in list(merged.items()):
            if "$" in v and "$(inherited)" not in v:
                exp = expand_build_setting(v, merged)
                if exp and exp != v:
                    merged[k] = exp
                    changed = True
        if not changed:
            break
    return merged


def _pick_target(
    objects: dict[str, Any],
    project_obj: dict[str, Any],
    *,
    target: str = "",
    scheme_target: str = "",
) -> dict[str, Any]:
    target_ids = project_obj.get("targets") or []
    targets = [
        (tid, objects[tid])
        for tid in target_ids
        if isinstance(tid, str) and isinstance(objects.get(tid), dict)
    ]
    if not targets:
        raise XcodeprojBuildError("No build targets found in project.pbxproj")

    for wanted in (target, scheme_target):
        if wanted:
            for _tid, tobj in targets:
                if str(tobj.get("name") or "").lower() == wanted.lower():
                    return tobj
    # Prefer application targets over unit test / extension targets
    for _tid, tobj in targets:
        if "application" in str(tobj.get("productType") or ""):
            return tobj
    return targets[0][1]


def _matches_platform_filter(pfilter: str, platform: str) -> bool:
    pf = pfilter.strip().lower()
    if not pf:
        return True
    if pf == "ios":
        return platform == "ios"
    if pf in ("macos", "macosx"):
        return platform == "macos"
    if pf == "maccatalyst":
        return False
    if pf == "watchos":
        return platform == "watchos"
    if pf == "tvos":
        return platform == "tvos"
    if pf in ("xros", "visionos"):
        return platform == "visionos"
    return pf == platform


def _find_object_id(objects: dict[str, Any], target_dict: dict[str, Any]) -> str:
    for oid, obj in objects.items():
        if obj is target_dict:
            return str(oid)
    return ""


def _collect_target_dependencies(
    objects: dict[str, Any],
    target_obj: dict[str, Any],
    *,
    platform: str = "ios",
) -> list[dict[str, Any]]:
    ordered: list[dict[str, Any]] = []
    visited: set[str] = set()

    def _visit(tobj: dict[str, Any], cur_plat: str) -> None:
        tname = str(tobj.get("name") or "")
        for dep_id in tobj.get("dependencies") or []:
            dep = objects.get(dep_id)
            if not isinstance(dep, dict):
                continue
            if not _matches_platform_filter(str(dep.get("platformFilter") or ""), cur_plat):
                continue
            tid = dep.get("target")
            if isinstance(tid, str) and tid not in visited and isinstance(objects.get(tid), dict):
                visited.add(tid)
                dep_target = objects[tid]
                # Detect if dependency target has its own SDKROOT (e.g. watchos companion app)
                child_plat = _detect_target_platform_override(objects, dep_target, default_plat=cur_plat)
                _visit(dep_target, child_plat)
                ordered.append(dep_target)
        if tname:
            visited.add(tname)

    _visit(target_obj, platform)
    return ordered


def _detect_target_platform_override(objects: dict[str, Any], target_obj: dict[str, Any], default_plat: str) -> str:
    cfg_list_id = target_obj.get("buildConfigurationList")
    if isinstance(cfg_list_id, str) and isinstance(objects.get(cfg_list_id), dict):
        for cid in objects[cfg_list_id].get("buildConfigurations") or []:
            cobj = objects.get(cid)
            if isinstance(cobj, dict) and isinstance(cobj.get("buildSettings"), dict):
                sdk_val = str(cobj["buildSettings"].get("SDKROOT") or "").strip().lower()
                if sdk_val.startswith("watchos"):
                    return "watchos"
                if sdk_val.startswith("appletvos"):
                    return "tvos"
                if sdk_val.startswith("xros"):
                    return "visionos"
    return default_plat


def _collect_phase_files(
    objects: dict[str, Any],
    target_obj: dict[str, Any],
    phase_isa: str,
    group_paths: dict[str, Path],
    *,
    platform: str = "ios",
) -> list[Path]:
    files: list[Path] = []
    seen: set[Path] = set()
    for phase_id in target_obj.get("buildPhases") or []:
        phase = objects.get(phase_id)
        if not isinstance(phase, dict) or phase.get("isa") != phase_isa:
            continue
        for bf_id in phase.get("files") or []:
            bf = objects.get(bf_id)
            if not isinstance(bf, dict):
                continue
            if not _matches_platform_filter(str(bf.get("platformFilter") or ""), platform):
                continue
            fref_id = bf.get("fileRef")
            if isinstance(fref_id, str):
                fref_obj = objects.get(fref_id)
                if isinstance(fref_obj, dict) and fref_obj.get("isa") == "PBXVariantGroup":
                    for child_id in fref_obj.get("children") or []:
                        if isinstance(child_id, str) and child_id in group_paths:
                            cp = group_paths[child_id]
                            if cp not in seen:
                                seen.add(cp)
                                files.append(cp)
                    continue
                if fref_id in group_paths:
                    p = group_paths[fref_id]
                    if p not in seen:
                        seen.add(p)
                        files.append(p)
    return files


_MACOS_COPYFILES_SUBFOLDER_MAP: dict[int, str] = {
    1: "",
    6: "Contents/MacOS",
    7: "Contents/Resources",
    10: "Contents/Frameworks",
    11: "Contents/SharedFrameworks",
    12: "Contents/SharedSupport",
    13: "Contents/PlugIns",
    15: "Contents/Java",
    16: "Contents",
}

_FLAT_COPYFILES_SUBFOLDER_MAP: dict[int, str] = {
    1: "",
    6: "",
    7: "",
    10: "Frameworks",
    11: "SharedFrameworks",
    12: "SharedSupport",
    13: "PlugIns",
    15: "Java",
    16: "",
}


def _is_truthy_build_setting(raw: str | None) -> bool:
    return str(raw or "").strip().lower() in ("1", "yes", "true", "on")


def resolve_copy_files_destination(
    dst_subfolder_spec: int | str,
    dst_path: str,
    *,
    platform: str = "macos",
    settings: dict[str, str] | None = None,
) -> Path:
    """Resolve a `PBXCopyFilesBuildPhase` (`dstSubfolderSpec`, `dstPath`) to a safe bundle-relative Path."""
    try:
        spec_int = int(str(dst_subfolder_spec).strip())
    except (TypeError, ValueError):
        spec_int = 1

    expanded_dst = expand_build_setting(str(dst_path or ""), settings) if settings else str(dst_path or "")
    norm_dst = expanded_dst.strip().replace("\\", "/")
    if norm_dst.startswith("/") or re.match(r"^[A-Za-z]:", norm_dst):
        raise XcodeprojBuildError(f"Refusing absolute PBXCopyFilesBuildPhase dstPath: {dst_path!r}")
    parts = [seg for seg in norm_dst.split("/") if seg and seg != "."]
    if any(seg == ".." for seg in parts):
        raise XcodeprojBuildError(f"Refusing path-traversal PBXCopyFilesBuildPhase dstPath: {dst_path!r}")

    is_mac = platform == "macos"
    sub_map = _MACOS_COPYFILES_SUBFOLDER_MAP if is_mac else _FLAT_COPYFILES_SUBFOLDER_MAP
    base_rel = sub_map.get(spec_int, "")
    # For macOS spec 16 (Products/wrapper-relative), avoid doubling `Contents/Contents/...`
    if is_mac and spec_int == 16 and parts and parts[0] == "Contents":
        base_rel = ""
    combined_parts = [*(seg for seg in base_rel.split("/") if seg), *parts]
    return Path(*combined_parts) if combined_parts else Path(".")


def stage_copy_files_build_phases(
    objects: dict[str, Any],
    target_obj: dict[str, Any],
    group_paths: dict[str, Path],
    *,
    built_artifacts: Mapping[str, Path],
    bundle_overlay_root: Path,
    platform: str = "macos",
    settings: dict[str, str] | None = None,
) -> list[Path]:
    """Parse and stage all `PBXCopyFilesBuildPhase` entries (both built target products and regular files)."""
    staged: list[Path] = []
    root_resolved = bundle_overlay_root.resolve()
    root_resolved.mkdir(parents=True, exist_ok=True)

    for phase_id in target_obj.get("buildPhases") or []:
        phase = objects.get(phase_id)
        if not isinstance(phase, dict) or phase.get("isa") != "PBXCopyFilesBuildPhase":
            continue
        dst_rel_dir = resolve_copy_files_destination(
            phase.get("dstSubfolderSpec", 1),
            str(phase.get("dstPath") or ""),
            platform=platform,
            settings=settings,
        )
        dst_dir = (root_resolved / dst_rel_dir).resolve()
        try:
            dst_dir.relative_to(root_resolved)
        except ValueError as exc:
            raise XcodeprojBuildError(f"PBXCopyFilesBuildPhase destination escapes bundle: {dst_rel_dir}") from exc

        for bf_id in phase.get("files") or []:
            bf = objects.get(bf_id)
            if not isinstance(bf, dict):
                continue
            if not _matches_platform_filter(str(bf.get("platformFilter") or ""), platform):
                continue
            fref_id = str(bf.get("fileRef") or bf.get("productRef") or "").strip()
            if not fref_id:
                continue

            src_path: Path | None = built_artifacts.get(fref_id)
            if src_path is None:
                fref_obj = objects.get(fref_id)
                if isinstance(fref_obj, dict):
                    for hint in (
                        str(fref_obj.get("path") or "").strip(),
                        str(fref_obj.get("name") or "").strip(),
                        Path(str(fref_obj.get("path") or "")).name,
                        Path(str(fref_obj.get("name") or "")).name,
                    ):
                        if hint and hint in built_artifacts:
                            src_path = built_artifacts[hint]
                            break
            if src_path is None and fref_id in group_paths:
                cand = group_paths[fref_id]
                if cand.exists():
                    src_path = cand
            if src_path is None or not src_path.exists():
                continue

            dst_dir.mkdir(parents=True, exist_ok=True)
            dst_item = dst_dir / src_path.name
            if src_path.is_dir():
                shutil.copytree(src_path, dst_item, dirs_exist_ok=True)
                staged.append(dst_item)
            elif src_path.is_file():
                shutil.copy2(src_path, dst_item)
                is_exec_bit = os.name != "nt" and bool(src_path.stat().st_mode & 0o111)
                is_macho_hdr = False
                try:
                    with src_path.open("rb") as fh:
                        hdr = fh.read(4)
                    is_macho_hdr = hdr in (
                        b"\xcf\xfa\xed\xfe",
                        b"\xfe\xed\xfa\xcf",
                        b"\xca\xfe\xba\xbe",
                        b"\xca\xfe\xba\xbf",
                    )
                except OSError:
                    pass
                if is_exec_bit or is_macho_hdr:
                    ensure_executable([dst_item])
                staged.append(dst_item)
    return staged


def _prepare_embedded_info_plist(
    settings: dict[str, str],
    *,
    project_root: Path,
    group_paths: dict[str, Path],
    work_dir: Path,
    prod_name: str,
    bundle_id: str,
    version: str,
    short_version: str,
) -> Path | None:
    """When `CREATE_INFOPLIST_SECTION_IN_BINARY` is enabled and `INFOPLIST_FILE` exists, expand all `$(...)`
    placeholders into a pure-LF temporary plist suitable for `-sectcreate __TEXT __info_plist`."""
    if not _is_truthy_build_setting(settings.get("CREATE_INFOPLIST_SECTION_IN_BINARY", "")):
        return None
    raw_info = expand_build_setting(settings.get("INFOPLIST_FILE", ""), settings).strip()
    if not raw_info:
        return None
    src_plist = _find_project_relative_file(raw_info, project_root, group_path_map=group_paths)
    if src_plist is None or not src_plist.is_file():
        return None
    parsed = plistlib.loads(src_plist.read_bytes())
    if not isinstance(parsed, dict):
        return None
    expand_env = {
        "DEVELOPMENT_LANGUAGE": "en",
        "DEVELOPMENT_TEAM": "",
        **settings,
        "EXECUTABLE_NAME": prod_name,
        "PRODUCT_NAME": prod_name,
        "PRODUCT_BUNDLE_IDENTIFIER": bundle_id,
        "MARKETING_VERSION": short_version,
        "CURRENT_PROJECT_VERSION": version,
    }
    cleaned = finalize_info_plist_placeholders(
        parsed,
        expand_env,
        default_short_version=short_version,
        default_version=version,
        default_bundle_id=bundle_id,
    )
    safe_stem = re.sub(r"[^A-Za-z0-9_.-]+", "_", prod_name) or "tool"
    out_plist = work_dir / f"embedded-info-{safe_stem}.plist"
    out_plist.parent.mkdir(parents=True, exist_ok=True)
    xml_bytes = plistlib.dumps(cleaned, fmt=plistlib.FMT_XML, sort_keys=True).replace(b"\r\n", b"\n")
    out_plist.write_bytes(xml_bytes)
    return out_plist


_APPINTENT_DECL_RE = re.compile(
    r"\b(?:struct|class|actor)\s+([A-Za-z_][A-Za-z0-9_]*)\s*(?:<[^>]+>)?\s*:\s*([^{]+)\{",
    re.MULTILINE,
)
_APPINTENT_PROTOCOLS = (
    "AppIntent",
    "WidgetConfigurationIntent",
    "ControlConfigurationIntent",
    "SetValueIntent",
    "OpenIntent",
    "AudioPlaybackIntent",
    "ForegroundContinuableIntent",
)
_APPINTENT_TITLE_RE = re.compile(
    r"static\s+(?:let|var)\s+title\s*(?::\s*[^=]+)?=\s*\"([^\"]+)\""
)
_APPINTENT_PARAM_RE = re.compile(
    r"@Parameter(?:\s*\([^)]*\))?\s*(?:public\s+|internal\s+|private\s+)?var\s+([A-Za-z_][A-Za-z0-9_]*)"
)


def generate_appintents_metadata(
    swift_sources: Sequence[Path],
    res_stage: Path,
    *,
    module_name: str,
    bundle_id: str = "",
) -> Path | None:
    """Synthesize `Metadata.appintents/{version.json,extract.actionsdata}` when Swift sources import `AppIntents`."""
    has_import = False
    actions: dict[str, dict[str, Any]] = {}
    safe_mod = re.sub(r"[^A-Za-z0-9_]", "_", module_name) or "App"

    for sf in swift_sources:
        if not sf.is_file() or sf.suffix.lower() not in _SWIFT_EXTS:
            continue
        text = sf.read_text(encoding="utf-8", errors="ignore")
        if not re.search(r"^\s*import\s+AppIntents\b", text, re.MULTILINE):
            continue
        has_import = True
        for m in _APPINTENT_DECL_RE.finditer(text):
            type_name = m.group(1)
            conformances = [c.strip().split(".")[-1] for c in m.group(2).split(",")]
            matched_protos = [p for p in _APPINTENT_PROTOCOLS if p in conformances]
            if not matched_protos:
                continue
            # Extract struct body up to matching closing brace
            start_idx = m.end()
            depth = 1
            pos = start_idx
            while pos < len(text) and depth > 0:
                ch = text[pos]
                if ch == "{":
                    depth += 1
                elif ch == "}":
                    depth -= 1
                pos += 1
            body = text[start_idx : max(start_idx, pos - 1)]
            tm = _APPINTENT_TITLE_RE.search(body)
            title_str = tm.group(1) if tm else type_name
            params = [
                {"name": pm.group(1), "isOptional": True}
                for pm in _APPINTENT_PARAM_RE.finditer(body)
            ]
            ident = f"{safe_mod}.{type_name}"
            actions[ident] = {
                "identifier": ident,
                "title": {"key": title_str},
                "mangledTypeName": ident,
                "protocols": matched_protos,
                "isDiscoverable": True,
                "parameters": params,
            }

    if not has_import:
        return None

    meta_dir = res_stage / "Metadata.appintents"
    meta_dir.mkdir(parents=True, exist_ok=True)
    version_payload = {
        "toolsVersion": "16.0.0",
        "version": "3.0",
    }
    actions_payload = {
        "actions": actions,
        "entities": {},
        "enums": {},
        "queries": {},
        "autoShortcuts": [],
        "bundleIdentifier": bundle_id,
    }
    (meta_dir / "version.json").write_bytes(
        (json.dumps(version_payload, indent=2, sort_keys=True) + "\n").encode("utf-8")
    )
    (meta_dir / "extract.actionsdata").write_bytes(
        (json.dumps(actions_payload, indent=2, sort_keys=True) + "\n").encode("utf-8")
    )
    return meta_dir


_OPAQUE_BUNDLE_EXTS = frozenset(
    {".xcassets", ".xcframework", ".bundle", ".xcdatamodeld", ".xcdatamodel", ".mlpackage", ".lproj", ".scnassets"}
)
_IGNORED_SYNC_EXTS = frozenset({".xcconfig", ".entitlements", ".xctestplan", ".md"})


def _collect_synchronized_files(
    objects: dict[str, Any],
    target_obj: dict[str, Any],
    project_root: Path,
) -> list[Path]:
    """Support Xcode 16+ `PBXFileSystemSynchronizedRootGroup` + symmetric `membershipExceptions`."""
    target_id = _find_object_id(objects, target_obj)
    member_gids = {str(g) for g in (target_obj.get("fileSystemSynchronizedGroups") or [])}
    collected: list[Path] = []
    seen: set[Path] = set()

    def _walk_sync_dir(cur_dir: Path, group_root: Path, excluded_rels: set[str]) -> None:
        if not cur_dir.is_dir():
            return
        for entry in sorted(cur_dir.iterdir()):
            if entry.name.startswith(".") or entry.name == "Preview Content":
                continue
            rel_posix = entry.relative_to(group_root).as_posix()
            if rel_posix in excluded_rels or entry.name in excluded_rels:
                continue
            ext = entry.suffix.lower()
            if entry.is_dir():
                if ext in _OPAQUE_BUNDLE_EXTS:
                    rp = entry.resolve()
                    if rp not in seen:
                        seen.add(rp)
                        collected.append(rp)
                else:
                    _walk_sync_dir(entry, group_root, excluded_rels)
            elif entry.is_file():
                if ext in _IGNORED_SYNC_EXTS or entry.name == "Info.plist":
                    continue
                rp = entry.resolve()
                if rp not in seen:
                    seen.add(rp)
                    collected.append(rp)

    # 1. Walk synchronized groups explicitly attached to this target (membershipExceptions = EXCLUDE)
    for gid in target_obj.get("fileSystemSynchronizedGroups") or []:
        gobj = objects.get(str(gid))
        if not isinstance(gobj, dict):
            continue
        rel = str(gobj.get("path") or "").strip()
        group_root = (project_root / rel).resolve() if rel else project_root
        excluded: set[str] = set()
        for exc_id in gobj.get("exceptions") or []:
            exc_obj = objects.get(str(exc_id))
            if isinstance(exc_obj, dict) and str(exc_obj.get("target") or "") == target_id:
                for m_rel in exc_obj.get("membershipExceptions") or []:
                    excluded.add(str(m_rel).strip().strip('"'))
        _walk_sync_dir(group_root, group_root, excluded)

    # 2. Check OTHER synchronized groups NOT attached to this target whose exception sets INCLUDE specific files into target_id!
    if target_id:
        for gid, gobj in objects.items():
            if str(gid) in member_gids or not isinstance(gobj, dict):
                continue
            if gobj.get("isa") != "PBXFileSystemSynchronizedRootGroup":
                continue
            rel = str(gobj.get("path") or "").strip()
            group_root = (project_root / rel).resolve() if rel else project_root
            for exc_id in gobj.get("exceptions") or []:
                exc_obj = objects.get(str(exc_id))
                if isinstance(exc_obj, dict) and str(exc_obj.get("target") or "") == target_id:
                    for m_rel in exc_obj.get("membershipExceptions") or []:
                        cand = (group_root / str(m_rel).strip().strip('"')).resolve()
                        if cand.exists() and cand not in seen:
                            seen.add(cand)
                            collected.append(cand)

    return collected


def _is_bridged_launch_ib_file(p: Path, *, launch_storyboard_name: str = "", has_programmatic_entry: bool = False) -> bool:
    ext = p.suffix.lower()
    if ext not in (".storyboard", ".xib"):
        return False
    stem_low = p.stem.lower()
    if "launch" in stem_low:
        return True
    if launch_storyboard_name and stem_low == Path(launch_storyboard_name).stem.lower():
        return True
    if p.is_file():
        try:
            head = p.read_text(encoding="utf-8", errors="ignore")[:2048]
            if 'launchScreen="YES"' in head:
                return True
        except OSError:
            pass
    # Hybrid SwiftUI @main / programmatic SceneDelegate apps often retain template Main.storyboard unused
    if has_programmatic_entry:
        return True
    return False


def _check_proprietary_assets(
    paths: list[Path],
    *,
    allow_skip: bool = False,
    launch_storyboard_name: str = "",
    has_programmatic_entry: bool = False,
) -> list[Path]:
    offending: list[tuple[Path, str]] = []
    for p in paths:
        ext = p.suffix.lower()
        if ext in _PROPRIETARY_EXT_TOOLS:
            if _is_bridged_launch_ib_file(
                p,
                launch_storyboard_name=launch_storyboard_name,
                has_programmatic_entry=has_programmatic_entry,
            ):
                continue
            offending.append((p, _PROPRIETARY_EXT_TOOLS[ext]))
    if not offending:
        return paths

    details = ", ".join(f"{p.name} (requires {tool})" for p, tool in offending[:6])
    if allow_skip:
        log_warn(
            f"Skipping {len(offending)} proprietary Xcode-only asset(s) because "
            f"--allow-skip-proprietary-assets is enabled: {details}"
        )
        blocked = {p for p, _ in offending}
        return [p for p in paths if p not in blocked]

    raise XcodeprojBuildError(
        f"Cannot directly compile proprietary Xcode-only asset(s) on zero-Xcode Linux: {details}. "
        "Switch to pure-code SwiftUI + UILaunchScreen (GENERATE_INFOPLIST_FILE = YES), pass "
        "--allow-skip-proprietary-assets to skip them, or build via "
        "ShintoKosei/xcode-linux-arm-action@v1."
    )


# ---------------------------------------------------------------------------
# Info.plist Synthesis
# ---------------------------------------------------------------------------


def _coerce_plist_setting(key: str, raw: str) -> Any:
    upper = raw.strip().upper()
    if upper == "YES":
        return True
    if upper == "NO":
        return False
    if key.startswith("UISupportedInterfaceOrientations"):
        return [tok for tok in raw.split() if tok.strip()]
    return raw


def synthesize_info_plist(
    *,
    settings: dict[str, str],
    platform: str,
    app_name: str,
    bundle_id: str,
    version: str,
    short_version: str,
    deployment_target: str,
    project_root: Path,
    icon_plist_keys: dict[str, Any] | None = None,
    launch_screen_dict: dict[str, Any] | None = None,
    scene_delegate_class: str = "",
) -> dict[str, Any]:
    """Synthesize a complete Info.plist dict from build settings & `INFOPLIST_KEY_*` entries."""
    is_ios = platform in ("ios", "watchos", "tvos", "visionos")
    plist: dict[str, Any] = {}

    raw_sv = short_version.strip() or expand_build_setting(settings.get('MARKETING_VERSION', ''), settings).strip()
    eff_short_ver = raw_sv if (raw_sv and not _VAR_RE.search(raw_sv)) else '1.0'
    raw_bv = version.strip() or expand_build_setting(settings.get('CURRENT_PROJECT_VERSION', ''), settings).strip()
    eff_bundle_ver = raw_bv if (raw_bv and not _VAR_RE.search(raw_bv)) else '1'

    plist_expand_env = {
        "DEVELOPMENT_LANGUAGE": "en",
        "PRODUCT_BUNDLE_PACKAGE_TYPE": "APPL",
        **settings,
        "EXECUTABLE_NAME": app_name,
        "PRODUCT_BUNDLE_IDENTIFIER": bundle_id,
        "PRODUCT_NAME": app_name,
        "MARKETING_VERSION": eff_short_ver,
        "CURRENT_PROJECT_VERSION": eff_bundle_ver,
    }

    def _expand_plist_node(node: Any) -> Any:
        if isinstance(node, str):
            return _clean_expanded_plist_str(node, plist_expand_env)
        if isinstance(node, list):
            return [_expand_plist_node(x) for x in node]
        if isinstance(node, dict):
            return {k: _expand_plist_node(v) for k, v in node.items()}
        return node

    info_file_rel = expand_build_setting(settings.get("INFOPLIST_FILE", ""), plist_expand_env).strip()
    if info_file_rel:
        info_path = (project_root / info_file_rel).resolve()
        if info_path.is_file():
            loaded = plistlib.loads(info_path.read_bytes())
            if isinstance(loaded, dict):
                plist.update(_expand_plist_node(loaded))

    # Apply INFOPLIST_KEY_* build settings (Xcode 13+ GENERATE_INFOPLIST_FILE = YES)
    gen_scene_manifest = False
    gen_launch_screen = False
    for k, v in sorted(settings.items()):
        if not k.startswith("INFOPLIST_KEY_"):
            continue
        expanded = expand_build_setting(v, plist_expand_env).strip()
        if not expanded:
            continue
        subkey = k[len("INFOPLIST_KEY_") :]
        if subkey == "UIApplicationSceneManifest_Generation":
            gen_scene_manifest = expanded.upper() == "YES"
            continue
        if subkey == "UILaunchScreen_Generation":
            gen_launch_screen = expanded.upper() == "YES"
            continue
        plist[subkey] = _coerce_plist_setting(subkey, expanded)

    plist.setdefault("CFBundleDevelopmentRegion", "en")
    plist["CFBundleExecutable"] = app_name
    plist["CFBundleIdentifier"] = bundle_id
    plist["CFBundleInfoDictionaryVersion"] = "6.0"
    plist["CFBundleName"] = app_name
    plist.setdefault("CFBundleDisplayName", app_name)
    plist["CFBundlePackageType"] = "APPL"
    plist["CFBundleShortVersionString"] = eff_short_ver
    plist["CFBundleVersion"] = eff_bundle_ver

    if is_ios:
        plist["LSRequiresIPhoneOS"] = True
        plist["MinimumOSVersion"] = deployment_target
        plist.setdefault("UIDeviceFamily", [1, 2])
        plist.setdefault("UIRequiredDeviceCapabilities", ["arm64"])
        if launch_screen_dict is not None:
            plist["UILaunchScreen"] = dict(launch_screen_dict)
            plist.pop("UILaunchStoryboardName", None)
        elif gen_launch_screen or "UILaunchScreen" not in plist:
            plist["UILaunchScreen"] = {}
        # iOS 27 BaseBoard requires UIApplicationSceneManifest for apps linked against SDK >= 27.
        # Pure SwiftUI @main apps register their own scene delegate dynamically, so an empty
        # UISceneConfigurations dict satisfies the manifest check cleanly.
        if scene_delegate_class.strip():
            plist["UIApplicationSceneManifest"] = {
                "UIApplicationSupportsMultipleScenes": False,
                "UISceneConfigurations": {
                    "UIWindowSceneSessionRoleApplication": [
                        {
                            "UISceneConfigurationName": "Default Configuration",
                            "UISceneDelegateClassName": scene_delegate_class.strip(),
                        }
                    ]
                },
            }
        elif gen_scene_manifest or "UIApplicationSceneManifest" not in plist:
            plist["UIApplicationSceneManifest"] = {
                "UIApplicationSupportsMultipleScenes": False,
                "UISceneConfigurations": {},
            }
    else:
        plist["LSMinimumSystemVersion"] = deployment_target
        plist.setdefault("NSHighResolutionCapable", True)

    if icon_plist_keys:
        for ik, iv in icon_plist_keys.items():
            plist[ik] = iv

    return finalize_info_plist_placeholders(
        plist,
        plist_expand_env,
        default_short_version=eff_short_ver,
        default_version=eff_bundle_ver,
        default_bundle_id=bundle_id,
    )


# ---------------------------------------------------------------------------
# Compilation Helpers
# ---------------------------------------------------------------------------


def _split_flags(raw: str) -> list[str]:
    if not raw.strip():
        return []
    try:
        return shlex.split(raw)
    except ValueError:
        return raw.split()


def _parse_swift_conditions(raw_conditions: str) -> list[str]:
    flags: list[str] = []
    for tok in _split_flags(raw_conditions):
        if tok == "$(inherited)":
            continue
        if tok.startswith("-D"):
            flags.append(tok)
        else:
            flags.append(f"-D{tok}")
    return flags


def _resolve_swift_module_cache(platform: str) -> Path:
    """Resolve persistent native ModuleCache (never WSL /mnt/* DrvFS or Android FUSE /sdcard) and purge stale locks."""
    from src.host_adapter import is_android_fuse_path

    default_base = Path.home() / ".cache" / "apple-cross" / "swift-module-cache"
    raw = os.environ.get("APPLE_CROSS_SWIFT_MODULE_CACHE", "").strip()
    base = Path(raw) if raw else default_base
    if is_android_fuse_path(base):
        log_warn(
            f"APPLE_CROSS_SWIFT_MODULE_CACHE={raw!r} is on Android FUSE/sdcardfs; "
            f"redirecting to native app-private path {default_base}"
        )
        base = default_base
    elif base.as_posix().startswith("/mnt/"):
        log_warn(
            f"APPLE_CROSS_SWIFT_MODULE_CACHE={raw!r} is on WSL DrvFS (/mnt/*); "
            f"redirecting to native ext4 path {default_base}"
        )
        base = default_base
    cache_dir = base / platform
    cache_dir.mkdir(parents=True, exist_ok=True)
    for pattern in ("*.lock*", "*/*.lock*"):
        for lock_file in cache_dir.glob(pattern):
            try:
                lock_file.unlink(missing_ok=True)
            except OSError:
                pass
    return cache_dir


def _fuse_macho_universal(arm64_bin: Path, x86_64_bin: Path, out_bin: Path) -> Path:
    """Create a 2-slice Fat/Universal Mach-O (`0xCAFEBABE`) via `llvm-lipo` or pure-Python 16 KB aligned slices."""
    lipo = which_linux_tool("lipo") or which_linux_tool("llvm-lipo") or which_linux_tool("llvm-lipo-19")
    out_bin.parent.mkdir(parents=True, exist_ok=True)
    if lipo:
        run_cmd([lipo, "-create", "-output", str(out_bin), str(arm64_bin), str(x86_64_bin)])
        ensure_executable([out_bin])
        return out_bin
    import struct as _st

    b_x86 = x86_64_bin.read_bytes()
    b_arm = arm64_bin.read_bytes()
    align_bits = 14  # 16384-byte page alignment
    page = 1 << align_bits
    off_x86 = page
    off_arm = ((off_x86 + len(b_x86) + page - 1) // page) * page
    cputype_x86, cpusub_x86 = _st.unpack_from("<ii", b_x86, 4)
    cputype_arm, cpusub_arm = _st.unpack_from("<ii", b_arm, 4)
    fat_hdr = _st.pack(
        ">IIiiIIIiiIII",
        0xCAFEBABE,
        2,
        cputype_x86,
        cpusub_x86,
        off_x86,
        len(b_x86),
        align_bits,
        cputype_arm,
        cpusub_arm,
        off_arm,
        len(b_arm),
        align_bits,
    )
    buf = bytearray(off_arm + len(b_arm))
    buf[0 : len(fat_hdr)] = fat_hdr
    buf[off_x86 : off_x86 + len(b_x86)] = b_x86
    buf[off_arm : off_arm + len(b_arm)] = b_arm
    out_bin.write_bytes(bytes(buf))
    ensure_executable([out_bin])
    return out_bin


def _resolve_xcodeproj_swiftpm_packages(
    *,
    objects: dict[str, Any],
    project_obj: dict[str, Any],
    target_obj: dict[str, Any],
    xproj: Path,
    project_root: Path,
    platform: str,
    deployment_target: str,
    arch: str,
    work_dir: Path,
    module_dir: Path,
) -> list[Path]:
    """Resolve & compile local (`XCLocalSwiftPackageReference`) and remote (`Package.resolved`) SwiftPM dependencies."""
    dep_ids = target_obj.get("packageProductDependencies") or []
    if not isinstance(dep_ids, list) or not dep_ids:
        return []

    # Map package reference IDs & identity -> checkout directory
    resolved_pins: dict[str, dict[str, str]] = {}
    for cand_resolved in (
        xproj / "project.xcworkspace" / "xcshareddata" / "swiftpm" / "Package.resolved",
        project_root / "Package.resolved",
    ):
        if cand_resolved.is_file():
            try:
                rdata = json.loads(cand_resolved.read_text(encoding="utf-8"))
                pins = rdata.get("pins") if "pins" in rdata else (rdata.get("object", {}).get("pins") or [])
                for pin in pins or []:
                    if isinstance(pin, dict):
                        loc = str(pin.get("location") or pin.get("repositoryURL") or "").strip()
                        ident = str(pin.get("identity") or pin.get("package") or "").strip().lower()
                        state = pin.get("state") or {}
                        rev = str(state.get("revision") or state.get("branch") or state.get("version") or "").strip()
                        if loc:
                            resolved_pins[loc.rstrip("/").removesuffix(".git").lower()] = {"url": loc, "rev": rev}
                        if ident:
                            resolved_pins[ident] = {"url": loc, "rev": rev}
            except Exception:
                pass

    checkouts_root = work_dir / "spm-checkouts"
    built_archives: list[Path] = []
    seen_products: set[str] = set()

    for prod_id in dep_ids:
        prod_obj = objects.get(str(prod_id))
        if not isinstance(prod_obj, dict):
            continue
        product_name = str(prod_obj.get("productName") or "").strip()
        if not product_name or product_name in seen_products:
            continue
        seen_products.add(product_name)

        pkg_ref_id = str(prod_obj.get("package") or "")
        pkg_ref = objects.get(pkg_ref_id) if pkg_ref_id else None
        pkg_dir: Path | None = None

        if isinstance(pkg_ref, dict):
            isa = str(pkg_ref.get("isa") or "")
            if isa == "XCLocalSwiftPackageReference":
                rel = str(pkg_ref.get("relativePath") or pkg_ref.get("path") or "").strip()
                if rel:
                    cand = (project_root / rel).resolve()
                    if cand.is_dir():
                        pkg_dir = cand
            elif isa == "XCRemoteSwiftPackageReference":
                repo_url = str(pkg_ref.get("repositoryURL") or "").strip()
                norm_key = repo_url.rstrip("/").removesuffix(".git").lower()
                ident_key = Path(norm_key).name
                pin_info = resolved_pins.get(norm_key) or resolved_pins.get(ident_key) or {"url": repo_url, "rev": ""}
                if repo_url:
                    dest = checkouts_root / (ident_key or "pkg")
                    if not dest.is_dir():
                        dest.parent.mkdir(parents=True, exist_ok=True)
                        if Path(repo_url).is_dir():
                            shutil.copytree(Path(repo_url), dest)
                        else:
                            run_cmd(["git", "clone", "--depth", "1", repo_url, str(dest)])
                            if pin_info.get("rev"):
                                run_cmd(["git", "-C", str(dest), "fetch", "--depth", "1", "origin", pin_info["rev"]], check=False)
                                run_cmd(["git", "-C", str(dest), "checkout", pin_info["rev"]], check=False)
                    pkg_dir = dest

        if pkg_dir is None or not pkg_dir.is_dir():
            continue

        # Locate target source directory (`Sources/<ProductName>` or single directory under `Sources/`)
        src_root = pkg_dir / "Sources"
        target_src_dir = src_root / product_name
        if not target_src_dir.is_dir() and src_root.is_dir():
            subdirs = [d for d in sorted(src_root.iterdir()) if d.is_dir()]
            if len(subdirs) == 1:
                target_src_dir = subdirs[0]
        if not target_src_dir.is_dir():
            continue

        pkg_sources = [
            p for p in sorted(target_src_dir.rglob("*"))
            if p.is_file() and p.suffix.lower() in (_SWIFT_EXTS | _C_EXTS | _CXX_EXTS)
        ]
        if not pkg_sources:
            continue

        lib_out = work_dir / f"libSPM_{product_name}_{arch}.a"
        inc_dir = target_src_dir / "include"
        extra_cflags = [f"-I{inc_dir}"] if inc_dir.is_dir() else []
        pkg_settings = {"OTHER_SWIFT_FLAGS": f"-Xcc -I{inc_dir}" if inc_dir.is_dir() else ""}
        _ = extra_cflags
        _compile_mixed_and_swift(
            sources=pkg_sources,
            frameworks=[],
            module_name=product_name,
            output_bin=lib_out,
            platform=platform,
            deployment_target=deployment_target,
            arch=arch,
            settings=pkg_settings,
            project_root=pkg_dir,
            work_dir=work_dir,
            emit_static_lib=True,
            emit_module_dir=module_dir,
            module_search_dirs=[module_dir],
        )
        built_archives.append(lib_out)

    return built_archives


def _compile_mixed_and_swift(
    *,
    sources: list[Path],
    frameworks: list[Path],
    module_name: str,
    output_bin: Path,
    platform: str,
    deployment_target: str,
    settings: dict[str, str],
    project_root: Path,
    work_dir: Path,
    arch: str = "arm64",
    emit_static_lib: bool = False,
    emit_dynamic_framework: bool = False,
    emit_app_extension: bool = False,
    emit_module_dir: Path | None = None,
    module_search_dirs: list[Path] | None = None,
    extra_include_dirs: list[Path] | None = None,
    extra_modulemaps: list[Path] | None = None,
    extra_framework_dirs: list[Path] | None = None,
    extra_system_frameworks: list[str] | None = None,
    extra_linked_libraries: list[str] | None = None,
    extra_link_inputs: list[Path] | None = None,
    extra_linker_flags: list[str] | None = None,
    extra_macro_plugins: list[str] | None = None,
) -> Path:
    def _which_cross_wrapper(stem: str) -> str | None:
        hit = which_linux_tool(stem)
        if hit:
            return hit
        if os.name == "nt":
            for ext in (".exe", ".cmd"):
                hit_win = shutil.which(f"{stem}{ext}")
                if hit_win:
                    return hit_win
        return None

    is_ios = platform in ("ios", "watchos", "tvos", "visionos")
    eff_arch = "x86_64" if (platform == "macos" and arch == "x86_64") else "arm64"
    wrapper_prefix_map = {
        "ios": "ios-arm64",
        "macos": ("macos-x64" if eff_arch == "x86_64" else "macos-arm64"),
        "watchos": "watchos-arm64",
        "tvos": "tvos-arm64",
        "visionos": "visionos-arm64",
    }
    w_prefix = wrapper_prefix_map.get(platform, "ios-arm64")
    swiftc = _which_cross_wrapper(f"{w_prefix}-swiftc")
    clang_c = _which_cross_wrapper(f"{w_prefix}-clang")
    clang_cxx = _which_cross_wrapper(f"{w_prefix}-clang++")
    if not swiftc:
        raise XcodeprojBuildError(
            f"Missing {w_prefix}-swiftc wrapper. Run actions/setup with install-swift: 'true' "
            f"and enable-{platform}: 'true'."
        )

    obj_dir = work_dir / f"objs-{module_name}-{platform}-{eff_arch}"
    obj_dir.mkdir(parents=True, exist_ok=True)
    mod_cache = _resolve_swift_module_cache(platform)

    swift_files = [p for p in sources if p.suffix.lower() in _SWIFT_EXTS and p.is_file()]
    c_files = [p for p in sources if p.suffix.lower() in _C_EXTS and p.is_file()]
    cxx_files = [p for p in sources if p.suffix.lower() in _CXX_EXTS and p.is_file()]

    obj_files: list[Path] = []
    if c_files or cxx_files:
        import concurrent.futures
        import src.common as _common_mod
        from src.rust_core import plan_and_compile_auto_pch, run_rust_gpu_mega_compile

        all_c_srcs = [*c_files, *cxx_files]
        per_unit_plan: list[tuple[int, Path, str, list[str], Path]] = []
        for idx, src in enumerate(all_c_srcs):
            compiler = clang_cxx if src.suffix.lower() in _CXX_EXTS else clang_c
            if not compiler:
                raise XcodeprojBuildError(f"Missing C/ObjC cross-compiler for {src.name}")
            obj_out = obj_dir / f"{idx}-{src.stem}.o"
            flags = ["-O2", *([] if src.suffix.lower() in (".s", ".c") else ["-fobjc-arc"]), f"-I{project_root}", f"-I{src.parent}"]
            if src.suffix.lower() in _CXX_EXTS:
                flags.append("-std=c++20")
            per_unit_plan.append((idx, src, compiler, flags, obj_out))

        max_cc_workers = min(8, os.cpu_count() or 4)
        enable_auto_pch = (run_cmd is _common_mod.run_cmd) or (os.environ.get("APPLE_CROSS_FORCE_AUTO_PCH") == "1")
        gpu_done_indices: set[int] = set()
        if (
            enable_auto_pch
            and eff_arch == "arm64"
            and os.environ.get("APPLE_CROSS_DISABLE_GPU_CC", "").strip() != "1"
        ):
            c_mega_items = [it for it in per_unit_plan if it[1].suffix.lower() == ".c"]
            if c_mega_items:
                mega_tus = [
                    {
                        "input": str(u_src),
                        "output": str(u_out),
                        "include_dirs": [f[2:] for f in u_flags if f.startswith("-I") and len(f) > 2],
                        "defines": [f[2:] for f in u_flags if f.startswith("-D") and len(f) > 2],
                    }
                    for (_, u_src, _, u_flags, u_out) in c_mega_items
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
                    for local_i, (u_idx, _, _, _, u_out) in enumerate(c_mega_items):
                        if local_i not in failed_local and u_out.is_file() and u_out.stat().st_size > 0:
                            gpu_done_indices.add(u_idx)

        remaining_plan = [it for it in per_unit_plan if it[0] not in gpu_done_indices]
        unit_specs: list[dict[str, object]] = [
            {"id": f"xc_{it[0]}", "source": str(it[1]), "compiler": it[2], "args": it[3]}
            for it in remaining_plan
            if it[1].suffix.lower() != ".s"
        ]
        pch_map = plan_and_compile_auto_pch(
            unit_specs,
            pch_dir=obj_dir / ".auto-pch",
            compile_runner=run_cmd,
            max_workers=max_cc_workers,
            enabled=enable_auto_pch,
        )

        def _compile_xc_unit(item: tuple[int, Path, str, list[str], Path]) -> Path:
            u_idx, u_src, u_comp, u_flags, u_out = item
            pch_file = pch_map.get(f"xc_{u_idx}")
            base_cmd = [u_comp, *u_flags, "-c", str(u_src), "-o", str(u_out)]
            if pch_file:
                try:
                    run_cmd([u_comp, *u_flags, "-include-pch", pch_file, "-c", str(u_src), "-o", str(u_out)])
                    return u_out
                except Exception:
                    pass
            run_cmd(base_cmd)
            return u_out

        if len(remaining_plan) <= 1 or not enable_auto_pch:
            for item in remaining_plan:
                _compile_xc_unit(item)
        else:
            with concurrent.futures.ThreadPoolExecutor(max_workers=max_cc_workers) as pool:
                list(pool.map(_compile_xc_unit, remaining_plan))
        obj_files.extend(it[4] for it in per_unit_plan)

    framework_names: list[str] = []
    framework_dirs: list[Path] = []
    link_libs: list[str] = []
    dynamic_frameworks_to_embed: list[Path] = []

    for fw in frameworks:
        lower_name = fw.name.lower()
        if lower_name.endswith(".xcframework") and fw.is_dir():
            sl = resolve_xcframework_slice(
                fw, platform=("ios" if is_ios else "macos"), arch="arm64", simulator=False
            )
            if sl.binary_kind == "static":
                link_libs.append(str(sl.binary_path))
                if sl.library_path.suffix.lower() == ".framework":
                    framework_dirs.append(sl.slice_dir)
            elif sl.library_path.suffix.lower() == ".framework":
                framework_dirs.append(sl.slice_dir)
                framework_names.append(sl.library_path.stem)
                dynamic_frameworks_to_embed.append(fw)
            else:
                link_libs.append(str(sl.library_path))
        elif lower_name.endswith(".framework"):
            if fw.stem and fw.stem not in framework_names:
                framework_names.append(fw.stem)
            if fw.exists() and "System/Library/Frameworks" not in fw.as_posix():
                framework_dirs.append(fw.parent)
                dynamic_frameworks_to_embed.append(fw)
        elif lower_name.endswith((".a", ".dylib")) and fw.is_file():
            link_libs.append(str(fw))
        elif lower_name.endswith(".tbd"):
            if fw.stem.startswith("lib"):
                link_libs.append(f"-l{fw.stem[3:]}")

    llvm_sys_map = {
        "ios": "ios",
        "macos": "macos",
        "watchos": "watchos",
        "tvos": "tvos",
        "visionos": "xros",
    }
    target_triple = f"{eff_arch}-apple-{llvm_sys_map.get(platform, 'ios')}{deployment_target}"
    bridging_rel = expand_build_setting(settings.get("SWIFT_OBJC_BRIDGING_HEADER", ""), settings).strip()
    swift_ver_raw = expand_build_setting(settings.get("SWIFT_VERSION", ""), settings).strip()
    swift_conds = expand_build_setting(settings.get("SWIFT_ACTIVE_COMPILATION_CONDITIONS", ""), settings)
    other_swift_flags = _split_flags(expand_build_setting(settings.get("OTHER_SWIFT_FLAGS", ""), settings))
    other_ld_flags = _split_flags(expand_build_setting(settings.get("OTHER_LDFLAGS", ""), settings))

    cmd = [
        swiftc,
        "-target",
        target_triple,
        "-module-name",
        re.sub(r"[^A-Za-z0-9_]", "_", module_name),
        "-module-cache-path",
        str(mod_cache),
        "-diagnostic-style=llvm",
        "-whole-module-optimization",
        *(["-explicit-module-build"] if (platform in ("ios", "macos") and os.environ.get("APPLE_CROSS_EXPLICIT_MODULES", "1").strip() != "0") else []),
        "-j",
        str(min(os.cpu_count() or 4, 4)),
        "-Xfrontend",
        "-Rmodule-interface-rebuild",
        *setup_tools.ensure_builtin_macro_plugin_flags(work_dir, swiftc),
        *([arg for mp in (extra_macro_plugins or []) for arg in ("-Xfrontend", "-load-plugin-executable", "-Xfrontend", mp)]),
        (expand_build_setting(settings.get("SWIFT_OPTIMIZATION_LEVEL", ""), settings).strip() or "-O"),
    ]
    if swift_ver_raw.startswith("6"):
        cmd.extend(["-swift-version", "6"])
    elif swift_ver_raw.startswith("5"):
        cmd.extend(["-swift-version", "5"])

    default_iso = expand_build_setting(settings.get("SWIFT_DEFAULT_ACTOR_ISOLATION", ""), settings).strip()
    if default_iso and default_iso.lower() not in ("nonisolated", "none") and "-default-isolation" not in other_swift_flags:
        cmd.extend(["-default-isolation", default_iso])

    approachable_conc = expand_build_setting(settings.get("SWIFT_APPROACHABLE_CONCURRENCY", ""), settings).strip().upper()
    if approachable_conc == "YES":
        for up_feat in (
            "DisableOutwardActorInference",
            "GlobalActorIsolatedTypesUsability",
            "InferIsolatedConformances",
            "InferSendableFromCaptures",
            "NonisolatedNonsendingByDefault",
        ):
            if up_feat not in other_swift_flags:
                cmd.extend(["-enable-upcoming-feature", up_feat])

    cmd.extend(_parse_swift_conditions(swift_conds))
    cmd.extend(other_swift_flags)

    if bridging_rel:
        hdr = (project_root / bridging_rel).resolve()
        if hdr.is_file():
            cmd.extend(["-import-objc-header", str(hdr)])

    for sys_fw in extra_system_frameworks or []:
        if sys_fw and sys_fw not in framework_names:
            framework_names.append(sys_fw)

    for mdir in module_search_dirs or []:
        if mdir.is_dir():
            cmd.extend(["-I", str(mdir)])
    for idir in extra_include_dirs or []:
        if idir.is_dir():
            cmd.extend(["-I", str(idir), "-Xcc", f"-I{idir}"])
    for mmf in extra_modulemaps or []:
        if mmf.is_file():
            cmd.extend(["-Xcc", f"-fmodule-map-file={mmf}"])
    for efdir in extra_framework_dirs or []:
        if efdir.is_dir() and efdir not in framework_dirs:
            framework_dirs.append(efdir)

    for fdir in framework_dirs:
        cmd.extend(["-F", str(fdir)])
    for fw_name in framework_names:
        cmd.extend(["-framework", fw_name])
    for llib in extra_linked_libraries or []:
        tok = llib if llib.startswith("-l") else f"-l{llib}"
        if tok not in link_libs:
            link_libs.append(tok)
    for lib_tok in link_libs:
        cmd.append(lib_tok)
    for dep_bin in extra_link_inputs or []:
        cmd.append(str(dep_bin))

    safe_mod_name = re.sub(r"[^A-Za-z0-9_]", "_", module_name)
    if emit_module_dir is not None and swift_files:
        emit_module_dir.mkdir(parents=True, exist_ok=True)
        cmd.extend(["-emit-module", "-emit-module-path", str(emit_module_dir / f"{safe_mod_name}.swiftmodule")])

    swift_static_obj: Path | None = None
    if emit_static_lib:
        if not swift_files:
            ar_bin = which_linux_tool("llvm-ar") or which_linux_tool("llvm-ar-19") or which_linux_tool("ar")
            if not ar_bin:
                raise XcodeprojBuildError("Missing llvm-ar / ar to archive pure C/ObjC static target")
            output_bin.parent.mkdir(parents=True, exist_ok=True)
            run_cmd([ar_bin, "rcs", str(output_bin), *(str(o) for o in obj_files)])
            return output_bin
        swift_static_obj = obj_dir / f"{safe_mod_name}_swift.o"
        cmd.extend(["-parse-as-library", "-c"])
    elif emit_dynamic_framework:
        cmd.extend(
            [
                "-emit-library",
                "-Xlinker",
                "-install_name",
                "-Xlinker",
                f"@rpath/{module_name}.framework/{module_name}",
            ]
        )
    else:
        if (os.cpu_count() or 1) > 1:
            cmd.extend(["-num-threads", str(int(os.environ.get("APPLE_CROSS_SWIFT_THREADS", "") or min(os.cpu_count() or 4, 8)))])
        has_main_swift = any(sf.name.lower() == "main.swift" for sf in swift_files)
        has_at_main = (not has_main_swift) and any(
            "@main" in sf.read_text(encoding="utf-8", errors="ignore")
            or "@UIApplicationMain" in sf.read_text(encoding="utf-8", errors="ignore")
            or "@NSApplicationMain" in sf.read_text(encoding="utf-8", errors="ignore")
            for sf in swift_files
        )
        if has_at_main:
            cmd.append("-parse-as-library")
        elif emit_app_extension:
            cmd.extend(["-parse-as-library", "-Xlinker", "-e", "-Xlinker", "_NSExtensionMain"])
        if emit_app_extension:
            rpath = "@executable_path/../../Frameworks" if is_ios else "@loader_path/../../../../Frameworks"
        else:
            rpath = "@executable_path/Frameworks" if is_ios else "@loader_path/../Frameworks"
        cmd.extend(["-Xlinker", "-rpath", "-Xlinker", rpath])

    for lf in other_ld_flags:
        cmd.extend(["-Xlinker", lf])
    for lf in extra_linker_flags or []:
        cmd.extend(["-Xlinker", lf])

    if swift_static_obj is None:
        cmd.extend(str(o) for o in obj_files)
    cmd.extend(str(s) for s in swift_files)
    output_bin.parent.mkdir(parents=True, exist_ok=True)
    cmd.extend(["-o", str(swift_static_obj if swift_static_obj is not None else output_bin)])

    log_info(
        f"Compiling {module_name} ({platform}, {len(swift_files)} Swift + {len(obj_files)} C/ObjC, "
        f"module-cache={mod_cache})..."
    )
    output_lines: list[str] = []
    child_env = dict(os.environ)
    sdk_env_lookup = {
        "ios": "IPHONEOS_SDKROOT",
        "watchos": "WATCHOS_SDKROOT",
        "tvos": "APPLETVOS_SDKROOT",
        "visionos": "XROS_SDKROOT",
        "macos": "MACOSX_SDKROOT",
    }
    target_sdk = os.environ.get(sdk_env_lookup.get(platform, "SDKROOT"), "") or (
        os.environ.get("SDKROOT", "") if platform == "macos" else ""
    )
    if target_sdk:
        child_env["SDKROOT"] = target_sdk
    from src.host_adapter import maybe_spill_response_file

    spilled_cmd, swift_rsp_path = maybe_spill_response_file(cmd, rsp_dir=work_dir, prefix="swiftc-")
    proc = subprocess.Popen(
        spilled_cmd,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        bufsize=1,
        env=child_env,
        start_new_session=(os.name != "nt"),
    )
    import threading

    def _drain() -> None:
        assert proc.stdout is not None
        for line in proc.stdout:
            output_lines.append(line)
            print(line, end="", flush=True)

    reader = threading.Thread(target=_drain, daemon=True)
    reader.start()
    timeout_sec = int(os.environ.get("APPLE_CROSS_SWIFTC_TIMEOUT", "720") or "720")
    try:
        rc = proc.wait(timeout=timeout_sec)
    except subprocess.TimeoutExpired:
        proc_pid = getattr(proc, "pid", None)
        if os.name != "nt" and isinstance(proc_pid, int):
            try:
                import signal
                os.killpg(proc_pid, signal.SIGKILL)
            except OSError:
                proc.kill()
        else:
            proc.kill()
        reader.join(timeout=5)
        lock_files = sorted(p.name for p in mod_cache.glob("*.lock*")) if mod_cache.is_dir() else []
        if mod_cache.is_dir():
            for stale_lk in list(mod_cache.glob("*.lock*")):
                stale_lk.unlink(missing_ok=True)
        built_mods = sorted(p.name for p in mod_cache.glob("*.swiftmodule")) if mod_cache.is_dir() else []
        tail = " | ".join(ln.strip() for ln in output_lines[-5:] if ln.strip())
        log_error(
            f"Swift compilation timed out after {timeout_sec}s for {module_name} ({platform}): "
            f"built={len(built_mods)} {built_mods[-10:]}, locks={lock_files}, tail={tail}"
        )
        raise XcodeprojBuildError(
            f"Swift compilation timed out after {timeout_sec}s for {module_name} ({platform}). "
            f"Built modules ({len(built_mods)}): {built_mods}. "
            f"Lock files ({len(lock_files)}): {lock_files}\n{''.join(output_lines[-40:])}"
        )
    reader.join(timeout=5)
    if swift_rsp_path is not None:
        swift_rsp_path.unlink(missing_ok=True)
    if rc != 0:
        err_lines: list[str] = []
        for ln in output_lines:
            stripped = ln.strip()
            if "error:" in stripped and stripped not in err_lines:
                err_lines.append(stripped)
                if len(err_lines) >= 3:
                    break
        if not err_lines:
            tail = [ln.strip() for ln in output_lines if ln.strip()]
            if tail:
                err_lines.append(tail[-1])
        if err_lines:
            log_error(f"Swift compilation failed for {module_name} ({platform}): {' | '.join(err_lines)}")
        header_notes: list[str] = []
        seen_ifaces: list[Path] = []
        for ln in output_lines:
            if "error:" in ln and ".swiftinterface" in ln:
                m_iface = re.search(r"(/[^\s:]+\.swiftinterface)", ln)
                if m_iface:
                    iface_path = Path(m_iface.group(1))
                    if iface_path not in seen_ifaces and iface_path.is_file():
                        seen_ifaces.append(iface_path)
                        if len(seen_ifaces) >= 2:
                            break
        for iface_path in seen_ifaces:
            try:
                head = "\n".join(iface_path.read_text(encoding="utf-8", errors="replace").splitlines()[:8])
                header_notes.append(f"\n--- {iface_path} (first 8 lines) ---\n{head}")
            except OSError:
                continue
        full_out = "".join(output_lines)
        if "SwiftUIMacros" in full_out:
            sdk_root_env = os.environ.get("IPHONEOS_SDKROOT" if is_ios else "SDKROOT", "")
            diag_lines: list[str] = []
            if sdk_root_env and Path(sdk_root_env).is_dir():
                sdk_root = Path(sdk_root_env)
                hits: list[str] = []
                search_roots = (
                    sdk_root / "System/Library/Frameworks",
                    sdk_root / "System/Library/PrivateFrameworks",
                    sdk_root / "System/Library/SubFrameworks",
                    sdk_root / "usr/lib/swift",
                )
                for sroot in search_roots:
                    if not sroot.is_dir():
                        continue
                    for mod_dir in sorted(sroot.rglob("SwiftUI*.swiftmodule")):
                        if not mod_dir.is_dir():
                            continue
                        entries = sorted(p.name for p in mod_dir.iterdir())
                        diag_lines.append(f"{mod_dir}: {entries}")
                        for iface in sorted(mod_dir.glob("*.swiftinterface")):
                            if len(hits) >= 15:
                                break
                            try:
                                ilines = iface.read_text(encoding="utf-8", errors="replace").splitlines()
                            except OSError:
                                continue
                            for idx, il in enumerate(ilines):
                                if "SwiftUIMacros" in il or "macro State" in il:
                                    lo = max(0, idx - 1)
                                    hi = min(len(ilines), idx + 2)
                                    ctx = " / ".join(f"{k + 1}:{ilines[k]}" for k in range(lo, hi))
                                    hits.append(f"{iface}:{idx + 1}: {ctx}")
                                    if len(hits) >= 15:
                                        break
                if not hits:
                    for iface in sorted(sdk_root.rglob("*.swiftinterface")):
                        if len(hits) >= 10:
                            break
                        try:
                            ilines = iface.read_text(encoding="utf-8", errors="replace").splitlines()
                        except OSError:
                            continue
                        for idx, il in enumerate(ilines):
                            if "StateMacro" in il:
                                hits.append(f"{iface}:{idx + 1}: {il}")
                                if len(hits) >= 10:
                                    break
                diag_lines.extend(hits)
            if diag_lines:
                diag_text = "\n".join(diag_lines)
                log_error(f"SwiftUIMacros SDK diagnostic:\n{diag_text}")
                header_notes.append(f"\n--- SwiftUIMacros SDK diagnostic ---\n{diag_text}")
        raise XcodeprojBuildError(
            f"Swift compilation failed for {module_name} ({platform}):\n{full_out}{''.join(header_notes)}"
        )
    if swift_static_obj is not None:
        ar_bin = which_linux_tool("llvm-ar") or which_linux_tool("llvm-ar-19") or which_linux_tool("ar")
        if not ar_bin:
            raise XcodeprojBuildError("Missing llvm-ar / ar to archive Swift static library target")
        if output_bin.exists():
            output_bin.unlink()
        run_cmd([ar_bin, "rcs", str(output_bin), str(swift_static_obj), *(str(o) for o in obj_files)])
    elif not emit_static_lib and output_bin.is_file():
        ensure_executable([output_bin])
    return output_bin


def _build_swiftpm_package(
    *,
    package_path: Path,
    platform: str,
    configuration: str,
    product_name: str,
) -> Path:
    swift_bin = which_linux_tool("swift")
    if not swift_bin and os.name == "nt":
        swift_bin = shutil.which("swift.exe")
    if not swift_bin:
        raise XcodeprojBuildError("Missing `swift` binary. Run actions/setup with install-swift: 'true'.")
    sdk_triple = (
        os.environ.get("SWIFT_IOS_SDK_ARM64", "arm64-apple-ios")
        if platform == "ios"
        else os.environ.get("SWIFT_SDK_ARM64", "arm64-apple-macosx")
    )
    cfg_flag = "release" if configuration.lower() == "release" else "debug"
    base_args = [swift_bin, "build", "--package-path", str(package_path), "-c", cfg_flag, "--swift-sdk", sdk_triple]
    cmd = list(base_args)
    if product_name:
        cmd.extend(["--product", product_name])
    log_info(f"Building SwiftPM package at {package_path} for {sdk_triple} ({cfg_flag})...")
    run_cmd(cmd)

    search_dirs: list[Path] = []
    bin_probe = run_cmd([*base_args, "--show-bin-path"], check=False, capture_output=True)
    if bin_probe.returncode == 0 and bin_probe.stdout.strip():
        cand_dir = Path(bin_probe.stdout.strip().splitlines()[-1].strip())
        if cand_dir.is_dir():
            search_dirs.append(cand_dir)
    for fallback_dir in (
        package_path / ".build" / sdk_triple / cfg_flag,
        package_path / ".build" / f"arm64-apple-{'ios' if platform == 'ios' else 'macosx'}" / cfg_flag,
        package_path / ".build" / cfg_flag,
    ):
        if fallback_dir.is_dir() and fallback_dir not in search_dirs:
            search_dirs.append(fallback_dir)

    from src.verify_artifacts import is_macho_file

    for bdir in search_dirs:
        if product_name:
            cand = bdir / product_name
            if cand.is_file():
                return cand
        for item in sorted(bdir.iterdir()):
            if item.is_file() and not item.name.endswith((".d", ".o", ".swiftmodule", ".swiftdoc", ".abi.json")):
                if is_macho_file(item) or os.access(item, os.X_OK):
                    return item
    raise XcodeprojBuildError(f"Could not locate built SwiftPM executable in {search_dirs or [package_path / '.build']}")


# ---------------------------------------------------------------------------
# Public Entry Point
# ---------------------------------------------------------------------------


def _process_target_assets_and_codegen(
    *,
    sources: list[Path],
    resources: list[Path],
    res_stage: Path,
    codegen_dir: Path,
    platform: str,
    module_name: str,
    project_root: Path,
    launch_sb_setting: str,
    icon_out_dir: Path,
) -> dict[str, Any]:
    """Compile all Xcode asset formats (`.xcassets`, `.xcstrings`, `.storyboard`, `.xib`, `.xcdatamodeld`,
    `.metal`, `.mlmodel`, `.mlpackage`, `.intentdefinition`, `.stringsdict`, `.lproj`) in pure Python."""
    icon_path = ""
    icon_plist_keys: dict[str, Any] = {}
    launch_screen_dict: dict[str, Any] | None = None
    main_storyboard_stem = ""
    generated_sources: list[Path] = []
    extra_frameworks: list[str] = []
    metal_files: list[Path] = []

    all_items: list[tuple[Path, bool]] = [(s, True) for s in sources] + [(r, False) for r in resources]
    kept_sources: list[Path] = []

    for item, from_sources in all_items:
        if not item.exists():
            continue
        low = item.name.lower()
        ext = item.suffix.lower()

        if ext == ".metal" and item.is_file():
            if item not in metal_files:
                metal_files.append(item)
            continue

        if ext in (".xcdatamodeld", ".xcdatamodel") and item.exists():
            cd_res = compile_coredata_asset(item, res_stage, codegen_dir=codegen_dir)
            for gf in cd_res.get("generated_swift_files") or []:
                generated_sources.append(Path(gf))
            if "CoreData" not in extra_frameworks:
                extra_frameworks.append("CoreData")
            continue

        if ext in (".mlmodel", ".mlpackage") and item.exists():
            ml_res = compile_coreml_asset(item, res_stage, codegen_dir=codegen_dir)
            gf_ml = ml_res.get("generated_swift_file")
            if gf_ml:
                generated_sources.append(Path(gf_ml))
            if "CoreML" not in extra_frameworks:
                extra_frameworks.append("CoreML")
            continue

        if ext == ".intentdefinition" and item.is_file():
            in_res = compile_intentdefinition_asset(item, res_stage, codegen_dir=codegen_dir)
            gf_in = in_res.get("generated_swift_file")
            if gf_in:
                generated_sources.append(Path(gf_in))
            if "Intents" not in extra_frameworks:
                extra_frameworks.append("Intents")
            continue

        if from_sources:
            kept_sources.append(item)
            continue

        # Resource-phase items
        if low.endswith(".xcassets") and item.is_dir():
            xc_res = compile_xcassets(
                item,
                res_stage,
                platform=platform,
                icon_out_dir=icon_out_dir,
                codegen_dir=codegen_dir,
            )
            if xc_res.get("icon_path") and not icon_path:
                icon_path = str(xc_res["icon_path"])
                icon_plist_keys = dict(xc_res.get("plist_keys") or {})
            if xc_res.get("generated_swift_path"):
                generated_sources.append(Path(xc_res["generated_swift_path"]))
        elif low.endswith(".xcstrings") and item.is_file():
            compile_xcstrings(item, res_stage)
        elif ext in (".storyboard", ".xib") and item.is_file():
            ib_res = compile_ib_asset(item, res_stage, platform=platform, module_name=module_name)
            is_launch = bool(ib_res.get("is_launch_screen")) or (
                bool(launch_sb_setting) and item.stem.lower() == Path(launch_sb_setting).stem.lower()
            )
            if is_launch:
                launch_screen_dict = dict(ib_res.get("ui_launch_screen") or {})
            elif ext == ".storyboard" and not main_storyboard_stem:
                main_storyboard_stem = item.stem
        elif low.endswith(".icon") and item.is_dir():
            icon_assets_dir = item / "Assets"
            if not icon_path and icon_assets_dir.is_dir():
                pngs = sorted(icon_assets_dir.glob("*.png"))
                if pngs:
                    icon_path = str(pngs[0])
        elif item.is_file():
            if item.parent.suffix.lower() == ".lproj":
                lproj_dst = res_stage / item.parent.name
                lproj_dst.mkdir(parents=True, exist_ok=True)
                shutil.copy2(item, lproj_dst / item.name)
            else:
                shutil.copy2(item, res_stage / item.name)
        elif item.is_dir():
            shutil.copytree(item, res_stage / item.name, dirs_exist_ok=True)

    if metal_files:
        m_res = compile_metal_shaders(
            metal_files,
            res_stage,
            codegen_dir=codegen_dir,
            include_dirs=[project_root],
            platform=platform,
            deployment_target="14.0" if platform == "macos" else "16.0",
        )
        if m_res.get("shim_objc_path"):
            generated_sources.append(Path(m_res["shim_objc_path"]))
        if "Metal" not in extra_frameworks:
            extra_frameworks.append("Metal")

    final_sources = list(kept_sources)
    for gs in generated_sources:
        if gs.is_file() and gs not in final_sources:
            final_sources.append(gs)

    return {
        "sources": final_sources,
        "icon_path": icon_path,
        "icon_plist_keys": icon_plist_keys,
        "launch_screen_dict": launch_screen_dict,
        "main_storyboard_stem": main_storyboard_stem,
        "extra_frameworks": extra_frameworks,
    }


def build_xcodeproj(
    *,
    project_path: str = "",
    workspace_path: str = "",
    package_path: str = "",
    scheme: str = "",
    target: str = "",
    configuration: str = "Release",
    platform: str = "ios",
    arch: str = "arm64",
    bundle_id: str = "",
    version: str = "",
    short_version: str = "",
    deployment_target: str = "",
    scene_delegate_class: str = "",
    allow_skip_proprietary_assets: bool = False,
    strip_symbols: bool = True,
    codesign_identity: str = "adhoc",
    p12_file: str = "",
    p12_base64: str = "",
    p12_password: str = "",
    windows_cert_thumbprint: str = "",
    mobileprovision_file: str = "",
    mobileprovision_base64: str = "",
    entitlements_path: str = "",
    output_dir: str = "dist-xcodebuild",
    ipa_out: str = "",
    create_tipa: bool = False,
    dmg_out: str = "",
    altstore_source_out: str = "",
    download_url: str = "",
    icon_url: str = "",
    check_linkage: bool = True,
    work_dir: Path | None = None,
) -> dict[str, str]:
    """Directly build a pure SwiftUI `.xcodeproj`, `.xcworkspace`, or `Package.swift` on Linux."""
    plat = platform.strip().lower()
    if plat == "xros":
        plat = "visionos"
    if plat not in ("ios", "macos", "watchos", "tvos", "visionos"):
        raise ValueError(
            f"Unsupported platform {platform!r}; expected 'ios', 'macos', 'watchos', 'tvos', or 'visionos'."
        )

    mask_secret(p12_base64)
    mask_secret(p12_password)

    wd = work_dir or get_work_dir(prefix="apple-cross-xcodeproj-", register_scrub=True)
    out_root = Path(os.path.abspath(output_dir.strip() or "dist-xcodebuild"))
    out_root.mkdir(parents=True, exist_ok=True)
    res_stage = wd / "compiled-resources"
    res_stage.mkdir(parents=True, exist_ok=True)

    icon_path = ""
    icon_plist_keys: dict[str, Any] = {}
    app_name = target.strip() or scheme.strip() or "App"
    eff_bundle_id = bundle_id.strip() or "com.example.app"
    eff_version = version.strip() or "1"
    eff_short_version = short_version.strip() or "1.0.0"
    default_deploys = {"ios": "17.0", "macos": "14.0", "watchos": "10.0", "tvos": "17.0", "visionos": "2.0"}
    eff_deploy = deployment_target.strip() or default_deploys[plat]
    info_plist_path = ""
    fw_stage_paths: list[str] = []
    t_settings: dict[str, str] = {}

    if package_path.strip() and not project_path.strip() and not workspace_path.strip():
        pkg_dir = Path(os.path.abspath(package_path.strip()))
        if not (pkg_dir / "Package.swift").is_file():
            raise FileNotFoundError(f"Package.swift not found under {pkg_dir}")
        built_bin = _build_swiftpm_package(
            package_path=pkg_dir,
            platform=plat,
            configuration=configuration,
            product_name=target.strip() or scheme.strip(),
        )
        app_name = built_bin.name
        swiftpm_launch_dict: dict[str, Any] | None = None
        sources_root = pkg_dir / "Sources"
        if sources_root.is_dir():
            for res_cand in sorted(sources_root.rglob("*")):
                low_c = res_cand.name.lower()
                if low_c.endswith(".xcassets") and res_cand.is_dir():
                    xc_res = compile_xcassets(res_cand, res_stage, platform=plat, icon_out_dir=wd)
                    if xc_res.get("icon_path") and not icon_path:
                        icon_path = str(xc_res["icon_path"])
                        icon_plist_keys = dict(xc_res.get("plist_keys") or {})
                elif low_c.endswith(".xcstrings") and res_cand.is_file():
                    compile_xcstrings(res_cand, res_stage)
                elif low_c.endswith((".storyboard", ".xib")) and res_cand.is_file():
                    ib_info = compile_storyboard_or_xib(res_cand, res_stage)
                    if ib_info.get("is_launch_screen"):
                        swiftpm_launch_dict = dict(ib_info.get("ui_launch_screen") or {})
        plist_dict = synthesize_info_plist(
            settings={},
            platform=plat,
            app_name=app_name,
            bundle_id=eff_bundle_id,
            version=eff_version,
            short_version=eff_short_version,
            deployment_target=eff_deploy,
            project_root=pkg_dir,
            icon_plist_keys=icon_plist_keys,
            launch_screen_dict=swiftpm_launch_dict,
            scene_delegate_class=scene_delegate_class,
        )
        plist_file = wd / "Info.plist"
        plist_file.write_bytes(plistlib.dumps(plist_dict, fmt=plistlib.FMT_XML, sort_keys=True))
        info_plist_path = str(plist_file)
    else:
        if workspace_path.strip():
            ws = Path(os.path.abspath(workspace_path.strip()))
            xproj = _resolve_workspace_project(ws, scheme=scheme)
        elif project_path.strip():
            xproj = Path(os.path.abspath(project_path.strip()))
        else:
            raise ValueError("Provide one of project-path, workspace-path, or package-path.")

        pbx_path = xproj / "project.pbxproj"
        xcproj_json_path = xproj / "project.xcproj"
        if pbx_path.is_file():
            pbx = parse_pbxproj(pbx_path.read_bytes())
        elif xcproj_json_path.is_file():
            pbx = parse_xcproj_to_pbx(xcproj_json_path.read_bytes())
        else:
            raise FileNotFoundError(f"Neither project.pbxproj nor project.xcproj found under {xproj}")
        objects = pbx.get("objects")
        if not isinstance(objects, dict):
            raise XcodeprojBuildError("Invalid project.pbxproj: missing objects dictionary")
        root_id = str(pbx.get("rootObject") or "")
        project_obj = objects.get(root_id)
        if not isinstance(project_obj, dict):
            raise XcodeprojBuildError("Invalid project.pbxproj: missing root PBXProject object")

        project_root = xproj.parent
        group_paths = _build_group_path_map(objects, project_root)
        scheme_target = _resolve_scheme_target_name(xproj, scheme)
        target_obj = _pick_target(objects, project_obj, target=target, scheme_target=scheme_target)
        tname = str(target_obj.get("name") or app_name)

        proj_defaults = {
            "SRCROOT": str(project_root),
            "PROJECT_DIR": str(project_root),
            "SOURCE_ROOT": str(project_root),
            "TARGET_NAME": tname,
            "PRODUCT_NAME": tname,
        }
        proj_settings = _resolve_build_config(
            objects,
            project_obj.get("buildConfigurationList"),
            configuration,
            platform=plat,
            base_settings=proj_defaults,
            group_path_map=group_paths,
        )
        t_settings = _resolve_build_config(
            objects,
            target_obj.get("buildConfigurationList"),
            configuration,
            platform=plat,
            base_settings=proj_settings,
            group_path_map=group_paths,
        )

        app_name = expand_build_setting(t_settings.get("PRODUCT_NAME", tname), t_settings).strip() or tname
        eff_bundle_id = (
            bundle_id.strip()
            or expand_build_setting(t_settings.get("PRODUCT_BUNDLE_IDENTIFIER", ""), t_settings).strip()
            or f"com.example.{re.sub(r'[^a-zA-Z0-9]+', '', app_name).lower() or 'app'}"
        )
        _raw_sv = short_version.strip() or expand_build_setting(t_settings.get("MARKETING_VERSION", ""), t_settings).strip()
        eff_short_version = _raw_sv if (_raw_sv and not _VAR_RE.search(_raw_sv)) else "1.0"
        _raw_bv = version.strip() or expand_build_setting(t_settings.get("CURRENT_PROJECT_VERSION", ""), t_settings).strip()
        eff_version = _raw_bv if (_raw_bv and not _VAR_RE.search(_raw_bv)) else "1"
        if not deployment_target.strip():
            dep_key = {
                "ios": "IPHONEOS_DEPLOYMENT_TARGET",
                "watchos": "WATCHOS_DEPLOYMENT_TARGET",
                "tvos": "TVOS_DEPLOYMENT_TARGET",
                "visionos": "XROS_DEPLOYMENT_TARGET",
                "macos": "MACOSX_DEPLOYMENT_TARGET",
            }.get(plat, "IPHONEOS_DEPLOYMENT_TARGET")
            raw_dep = expand_build_setting(t_settings.get(dep_key, ""), t_settings).strip()
            if raw_dep:
                eff_deploy = raw_dep

        frameworks: list[Path] = []
        req_arch = arch.strip().lower() or "arm64"
        if req_arch not in ("arm64", "x86_64", "universal"):
            raise ValueError(f"Unsupported arch {arch!r}; expected 'arm64', 'x86_64', or 'universal'.")
        arch_slices = ["arm64", "x86_64"] if (plat == "macos" and req_arch == "universal") else [req_arch if plat == "macos" else "arm64"]

        modules_root = wd / "modules"
        codegen_dir = wd / "generated-sources"
        codegen_dir.mkdir(parents=True, exist_ok=True)

        from src.swiftpm_dep_builder import (
            SpmBuildArtifacts,
            build_xcodeproj_swiftpm_dependencies,
            max_deployment_target,
        )

        # 1. Resolve SwiftPM package dependencies (local & Package.resolved) per arch slice
        spm_by_arch: dict[str, SpmBuildArtifacts] = {}
        for sl_arch in arch_slices:
            mod_arch_dir = modules_root / f"{plat}-{sl_arch}"
            art = build_xcodeproj_swiftpm_dependencies(
                objects=objects,
                target_obj=target_obj,
                xproj=xproj,
                project_root=project_root,
                platform=plat,
                deployment_target=eff_deploy,
                arch=sl_arch,
                configuration=configuration,
                work_dir=wd,
                module_dir=mod_arch_dir,
            )
            spm_by_arch[sl_arch] = art
            dep_floor = art.min_deployment_targets.get(plat, "")
            if dep_floor:
                eff_deploy = max_deployment_target(eff_deploy, dep_floor)
            for rbun in art.resource_bundles:
                if rbun.is_dir():
                    shutil.copytree(rbun, res_stage / rbun.name, dirs_exist_ok=True)
            for dfw in art.dynamic_frameworks:
                if str(dfw) not in fw_stage_paths:
                    fw_stage_paths.append(str(dfw))

        # 2. Compile internal target dependencies (tools, static libraries, dynamic frameworks, `.appex` PlugIns, AND companion Watch `.app`!)
        extension_entitlements_map: dict[str, Path] = {}
        internal_static_libs_by_arch: dict[str, list[Path]] = {a: [] for a in arch_slices}
        built_dep_artifacts: dict[str, Path] = {}

        def _register_built_artifact(
            d_obj: dict[str, Any],
            d_name: str,
            d_prod_name: str,
            artifact_path: Path,
        ) -> None:
            dep_tid = _find_object_id(objects, d_obj)
            prod_ref_id = str(d_obj.get("productReference") or "").strip()
            keys = [dep_tid, prod_ref_id, d_name, d_prod_name, artifact_path.name]
            if prod_ref_id and isinstance(objects.get(prod_ref_id), dict):
                pr_obj = objects[prod_ref_id]
                for field_k in ("path", "name"):
                    val = str(pr_obj.get(field_k) or "").strip()
                    if val:
                        keys.append(val)
                        keys.append(Path(val).name)
            for k in keys:
                if k:
                    built_dep_artifacts[k] = artifact_path
        for dep_obj in _collect_target_dependencies(objects, target_obj, platform=plat):
            dep_name = str(dep_obj.get("name") or "Dep")
            dep_prod_type = str(dep_obj.get("productType") or "")
            dep_plat = _detect_target_platform_override(objects, dep_obj, default_plat=plat)
            if dep_plat == "watchos" and plat == "ios":
                # Build companion watchOS app (and any watchOS .appex) ONLY if watchOS SDK is staged; skip gracefully otherwise
                if not os.environ.get("WATCHOS_SDKROOT", "").strip():
                    log_warn(f"Skipping companion watchOS target {dep_name!r} (WATCHOS_SDKROOT not staged)")
                    continue
            dep_sources = _collect_phase_files(objects, dep_obj, "PBXSourcesBuildPhase", group_paths, platform=dep_plat)
            dep_resources = _collect_phase_files(objects, dep_obj, "PBXResourcesBuildPhase", group_paths, platform=dep_plat)
            dep_fws = _collect_phase_files(objects, dep_obj, "PBXFrameworksBuildPhase", group_paths, platform=dep_plat)
            dep_sync = _collect_synchronized_files(objects, dep_obj, project_root)
            if dep_sync and not dep_sources:
                for dsf in dep_sync:
                    if dsf.suffix.lower() in (_SWIFT_EXTS | _C_EXTS | _CXX_EXTS | {".metal", ".xcdatamodeld", ".xcdatamodel", ".mlmodel", ".mlpackage", ".intentdefinition"}):
                        dep_sources.append(dsf)
                    else:
                        dep_resources.append(dsf)
            dep_settings = _resolve_build_config(
                objects,
                dep_obj.get("buildConfigurationList"),
                configuration,
                platform=dep_plat,
                base_settings={**proj_settings, "TARGET_NAME": dep_name, "PRODUCT_NAME": dep_name},
                group_path_map=group_paths,
            )
            dep_prod_name = expand_build_setting(dep_settings.get("PRODUCT_NAME", dep_name), dep_settings).strip() or dep_name
            dep_deploy_key = {
                "ios": "IPHONEOS_DEPLOYMENT_TARGET",
                "watchos": "WATCHOS_DEPLOYMENT_TARGET",
                "tvos": "TVOS_DEPLOYMENT_TARGET",
                "visionos": "XROS_DEPLOYMENT_TARGET",
                "macos": "MACOSX_DEPLOYMENT_TARGET",
            }.get(dep_plat, "IPHONEOS_DEPLOYMENT_TARGET")
            dep_eff_deploy = (
                expand_build_setting(dep_settings.get(dep_deploy_key, ""), dep_settings).strip()
                or default_deploys[dep_plat]
            )
            dep_arch_slices = ["arm64"] if dep_plat != "macos" else arch_slices
            dep_spm_by_arch: dict[str, SpmBuildArtifacts] = {}
            for d_arch in dep_arch_slices:
                d_art = build_xcodeproj_swiftpm_dependencies(
                    objects=objects,
                    target_obj=dep_obj,
                    xproj=xproj,
                    project_root=project_root,
                    platform=dep_plat,
                    deployment_target=dep_eff_deploy,
                    arch=d_arch,
                    configuration=configuration,
                    work_dir=wd,
                    module_dir=modules_root / f"{dep_plat}-{d_arch}",
                )
                dep_spm_by_arch[d_arch] = d_art
                if dep_plat == plat:
                    for dfw in d_art.dynamic_frameworks:
                        if str(dfw) not in fw_stage_paths:
                            fw_stage_paths.append(str(dfw))

            is_appex = any(k in dep_prod_type for k in ("app-extension", "widgetkit-extension", "extensionkit-extension"))
            is_dyn_fw = dep_prod_type == "com.apple.product-type.framework"
            is_tool = dep_prod_type == "com.apple.product-type.tool"
            is_companion_watch_app = ("application" in dep_prod_type and dep_plat == "watchos" and plat == "ios")
            if is_tool:
                dep_assets = _process_target_assets_and_codegen(
                    sources=dep_sources,
                    resources=dep_resources,
                    res_stage=wd / f"tool-res-{dep_prod_name}",
                    codegen_dir=codegen_dir / f"tool_{dep_name}",
                    platform=dep_plat,
                    module_name=dep_prod_name,
                    project_root=project_root,
                    launch_sb_setting="",
                    icon_out_dir=wd,
                )
                tool_bid = (
                    expand_build_setting(dep_settings.get("PRODUCT_BUNDLE_IDENTIFIER", ""), dep_settings).strip()
                    or f"{eff_bundle_id}.{re.sub(r'[^A-Za-z0-9.-]+', '-', dep_prod_name).strip('-').lower() or 'tool'}"
                )
                tool_extra_ld: list[str] = []
                emb_plist = _prepare_embedded_info_plist(
                    dep_settings,
                    project_root=project_root,
                    group_paths=group_paths,
                    work_dir=wd,
                    prod_name=dep_prod_name,
                    bundle_id=tool_bid,
                    version=eff_version,
                    short_version=eff_short_version,
                )
                if emb_plist is not None:
                    tool_extra_ld.extend(["-sectcreate", "__TEXT", "__info_plist", str(emb_plist)])

                tool_slices: list[Path] = []
                for sl_arch in dep_arch_slices:
                    d_spm = dep_spm_by_arch[sl_arch]
                    sl_out = wd / f"tool-{dep_prod_name}.{sl_arch}"
                    _compile_mixed_and_swift(
                        sources=dep_assets["sources"],
                        frameworks=dep_fws,
                        module_name=dep_prod_name,
                        output_bin=sl_out,
                        platform=dep_plat,
                        deployment_target=dep_eff_deploy,
                        arch=sl_arch,
                        settings=dep_settings,
                        project_root=project_root,
                        work_dir=wd,
                        emit_static_lib=False,
                        module_search_dirs=[modules_root / f"{dep_plat}-{sl_arch}"],
                        extra_include_dirs=d_spm.include_dirs,
                        extra_modulemaps=d_spm.modulemap_files,
                        extra_framework_dirs=d_spm.framework_search_dirs,
                        extra_system_frameworks=[*dep_assets["extra_frameworks"], *d_spm.linked_frameworks],
                        extra_linked_libraries=d_spm.linked_libraries,
                        extra_link_inputs=(
                            d_spm.static_archives
                            if dep_plat != plat
                            else [
                                *internal_static_libs_by_arch[sl_arch],
                                *(a for a in d_spm.static_archives if a not in internal_static_libs_by_arch[sl_arch]),
                            ]
                        ),
                        extra_linker_flags=tool_extra_ld,
                        extra_macro_plugins=d_spm.macro_plugin_executables,
                    )
                    tool_slices.append(sl_out)
                tools_stage_dir = wd / "built-tools"
                tools_stage_dir.mkdir(parents=True, exist_ok=True)
                final_tool_bin = tools_stage_dir / dep_prod_name
                if len(tool_slices) == 2:
                    _fuse_macho_universal(tool_slices[0], tool_slices[1], final_tool_bin)
                else:
                    shutil.copy2(tool_slices[0], final_tool_bin)
                ensure_executable([final_tool_bin])
                _register_built_artifact(dep_obj, dep_name, dep_prod_name, final_tool_bin)
                continue
            if is_companion_watch_app:
                watch_app_dir = res_stage / "Watch" / f"{dep_prod_name}.app"
                watch_app_dir.mkdir(parents=True, exist_ok=True)
                # Move any already-built watchOS .appex (e.g. MoblinWidget.appex) into Watch/<App>.app/PlugIns/
                watch_plugins_stage = wd / "watchos-plugins"
                if watch_plugins_stage.is_dir():
                    shutil.copytree(watch_plugins_stage, watch_app_dir / "PlugIns", dirs_exist_ok=True)
                dep_assets = _process_target_assets_and_codegen(
                    sources=dep_sources,
                    resources=dep_resources,
                    res_stage=watch_app_dir,
                    codegen_dir=codegen_dir / f"watch_{dep_name}",
                    platform="watchos",
                    module_name=dep_prod_name,
                    project_root=project_root,
                    launch_sb_setting="",
                    icon_out_dir=wd,
                )
                w_spm = dep_spm_by_arch["arm64"]
                for rbun in w_spm.resource_bundles:
                    if rbun.is_dir():
                        shutil.copytree(rbun, watch_app_dir / rbun.name, dirs_exist_ok=True)
                w_out = watch_app_dir / dep_prod_name
                _compile_mixed_and_swift(
                    sources=dep_assets["sources"],
                    frameworks=dep_fws,
                    module_name=dep_prod_name,
                    output_bin=w_out,
                    platform="watchos",
                    deployment_target=dep_eff_deploy,
                    arch="arm64",
                    settings=dep_settings,
                    project_root=project_root,
                    work_dir=wd,
                    module_search_dirs=[modules_root / "watchos-arm64"],
                    extra_include_dirs=w_spm.include_dirs,
                    extra_modulemaps=w_spm.modulemap_files,
                    extra_framework_dirs=w_spm.framework_search_dirs,
                    extra_system_frameworks=[*dep_assets["extra_frameworks"], *w_spm.linked_frameworks],
                    extra_linked_libraries=w_spm.linked_libraries,
                    extra_link_inputs=w_spm.static_archives,
                )
                w_bid = (
                    expand_build_setting(dep_settings.get("PRODUCT_BUNDLE_IDENTIFIER", ""), dep_settings).strip()
                    or f"{eff_bundle_id}.watchkitapp"
                )
                w_plist = synthesize_info_plist(
                    settings=dep_settings,
                    platform="watchos",
                    app_name=dep_prod_name,
                    bundle_id=w_bid,
                    version=eff_version,
                    short_version=eff_short_version,
                    deployment_target=dep_eff_deploy,
                    project_root=project_root,
                    icon_plist_keys=dep_assets["icon_plist_keys"],
                )
                w_plist["WKApplication"] = True
                (watch_app_dir / "Info.plist").write_bytes(plistlib.dumps(w_plist, fmt=plistlib.FMT_XML, sort_keys=True))
                from src.macho_align import align_bundle_machos
                align_bundle_machos(watch_app_dir)
                rcodesign_bin = which_linux_tool("rcodesign")
                if rcodesign_bin:
                    from src.common import format_rcodesign_entitlements_arg, strip_rcodesign_figment_env
                    from src.package_ios import sanitize_entitlements_for_signing

                    w_ent_rel = expand_build_setting(dep_settings.get("CODE_SIGN_ENTITLEMENTS", ""), dep_settings).strip()
                    w_ent_src = _find_project_relative_file(w_ent_rel, project_root, group_path_map=group_paths)
                    scmd = [rcodesign_bin, "sign"]
                    if w_ent_src is not None and w_ent_src.is_file():
                        w_ent_san = wd / f"sanitized-watch-{dep_prod_name}.entitlements"
                        sanitize_entitlements_for_signing(
                            w_ent_src,
                            w_ent_san,
                            mode="adhoc",
                            bundle_id=w_bid,
                            extra_vars=dep_settings,
                        )
                        scmd.extend(["--entitlements-xml-file", format_rcodesign_entitlements_arg(w_ent_san)])
                    scmd.append(str(watch_app_dir))
                    run_cmd(scmd, env=strip_rcodesign_figment_env())
                continue

            if is_appex:
                if dep_plat == "watchos" and plat == "ios":
                    appex_dir = wd / "watchos-plugins" / f"{dep_prod_name}.appex"
                elif dep_plat == "macos":
                    appex_dir = wd / "macos-plugins" / f"{dep_prod_name}.appex"
                else:
                    appex_dir = res_stage / "PlugIns" / f"{dep_prod_name}.appex"
                appex_res_dir = (appex_dir / "Contents" / "Resources") if dep_plat == "macos" else appex_dir
                appex_bin_dir = (appex_dir / "Contents" / "MacOS") if dep_plat == "macos" else appex_dir
                appex_res_dir.mkdir(parents=True, exist_ok=True)
                appex_bin_dir.mkdir(parents=True, exist_ok=True)

                dep_assets = _process_target_assets_and_codegen(
                    sources=dep_sources,
                    resources=dep_resources,
                    res_stage=appex_res_dir,
                    codegen_dir=codegen_dir / f"appex_{dep_name}",
                    platform=dep_plat,
                    module_name=dep_prod_name,
                    project_root=project_root,
                    launch_sb_setting="",
                    icon_out_dir=wd,
                )
                ext_slices: list[Path] = []
                for sl_arch in dep_arch_slices:
                    d_spm = dep_spm_by_arch[sl_arch]
                    for rbun in d_spm.resource_bundles:
                        if rbun.is_dir():
                            shutil.copytree(rbun, appex_res_dir / rbun.name, dirs_exist_ok=True)
                    sl_out = wd / f"{dep_prod_name}.appex.{sl_arch}"
                    _compile_mixed_and_swift(
                        sources=dep_assets["sources"],
                        frameworks=dep_fws,
                        module_name=dep_prod_name,
                        output_bin=sl_out,
                        platform=dep_plat,
                        deployment_target=dep_eff_deploy,
                        arch=sl_arch,
                        settings=dep_settings,
                        project_root=project_root,
                        work_dir=wd,
                        emit_app_extension=True,
                        module_search_dirs=[modules_root / f"{dep_plat}-{sl_arch}"],
                        extra_include_dirs=d_spm.include_dirs,
                        extra_modulemaps=d_spm.modulemap_files,
                        extra_framework_dirs=d_spm.framework_search_dirs,
                        extra_system_frameworks=[*dep_assets["extra_frameworks"], *d_spm.linked_frameworks],
                        extra_linked_libraries=d_spm.linked_libraries,
                        extra_link_inputs=d_spm.static_archives if dep_plat != plat else [*internal_static_libs_by_arch[sl_arch], *(a for a in d_spm.static_archives if a not in internal_static_libs_by_arch[sl_arch])],
                        extra_macro_plugins=d_spm.macro_plugin_executables,
                    )
                    ext_slices.append(sl_out)
                final_ext_bin = appex_bin_dir / dep_prod_name
                if len(ext_slices) == 2:
                    _fuse_macho_universal(ext_slices[0], ext_slices[1], final_ext_bin)
                else:
                    shutil.copy2(ext_slices[0], final_ext_bin)
                    ensure_executable([final_ext_bin])

                ext_bid = (
                    expand_build_setting(dep_settings.get("PRODUCT_BUNDLE_IDENTIFIER", ""), dep_settings).strip()
                    or f"{eff_bundle_id}.{re.sub(r'[^A-Za-z0-9]+', '', dep_prod_name).lower()}"
                )
                ext_plist = synthesize_info_plist(
                    settings=dep_settings,
                    platform=dep_plat,
                    app_name=dep_prod_name,
                    bundle_id=ext_bid,
                    version=eff_version,
                    short_version=eff_short_version,
                    deployment_target=dep_eff_deploy,
                    project_root=project_root,
                )
                ext_plist["CFBundlePackageType"] = "XPC!"
                ext_plist.setdefault(
                    "NSExtension",
                    {"NSExtensionPointIdentifier": "com.apple.widgetkit-extension"},
                )
                ext_plist_dest = (appex_dir / "Contents" / "Info.plist") if dep_plat == "macos" else (appex_dir / "Info.plist")
                ext_plist_dest.write_bytes(plistlib.dumps(ext_plist, fmt=plistlib.FMT_XML, sort_keys=True))

                from src.common import format_rcodesign_entitlements_arg, strip_rcodesign_figment_env
                from src.macho_align import align_bundle_machos
                from src.package_ios import sanitize_entitlements_for_signing

                align_bundle_machos(appex_dir)
                ext_ent_rel = expand_build_setting(dep_settings.get("CODE_SIGN_ENTITLEMENTS", ""), dep_settings).strip()
                ext_ent_src = _find_project_relative_file(ext_ent_rel, project_root, group_path_map=group_paths)
                ext_ent_san: Path | None = None
                if ext_ent_src is not None and ext_ent_src.is_file():
                    ext_ent_san = wd / f"sanitized-appex-{dep_prod_name}.entitlements"
                    ext_team = expand_build_setting(dep_settings.get("DEVELOPMENT_TEAM", ""), dep_settings).strip()
                    ext_team_prefix = "" if codesign_identity.strip().lower() == "adhoc" else (f"{ext_team}." if ext_team else "")
                    sanitize_entitlements_for_signing(
                        ext_ent_src,
                        ext_ent_san,
                        mode="adhoc",
                        bundle_id=ext_bid,
                        preserve_raw=(dep_plat == "macos"),
                        extra_vars={**dep_settings, "TeamIdentifierPrefix": ext_team_prefix},
                    )
                    extension_entitlements_map[f"{dep_prod_name}.appex"] = ext_ent_san
                generate_appintents_metadata(
                    dep_assets["sources"],
                    appex_res_dir,
                    module_name=dep_prod_name,
                    bundle_id=ext_bid,
                )
                stage_copy_files_build_phases(
                    objects,
                    dep_obj,
                    group_paths,
                    built_artifacts=built_dep_artifacts,
                    bundle_overlay_root=appex_dir,
                    platform=dep_plat,
                    settings=dep_settings,
                )
                rcodesign_bin = which_linux_tool("rcodesign")
                if rcodesign_bin:
                    sign_cmd = [rcodesign_bin, "sign"]
                    if ext_ent_san is not None and ext_ent_san.is_file():
                        sign_cmd.extend(["--entitlements-xml-file", format_rcodesign_entitlements_arg(ext_ent_san)])
                    sign_cmd.append(str(appex_dir))
                    run_cmd(sign_cmd, env=strip_rcodesign_figment_env())
                _register_built_artifact(dep_obj, dep_name, dep_prod_name, appex_dir)
                continue

            if is_dyn_fw:
                fw_bundle = wd / "staged-frameworks" / f"{dep_prod_name}.framework"
                fw_bundle.mkdir(parents=True, exist_ok=True)
                dep_assets = _process_target_assets_and_codegen(
                    sources=dep_sources,
                    resources=dep_resources,
                    res_stage=fw_bundle,
                    codegen_dir=codegen_dir / f"fw_{dep_prod_name}",
                    platform=plat,
                    module_name=dep_prod_name,
                    project_root=project_root,
                    launch_sb_setting="",
                    icon_out_dir=wd,
                )
                fw_slices: list[Path] = []
                for sl_arch in arch_slices:
                    d_spm = dep_spm_by_arch[sl_arch]
                    for rbun in d_spm.resource_bundles:
                        if rbun.is_dir():
                            shutil.copytree(rbun, fw_bundle / rbun.name, dirs_exist_ok=True)
                    mod_arch_dir = modules_root / f"{plat}-{sl_arch}"
                    sl_out = wd / f"{dep_prod_name}.fw.{sl_arch}"
                    _compile_mixed_and_swift(
                        sources=dep_assets["sources"],
                        frameworks=[*frameworks, *(f for f in dep_fws if f not in frameworks)],
                        module_name=dep_prod_name,
                        output_bin=sl_out,
                        platform=plat,
                        deployment_target=eff_deploy,
                        arch=sl_arch,
                        settings=dep_settings,
                        project_root=project_root,
                        work_dir=wd,
                        emit_dynamic_framework=True,
                        emit_module_dir=mod_arch_dir,
                        module_search_dirs=[mod_arch_dir],
                        extra_include_dirs=d_spm.include_dirs,
                        extra_modulemaps=d_spm.modulemap_files,
                        extra_framework_dirs=d_spm.framework_search_dirs,
                        extra_system_frameworks=[*dep_assets["extra_frameworks"], *d_spm.linked_frameworks],
                        extra_linked_libraries=d_spm.linked_libraries,
                        extra_link_inputs=[*d_spm.static_archives, *internal_static_libs_by_arch[sl_arch]],
                        extra_macro_plugins=d_spm.macro_plugin_executables,
                    )
                    fw_slices.append(sl_out)
                fw_bin = fw_bundle / dep_prod_name
                if len(fw_slices) == 2:
                    _fuse_macho_universal(fw_slices[0], fw_slices[1], fw_bin)
                else:
                    shutil.copy2(fw_slices[0], fw_bin)
                fw_plist = {
                    "CFBundleExecutable": dep_prod_name,
                    "CFBundleIdentifier": f"{eff_bundle_id}.{dep_prod_name}",
                    "CFBundleName": dep_prod_name,
                    "CFBundlePackageType": "FMWK",
                    "CFBundleShortVersionString": eff_short_version,
                    "CFBundleVersion": eff_version,
                }
                (fw_bundle / "Info.plist").write_bytes(plistlib.dumps(fw_plist, fmt=plistlib.FMT_XML, sort_keys=True))
                fw_stage_paths.append(str(fw_bundle))
                frameworks.append(fw_bundle)
                _register_built_artifact(dep_obj, dep_name, dep_prod_name, fw_bundle)
                continue

            # Static library dependency
            dep_assets = _process_target_assets_and_codegen(
                sources=dep_sources,
                resources=dep_resources,
                res_stage=res_stage,
                codegen_dir=codegen_dir / f"lib_{dep_prod_name}",
                platform=plat,
                module_name=dep_prod_name,
                project_root=project_root,
                launch_sb_setting="",
                icon_out_dir=wd,
            )
            for sl_arch in arch_slices:
                d_spm = dep_spm_by_arch[sl_arch]
                for rbun in d_spm.resource_bundles:
                    if rbun.is_dir():
                        shutil.copytree(rbun, res_stage / rbun.name, dirs_exist_ok=True)
                mod_arch_dir = modules_root / f"{plat}-{sl_arch}"
                dep_out = wd / f"lib{dep_prod_name}_{sl_arch}.a"
                _compile_mixed_and_swift(
                    sources=dep_assets["sources"],
                    frameworks=[*frameworks, *(f for f in dep_fws if f not in frameworks)],
                    module_name=dep_prod_name,
                    output_bin=dep_out,
                    platform=plat,
                    deployment_target=eff_deploy,
                    arch=sl_arch,
                    settings=dep_settings,
                    project_root=project_root,
                    work_dir=wd,
                    emit_static_lib=True,
                    emit_module_dir=mod_arch_dir,
                    module_search_dirs=[mod_arch_dir],
                    extra_include_dirs=d_spm.include_dirs,
                    extra_modulemaps=d_spm.modulemap_files,
                    extra_framework_dirs=d_spm.framework_search_dirs,
                    extra_system_frameworks=[*dep_assets["extra_frameworks"], *d_spm.linked_frameworks],
                    extra_linked_libraries=d_spm.linked_libraries,
                    extra_macro_plugins=d_spm.macro_plugin_executables,
                )
                internal_static_libs_by_arch[sl_arch].append(dep_out)

        sources = _collect_phase_files(objects, target_obj, "PBXSourcesBuildPhase", group_paths, platform=plat)
        resources = _collect_phase_files(objects, target_obj, "PBXResourcesBuildPhase", group_paths, platform=plat)
        frameworks = [
            *frameworks,
            *(f for f in _collect_phase_files(objects, target_obj, "PBXFrameworksBuildPhase", group_paths, platform=plat) if f not in frameworks),
        ]

        sync_files = _collect_synchronized_files(objects, target_obj, project_root)
        if sync_files and not sources:
            for sf in sync_files:
                if sf.suffix.lower() in (_SWIFT_EXTS | _C_EXTS | _CXX_EXTS | {".metal", ".xcdatamodeld", ".xcdatamodel", ".mlmodel", ".mlpackage", ".intentdefinition"}):
                    sources.append(sf)
                else:
                    resources.append(sf)

        has_prog_entry = bool(scene_delegate_class.strip()) or any(
            p.is_file() and ("@main" in p.read_text(encoding="utf-8", errors="ignore") or "@UIApplicationMain" in p.read_text(encoding="utf-8", errors="ignore"))
            for p in sources
            if p.suffix.lower() in _SWIFT_EXTS
        )
        launch_sb_setting = expand_build_setting(
            t_settings.get("INFOPLIST_KEY_UILaunchStoryboardName", "")
            or t_settings.get("UILaunchStoryboardName", ""),
            t_settings,
        ).strip()

        asset_out = _process_target_assets_and_codegen(
            sources=sources,
            resources=resources,
            res_stage=res_stage,
            codegen_dir=codegen_dir,
            platform=plat,
            module_name=app_name,
            project_root=project_root,
            launch_sb_setting=launch_sb_setting,
            icon_out_dir=wd,
        )
        sources = asset_out["sources"]
        if asset_out["icon_path"] and not icon_path:
            icon_path = asset_out["icon_path"]
            icon_plist_keys = asset_out["icon_plist_keys"]
        launch_screen_dict = asset_out["launch_screen_dict"]

        if not sources:
            raise XcodeprojBuildError(f"Target {tname!r} has no Swift/C/ObjC source files.")

        generate_appintents_metadata(
            sources,
            res_stage,
            module_name=app_name,
            bundle_id=eff_bundle_id,
        )

        main_extra_ld: list[str] = []
        main_emb_plist = _prepare_embedded_info_plist(
            t_settings,
            project_root=project_root,
            group_paths=group_paths,
            work_dir=wd,
            prod_name=app_name,
            bundle_id=eff_bundle_id,
            version=eff_version,
            short_version=eff_short_version,
        )
        if main_emb_plist is not None:
            main_extra_ld.extend(["-sectcreate", "__TEXT", "__info_plist", str(main_emb_plist)])

        built_slices: list[Path] = []
        for sl_arch in arch_slices:
            m_spm = spm_by_arch[sl_arch]
            sl_bin = wd / f"{app_name}-{plat}-{sl_arch}"
            _compile_mixed_and_swift(
                sources=sources,
                frameworks=frameworks,
                module_name=app_name,
                output_bin=sl_bin,
                platform=plat,
                deployment_target=eff_deploy,
                arch=sl_arch,
                settings=t_settings,
                project_root=project_root,
                work_dir=wd,
                module_search_dirs=[modules_root / f"{plat}-{sl_arch}"],
                extra_include_dirs=m_spm.include_dirs,
                extra_modulemaps=m_spm.modulemap_files,
                extra_framework_dirs=m_spm.framework_search_dirs,
                extra_system_frameworks=[*asset_out["extra_frameworks"], *m_spm.linked_frameworks],
                extra_linked_libraries=m_spm.linked_libraries,
                extra_link_inputs=[*m_spm.static_archives, *internal_static_libs_by_arch[sl_arch]],
                extra_linker_flags=main_extra_ld,
                extra_macro_plugins=m_spm.macro_plugin_executables,
            )
            built_slices.append(sl_bin)

        bundle_overlay_dir: Path | None = None
        if plat == "macos":
            bundle_overlay_dir = wd / "bundle-overlay"
            bundle_overlay_dir.mkdir(parents=True, exist_ok=True)
            stage_copy_files_build_phases(
                objects,
                target_obj,
                group_paths,
                built_artifacts=built_dep_artifacts,
                bundle_overlay_root=bundle_overlay_dir,
                platform=plat,
                settings=t_settings,
            )
            mac_plugins_stage = wd / "macos-plugins"
            if mac_plugins_stage.is_dir():
                plugins_dst = bundle_overlay_dir / "Contents" / "PlugIns"
                for appex_src in sorted(mac_plugins_stage.glob("*.appex")):
                    if appex_src.is_dir() and not (plugins_dst / appex_src.name).exists():
                        plugins_dst.mkdir(parents=True, exist_ok=True)
                        shutil.copytree(appex_src, plugins_dst / appex_src.name, dirs_exist_ok=True)
        else:
            stage_copy_files_build_phases(
                objects,
                target_obj,
                group_paths,
                built_artifacts=built_dep_artifacts,
                bundle_overlay_root=res_stage,
                platform=plat,
                settings=t_settings,
            )

        built_bin = wd / f"{app_name}-{plat}"
        if len(built_slices) == 2:
            _fuse_macho_universal(built_slices[0], built_slices[1], built_bin)
        else:
            shutil.copy2(built_slices[0], built_bin)
            ensure_executable([built_bin])

        for fw in frameworks:
            if fw.exists() and "System/Library/Frameworks" not in fw.as_posix():
                if fw.suffix.lower() in (".xcframework", ".framework"):
                    fw_stage_paths.append(str(fw))

        plist_dict = synthesize_info_plist(
            settings=t_settings,
            platform=plat,
            app_name=app_name,
            bundle_id=eff_bundle_id,
            version=eff_version,
            short_version=eff_short_version,
            deployment_target=eff_deploy,
            project_root=project_root,
            icon_plist_keys=icon_plist_keys,
            launch_screen_dict=launch_screen_dict,
            scene_delegate_class=scene_delegate_class,
        )
        if has_prog_entry:
            plist_dict.pop("UIMainStoryboardFile", None)
        plist_file = wd / "Info.plist"
        plist_file.write_bytes(plistlib.dumps(plist_dict, fmt=plistlib.FMT_XML, sort_keys=True))
        info_plist_path = str(plist_file)

    sanitize_bundle_info_plists(
        res_stage,
        {
            "DEVELOPMENT_LANGUAGE": "en",
            "DEVELOPMENT_TEAM": "",
            **t_settings,
            "MARKETING_VERSION": eff_short_version,
            "CURRENT_PROJECT_VERSION": eff_version,
            "PRODUCT_BUNDLE_IDENTIFIER": eff_bundle_id,
        },
        default_short_version=eff_short_version,
        default_version=eff_version,
        default_bundle_id=eff_bundle_id,
    )

    if plat in ("ios", "watchos", "tvos", "visionos"):
        from src.package_ios import package_ios, sanitize_entitlements_for_signing

        eff_ent_path = entitlements_path
        if not eff_ent_path.strip():
            raw_main_ent = expand_build_setting(t_settings.get("CODE_SIGN_ENTITLEMENTS", ""), t_settings).strip()
            found_main_ent = _find_project_relative_file(raw_main_ent, project_root, group_path_map=locals().get("group_paths"))
            if found_main_ent is not None and found_main_ent.is_file():
                expanded_main_ent = wd / f"expanded-main-{app_name}.entitlements"
                sanitize_entitlements_for_signing(
                    found_main_ent,
                    expanded_main_ent,
                    mode="adhoc",
                    bundle_id=eff_bundle_id,
                    preserve_raw=True,
                    extra_vars=t_settings,
                )
                eff_ent_path = str(expanded_main_ent)

        pkg_fmt = "both" if create_tipa else "ipa"
        res = package_ios(
            app_name=app_name,
            bundle_id=eff_bundle_id,
            version=eff_version,
            short_version=eff_short_version,
            min_ios_version=eff_deploy,
            arm64_binary=str(built_bin),
            icon_path=icon_path,
            info_plist_path=info_plist_path,
            resources_dir=str(res_stage),
            frameworks_dir=",".join(fw_stage_paths),
            strip_symbols=strip_symbols,
            codesign_identity=codesign_identity,
            p12_file=p12_file,
            p12_base64=p12_base64,
            p12_password=p12_password,
            windows_cert_thumbprint=windows_cert_thumbprint,
            mobileprovision_file=mobileprovision_file,
            mobileprovision_base64=mobileprovision_base64,
            entitlements_path=eff_ent_path,
            extension_entitlements=locals().get("extension_entitlements_map") or None,
            package_format=pkg_fmt,
            output_dir=str(out_root),
            ipa_out=ipa_out,
            check_linkage=check_linkage,
            altstore_source_out=altstore_source_out,
            download_url=download_url,
            icon_url=icon_url,
            work_dir=wd,
        )
        return {
            "binary-path": str(built_bin),
            "app-path": str(res.get("app-path", "")),
            "ipa-path": str(res.get("ipa-path", "")),
            "tipa-path": str(res.get("tipa-path", "")),
            "dmg-path": "",
            "altstore-source-path": str(res.get("altstore-source-path", "")),
        }

    from src.package_ios import sanitize_entitlements_for_signing
    from src.package_macos import SigningConfig, package_macos

    mac_overlay_arg = ""
    _overlay_cand = locals().get("bundle_overlay_dir")
    if isinstance(_overlay_cand, Path) and _overlay_cand.is_dir():
        sanitize_bundle_info_plists(
            _overlay_cand,
            {
                "DEVELOPMENT_LANGUAGE": "en",
                "DEVELOPMENT_TEAM": "",
                **t_settings,
                "MARKETING_VERSION": eff_short_version,
                "CURRENT_PROJECT_VERSION": eff_version,
                "PRODUCT_BUNDLE_IDENTIFIER": eff_bundle_id,
            },
            default_short_version=eff_short_version,
            default_version=eff_version,
            default_bundle_id=eff_bundle_id,
        )
        if any(_overlay_cand.rglob("*")):
            mac_overlay_arg = str(_overlay_cand)

    eff_mac_ent_path = entitlements_path
    if not eff_mac_ent_path.strip():
        raw_mac_ent = expand_build_setting(t_settings.get("CODE_SIGN_ENTITLEMENTS", ""), t_settings).strip()
        found_mac_ent = _find_project_relative_file(raw_mac_ent, project_root, group_path_map=locals().get("group_paths"))
        if found_mac_ent is not None and found_mac_ent.is_file():
            expanded_mac_ent = wd / f"sanitized-main-macos-{app_name}.entitlements"
            dev_team = expand_build_setting(t_settings.get("DEVELOPMENT_TEAM", ""), t_settings).strip()
            team_prefix = "" if codesign_identity.strip().lower() == "adhoc" else (f"{dev_team}." if dev_team else "")
            sanitize_entitlements_for_signing(
                found_mac_ent,
                expanded_mac_ent,
                mode="adhoc",
                bundle_id=eff_bundle_id,
                preserve_raw=True,
                extra_vars={**t_settings, "TeamIdentifierPrefix": team_prefix},
            )
            eff_mac_ent_path = str(expanded_mac_ent)

    is_uni = len(built_slices) == 2
    mac_arm_bin = str(built_slices[0]) if is_uni else (str(built_bin) if arch != "x86_64" else "")
    mac_x64_bin = str(built_slices[1]) if is_uni else (str(built_bin) if arch == "x86_64" else "")
    mac_res = package_macos(
        app_name=app_name,
        bundle_id=eff_bundle_id,
        version=eff_short_version,
        short_version=eff_short_version,
        min_macos_version=eff_deploy,
        arm64_binary=mac_arm_bin,
        x64_binary=mac_x64_bin,
        universal=is_uni,
        icon_path=icon_path,
        info_plist_path=info_plist_path,
        resources_dir=str(res_stage),
        frameworks_dir=",".join(fw_stage_paths),
        bundle_root_overlay_dir=mac_overlay_arg,
        extension_entitlements=locals().get("extension_entitlements_map") or None,
        strip_symbols=strip_symbols,
        check_linkage=check_linkage,
        signing_cfg=SigningConfig(
            identity=codesign_identity,
            p12_file=p12_file,
            p12_base64=p12_base64,
            p12_password=p12_password,
            windows_cert_thumbprint=windows_cert_thumbprint,
            entitlements_path=eff_mac_ent_path,
        ),
        output_dir=str(out_root),
        dmg_out=dmg_out,
        build_dmg=True,
    )
    return {
        "binary-path": str(built_bin),
        "app-path": str(mac_res.get("app-path", "")),
        "ipa-path": "",
        "tipa-path": "",
        "dmg-path": str(mac_res.get("dmg-universal-path") or mac_res.get("dmg-arm64-path") or mac_res.get("dmg-x64-path") or mac_res.get("dmg-path") or ""),
        "altstore-source-path": "",
    }


def run() -> dict[str, str]:
    result = build_xcodeproj(
        project_path=get_input("project-path", ""),
        workspace_path=get_input("workspace-path", ""),
        package_path=get_input("package-path", ""),
        scheme=get_input("scheme", ""),
        target=get_input("target", ""),
        configuration=get_input("configuration", "Release"),
        platform=get_input("platform", "ios"),
        arch=get_input("arch", "arm64"),
        bundle_id=get_input("bundle-id", ""),
        version=get_input("version", ""),
        short_version=get_input("short-version", ""),
        deployment_target=get_input("deployment-target", ""),
        scene_delegate_class=get_input("scene-delegate-class", ""),
        allow_skip_proprietary_assets=get_bool_input("allow-skip-proprietary-assets", False),
        strip_symbols=get_bool_input("strip-symbols", True),
        codesign_identity=get_input("codesign-identity", "adhoc"),
        p12_file=get_input("p12-file", ""),
        p12_base64=get_input("p12-base64", ""),
        p12_password=get_input("p12-password", ""),
        windows_cert_thumbprint=get_input("windows-cert-thumbprint", ""),
        mobileprovision_file=get_input("mobileprovision-file", ""),
        mobileprovision_base64=get_input("mobileprovision-base64", ""),
        entitlements_path=get_input("entitlements-path", ""),
        output_dir=get_input("output-dir", "dist-xcodebuild"),
        ipa_out=get_input("ipa-out", ""),
        create_tipa=get_bool_input("create-tipa", False),
        dmg_out=get_input("dmg-out", ""),
        altstore_source_out=get_input("altstore-source-out", ""),
        download_url=get_input("download-url", ""),
        icon_url=get_input("icon-url", ""),
        check_linkage=get_bool_input("check-linkage", True),
    )
    for key, val in result.items():
        set_github_output(key, val)
    log_info(f"Built Xcode project ({get_input('platform', 'ios')}): {result.get('app-path', '')}")
    return result
