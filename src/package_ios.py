# SPDX-License-Identifier: Apache-2.0
"""Pure-Linux iOS .app bundler, bottom-up rcodesign signer, and .ipa / .tipa packager.

Zero macOS runners required. Supports:
  - `.png` or `.icns` icon extraction (auto-selects largest PNG chunk inside `.icns`)
  - Standard iOS `Info.plist` & `PrivacyInfo.xcprivacy` generation
  - Nested `Frameworks/*.framework` and `*.dylib` copying + `llvm-strip -x` + optional `.dSYM.zip`
  - Ad-hoc or `.p12` + `.mobileprovision` bottom-up signing (`0o700` dir / `0o600` `--p12-password-file`)
  - POSIX-permission-preserving ZIP packing (`0o100755` execs, `0o100644` files, `0o120777` symlinks)
  - Optional post-package deep verification via `src.verify_artifacts.verify_artifact_path`
"""

from __future__ import annotations

import base64
import io
import os
import plistlib
import re
import shutil
import stat
import struct
import tempfile
import zipfile
import zlib
from pathlib import Path
from typing import Any, Mapping, Sequence

from src.common import (
    ensure_executable,
    get_bool_input,
    get_input,
    get_work_dir,
    log_info,
    mask_secret,
    parse_info_plist_extra,
    register_scrub_path,
    run_cmd,
    set_github_output,
)
from src.icns_gen import parse_icns_chunks
from src.ios_scene_bridge import (
    BRIDGE_CLASS_NAME,
    BRIDGE_DYLIB_BASENAME,
    BRIDGE_DYLIB_INSTALL_NAME,
    inject_lc_load_dylib,
    inspect_ios_binary_scene_profile,
)
from src.macho_align import align_bundle_machos
from src.package_macos import (
    _copy_tree_contents,
    _find_tool,
    extract_dsym_archive,
    prune_flattened_framework_duplicate_apps,
    sanitize_filename,
    strip_app_bundle_machos,
)
from src.verify_artifacts import is_macho_file, prune_unsignable_bundle_build_objects, verify_artifact_path

_PNG_MAGIC = b"\x89PNG\r\n\x1a\n"
_MIN_IOS_ICON_SIZE = 120

# F43: Standard iOS SpringBoard icon size table (iPhone @2x/@3x + iPad @2x + iPad Pro @2x).
IOS_APP_ICON_VARIANTS: tuple[tuple[str, int], ...] = (
    ("AppIcon60x60@2x.png", 120),
    ("AppIcon60x60@3x.png", 180),
    ("AppIcon76x76@2x~ipad.png", 152),
    ("AppIcon83.5x83.5@2x~ipad.png", 167),
)
_SUPPORTED_ICON_EXTS: tuple[str, ...] = (".png", ".icns", ".webp", ".jpg", ".jpeg")

_ENT_VAR_RE = re.compile(r"\$\(([^)]*)\)|\$\{([^}]*)\}")

# Cloud-portal-only entitlements stripped in ad-hoc mode unless preserve-raw-entitlements=true.
_CLOUD_PORTAL_ENTITLEMENT_EXACT: frozenset[str] = frozenset(
    {
        "aps-environment",
        "beta-reports-active",
        "inter-app-audio",
        "com.apple.external-accessory.wireless-configuration",
        "com.apple.security.app-sandbox",
        "com.apple.developer.applesignin",
        "com.apple.developer.associated-domains",
        "com.apple.developer.associated-domains.applinks.read-write",
        "com.apple.developer.ClassKit-environment",
        "com.apple.developer.default-data-protection",
        "com.apple.developer.devicecheck.appattest-environment",
        "com.apple.developer.family-controls",
        "com.apple.developer.game-center",
        "com.apple.developer.group-session",
        "com.apple.developer.healthkit",
        "com.apple.developer.homekit",
        "com.apple.developer.icloud-container-development-container-identifiers",
        "com.apple.developer.icloud-container-environment",
        "com.apple.developer.icloud-container-identifiers",
        "com.apple.developer.icloud-services",
        "com.apple.developer.in-app-payments",
        "com.apple.developer.matter.allow-setup-payload",
        "com.apple.developer.pass-type-identifiers",
        "com.apple.developer.push-to-talk",
        "com.apple.developer.siri",
        "com.apple.developer.team-identifier",
        "com.apple.developer.ubiquity-container-identifiers",
        "com.apple.developer.ubiquity-kvstore-identifier",
        "com.apple.developer.weatherkit",
    }
)

_CLOUD_PORTAL_ENTITLEMENT_PREFIXES: tuple[str, ...] = (
    "com.apple.developer.usernotifications.",
    "com.apple.developer.networking.",
    "com.apple.developer.icloud-",
    "com.apple.developer.ubiquity-",
    "com.apple.developer.healthkit.",
    "com.apple.developer.nfc.",
    "com.apple.developer.carplay-",
    "com.apple.developer.sensorkit.",
    "com.apple.developer.journal.",
    "com.apple.developer.kernel.",
    "com.apple.developer.driverkit",
    "com.apple.developer.coremedia.",
    "com.apple.developer.authentication-services.",
    "com.apple.developer.web-browser.",
    "com.apple.developer.storekit.",
    "com.apple.developer.managed-app-distribution.",
    "com.apple.developer.sensitivecontentanalysis.",
    "com.apple.developer.associated-domains",
)

# Entitlements explicitly retained after variable expansion in ad-hoc mode.
_ADHOC_SAFE_ENTITLEMENT_KEYS: frozenset[str] = frozenset(
    {
        "application-identifier",
        "com.apple.security.application-groups",
        "keychain-access-groups",
        "get-task-allow",
    }
)


def extract_mobileprovision_plist(profile_path: str | Path) -> dict[str, Any]:
    """Extract the embedded XML plist dictionary from a CMS-signed `.mobileprovision` file."""
    raw = Path(profile_path).read_bytes()
    start = raw.find(b"<?xml")
    if start == -1:
        start = raw.find(b"<plist")
    end = raw.find(b"</plist>", max(start, 0))
    if start == -1 or end == -1:
        raise ValueError(f"Could not locate XML plist inside mobileprovision: {profile_path}")
    xml_bytes = raw[start : end + len(b"</plist>")]
    parsed = plistlib.loads(xml_bytes)
    if not isinstance(parsed, dict):
        raise ValueError(f"Mobileprovision plist root is not a dictionary: {profile_path}")
    return parsed


def _is_cloud_portal_entitlement(key: str) -> bool:
    if key in _ADHOC_SAFE_ENTITLEMENT_KEYS:
        return False
    if key in _CLOUD_PORTAL_ENTITLEMENT_EXACT:
        return True
    return any(key.startswith(pref) for pref in _CLOUD_PORTAL_ENTITLEMENT_PREFIXES)


def _expand_entitlement_value(val: Any, vars_map: Mapping[str, str]) -> Any:
    if isinstance(val, str):
        def _repl(m: re.Match[str]) -> str:
            k = (m.group(1) or m.group(2) or "").strip()
            return vars_map.get(k, "")

        out = val
        for _ in range(6):
            nxt = _ENT_VAR_RE.sub(_repl, out)
            if nxt == out:
                break
            out = nxt
        return out
    if isinstance(val, list):
        expanded_list = [_expand_entitlement_value(item, vars_map) for item in val]
        return [item for item in expanded_list if item != ""]
    if isinstance(val, dict):
        return {k: _expand_entitlement_value(v, vars_map) for k, v in val.items()}
    return val


def _matches_profile_wildcard(value: str, allowed_pattern: str) -> bool:
    if allowed_pattern == "*" or value == allowed_pattern:
        return True
    if allowed_pattern.endswith("*"):
        return value.startswith(allowed_pattern[:-1])
    return False


def sanitize_entitlements_for_signing(
    input_path: str | Path,
    output_path: str | Path,
    *,
    mode: str = "adhoc",
    bundle_id: str = "",
    team_id: str = "",
    profile_path: str | Path | None = None,
    preserve_raw: bool = False,
    extra_vars: Mapping[str, str] | None = None,
) -> dict[str, Any]:
    """Sanitize iOS `.entitlements` plist for ad-hoc or `.mobileprovision` signing (F27).

    - Expands `$(AppIdentifierPrefix)`, `$(CFBundleIdentifier)`, `$(PRODUCT_BUNDLE_IDENTIFIER)`,
      and any supplied build-setting variables (`extra_vars`).
    - In `adhoc` mode (`preserve_raw=False`): retains expanded `com.apple.security.application-groups`
      and `keychain-access-groups`, while stripping cloud-portal-only keys (`aps-environment`,
      `com.apple.developer.associated-domains`, `com.apple.developer.icloud-*`,
      `com.apple.developer.usernotifications.*`, etc.).
    - In `profile` mode (`profile_path` supplied and `preserve_raw=False`): extracts the real
      `<TEAM>.` prefix and `Entitlements` whitelist from `.mobileprovision`, expands variables,
      and trims/aligns entitlements to the provisioning profile whitelist.
    """
    src = Path(input_path)
    dst = Path(output_path)
    if not src.is_file():
        raise FileNotFoundError(f"Entitlements plist not found: {src}")

    eff_mode = (mode or "adhoc").strip().lower()
    if profile_path is not None and str(profile_path).strip() and eff_mode == "adhoc":
        eff_mode = "profile"

    # When no custom extra_vars override is needed, attempt Rust acceleration first.
    if not extra_vars:
        try:
            from src.rust_core import run_rust_entitlements_sanitize

            rust_res = run_rust_entitlements_sanitize(
                input_path=src,
                output_path=dst,
                mode=eff_mode,
                bundle_id=bundle_id,
                team_id=team_id,
                profile_path=Path(profile_path) if (profile_path and str(profile_path).strip()) else None,
                preserve_raw=preserve_raw,
            )
            if isinstance(rust_res, dict) and rust_res.get("ok") is True and dst.is_file():
                return rust_res
        except Exception:
            pass

    raw_data = plistlib.loads(src.read_bytes())
    if not isinstance(raw_data, dict):
        raise ValueError(f"Entitlements plist must be a top-level dictionary: {src}")

    profile_entitlements: dict[str, Any] = {}
    resolved_team = team_id.strip()
    app_id_prefix = f"{resolved_team}." if resolved_team else ""

    if eff_mode == "profile" and profile_path is not None and str(profile_path).strip():
        mp = extract_mobileprovision_plist(profile_path)
        mp_ent = mp.get("Entitlements")
        if isinstance(mp_ent, dict):
            profile_entitlements = mp_ent
        mp_prefixes = mp.get("ApplicationIdentifierPrefix")
        if isinstance(mp_prefixes, list) and mp_prefixes and str(mp_prefixes[0]).strip():
            raw_pref = str(mp_prefixes[0]).strip()
            app_id_prefix = raw_pref if raw_pref.endswith(".") else f"{raw_pref}."
            if not resolved_team:
                resolved_team = raw_pref.rstrip(".")
        mp_teams = mp.get("TeamIdentifier")
        if not resolved_team and isinstance(mp_teams, list) and mp_teams and str(mp_teams[0]).strip():
            resolved_team = str(mp_teams[0]).strip()
            if not app_id_prefix:
                app_id_prefix = f"{resolved_team}."

    vars_map: dict[str, str] = {}
    if extra_vars:
        for k, v in extra_vars.items():
            vars_map[str(k)] = str(v)
    if bundle_id.strip():
        vars_map["CFBundleIdentifier"] = bundle_id.strip()
        vars_map["PRODUCT_BUNDLE_IDENTIFIER"] = bundle_id.strip()
    vars_map["AppIdentifierPrefix"] = app_id_prefix
    if resolved_team:
        vars_map.setdefault("DEVELOPMENT_TEAM", resolved_team)
        vars_map.setdefault("TeamIdentifierPrefix", app_id_prefix)

    expanded: dict[str, Any] = {
        k: _expand_entitlement_value(v, vars_map) for k, v in raw_data.items()
    }

    stripped_keys: list[str] = []
    if preserve_raw:
        sanitized = expanded
    elif eff_mode == "profile" and profile_entitlements:
        sanitized = {}
        for k, v in expanded.items():
            if k not in profile_entitlements:
                if k in ("com.apple.security.application-groups", "keychain-access-groups") and not _is_cloud_portal_entitlement(k):
                    # Only retain if profile also grants the key; otherwise trim strictly to profile whitelist.
                    stripped_keys.append(k)
                    continue
                stripped_keys.append(k)
                continue
            allowed = profile_entitlements[k]
            if isinstance(v, list) and isinstance(allowed, list):
                allowed_strs = [str(a) for a in allowed]
                kept_items = [
                    item
                    for item in v
                    if any(_matches_profile_wildcard(str(item), pat) for pat in allowed_strs)
                ]
                if kept_items:
                    sanitized[k] = kept_items
                else:
                    stripped_keys.append(k)
            elif isinstance(v, str) and isinstance(allowed, str):
                if _matches_profile_wildcard(v, allowed):
                    sanitized[k] = v
                else:
                    sanitized[k] = allowed
            else:
                sanitized[k] = v
        # Ensure team/application identifiers from profile are aligned if present.
        if "com.apple.developer.team-identifier" in profile_entitlements:
            sanitized.setdefault(
                "com.apple.developer.team-identifier",
                profile_entitlements["com.apple.developer.team-identifier"],
            )
        if "application-identifier" in profile_entitlements:
            prof_ai = str(profile_entitlements["application-identifier"])
            target_ai = f"{app_id_prefix}{bundle_id.strip()}" if (app_id_prefix and bundle_id.strip()) else prof_ai
            if _matches_profile_wildcard(target_ai, prof_ai):
                sanitized["application-identifier"] = target_ai
            else:
                sanitized["application-identifier"] = prof_ai
    else:
        sanitized = {}
        for k, v in expanded.items():
            if _is_cloud_portal_entitlement(k):
                stripped_keys.append(k)
                continue
            sanitized[k] = v

    dst.parent.mkdir(parents=True, exist_ok=True)
    dst.write_bytes(plistlib.dumps(sanitized, fmt=plistlib.FMT_XML, sort_keys=True))
    return {
        "ok": True,
        "mode": eff_mode,
        "preserve_raw": bool(preserve_raw),
        "output_path": str(dst),
        "kept_keys": sorted(sanitized.keys()),
        "stripped_keys": sorted(stripped_keys),
        "entitlements": sanitized,
    }


def _read_png_dimensions(png_bytes: bytes) -> tuple[int, int]:
    if len(png_bytes) < 24 or png_bytes[:8] != _PNG_MAGIC:
        raise ValueError("Invalid PNG image header")
    width, height = struct.unpack_from(">II", png_bytes, 16)
    return int(width), int(height)


def _png_chunk(chunk_type: bytes, data: bytes) -> bytes:
    crc = zlib.crc32(chunk_type + data) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + chunk_type + data + struct.pack(">I", crc)


def _encode_opaque_rgb_png(width: int, height: int, rgb_rows: list[bytes]) -> bytes:
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    raw = bytearray()
    for row in rgb_rows:
        raw.append(0)  # filter type 0 (None)
        raw.extend(row)
    idat = zlib.compress(bytes(raw), level=6)
    return _PNG_MAGIC + _png_chunk(b"IHDR", ihdr) + _png_chunk(b"IDAT", idat) + _png_chunk(b"IEND", b"")


def _paeth_predictor(a: int, b: int, c: int) -> int:
    p = a + b - c
    pa = abs(p - a)
    pb = abs(p - b)
    pc = abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    if pb <= pc:
        return b
    return c


def _decode_png_to_opaque_rgb(
    png_bytes: bytes,
    *,
    background_rgb: tuple[int, int, int] = (255, 255, 255),
) -> tuple[int, int, list[bytearray]]:
    """Pure-Python PNG decoder (color types 0, 2, 3, 4, 6; 8-bit) compositing alpha over opaque RGB."""
    if len(png_bytes) < 33 or png_bytes[:8] != _PNG_MAGIC:
        raise ValueError("Invalid PNG header")
    pos = 8
    width = height = bit_depth = color_type = interlace = 0
    idat_parts: list[bytes] = []
    palette: bytes = b""
    trns: bytes = b""
    while pos + 12 <= len(png_bytes):
        length = struct.unpack_from(">I", png_bytes, pos)[0]
        ctype = png_bytes[pos + 4 : pos + 8]
        cdata = png_bytes[pos + 8 : pos + 8 + length]
        pos += 12 + length
        if ctype == b"IHDR":
            width, height, bit_depth, color_type, _comp, _filt, interlace = struct.unpack(">IIBBBBB", cdata)
        elif ctype == b"PLTE":
            palette = cdata
        elif ctype == b"tRNS":
            trns = cdata
        elif ctype == b"IDAT":
            idat_parts.append(cdata)
        elif ctype == b"IEND":
            break

    if width <= 0 or height <= 0 or bit_depth != 8 or interlace != 0:
        raise ValueError(
            f"Pure-Python PNG decoder requires 8-bit non-interlaced PNG (got {width}x{height}, depth={bit_depth}, interlace={interlace})"
        )
    channels_map = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}
    if color_type not in channels_map:
        raise ValueError(f"Unsupported PNG color type: {color_type}")
    bpp = channels_map[color_type]
    stride = width * bpp
    raw = zlib.decompress(b"".join(idat_parts))
    if len(raw) < height * (stride + 1):
        raise ValueError("Truncated PNG IDAT payload")

    bg_r, bg_g, bg_b = background_rgb
    prev = bytearray(stride)
    rows_rgb: list[bytearray] = []
    offset = 0
    for _y in range(height):
        filt = raw[offset]
        offset += 1
        line = bytearray(raw[offset : offset + stride])
        offset += stride
        if filt == 1:
            for i in range(bpp, stride):
                line[i] = (line[i] + line[i - bpp]) & 0xFF
        elif filt == 2:
            for i in range(stride):
                line[i] = (line[i] + prev[i]) & 0xFF
        elif filt == 3:
            for i in range(stride):
                left = line[i - bpp] if i >= bpp else 0
                line[i] = (line[i] + ((left + prev[i]) >> 1)) & 0xFF
        elif filt == 4:
            for i in range(stride):
                left = line[i - bpp] if i >= bpp else 0
                up = prev[i]
                up_left = prev[i - bpp] if i >= bpp else 0
                line[i] = (line[i] + _paeth_predictor(left, up, up_left)) & 0xFF
        elif filt != 0:
            raise ValueError(f"Unknown PNG filter type: {filt}")
        prev = line

        out_row = bytearray(width * 3)
        if color_type == 2:
            out_row[:] = line
        elif color_type == 6:
            for x in range(width):
                si = x * 4
                di = x * 3
                a = line[si + 3]
                if a == 255:
                    out_row[di] = line[si]
                    out_row[di + 1] = line[si + 1]
                    out_row[di + 2] = line[si + 2]
                elif a == 0:
                    out_row[di] = bg_r
                    out_row[di + 1] = bg_g
                    out_row[di + 2] = bg_b
                else:
                    inv = 255 - a
                    out_row[di] = (line[si] * a + bg_r * inv + 127) // 255
                    out_row[di + 1] = (line[si + 1] * a + bg_g * inv + 127) // 255
                    out_row[di + 2] = (line[si + 2] * a + bg_b * inv + 127) // 255
        elif color_type == 0:
            for x in range(width):
                v = line[x]
                di = x * 3
                out_row[di] = out_row[di + 1] = out_row[di + 2] = v
        elif color_type == 4:
            for x in range(width):
                v = line[x * 2]
                a = line[x * 2 + 1]
                inv = 255 - a
                di = x * 3
                out_row[di] = (v * a + bg_r * inv + 127) // 255
                out_row[di + 1] = (v * a + bg_g * inv + 127) // 255
                out_row[di + 2] = (v * a + bg_b * inv + 127) // 255
        elif color_type == 3:
            for x in range(width):
                idx = line[x]
                pi = idx * 3
                r = palette[pi] if pi + 2 < len(palette) else bg_r
                g = palette[pi + 1] if pi + 2 < len(palette) else bg_g
                b = palette[pi + 2] if pi + 2 < len(palette) else bg_b
                a = trns[idx] if idx < len(trns) else 255
                inv = 255 - a
                di = x * 3
                out_row[di] = (r * a + bg_r * inv + 127) // 255
                out_row[di + 1] = (g * a + bg_g * inv + 127) // 255
                out_row[di + 2] = (b * a + bg_b * inv + 127) // 255
        rows_rgb.append(out_row)

    return width, height, rows_rgb


def _pure_py_resize_rgb_rows(
    src_w: int,
    src_h: int,
    src_rows: list[bytearray],
    dst_w: int,
    dst_h: int,
) -> list[bytes]:
    """High-quality pure-Python area-box downscaler / bilinear upscaler for opaque RGB rows."""
    if src_w == dst_w and src_h == dst_h:
        return [bytes(r) for r in src_rows]

    out_rows: list[bytes] = []
    scale_x = src_w / float(dst_w)
    scale_y = src_h / float(dst_h)
    use_box = scale_x >= 1.0 and scale_y >= 1.0

    for dy in range(dst_h):
        row = bytearray(dst_w * 3)
        if use_box:
            y0 = int(dy * scale_y)
            y1 = max(y0 + 1, min(src_h, int((dy + 1) * scale_y)))
            for dx in range(dst_w):
                x0 = int(dx * scale_x)
                x1 = max(x0 + 1, min(src_w, int((dx + 1) * scale_x)))
                sr = sg = sb = cnt = 0
                for sy in range(y0, y1):
                    srow = src_rows[sy]
                    for sx in range(x0, x1):
                        si = sx * 3
                        sr += srow[si]
                        sg += srow[si + 1]
                        sb += srow[si + 2]
                        cnt += 1
                di = dx * 3
                row[di] = sr // cnt
                row[di + 1] = sg // cnt
                row[di + 2] = sb // cnt
        else:
            fy = (dy + 0.5) * scale_y - 0.5
            sy0 = max(0, min(src_h - 1, int(fy)))
            sy1 = min(src_h - 1, sy0 + 1)
            wy = max(0.0, min(1.0, fy - sy0))
            r0 = src_rows[sy0]
            r1 = src_rows[sy1]
            for dx in range(dst_w):
                fx = (dx + 0.5) * scale_x - 0.5
                sx0 = max(0, min(src_w - 1, int(fx)))
                sx1 = min(src_w - 1, sx0 + 1)
                wx = max(0.0, min(1.0, fx - sx0))
                i00, i01 = sx0 * 3, sx1 * 3
                di = dx * 3
                for c in range(3):
                    top = r0[i00 + c] * (1.0 - wx) + r0[i01 + c] * wx
                    bot = r1[i00 + c] * (1.0 - wx) + r1[i01 + c] * wx
                    row[di + c] = max(0, min(255, int(top * (1.0 - wy) + bot * wy + 0.5)))
        out_rows.append(bytes(row))
    return out_rows


def _pure_py_resize_png_to_opaque_rgb(
    png_bytes: bytes,
    target_px: int,
    *,
    background_rgb: tuple[int, int, int] = (255, 255, 255),
) -> bytes:
    src_w, src_h, rows = _decode_png_to_opaque_rgb(png_bytes, background_rgb=background_rgb)
    resized = _pure_py_resize_rgb_rows(src_w, src_h, rows, target_px, target_px)
    return _encode_opaque_rgb_png(target_px, target_px, resized)


def _resolve_icon_source_file(icon_path: str | Path) -> Path:
    """Resolve an icon file or `.appiconset` directory to its largest image file."""
    src = Path(icon_path)
    if not src.exists():
        raise FileNotFoundError(f"icon-path not found: {src}")
    if src.is_file():
        return src

    # Directory (e.g. AppIcon.appiconset): pick largest raster image by pixel area (fallback file size)
    best_path: Path | None = None
    best_score = (-1, -1)
    for cand in sorted(src.iterdir()):
        if not cand.is_file() or cand.suffix.lower() not in _SUPPORTED_ICON_EXTS:
            continue
        area = 0
        try:
            head = cand.read_bytes()
            if head.startswith(_PNG_MAGIC):
                w, h = _read_png_dimensions(head)
                area = w * h
            else:
                from PIL import Image

                with Image.open(cand) as img:
                    area = int(img.size[0]) * int(img.size[1])
        except Exception:
            area = 0
        score = (area, cand.stat().st_size)
        if score > best_score:
            best_score = score
            best_path = cand
    if best_path is None:
        raise ValueError(f"No supported icon image found in directory: {src}")
    return best_path


def _load_icon_png_bytes(src: Path, *, force_pure_python: bool = False) -> bytes:
    """Load `.png`, `.icns`, `.webp`, or `.jpg`/`.jpeg` into raw PNG bytes."""
    suf = src.suffix.lower()
    if suf == ".icns":
        chunks = parse_icns_chunks(src)
        best_bytes: bytes | None = None
        best_area = 0
        for _ostype, payload in chunks.items():
            if not payload.startswith(_PNG_MAGIC):
                continue
            try:
                w, h = _read_png_dimensions(payload)
            except ValueError:
                continue
            if w * h > best_area:
                best_area = w * h
                best_bytes = payload
        if best_bytes is None:
            raise ValueError(f"No embedded PNG slice found inside ICNS file: {src}")
        return best_bytes

    raw = src.read_bytes()
    if raw.startswith(_PNG_MAGIC):
        return raw

    if not force_pure_python:
        try:
            from PIL import Image

            with Image.open(io.BytesIO(raw)) as img:
                buf = io.BytesIO()
                img.convert("RGBA").save(buf, format="PNG")
                return buf.getvalue()
        except Exception as exc:
            raise ValueError(f"Failed to decode non-PNG icon {src}: {exc}") from exc
    raise ValueError(f"Unsupported non-PNG icon format without Pillow: {src}")


def extract_icon_png(icon_path: str | Path, dst_png: Path) -> tuple[int, int]:
    """Extract a >=120x120 AppIcon.png from a `.png`, `.icns`, `.webp`, `.jpg`, or `.appiconset`."""
    src = _resolve_icon_source_file(icon_path)
    png_bytes = _load_icon_png_bytes(src)
    width, height = _read_png_dimensions(png_bytes)
    if width < _MIN_IOS_ICON_SIZE or height < _MIN_IOS_ICON_SIZE:
        raise ValueError(
            f"iOS AppIcon dimensions {width}x{height} are smaller than required "
            f"{_MIN_IOS_ICON_SIZE}x{_MIN_IOS_ICON_SIZE}: {src}"
        )

    dst_png.parent.mkdir(parents=True, exist_ok=True)
    dst_png.write_bytes(png_bytes)
    return width, height


def stage_ios_app_icons(
    icon_path: str | Path,
    app_bundle: Path,
    *,
    background_rgb: tuple[int, int, int] = (255, 255, 255),
    force_pure_python: bool = False,
) -> dict[str, Any]:
    """Stage full opaque RGB iOS SpringBoard icon set (`@2x`/`@3x`/iPad + `AppIcon.png`) into `app_bundle` (F43)."""
    src = _resolve_icon_source_file(icon_path)
    png_bytes = _load_icon_png_bytes(src, force_pure_python=force_pure_python)
    src_w, src_h = _read_png_dimensions(png_bytes)
    if src_w < _MIN_IOS_ICON_SIZE or src_h < _MIN_IOS_ICON_SIZE:
        raise ValueError(
            f"iOS AppIcon dimensions {src_w}x{src_h} are smaller than required "
            f"{_MIN_IOS_ICON_SIZE}x{_MIN_IOS_ICON_SIZE}: {src}"
        )

    app_bundle.mkdir(parents=True, exist_ok=True)
    written: list[str] = []
    used_pillow = False

    if not force_pure_python:
        try:
            from PIL import Image

            resample = getattr(getattr(Image, "Resampling", Image), "LANCZOS")
            with Image.open(io.BytesIO(png_bytes)) as img:
                rgba = img.convert("RGBA")
                bg = Image.new("RGB", rgba.size, background_rgb)
                bg.paste(rgba, mask=rgba.split()[3])
                for fname, px in IOS_APP_ICON_VARIANTS:
                    resized = bg if bg.size == (px, px) else bg.resize((px, px), resample=resample)
                    resized.save(app_bundle / fname, format="PNG")
                    written.append(fname)
                compat_px = min(max(src_w, src_h), 1024)
                compat_img = bg if bg.size == (compat_px, compat_px) else bg.resize((compat_px, compat_px), resample=resample)
                compat_img.save(app_bundle / "AppIcon.png", format="PNG")
                written.append("AppIcon.png")
                used_pillow = True
        except ImportError:
            used_pillow = False

    if not used_pillow:
        dec_w, dec_h, dec_rows = _decode_png_to_opaque_rgb(png_bytes, background_rgb=background_rgb)
        for fname, px in IOS_APP_ICON_VARIANTS:
            out_rows = _pure_py_resize_rgb_rows(dec_w, dec_h, dec_rows, px, px)
            (app_bundle / fname).write_bytes(_encode_opaque_rgb_png(px, px, out_rows))
            written.append(fname)
        compat_rows = _pure_py_resize_rgb_rows(dec_w, dec_h, dec_rows, 180, 180)
        (app_bundle / "AppIcon.png").write_bytes(_encode_opaque_rgb_png(180, 180, compat_rows))
        written.append("AppIcon.png")

    return {
        "source": str(src),
        "source_size": (src_w, src_h),
        "backend": "pillow" if used_pillow else "pure-python",
        "files": written,
    }


def _assets_car_has_compiled_appicon(car_path: Path) -> bool:
    """Return True only if `Assets.car` is a real Apple BOM catalog with compiled `AppIcon` renditions."""
    if not car_path.is_file():
        return False
    try:
        raw = car_path.read_bytes()
    except OSError:
        return False
    return raw.startswith(b"BOMStore") and b"AppIcon" in raw


def _inject_ios_bundle_icons_plist(plist_dict: dict[str, Any], app_bundle: Path) -> bool:
    """Inject standard iOS 16-27+ `CFBundleIcons` / `CFBundleIcons~ipad` and clean dangling `CFBundleIconName`."""
    has_sized = (app_bundle / "AppIcon60x60@2x.png").is_file() or (app_bundle / "AppIcon60x60@3x.png").is_file()
    has_legacy = (app_bundle / "AppIcon.png").is_file()
    if not has_sized and not has_legacy:
        return False

    modified = False
    iphone_files = ["AppIcon60x60"] if has_sized else ["AppIcon.png"]
    ipad_files = ["AppIcon60x60", "AppIcon76x76"] if has_sized else ["AppIcon.png"]
    compat_files = ["AppIcon60x60", "AppIcon.png"] if (has_sized and has_legacy) else (iphone_files if has_sized else ["AppIcon.png"])

    primary_iphone: dict[str, Any] = {
        "CFBundleIconFiles": iphone_files,
        "UIPrerenderedIcon": True,
    }
    primary_ipad: dict[str, Any] = {
        "CFBundleIconFiles": ipad_files,
        "UIPrerenderedIcon": True,
    }

    has_real_car_icon = _assets_car_has_compiled_appicon(app_bundle / "Assets.car")
    if has_real_car_icon and isinstance(plist_dict.get("CFBundleIconName"), str) and plist_dict["CFBundleIconName"].strip():
        icon_name = str(plist_dict["CFBundleIconName"]).strip()
        primary_iphone["CFBundleIconName"] = icon_name
        primary_ipad["CFBundleIconName"] = icon_name
    else:
        # Remove dangling CFBundleIconName so iOS 27 IconServices uses CFBundleIconFiles instead of white grid fallback
        if "CFBundleIconName" in plist_dict:
            plist_dict.pop("CFBundleIconName", None)
            modified = True

    new_icons = {"CFBundlePrimaryIcon": primary_iphone}
    new_icons_ipad = {"CFBundlePrimaryIcon": primary_ipad}
    if plist_dict.get("CFBundleIcons") != new_icons:
        plist_dict["CFBundleIcons"] = new_icons
        modified = True
    if plist_dict.get("CFBundleIcons~ipad") != new_icons_ipad:
        plist_dict["CFBundleIcons~ipad"] = new_icons_ipad
        modified = True
    if plist_dict.get("CFBundleIconFiles") != compat_files:
        plist_dict["CFBundleIconFiles"] = compat_files
        modified = True
    if plist_dict.get("CFBundleIconFile") != "AppIcon.png":
        plist_dict["CFBundleIconFile"] = "AppIcon.png"
        modified = True
    return modified


def build_ios_info_plist(
    *,
    app_name: str,
    bundle_id: str,
    display_name: str = "",
    version: str = "1",
    short_version: str = "1.0.0",
    min_ios_version: str = "16.0",
    executable_name: str = "",
    has_icon: bool = False,
    scene_delegate_class: str = "",
    extra_keys: dict[str, object] | None = None,
) -> bytes:
    exe = executable_name.strip() or app_name
    disp = display_name.strip() or app_name
    payload: dict[str, object] = {
        "CFBundleDevelopmentRegion": "en",
        "CFBundleDisplayName": disp,
        "CFBundleExecutable": exe,
        "CFBundleIdentifier": bundle_id,
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundleName": app_name,
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": short_version.strip() or "1.0.0",
        "CFBundleVersion": version.strip() or "1",
        "LSRequiresIPhoneOS": True,
        "MinimumOSVersion": min_ios_version.strip() or "16.0",
        "UIDeviceFamily": [1, 2],
        "UIRequiredDeviceCapabilities": ["arm64"],
        "UILaunchScreen": {},
        "CADisableMinimumFrameDurationOnPhone": True,
        "UISupportedInterfaceOrientations": [
            "UIInterfaceOrientationPortrait",
            "UIInterfaceOrientationLandscapeLeft",
            "UIInterfaceOrientationLandscapeRight",
        ],
    }
    if scene_delegate_class.strip():
        payload["UIApplicationSceneManifest"] = {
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
    else:
        payload["UIApplicationSceneManifest"] = {
            "UIApplicationSupportsMultipleScenes": False,
            "UISceneConfigurations": {},
        }
    if has_icon:
        payload["CFBundleIconFile"] = "AppIcon.png"
        payload["CFBundleIconFiles"] = ["AppIcon60x60", "AppIcon.png"]
        payload["CFBundleIcons"] = {
            "CFBundlePrimaryIcon": {
                "CFBundleIconFiles": ["AppIcon60x60"],
                "UIPrerenderedIcon": True,
            }
        }
        payload["CFBundleIcons~ipad"] = {
            "CFBundlePrimaryIcon": {
                "CFBundleIconFiles": ["AppIcon60x60", "AppIcon76x76"],
                "UIPrerenderedIcon": True,
            }
        }
    if extra_keys:
        payload.update(extra_keys)
    return plistlib.dumps(payload, fmt=plistlib.FMT_XML, sort_keys=True)


def build_privacy_manifest() -> bytes:
    return plistlib.dumps(
        {
            "NSPrivacyTracking": False,
            "NSPrivacyTrackingDomains": [],
            "NSPrivacyAccessedAPITypes": [],
            "NSPrivacyCollectedDataTypes": [],
        },
        fmt=plistlib.FMT_XML,
        sort_keys=True,
    )


def _ensure_framework_info_plist(
    fw_dir: Path,
    *,
    parent_bundle_id: str,
    version: str,
    short_version: str,
    min_ios_version: str,
) -> None:
    """Emit a minimal iOS framework Info.plist when a bare .framework directory lacks one."""
    plist_path = fw_dir / "Info.plist"
    if plist_path.is_file():
        return
    fw_name = fw_dir.stem
    safe_suffix = "".join(ch if ch.isalnum() or ch == "-" else "-" for ch in fw_name)
    fw_id = f"{parent_bundle_id}.framework.{safe_suffix}" if parent_bundle_id else f"org.example.{safe_suffix}"
    payload: dict[str, Any] = {
        "CFBundleDevelopmentRegion": "en",
        "CFBundleExecutable": fw_name,
        "CFBundleIdentifier": fw_id,
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundleName": fw_name,
        "CFBundlePackageType": "FMWK",
        "CFBundleShortVersionString": short_version,
        "CFBundleSupportedPlatforms": ["iPhoneOS"],
        "CFBundleVersion": version,
        "MinimumOSVersion": min_ios_version,
    }
    plist_path.write_bytes(plistlib.dumps(payload, fmt=plistlib.FMT_XML, sort_keys=True))


def _split_multi_paths(raw: str) -> list[str]:
    items: list[str] = []
    for line in raw.replace(",", "\n").splitlines():
        tok = line.strip()
        if tok:
            items.append(tok)
    return items


def _strip_embedded_framework_dev_files(fw_dir: Path) -> None:
    """Remove Headers, PrivateHeaders, Modules, and .tbd files from embedded .framework bundles."""
    for dev_dir in ("Headers", "PrivateHeaders", "Modules"):
        target = fw_dir / dev_dir
        if target.is_dir() or target.is_symlink():
            if target.is_symlink():
                target.unlink()
            else:
                shutil.rmtree(target)
    for tbd in list(fw_dir.glob("*.tbd")):
        tbd.unlink(missing_ok=True)


def _extract_inner_bundles(src_dir: Path, app_bundle: Path) -> None:
    for entry in sorted(src_dir.iterdir()):
        if entry.is_dir() and entry.name.endswith(".bundle"):
            dst = app_bundle / entry.name
            if dst.exists():
                shutil.rmtree(dst)
            shutil.copytree(entry, dst, symlinks=True)


def _embed_single_framework_path(
    entry: Path,
    dst_frameworks: Path,
    app_bundle: Path,
    *,
    parent_bundle_id: str,
    version: str,
    short_version: str,
    min_ios_version: str,
) -> None:
    from src.xcframework_resolver import (
        classify_apple_binary,
        extract_thin_archive_slice,
        is_fat_apple_binary,
        resolve_xcframework_slice,
    )

    if entry.is_dir() and entry.name.endswith(".xcframework"):
        sl = resolve_xcframework_slice(entry, platform="ios", arch="arm64", simulator=False)
        if sl.library_path.suffix.lower() == ".framework":
            _embed_single_framework_path(
                sl.library_path,
                dst_frameworks,
                app_bundle,
                parent_bundle_id=parent_bundle_id,
                version=version,
                short_version=short_version,
                min_ios_version=min_ios_version,
            )
        return

    if entry.is_dir() and entry.name.endswith(".framework"):
        bin_path = entry / entry.stem
        kind = classify_apple_binary(bin_path) if bin_path.is_file() else "unknown"
        if kind == "static":
            # Static archives inside Frameworks/ break iOS installd; extract inner .bundle resources only.
            log_info(f"Skipping static framework {entry.name} from Frameworks/; extracting inner .bundle resources.")
            _extract_inner_bundles(entry, app_bundle)
            return
        dst_frameworks.mkdir(parents=True, exist_ok=True)
        dst_fw = dst_frameworks / entry.name
        shutil.copytree(entry, dst_fw, symlinks=True, dirs_exist_ok=True)
        dst_bin = dst_fw / dst_fw.stem
        if dst_bin.is_file() and is_fat_apple_binary(dst_bin) and kind == "dylib":
            tmp_thin = dst_bin.with_name(f"{dst_bin.name}.thin.tmp")
            extract_thin_archive_slice(dst_bin, "arm64", tmp_thin)
            os.replace(tmp_thin, dst_bin)
            ensure_executable([dst_bin])
        _strip_embedded_framework_dev_files(dst_fw)
        _ensure_framework_info_plist(
            dst_fw,
            parent_bundle_id=parent_bundle_id,
            version=version,
            short_version=short_version,
            min_ios_version=min_ios_version,
        )
        return

    if entry.is_file() and entry.name.endswith(".dylib"):
        dst_frameworks.mkdir(parents=True, exist_ok=True)
        dst_dylib = dst_frameworks / entry.name
        if is_fat_apple_binary(entry) and classify_apple_binary(entry) == "dylib":
            extract_thin_archive_slice(entry, "arm64", dst_dylib)
            ensure_executable([dst_dylib])
        else:
            shutil.copy2(entry, dst_dylib)
        return

    if entry.is_dir() and entry.name.endswith(".bundle"):
        dst = app_bundle / entry.name
        if dst.exists():
            shutil.rmtree(dst)
        shutil.copytree(entry, dst, symlinks=True)


def _copy_frameworks_into_app(
    frameworks_dir: str,
    dst_frameworks: Path,
    *,
    app_bundle: Path | None = None,
    parent_bundle_id: str = "",
    version: str = "1",
    short_version: str = "1.0.0",
    min_ios_version: str = "16.0",
) -> None:
    if not frameworks_dir.strip():
        return
    eff_app = app_bundle if app_bundle is not None else dst_frameworks.parent
    for raw_item in _split_multi_paths(frameworks_dir):
        src = Path(raw_item)
        if not src.exists():
            raise FileNotFoundError(f"frameworks-dir entry not found: {src}")
        if src.is_dir() and src.name.endswith((".framework", ".xcframework", ".bundle")):
            _embed_single_framework_path(
                src,
                dst_frameworks,
                eff_app,
                parent_bundle_id=parent_bundle_id,
                version=version,
                short_version=short_version,
                min_ios_version=min_ios_version,
            )
        elif src.is_file():
            _embed_single_framework_path(
                src,
                dst_frameworks,
                eff_app,
                parent_bundle_id=parent_bundle_id,
                version=version,
                short_version=short_version,
                min_ios_version=min_ios_version,
            )
        else:
            for child in sorted(src.iterdir()):
                if child.name.endswith((".framework", ".xcframework", ".dylib", ".bundle")):
                    _embed_single_framework_path(
                        child,
                        dst_frameworks,
                        eff_app,
                        parent_bundle_id=parent_bundle_id,
                        version=version,
                        short_version=short_version,
                        min_ios_version=min_ios_version,
                    )


def _copy_bundles_into_app(bundles_dir: str, app_bundle: Path) -> None:
    if not bundles_dir.strip():
        return
    for raw_item in _split_multi_paths(bundles_dir):
        src = Path(raw_item)
        if not src.exists():
            raise FileNotFoundError(f"bundles-dir entry not found: {src}")
        if src.is_dir() and src.name.endswith(".bundle"):
            dst = app_bundle / src.name
            if dst.exists():
                shutil.rmtree(dst)
            shutil.copytree(src, dst, symlinks=True)
        elif src.is_dir():
            _extract_inner_bundles(src, app_bundle)


def _write_secure_temp_file(directory: Path, name: str, data: bytes) -> Path:
    directory.mkdir(parents=True, exist_ok=True)
    if os.name != "nt":
        os.chmod(directory, 0o700)
    target = directory / name
    fd = os.open(
        str(target),
        os.O_WRONLY | os.O_CREAT | os.O_TRUNC,
        0o600,
    )
    try:
        os.write(fd, data)
    finally:
        os.close(fd)
    register_scrub_path(target)
    return target


def assemble_ios_app_bundle(
    *,
    app_bundle: Path,
    app_name: str,
    bundle_id: str,
    display_name: str = "",
    version: str = "1",
    short_version: str = "1.0.0",
    min_ios_version: str = "16.0",
    arm64_binary: str = "",
    source_app_bundle: str = "",
    icon_path: str = "",
    info_plist_path: str = "",
    privacy_manifest_path: str = "",
    resources_dir: str = "",
    frameworks_dir: str = "",
    bundles_dir: str = "",
    scene_delegate_class: str = "",
    extra_info_plist_keys: dict[str, object] | None = None,
    info_plist_extra: str | Mapping[str, object] = "",
    allow_local_networking: bool = False,
    mobileprovision_file: str = "",
    mobileprovision_base64: str = "",
) -> Path:
    """Assemble a flat iOS `<App>.app` directory ready for bottom-up signing and IPA zipping."""
    if app_bundle.exists():
        shutil.rmtree(app_bundle)

    if source_app_bundle.strip():
        src_app = Path(source_app_bundle)
        if not src_app.is_dir():
            raise FileNotFoundError(f"app-bundle not found: {src_app}")
        shutil.copytree(src_app, app_bundle, symlinks=True)
    else:
        if not arm64_binary.strip():
            raise ValueError("Provide either 'arm64-binary' or 'app-bundle' for package-ipa.")
        src_bin = Path(arm64_binary)
        if not src_bin.is_file():
            raise FileNotFoundError(f"arm64-binary not found: {src_bin}")
        app_bundle.mkdir(parents=True, exist_ok=True)
        dst_bin = app_bundle / app_name
        shutil.copy2(src_bin, dst_bin)
        ensure_executable([dst_bin])

    if resources_dir.strip():
        src_res = Path(resources_dir)
        if not src_res.is_dir():
            raise FileNotFoundError(f"resources-dir not found: {src_res}")
        _copy_tree_contents(src_res, app_bundle)

    # F43: Stage/complete iOS AppIcon sizes AFTER resources_dir copy so bundled icons are detected & upgraded.
    has_icon = False
    if icon_path.strip():
        stage_ios_app_icons(icon_path, app_bundle)
        has_icon = True
    else:
        existing_icons = [
            app_bundle / fn
            for fn in ("AppIcon.png", "AppIcon60x60@3x.png", "AppIcon60x60@2x.png", "AppIcon76x76@2x~ipad.png")
            if (app_bundle / fn).is_file()
        ]
        if existing_icons:
            has_icon = True
            missing_variants = [fn for fn, _px in IOS_APP_ICON_VARIANTS if not (app_bundle / fn).is_file()]
            if missing_variants:
                best_existing = max(existing_icons, key=lambda p: p.stat().st_size)
                try:
                    stage_ios_app_icons(best_existing, app_bundle)
                except ValueError:
                    pass

    if frameworks_dir.strip():
        _copy_frameworks_into_app(
            frameworks_dir,
            app_bundle / "Frameworks",
            app_bundle=app_bundle,
            parent_bundle_id=bundle_id,
            version=version,
            short_version=short_version,
            min_ios_version=min_ios_version,
        )

    if bundles_dir.strip():
        _copy_bundles_into_app(bundles_dir, app_bundle)

    if info_plist_path.strip():
        src_plist = Path(info_plist_path)
        if not src_plist.is_file():
            raise FileNotFoundError(f"info-plist-path not found: {src_plist}")
        shutil.copy2(src_plist, app_bundle / "Info.plist")
    elif not (app_bundle / "Info.plist").is_file():
        (app_bundle / "Info.plist").write_bytes(
            build_ios_info_plist(
                app_name=app_name,
                bundle_id=bundle_id,
                display_name=display_name,
                version=version,
                short_version=short_version,
                min_ios_version=min_ios_version,
                executable_name=app_name,
                has_icon=has_icon,
                scene_delegate_class=scene_delegate_class,
                extra_keys=extra_info_plist_keys,
            )
        )

    merged_extra: dict[str, object] = {}
    if extra_info_plist_keys and info_plist_path.strip():
        merged_extra.update(extra_info_plist_keys)
    parsed_extra = parse_info_plist_extra(info_plist_extra)
    if parsed_extra:
        merged_extra.update(parsed_extra)
    plist_file = app_bundle / "Info.plist"
    if plist_file.is_file() and (merged_extra or allow_local_networking or has_icon):
        plist_dict = plistlib.loads(plist_file.read_bytes())
        if isinstance(plist_dict, dict):
            dirty = False
            if merged_extra:
                plist_dict.update(merged_extra)
                dirty = True
            if allow_local_networking:
                ats = plist_dict.get("NSAppTransportSecurity")
                ats_dict = dict(ats) if isinstance(ats, dict) else {}
                ats_dict["NSAllowsLocalNetworking"] = True
                plist_dict["NSAppTransportSecurity"] = ats_dict
                dirty = True
            if has_icon and _inject_ios_bundle_icons_plist(plist_dict, app_bundle):
                dirty = True
            if dirty:
                plist_file.write_bytes(plistlib.dumps(plist_dict, fmt=plistlib.FMT_XML, sort_keys=True))

    if privacy_manifest_path.strip():
        src_priv = Path(privacy_manifest_path)
        if not src_priv.is_file():
            raise FileNotFoundError(f"privacy-manifest-path not found: {src_priv}")
        shutil.copy2(src_priv, app_bundle / "PrivacyInfo.xcprivacy")
    elif not (app_bundle / "PrivacyInfo.xcprivacy").is_file():
        (app_bundle / "PrivacyInfo.xcprivacy").write_bytes(build_privacy_manifest())

    mask_secret(mobileprovision_base64)
    if mobileprovision_file.strip():
        src_mp = Path(mobileprovision_file)
        if not src_mp.is_file():
            raise FileNotFoundError(f"mobileprovision-file not found: {src_mp}")
        mp_dst = app_bundle / "embedded.mobileprovision"
        shutil.copy2(src_mp, mp_dst)
        register_scrub_path(mp_dst)
    elif mobileprovision_base64.strip():
        mp_bytes = base64.b64decode(mobileprovision_base64.strip())
        mp_dst = app_bundle / "embedded.mobileprovision"
        mp_dst.write_bytes(mp_bytes)
        register_scrub_path(mp_dst)

    _apply_automatic_ios_scene_bridge(
        app_bundle,
        app_name=app_name,
        explicit_scene_delegate=scene_delegate_class,
    )

    return app_bundle


def _resolve_prebuilt_ios_scene_bridge_dylib() -> Path | None:
    explicit = os.environ.get('APPLE_CROSS_IOS_SCENE_BRIDGE_DYLIB', '').strip()
    if explicit and Path(explicit).is_file():
        return Path(explicit)
    mc_bin = os.environ.get('MACOS_CROSS_BIN', '').strip()
    if mc_bin:
        cand = Path(mc_bin).parent / 'ios-scene-bridge' / 'libAppleCrossSceneBridge_ios.dylib'
        if cand.is_file():
            return cand
    return None


def _apply_automatic_ios_scene_bridge(
    app_bundle: Path,
    *,
    app_name: str,
    explicit_scene_delegate: str = '',
) -> None:
    plist_path = app_bundle / 'Info.plist'
    if not plist_path.is_file():
        return
    try:
        plist_dict = plistlib.loads(plist_path.read_bytes())
    except Exception:
        return
    if not isinstance(plist_dict, dict):
        return

    exp_cls = explicit_scene_delegate.strip()
    if exp_cls:
        manifest = plist_dict.get('UIApplicationSceneManifest')
        cfgs = manifest.get('UISceneConfigurations') if isinstance(manifest, dict) else None
        if not (isinstance(cfgs, dict) and any(bool(v) for v in cfgs.values())):
            new_m = dict(manifest) if isinstance(manifest, dict) else {}
            new_m.setdefault('UIApplicationSupportsMultipleScenes', False)
            new_m['UISceneConfigurations'] = {
                'UIWindowSceneSessionRoleApplication': [
                    {
                        'UISceneConfigurationName': 'Default Configuration',
                        'UISceneDelegateClassName': exp_cls,
                    }
                ]
            }
            plist_dict['UIApplicationSceneManifest'] = new_m
            plist_path.write_bytes(plistlib.dumps(plist_dict, fmt=plistlib.FMT_XML, sort_keys=True))
        return

    exe_name = str(plist_dict.get('CFBundleExecutable') or app_name).strip() or app_name
    main_bin = app_bundle / exe_name
    if not main_bin.is_file() or not is_macho_file(main_bin):
        return

    profile = inspect_ios_binary_scene_profile(main_bin)
    plist_modified = False
    if profile.get('links_webkit') and 'UILaunchScreen' not in plist_dict and 'UILaunchStoryboardName' not in plist_dict:
        plist_dict['UILaunchScreen'] = {}
        plist_modified = True
    if not profile['links_uikit'] or profile['links_swiftui'] or profile['has_custom_scene_delegate']:
        if plist_modified:
            plist_path.write_bytes(plistlib.dumps(plist_dict, fmt=plistlib.FMT_XML, sort_keys=True))
        return

    existing_manifest = plist_dict.get('UIApplicationSceneManifest')
    existing_cfgs = existing_manifest.get('UISceneConfigurations') if isinstance(existing_manifest, dict) else None
    if isinstance(existing_cfgs, dict) and any(bool(v) for v in existing_cfgs.values()):
        if plist_modified:
            plist_path.write_bytes(plistlib.dumps(plist_dict, fmt=plistlib.FMT_XML, sort_keys=True))
        return

    has_bridge = bool(profile['has_bridge_class'])
    if not has_bridge:
        src_dylib = _resolve_prebuilt_ios_scene_bridge_dylib()
        if src_dylib is not None:
            fw_dir = app_bundle / 'Frameworks'
            fw_dir.mkdir(parents=True, exist_ok=True)
            dst_dylib = fw_dir / BRIDGE_DYLIB_BASENAME
            shutil.copy2(src_dylib, dst_dylib)
            ensure_executable([dst_dylib])
            inject_lc_load_dylib(main_bin, BRIDGE_DYLIB_INSTALL_NAME)
            log_info(f'Injected {BRIDGE_DYLIB_BASENAME} into pure-UIKit executable {main_bin.name}')
            has_bridge = True

    if not has_bridge:
        if plist_modified:
            plist_path.write_bytes(plistlib.dumps(plist_dict, fmt=plistlib.FMT_XML, sort_keys=True))
        return

    new_manifest = dict(existing_manifest) if isinstance(existing_manifest, dict) else {}
    new_manifest.setdefault('UIApplicationSupportsMultipleScenes', False)
    new_manifest['UISceneConfigurations'] = {
        'UIWindowSceneSessionRoleApplication': [
            {
                'UISceneConfigurationName': 'Default Configuration',
                'UISceneDelegateClassName': BRIDGE_CLASS_NAME,
            }
        ]
    }
    plist_dict['UIApplicationSceneManifest'] = new_manifest
    plist_path.write_bytes(plistlib.dumps(plist_dict, fmt=plistlib.FMT_XML, sort_keys=True))
    log_info(f'Configured UISceneDelegateClassName={BRIDGE_CLASS_NAME} in {app_bundle.name}/Info.plist')


def collect_ios_sign_targets(app_bundle: Path) -> list[Path]:
    """Return nested signing targets bottom-up: dylibs/frameworks/appex first, outer .app last."""
    root = app_bundle.resolve()
    for pruned_obj in prune_unsignable_bundle_build_objects(root):
        log_info(f"Pruned unsignable build-time object before iOS code signing: {pruned_obj.relative_to(root)}")
    for dup_app in prune_flattened_framework_duplicate_apps(root):
        log_info(f"Pruned flattened framework shallow duplicate before iOS signing: {dup_app.relative_to(root)}")
    targets: list[tuple[int, int, str, Path]] = []
    seen: set[Path] = set()

    for cur_str, dirnames, filenames in os.walk(root, followlinks=False):
        cur = Path(cur_str)
        for dname in sorted(dirnames):
            dp = cur / dname
            if dp.is_symlink():
                continue
            ext = dp.suffix.lower()
            if ext in (".framework", ".appex", ".bundle"):
                # Pure resource .bundle dirs (no Info.plist) are sealed by enclosing framework/app.
                if ext == ".bundle" and not (dp / "Info.plist").is_file():
                    continue
                rel = dp.relative_to(root)
                prio = 1 if ext == ".framework" else 2
                targets.append((-len(rel.parts), prio, rel.as_posix(), dp))
                seen.add(dp.resolve())
        for fname in sorted(filenames):
            fp = cur / fname
            if fp.is_symlink():
                continue
            if fname.endswith(".dylib") or (fp.parent != root and is_macho_file(fp)):
                # Skip the main binary inside a .framework or .appex (it is signed by its bundle wrapper).
                if fp.parent.resolve() in seen:
                    continue
                rel = fp.relative_to(root)
                targets.append((-len(rel.parts), 0, rel.as_posix(), fp))

    targets.sort(key=lambda item: (item[0], item[1], item[2]))
    ordered = [item[3] for item in targets]
    ordered.append(root)
    return ordered


def sign_ios_app_bundle(
    app_bundle: Path,
    *,
    codesign_identity: str = "adhoc",
    p12_file: str = "",
    p12_base64: str = "",
    p12_password: str = "",
    cert_sha1: str = "",
    windows_cert_thumbprint: str = "",
    entitlements_path: str = "",
    preserve_raw_entitlements: bool = False,
    extension_entitlements: Mapping[str, str | Path] | None = None,
    bundle_id: str = "",
    work_dir: Path,
) -> list[Path]:
    """Sign an iOS .app bundle strictly bottom-up via built-in codesign-adhoc or rcodesign."""
    import src.common as _common
    from src.host_adapter import detect_host_environment
    from src.package_macos import resolve_appstore_env_credentials, select_p12_identity
    from src.rust_core import run_rust_codesign_adhoc

    _asc_env = resolve_appstore_env_credentials()
    p12_base64 = p12_base64 or _asc_env["p12_base64"]
    if p12_password == "" and _asc_env["p12_password"] != "":
        p12_password = _asc_env["p12_password"]
    mask_secret(p12_base64)
    mask_secret(p12_password)

    targets = collect_ios_sign_targets(app_bundle)
    for aligned_p in align_bundle_machos(app_bundle):
        log_info(f"Aligned iOS Mach-O LC_SYMTAB.stroff to 8-byte boundary: {aligned_p.name}")

    work_dir.mkdir(parents=True, exist_ok=True)
    secrets_dir = Path(tempfile.mkdtemp(prefix="ios-sign-", dir=str(work_dir)))
    if os.name != "nt":
        os.chmod(secrets_dir, 0o700)
    register_scrub_path(secrets_dir)

    has_win_thumb = bool(windows_cert_thumbprint.strip())
    is_adhoc = (
        codesign_identity.strip().lower() == "adhoc"
        and not p12_file.strip()
        and not p12_base64.strip()
        and not has_win_thumb
    )
    allow_rust_adhoc = is_adhoc and (run_cmd is _common.run_cmd)
    rcodesign: str | None = None

    def _get_rcodesign() -> str:
        nonlocal rcodesign
        if rcodesign is not None:
            return rcodesign
        try:
            rcodesign = _find_tool(("rcodesign",), env_var="RCODESIGN_PATH")
            return rcodesign
        except FileNotFoundError as exc:
            if detect_host_environment().is_harmonyos:
                raise FileNotFoundError(
                    f"{exc} On HarmonyOS, ad-hoc signing uses built-in apple-cross-core codesign-adhoc; "
                    "for .p12 signing, build rcodesign natively (`cargo install --locked apple-codesign`) "
                    "or set RCODESIGN_PATH."
                ) from exc
            raise

    if not allow_rust_adhoc:
        rcodesign = _get_rcodesign()
    p12_path: Path | None = None
    pw_path: Path | None = None

    try:
        if not is_adhoc and not (has_win_thumb and not p12_file.strip() and not p12_base64.strip()):
            if p12_file.strip():
                p12_path = Path(p12_file).resolve()
                if not p12_path.is_file():
                    raise FileNotFoundError(f"p12-file not found: {p12_path}")
            elif p12_base64.strip():
                p12_path = _write_secure_temp_file(
                    secrets_dir, "cert.p12", base64.b64decode(p12_base64.strip())
                )
            else:
                raise ValueError(
                    "Non-adhoc signing requested but neither p12-file nor p12-base64 was provided."
                )
            if cert_sha1.strip() and p12_path is not None:
                p12_path, _sel_meta = select_p12_identity(
                    p12_path,
                    cert_sha1=cert_sha1.strip(),
                    p12_password=p12_password,
                    work_dir=secrets_dir,
                )
            if p12_password != "":
                pw_path = _write_secure_temp_file(
                    secrets_dir, "cert.pass", p12_password.encode("utf-8")
                )

        embedded_mp = app_bundle / "embedded.mobileprovision"
        profile_for_san = embedded_mp if (embedded_mp.is_file() and not is_adhoc) else None
        san_mode = "profile" if profile_for_san is not None else "adhoc"

        eff_bid = bundle_id.strip()
        if not eff_bid and (app_bundle / "Info.plist").is_file():
            try:
                _ip = plistlib.loads((app_bundle / "Info.plist").read_bytes())
                if isinstance(_ip, dict):
                    eff_bid = str(_ip.get("CFBundleIdentifier") or "").strip()
            except Exception:
                pass

        ent_file: Path | None = None
        if entitlements_path.strip():
            raw_ent = Path(entitlements_path).resolve()
            if not raw_ent.is_file():
                raise FileNotFoundError(f"entitlements-path not found: {raw_ent}")
            if preserve_raw_entitlements:
                ent_file = raw_ent
            else:
                ent_file = secrets_dir / "sanitized-main.entitlements"
                sanitize_entitlements_for_signing(
                    raw_ent,
                    ent_file,
                    mode=san_mode,
                    bundle_id=eff_bid,
                    profile_path=profile_for_san,
                    preserve_raw=False,
                )

        ext_ent_map: dict[str, Path] = {}
        if extension_entitlements:
            for ext_key, raw_ext_ent in extension_entitlements.items():
                ep = Path(raw_ext_ent).resolve()
                if not ep.is_file():
                    continue
                if preserve_raw_entitlements:
                    ext_ent_map[ext_key] = ep
                else:
                    safe_name = re.sub(r"[^A-Za-z0-9_.-]+", "_", ext_key)
                    dst_ext_ent = secrets_dir / f"sanitized-ext-{safe_name}.entitlements"
                    sanitize_entitlements_for_signing(
                        ep,
                        dst_ext_ent,
                        mode=san_mode,
                        bundle_id=f"{eff_bid}.{safe_name}" if eff_bid else "",
                        profile_path=profile_for_san,
                        preserve_raw=False,
                    )
                    ext_ent_map[ext_key] = dst_ext_ent

        for target in targets:
            target_ent: Path | None = None
            if ent_file is not None and target.resolve() == app_bundle.resolve():
                target_ent = ent_file
            elif target.suffix.lower() == ".appex":
                matched_ext_ent = ext_ent_map.get(target.name) or ext_ent_map.get(target.stem)
                if matched_ext_ent is not None and matched_ext_ent.is_file():
                    target_ent = matched_ext_ent

            if allow_rust_adhoc:
                rust_res = run_rust_codesign_adhoc(
                    target,
                    entitlements_xml_file=str(target_ent) if target_ent is not None else "",
                    hardened_runtime=False,
                    deep=False,
                )
                if rust_res is not None:
                    log_info(f"Signing iOS target (adhoc, rust-core): {target.name}")
                    continue

            cmd = [_get_rcodesign(), "sign"]
            if p12_path is not None:
                cmd.extend(["--p12-file", str(p12_path)])
                if pw_path is not None:
                    cmd.extend(["--p12-password-file", str(pw_path)])
            elif has_win_thumb:
                cmd.extend(
                    [
                        "--windows-store-name",
                        "My",
                        "--windows-store-sha1-fingerprint",
                        windows_cert_thumbprint.strip(),
                    ]
                )
            from src.common import format_rcodesign_entitlements_arg, strip_rcodesign_figment_env

            if target_ent is not None:
                cmd.extend(["--entitlements-xml-file", format_rcodesign_entitlements_arg(target_ent)])
            cmd.append(str(target))
            log_info(f"Signing iOS target ({'adhoc' if is_adhoc else 'certificate'}): {target.name}")

            run_cmd(cmd, env=strip_rcodesign_figment_env())
    finally:
        shutil.rmtree(secrets_dir, ignore_errors=True)

    return targets


def pack_ipa_zip(app_bundle: Path, output_zip: Path) -> Path:
    """Pack `<App>.app` into `Payload/<App>.app/...` preserving POSIX permissions & symlinks."""
    output_zip.parent.mkdir(parents=True, exist_ok=True)
    app_name = app_bundle.name
    try:
        from src.rust_core import run_rust_zip_pack

        _zp = run_rust_zip_pack(
            input_dir=app_bundle,
            output_zip=output_zip,
            prefix=f"Payload/{app_name}",
            restore_framework_symlinks=True,
            deterministic=True,
        )
        if isinstance(_zp, dict) and _zp.get("ok") is True and output_zip.is_file():
            return output_zip
    except Exception:
        pass

    with zipfile.ZipFile(output_zip, "w", compression=zipfile.ZIP_DEFLATED) as zf:
        for cur_str, dirnames, filenames in os.walk(app_bundle, followlinks=False):
            cur = Path(cur_str)
            rel_dir = cur.relative_to(app_bundle)
            arc_dir = (
                f"Payload/{app_name}/"
                if str(rel_dir) == "."
                else f"Payload/{app_name}/{rel_dir.as_posix()}/"
            )
            dir_info = zipfile.ZipInfo(arc_dir)
            dir_info.external_attr = (0o040755 << 16) | 0x10
            zf.writestr(dir_info, b"")

            for dname in sorted(dirnames):
                dp = cur / dname
                if dp.is_symlink():
                    link_target = os.readlink(dp)
                    arc_name = f"Payload/{app_name}/{dp.relative_to(app_bundle).as_posix()}"
                    info = zipfile.ZipInfo(arc_name)
                    info.create_system = 3
                    info.compress_type = zipfile.ZIP_STORED
                    info.external_attr = 0o120777 << 16
                    zf.writestr(info, link_target.encode("utf-8"))

            for fname in sorted(filenames):
                fp = cur / fname
                arc_name = f"Payload/{app_name}/{fp.relative_to(app_bundle).as_posix()}"
                if fp.is_symlink():
                    link_target = os.readlink(fp)
                    info = zipfile.ZipInfo(arc_name)
                    info.create_system = 3
                    info.compress_type = zipfile.ZIP_STORED
                    info.external_attr = 0o120777 << 16
                    zf.writestr(info, link_target.encode("utf-8"))
                    continue

                raw = fp.read_bytes()
                is_exec = is_macho_file(fp) or (os.name != "nt" and bool(fp.stat().st_mode & stat.S_IXUSR))
                mode = 0o100755 if is_exec else 0o100644
                info = zipfile.ZipInfo(arc_name)
                info.create_system = 3
                info.compress_type = zipfile.ZIP_DEFLATED
                info.external_attr = mode << 16
                zf.writestr(info, raw)

    return output_zip


def package_ios(
    *,
    app_name: str,
    bundle_id: str,
    display_name: str = "",
    version: str = "1",
    short_version: str = "1.0.0",
    min_ios_version: str = "16.0",
    arm64_binary: str = "",
    source_app_bundle: str = "",
    icon_path: str = "",
    info_plist_path: str = "",
    privacy_manifest_path: str = "",
    resources_dir: str = "",
    frameworks_dir: str = "",
    bundles_dir: str = "",
    scene_delegate_class: str = "",
    extra_info_plist_keys: dict[str, object] | None = None,
    info_plist_extra: str | Mapping[str, object] = "",
    allow_local_networking: bool = False,
    strip_symbols: bool = True,
    extract_dsym: bool = False,
    codesign_identity: str = "adhoc",
    p12_file: str = "",
    p12_base64: str = "",
    p12_password: str = "",
    cert_sha1: str = "",
    windows_cert_thumbprint: str = "",
    mobileprovision_file: str = "",
    mobileprovision_base64: str = "",
    entitlements_path: str = "",
    preserve_raw_entitlements: bool = False,
    extension_entitlements: Mapping[str, str | Path] | None = None,
    package_format: str = "ipa",
    output_dir: str = "dist-ios",
    ipa_out: str = "",
    check_linkage: bool = True,
    altstore_source_out: str = "",
    download_url: str = "",
    icon_url: str = "",
    tint_color: str = "#0366d6",
    developer_name: str = "",
    app_subtitle: str = "",
    localized_description: str = "",
    work_dir: Path | None = None,
) -> dict[str, object]:
    """Assemble, strip, sign, pack, and verify iOS `.ipa` and/or `.tipa` artifacts."""
    fmt = (package_format or "ipa").strip().lower()
    if fmt not in ("ipa", "tipa", "both"):
        raise ValueError(f"Unsupported package-format {package_format!r}; expected ipa, tipa, or both.")

    wd = work_dir or get_work_dir(prefix="macos-cross-ipa-", register_scrub=True)
    out_root = Path(os.path.abspath(output_dir.strip() or "dist-ios"))
    out_root.mkdir(parents=True, exist_ok=True)
    app_bundle = out_root / f"{app_name}.app"

    assemble_ios_app_bundle(
        app_bundle=app_bundle,
        app_name=app_name,
        bundle_id=bundle_id,
        display_name=display_name,
        version=version,
        short_version=short_version,
        min_ios_version=min_ios_version,
        arm64_binary=arm64_binary,
        source_app_bundle=source_app_bundle,
        icon_path=icon_path,
        info_plist_path=info_plist_path,
        privacy_manifest_path=privacy_manifest_path,
        resources_dir=resources_dir,
        frameworks_dir=frameworks_dir,
        bundles_dir=bundles_dir,
        scene_delegate_class=scene_delegate_class,
        extra_info_plist_keys=extra_info_plist_keys,
        info_plist_extra=info_plist_extra,
        allow_local_networking=allow_local_networking,
        mobileprovision_file=mobileprovision_file,
        mobileprovision_base64=mobileprovision_base64,
    )

    dsym_paths: list[str] = []
    if extract_dsym:
        for cur_str, _dirs, files in os.walk(app_bundle, followlinks=False):
            for fname in sorted(files):
                cand = Path(cur_str) / fname
                if is_macho_file(cand):
                    dsym_zip = out_root / f"{cand.name}.dSYM.zip"
                    extract_dsym_archive(cand, dsym_zip, work_dir=wd)
                    dsym_paths.append(str(dsym_zip))

    if strip_symbols:
        strip_app_bundle_machos(app_bundle)

    effective_verify_entitlements = entitlements_path
    if entitlements_path.strip() and not preserve_raw_entitlements:
        embedded_mp = app_bundle / "embedded.mobileprovision"
        is_adhoc_pkg = (
            codesign_identity.strip().lower() == "adhoc"
            and not p12_file.strip()
            and not p12_base64.strip()
            and not windows_cert_thumbprint.strip()
        )
        san_ent_path = wd / "sanitized-main.entitlements"
        sanitize_entitlements_for_signing(
            entitlements_path.strip(),
            san_ent_path,
            mode="profile" if (embedded_mp.is_file() and not is_adhoc_pkg) else "adhoc",
            bundle_id=bundle_id,
            profile_path=embedded_mp if (embedded_mp.is_file() and not is_adhoc_pkg) else None,
            preserve_raw=False,
        )
        effective_verify_entitlements = str(san_ent_path)

    slug = sanitize_filename(app_name)
    ipa_path = ""
    tipa_path = ""
    dst_ipa = (Path(os.path.abspath(ipa_out.strip())) if ipa_out.strip() else (out_root / f"{slug}-arm64.ipa")) if fmt in ("ipa", "both") else None
    dst_tipa = (out_root / f"{slug}-arm64.tipa") if fmt in ("tipa", "both") else None

    import src.common as _common_mod
    from src.rust_core import run_rust_bundle_pipeline

    _can_fast_pipeline = (
        os.environ.get("APPLE_CROSS_BUNDLE_PIPELINE", "1").strip() != "0"
        and codesign_identity.strip().lower() == "adhoc"
        and not p12_file.strip()
        and not p12_base64.strip()
        and not windows_cert_thumbprint.strip()
        and run_cmd is _common_mod.run_cmd
    )
    _pipeline_done = False
    if _can_fast_pipeline:
        if check_linkage:
            from src.verify_artifacts import _verify_ios_bundle_metadata

            _verify_ios_bundle_metadata(app_bundle)
        _ext_san_map: dict[str, str] = {}
        if extension_entitlements:
            _emb_mp = app_bundle / "embedded.mobileprovision"
            for _ek, _ev in extension_entitlements.items():
                _ep = Path(_ev).resolve()
                if not _ep.is_file():
                    continue
                if preserve_raw_entitlements:
                    _ext_san_map[str(_ek)] = str(_ep)
                else:
                    _safe_ek = re.sub(r"[^A-Za-z0-9_.-]+", "_", str(_ek))
                    _dst_ee = wd / f"sanitized-ext-{_safe_ek}.entitlements"
                    sanitize_entitlements_for_signing(
                        _ep,
                        _dst_ee,
                        mode="adhoc",
                        bundle_id=f"{bundle_id}.{_safe_ek}" if bundle_id else "",
                        profile_path=None,
                        preserve_raw=False,
                    )
                    _ext_san_map[str(_ek)] = str(_dst_ee)
        _bp_spec: dict[str, object] = {
            "app_bundle": str(app_bundle),
            "platform": "embedded",
            "sign_adhoc": True,
            "verify": bool(check_linkage),
            "expected_arches": ["arm64"],
            "check_linkage": bool(check_linkage),
            "check_nested": True,
            "entitlements_xml_file": effective_verify_entitlements or None,
            "extension_entitlements": _ext_san_map,
            "ipa_output": str(dst_ipa) if dst_ipa is not None else None,
            "tipa_output": str(dst_tipa) if dst_tipa is not None else None,
            "restore_framework_symlinks": True,
            "deterministic": True,
        }
        _bp_rep = run_rust_bundle_pipeline(_bp_spec, work_dir=wd)
        if isinstance(_bp_rep, dict) and _bp_rep.get("ok") is True:
            if dst_ipa is not None and dst_ipa.is_file():
                ipa_path = str(dst_ipa)
            if dst_tipa is not None and dst_tipa.is_file():
                tipa_path = str(dst_tipa)
            _pipeline_done = True

    if not _pipeline_done:
        sign_ios_app_bundle(
            app_bundle,
            codesign_identity=codesign_identity,
            p12_file=p12_file,
            p12_base64=p12_base64,
            p12_password=p12_password,
            cert_sha1=cert_sha1,
            windows_cert_thumbprint=windows_cert_thumbprint,
            entitlements_path=effective_verify_entitlements,
            preserve_raw_entitlements=True if effective_verify_entitlements != entitlements_path else preserve_raw_entitlements,
            extension_entitlements=extension_entitlements,
            bundle_id=bundle_id,
            work_dir=wd,
        )

        if dst_ipa is not None:
            pack_ipa_zip(app_bundle, dst_ipa)
            ipa_path = str(dst_ipa)
            if check_linkage:
                verify_artifact_path(
                    dst_ipa,
                    expected_arches=["arm64"],
                    require_signed=True,
                    check_linkage=True,
                    check_nested=True,
                    entitlements_path=effective_verify_entitlements or None,
                )

        if dst_tipa is not None:
            if ipa_path and Path(ipa_path).is_file():
                dst_tipa.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(ipa_path, dst_tipa)
            else:
                pack_ipa_zip(app_bundle, dst_tipa)
            tipa_path = str(dst_tipa)
            if check_linkage and not ipa_path:
                verify_artifact_path(
                    dst_tipa,
                    expected_arches=["arm64"],
                    require_signed=True,
                    check_linkage=True,
                    check_nested=True,
                    entitlements_path=effective_verify_entitlements or None,
                )

    altstore_source_path = ""
    if altstore_source_out.strip() and ipa_path:
        from src.dist_generators import generate_altstore_source

        src_out = generate_altstore_source(
            ipa_path=ipa_path,
            app_name=display_name.strip() or app_name,
            bundle_id=bundle_id,
            version=short_version.strip() or version,
            download_url=download_url.strip() or f"https://example.com/{Path(ipa_path).name}",
            output_path=os.path.abspath(altstore_source_out.strip()),
            developer_name=developer_name,
            subtitle=app_subtitle,
            localized_description=localized_description,
            icon_url=icon_url,
            tint_color=tint_color,
            min_os_version=min_ios_version,
        )
        altstore_source_path = str(src_out)

    return {
        "app-path": str(app_bundle),
        "ipa-path": ipa_path,
        "tipa-path": tipa_path,
        "dsym-paths": ",".join(dsym_paths),
        "altstore-source-path": altstore_source_path,
    }


def run() -> dict[str, object]:
    app_name = get_input("app-name", "")
    bundle_id = get_input("bundle-id", "")
    if not app_name or not bundle_id:
        raise ValueError("package-ipa requires both 'app-name' and 'bundle-id'.")

    result = package_ios(
        app_name=app_name,
        bundle_id=bundle_id,
        display_name=get_input("display-name", ""),
        version=get_input("version", "1"),
        short_version=get_input("short-version", "1.0.0"),
        min_ios_version=get_input("min-ios-version", "16.0"),
        arm64_binary=get_input("arm64-binary", ""),
        source_app_bundle=get_input("app-bundle", ""),
        icon_path=get_input("icon-path", ""),
        info_plist_path=get_input("info-plist-path", ""),
        privacy_manifest_path=get_input("privacy-manifest-path", ""),
        resources_dir=get_input("resources-dir", ""),
        frameworks_dir=get_input("frameworks-dir", ""),
        bundles_dir=get_input("bundles-dir", ""),
        scene_delegate_class=get_input("scene-delegate-class", ""),
        info_plist_extra=get_input("info-plist-extra", ""),
        allow_local_networking=get_bool_input("allow-local-networking", False),
        strip_symbols=get_bool_input("strip-symbols", True),
        extract_dsym=get_bool_input("extract-dsym", False),
        codesign_identity=get_input("codesign-identity", "adhoc"),
        p12_file=get_input("p12-file", ""),
        p12_base64=get_input("p12-base64", "") or os.environ.get("APPSTORE_CERTIFICATES_FILE_BASE64", "").strip(),
        p12_password=get_input("p12-password", "") or os.environ.get("APPSTORE_CERTIFICATES_PASSWORD", ""),
        cert_sha1=get_input("cert-sha1", ""),
        windows_cert_thumbprint=get_input("windows-cert-thumbprint", ""),
        mobileprovision_file=get_input("mobileprovision-file", ""),
        mobileprovision_base64=get_input("mobileprovision-base64", ""),
        entitlements_path=get_input("entitlements-path", ""),
        preserve_raw_entitlements=get_bool_input("preserve-raw-entitlements", False),
        package_format=get_input("package-format", "ipa"),
        output_dir=get_input("output-dir", "dist-ios"),
        ipa_out=get_input("ipa-out", ""),
        check_linkage=get_bool_input("check-linkage", True),
        altstore_source_out=get_input("altstore-source-out", ""),
        download_url=get_input("download-url", ""),
        icon_url=get_input("icon-url", ""),
        tint_color=get_input("tint-color", "#0366d6"),
        developer_name=get_input("developer-name", ""),
        app_subtitle=get_input("app-subtitle", ""),
        localized_description=get_input("localized-description", ""),
    )
    for key, val in result.items():
        set_github_output(key, str(val))
    log_info(f"Packaged iOS bundle: {result['app-path']}")
    return result
