"""Generate cross-compilation wrappers, CMake/Meson toolchains, and GitHub Actions env exports."""

from __future__ import annotations

import sys

import dataclasses
import os
import shlex
from pathlib import Path

from src.common import (
    append_github_env,
    append_github_path,
    ensure_executable,
    find_llvm_tool,
    log_info,
    run_cmd,
    which_linux_tool,
)
from src.fetch_apple_clt import SDKStageResult
from src.host_adapter import posix_bash_shebang
from src.ld64_wrapper import probe_ld64_lld_parallel_flags

_WSL_PATH_SANITIZE_LINES: tuple[str, ...] = (
    'case "${LD_PRELOAD:-}" in',
    '  *libtermux-exec*) unset LD_PRELOAD ;;',
    'esac',
    'if [ -z "${GOROOT:-}" ] && [ -n "${PREFIX:-}" ] && [ -d "${PREFIX}/lib/go/src" ]; then',
    '  export GOROOT="${PREFIX}/lib/go"',
    'fi',
    'if [ -n "${WSL_DISTRO_NAME:-}${WSL_INTEROP:-}" ] || [ -e /proc/sys/fs/binfmt_misc/WSLInterop ]; then',
    '  _mc_path=""',
    '  IFS=":" read -r -a _mc_entries <<< "${PATH:-}"',
    '  for _mc_entry in "${_mc_entries[@]}"; do',
    '    case "$_mc_entry" in',
    '      ""|/mnt/[a-zA-Z]|/mnt/[a-zA-Z]/*) continue ;;',
    "    esac",
    '    if [ -n "$_mc_path" ]; then',
    '      _mc_path="${_mc_path}:${_mc_entry}"',
    "    else",
    '      _mc_path="${_mc_entry}"',
    "    fi",
    "  done",
    '  if [ -n "$_mc_path" ]; then',
    '    PATH="$_mc_path"',
    "    export PATH",
    "  fi",
    "fi",
    'if [ -n "${APPLE_CROSS_HARMONYOS:-}" ] || [ -d "/storage/Users/currentUser/.harmonybrew" ] || [ -d "${HOME:-}/.harmonybrew" ] || [ -d "/system/etc/param" ]; then',
    '  _mc_hb_libs=""',
    '  for _mc_ld in \\',
    '    "${HARMONYBREW_PREFIX:-}/opt/llvm/lib" \\',
    '    "${HARMONYBREW_PREFIX:-}/opt/lld/lib" \\',
    '    "${HARMONYBREW_PREFIX:-}/musl-compat" \\',
    '    "${HARMONYBREW_PREFIX:-}/lib/musl-compat" \\',
    '    "${HARMONYBREW_PREFIX:-}/lib" \\',
    '    "/storage/Users/currentUser/.harmonybrew/opt/llvm/lib" \\',
    '    "/storage/Users/currentUser/.harmonybrew/opt/lld/lib" \\',
    '    "/storage/Users/currentUser/.harmonybrew/musl-compat" \\',
    '    "/storage/Users/currentUser/.harmonybrew/lib/musl-compat" \\',
    '    "/storage/Users/currentUser/.harmonybrew/lib" \\',
    '    "${HOME:-}/.harmonybrew/opt/llvm/lib" \\',
    '    "${HOME:-}/.harmonybrew/opt/lld/lib" \\',
    '    "${HOME:-}/.harmonybrew/musl-compat" \\',
    '    "${HOME:-}/.harmonybrew/lib/musl-compat" \\',
    '    "${HOME:-}/.harmonybrew/lib"; do',
    '    if [ -n "$_mc_ld" ] && [ -d "$_mc_ld" ]; then',
    '      case ":${_mc_hb_libs}:" in',
    '        *":${_mc_ld}:"*) ;;',
    '        *) _mc_hb_libs="${_mc_hb_libs:+${_mc_hb_libs}:}${_mc_ld}" ;;',
    "      esac",
    "    fi",
    "  done",
    '  if [ -n "${APPLE_CROSS_HARMONYOS_LD_LIBRARY_PATH:-}" ]; then',
    '    _mc_hb_libs="${APPLE_CROSS_HARMONYOS_LD_LIBRARY_PATH}${_mc_hb_libs:+:${_mc_hb_libs}}"',
    "  fi",
    '  if [ -n "$_mc_hb_libs" ]; then',
    '    LD_LIBRARY_PATH="${_mc_hb_libs}${LD_LIBRARY_PATH:+:${LD_LIBRARY_PATH}}"',
    "    export LD_LIBRARY_PATH",
    "  fi",
    "fi",
)

_LLVM_PROBE_FUNC_LINES: tuple[str, ...] = (
    "_mc_find_llvm() {",
    '  local _stem="$1" _v _p _hb',
    '  for _hb in "${HARMONYBREW_PREFIX:-}" "/storage/Users/currentUser/.harmonybrew" "${HOME:-}/.harmonybrew"; do',
    '    if [ -n "$_hb" ] && [ -d "$_hb" ]; then',
    '      for _p in "${_hb}/opt/llvm/bin/${_stem}" "${_hb}/opt/lld/bin/${_stem}" "${_hb}/bin/${_stem}"; do',
    '        if [ -x "$_p" ]; then',
    '          printf \'%s\\n\' "$_p"',
    "          return 0",
    "        fi",
    "      done",
    "    fi",
    "  done",
    "  for _v in 21 20 19 18; do",
    '    _p="$(command -v "${_stem}-${_v}" 2>/dev/null || true)"',
    '    if [ -n "$_p" ]; then',
    '      printf \'%s\\n\' "$_p"',
    "      return 0",
    "    fi",
    '    if [ -x "/usr/lib/llvm-${_v}/bin/${_stem}" ]; then',
    '      printf \'%s\\n\' "/usr/lib/llvm-${_v}/bin/${_stem}"',
    "      return 0",
    "    fi",
    "  done",
    '  _p="$(command -v "$_stem" 2>/dev/null || true)"',
    '  if [ -n "$_p" ]; then',
    '    printf \'%s\\n\' "$_p"',
    "    return 0",
    "  fi",
    '  printf \'%s\\n\' "${_stem}-18"',
    "}",
    "_mc_find_llvm_bin_dir() {",
    "  local _v _hb _d",
    '  for _hb in "${HARMONYBREW_PREFIX:-}" "/storage/Users/currentUser/.harmonybrew" "${HOME:-}/.harmonybrew"; do',
    '    if [ -n "$_hb" ] && [ -d "$_hb" ]; then',
    '      for _d in "${_hb}/opt/lld/bin" "${_hb}/opt/llvm/bin" "${_hb}/bin"; do',
    '        if [ -x "${_d}/ld64.lld" ]; then',
    '          printf \'%s\\n\' "$_d"',
    "          return 0",
    "        fi",
    "      done",
    "    fi",
    "  done",
    "  for _v in 21 20 19 18; do",
    '    if [ -x "/usr/lib/llvm-${_v}/bin/ld64.lld" ]; then',
    '      printf \'%s\\n\' "/usr/lib/llvm-${_v}/bin"',
    "      return 0",
    "    fi",
    "  done",
    '  printf \'%s\\n\' ""',
    "}",
)


@dataclasses.dataclass
class ExportedToolchain:
    """Artifacts and paths produced by export_toolchain_env."""

    bin_dir: Path
    cmake_toolchain_arm64: Path
    cmake_toolchain_x64: Path
    wrappers: dict[str, Path]
    env_vars: dict[str, str]
    codesign_shim_path: Path | None = None
    meson_cross_arm64: Path | None = None
    meson_cross_x64: Path | None = None
    cmake_toolchain_ios_arm64: Path | None = None
    meson_cross_ios_arm64: Path | None = None



_CLEAN_OSX_AVAIL_RT_C = """\
typedef unsigned int uint32_t;
typedef int int32_t;

int32_t __isOSVersionAtLeast(int32_t major, int32_t minor, int32_t subminor) {
    (void)major;
    (void)minor;
    (void)subminor;
    return 1;
}

int32_t __isPlatformVersionAtLeast(uint32_t platform, uint32_t major, uint32_t minor, uint32_t subminor) {
    (void)platform;
    (void)major;
    (void)minor;
    (void)subminor;
    return 1;
}
"""


def _ensure_universal_osx_clang_rt(clang_rt_path: Path | None, work_dir: Path) -> Path | None:
    """Upgrade an `arm64`-only `libclang_rt.osx.a` (as shipped in macOS 27+ CLT) into a
    Universal `x86_64 + arm64` fat archive (`0xCAFEBABE`) so Intel & Universal macOS builds link cleanly."""
    if clang_rt_path is None or not clang_rt_path.is_file():
        return clang_rt_path
    raw = clang_rt_path.read_bytes()
    if raw[:4] in (b"\xca\xfe\xba\xbe", b"\xbe\xba\xfe\xca"):
        return clang_rt_path
    if raw[:8] != b"!<arch>\n" or b"\xcf\xfa\xed\xfe" not in raw:
        return clang_rt_path

    out_dir = work_dir / "universal-clang-rt"
    fat_out = out_dir / "libclang_rt.osx.a"
    if fat_out.is_file() and fat_out.stat().st_size > len(raw):
        return fat_out

    clang_bin = find_llvm_tool("clang")
    ar_bin = find_llvm_tool("llvm-ar") or which_linux_tool("ar")
    if not clang_bin or not ar_bin:
        return clang_rt_path

    import struct

    out_dir.mkdir(parents=True, exist_ok=True)
    c_src = out_dir / "osx_avail_x86_64.c"
    o_x64 = out_dir / "osx_avail_x86_64.o"
    a_x64 = out_dir / "libclang_rt_x86_64.a"
    c_src.write_text(_CLEAN_OSX_AVAIL_RT_C, encoding="utf-8", newline="\n")
    res_cc = run_cmd(
        [clang_bin, "-target", "x86_64-apple-macos13.0", "-O2", "-ffreestanding", "-fno-builtin", "-c", str(c_src), "-o", str(o_x64)],
        check=False,
        capture_output=True,
    )
    if res_cc.returncode != 0 or not o_x64.is_file():
        return clang_rt_path
    a_x64.unlink(missing_ok=True)
    res_ar = run_cmd([ar_bin, "rcs", str(a_x64), str(o_x64)], check=False, capture_output=True)
    if res_ar.returncode != 0 or not a_x64.is_file():
        return clang_rt_path

    x64_bytes = a_x64.read_bytes()
    arm_bytes = raw
    align_bits = 3  # 8-byte alignment for static archives inside fat container
    align = 1 << align_bits
    hdr_len = 8 + 2 * 20
    off_x64 = (hdr_len + align - 1) & ~(align - 1)
    off_arm = (off_x64 + len(x64_bytes) + align - 1) & ~(align - 1)

    buf = bytearray()
    buf.extend(struct.pack(">II", 0xCAFEBABE, 2))
    # CPU_TYPE_X86_64 = 0x01000007, CPU_SUBTYPE_X86_64_ALL = 3
    buf.extend(struct.pack(">IIIII", 0x01000007, 3, off_x64, len(x64_bytes), align_bits))
    # CPU_TYPE_ARM64 = 0x0100000C, CPU_SUBTYPE_ARM64_ALL = 0
    buf.extend(struct.pack(">IIIII", 0x0100000C, 0, off_arm, len(arm_bytes), align_bits))
    buf.extend(b"\x00" * (off_x64 - len(buf)))
    buf.extend(x64_bytes)
    buf.extend(b"\x00" * (off_arm - len(buf)))
    buf.extend(arm_bytes)
    fat_out.write_bytes(bytes(buf))
    return fat_out




_SWIFT_COMPAT_SUFFIXES: tuple[str, ...] = (
    "50",
    "51",
    "56",
    "Concurrency",
    "Packs",
    "DynamicReplacements",
    "Span",
)

_SWIFT_COMPAT_TRIPLES: dict[str, tuple[str, ...]] = {
    "macosx": ("x86_64-apple-macosx10.15", "arm64-apple-macosx11.0"),
    "iphoneos": ("arm64-apple-ios12.0",),
    "iphonesimulator": ("x86_64-apple-ios12.0-simulator", "arm64-apple-ios14.0-simulator"),
    "watchos": ("arm64-apple-watchos6.0",),
    "watchsimulator": ("x86_64-apple-watchos6.0-simulator", "arm64-apple-watchos7.0-simulator"),
    "appletvos": ("arm64-apple-tvos12.0",),
    "appletvsimulator": ("x86_64-apple-tvos12.0-simulator", "arm64-apple-tvos14.0-simulator"),
    "xros": ("arm64-apple-xros1.0",),
    "xrsimulator": ("x86_64-apple-xros1.0-simulator", "arm64-apple-xros1.0-simulator"),
}


def _pack_fat_archive_pair(x64_bytes: bytes, arm_bytes: bytes) -> bytes:
    import struct

    align_bits = 3
    align = 1 << align_bits
    hdr_len = 8 + 2 * 20
    off_x64 = (hdr_len + align - 1) & ~(align - 1)
    off_arm = (off_x64 + len(x64_bytes) + align - 1) & ~(align - 1)
    buf = bytearray()
    buf.extend(struct.pack(">II", 0xCAFEBABE, 2))
    buf.extend(struct.pack(">IIIII", 0x01000007, 3, off_x64, len(x64_bytes), align_bits))
    buf.extend(struct.pack(">IIIII", 0x0100000C, 0, off_arm, len(arm_bytes), align_bits))
    buf.extend(b"\x00" * (off_x64 - len(buf)))
    buf.extend(x64_bytes)
    buf.extend(b"\x00" * (off_arm - len(buf)))
    buf.extend(arm_bytes)
    return bytes(buf)


def _ensure_swift_compat_archives(swift_root_dirs: tuple[Path, ...], work_dir: Path) -> None:
    """Populate `libswiftCompatibility*.a` archives with `__swift_FORCE_LOAD_$_swiftCompatibility*`
    anchor symbols whenever CLT or stub archives are empty (`<= 8` bytes), enabling legacy
    deployment targets (e.g. `IPHONEOS_DEPLOYMENT_TARGET = 13.0` / `MACOSX_DEPLOYMENT_TARGET = 11.0`)."""
    existing_roots = [r for r in swift_root_dirs if r is not None and r.is_dir()]
    if not existing_roots:
        return

    needs_any = False
    for root in existing_roots:
        for pleaf in _SWIFT_COMPAT_TRIPLES:
            pdir = root / pleaf
            if not pdir.is_dir():
                continue
            for suf in _SWIFT_COMPAT_SUFFIXES:
                ap = pdir / f"libswiftCompatibility{suf}.a"
                if not ap.is_file() or ap.stat().st_size <= 8:
                    needs_any = True
                    break
            if needs_any:
                break
        if needs_any:
            break

    if not needs_any:
        return

    clang_bin = find_llvm_tool("clang")
    ar_bin = find_llvm_tool("llvm-ar") or which_linux_tool("ar")
    if not clang_bin or not ar_bin:
        return

    build_dir = work_dir / "swift-compat-stubs"
    build_dir.mkdir(parents=True, exist_ok=True)

    built_blobs: dict[tuple[str, str], bytes] = {}
    for pleaf, triples in _SWIFT_COMPAT_TRIPLES.items():
        for suf in _SWIFT_COMPAT_SUFFIXES:
            sym = f"__swift_FORCE_LOAD_$_swiftCompatibility{suf}"
            c_file = build_dir / f"compat_{suf}.c"
            if not c_file.is_file():
                c_file.write_text(
                    f'__attribute__((visibility("hidden"), used)) char _s_{suf} __asm__("{sym}") = 0;\n',
                    encoding="utf-8",
                    newline="\n",
                )
            slice_archives: list[bytes] = []
            ok = True
            for idx, triple in enumerate(triples):
                o_file = build_dir / f"{pleaf}_{suf}_{idx}.o"
                a_file = build_dir / f"{pleaf}_{suf}_{idx}.a"
                if not a_file.is_file() or a_file.stat().st_size <= 8:
                    rc = run_cmd(
                        [clang_bin, "-target", triple, "-O2", "-ffreestanding", "-fno-builtin", "-c", str(c_file), "-o", str(o_file)],
                        check=False,
                        capture_output=True,
                    )
                    if rc.returncode != 0 or not o_file.is_file():
                        ok = False
                        break
                    a_file.unlink(missing_ok=True)
                    ra = run_cmd([ar_bin, "rcs", str(a_file), str(o_file)], check=False, capture_output=True)
                    if ra.returncode != 0 or not a_file.is_file():
                        ok = False
                        break
                slice_archives.append(a_file.read_bytes())
            if ok and slice_archives:
                built_blobs[(pleaf, suf)] = (
                    _pack_fat_archive_pair(slice_archives[0], slice_archives[1])
                    if len(slice_archives) == 2
                    else slice_archives[0]
                )

    for root in existing_roots:
        for pleaf in _SWIFT_COMPAT_TRIPLES:
            pdir = root / pleaf
            if not pdir.is_dir():
                continue
            for suf in _SWIFT_COMPAT_SUFFIXES:
                blob = built_blobs.get((pleaf, suf))
                if not blob:
                    continue
                ap = pdir / f"libswiftCompatibility{suf}.a"
                if not ap.is_file() or ap.stat().st_size <= 8:
                    try:
                        ap.write_bytes(blob)
                    except OSError:
                        pass


def _prepare_clang_resource_dir(
    work_dir: Path,
    clang_rt_path: Path | None,
    *,
    clang_rt_ios_path: Path | None = None,
    clang_rt_iossim_path: Path | None = None,
    clang_exe_override: str | Path | None = None,
) -> Path | None:
    """Build a runner-local Clang resource dir with C++20 float.h shim and Darwin compiler-rt links.

    Allows `clang -target <arch>-apple-{macos,ios}<ver>` to satisfy automatic
    `<resource-dir>/lib/darwin/libclang_rt.*.a` lookup and ensures C++20
    `Metal/MTLAccelerationStructureTypes.h` sees INFINITY/NAN on Linux Clang 18-20.
    """
    if (
        (clang_rt_path is None or not clang_rt_path.is_file())
        and (clang_rt_ios_path is None or not clang_rt_ios_path.is_file())
        and (clang_rt_iossim_path is None or not clang_rt_iossim_path.is_file())
    ):
        return None
    clang_exe = str(clang_exe_override) if clang_exe_override else find_llvm_tool("clang")
    if not clang_exe:
        return None
    try:
        res = run_cmd([clang_exe, "-print-resource-dir"], capture_output=True)
        sys_res_dir = Path(res.stdout.strip())
    except Exception:
        return None

    sys_inc = sys_res_dir / "include"
    if not sys_inc.is_dir():
        return None

    local_res = work_dir / "clang-resource"
    darwin_lib_dir = local_res / "lib" / "darwin"
    darwin_lib_dir.mkdir(parents=True, exist_ok=True)

    # Real include dir so we can place a C++20 float.h compatibility shim without touching system dirs.
    origin_marker = local_res / ".origin_resource_dir"
    inc_dir = local_res / "include"
    if inc_dir.is_symlink():
        inc_dir.unlink()
    elif inc_dir.is_dir() and (
        not origin_marker.is_file() or origin_marker.read_text(encoding="utf-8").strip() != str(sys_res_dir)
    ):
        import shutil as _shutil

        _shutil.rmtree(inc_dir)
    inc_dir.mkdir(parents=True, exist_ok=True)
    origin_marker.write_text(str(sys_res_dir) + "\n", encoding="utf-8")

    from src.host_adapter import safe_symlink_or_copy

    for entry in sorted(sys_inc.iterdir()):
        if entry.name == "float.h":
            sys_float_link = inc_dir / "_clang_sys_float.h"
            safe_symlink_or_copy(entry, sys_float_link, target_is_directory=False)
            continue
        link_dst = inc_dir / entry.name
        if link_dst.is_symlink() or link_dst.exists():
            continue
        safe_symlink_or_copy(entry, link_dst, target_is_directory=entry.is_dir())

    float_shim = inc_dir / "float.h"
    float_shim.write_text(
        "\n".join(
            [
                "/* Runner-local C++20 compatibility shim for Apple usr/include/math.h */",
                '#include "_clang_sys_float.h"',
                "#ifdef __need_infinity_nan",
                "#ifndef INFINITY",
                "#define INFINITY (__builtin_huge_valf())",
                "#endif",
                "#ifndef NAN",
                '#define NAN (__builtin_nanf("0x7fc00000"))',
                "#endif",
                "#endif",
                "",
            ]
        ),
        encoding="utf-8",
        newline="\n",
    )

    for lib_name, lib_path in (
        ("libclang_rt.osx.a", clang_rt_path),
        ("libclang_rt.ios.a", clang_rt_ios_path),
        ("libclang_rt.iossim.a", clang_rt_iossim_path),
    ):
        if lib_path is None or not lib_path.is_file():
            continue
        rt_link = darwin_lib_dir / lib_name
        safe_symlink_or_copy(lib_path, rt_link, target_is_directory=False)

    # Synthesize retagged compiler-rt archives for watchOS, tvOS, and visionOS (xros)
    from src.dyld_tbd_extractor import retag_macho_or_ar_platform

    if clang_rt_ios_path is not None and clang_rt_ios_path.is_file():
        ios_rt_bytes = clang_rt_ios_path.read_bytes()
        for plat_sys, min_v, fname in (
            ("watchos", "10.0", "libclang_rt.watchos.a"),
            ("tvos", "17.0", "libclang_rt.tvos.a"),
            ("xros", "2.0", "libclang_rt.xros.a"),
        ):
            dst_rt = darwin_lib_dir / fname
            if not dst_rt.is_file():
                dst_rt.write_bytes(
                    retag_macho_or_ar_platform(
                        ios_rt_bytes, target_platform=plat_sys, minos_version=min_v
                    )
                )
    if clang_rt_iossim_path is not None and clang_rt_iossim_path.is_file():
        sim_rt_bytes = clang_rt_iossim_path.read_bytes()
        for plat_sys, min_v, fname in (
            ("watchos-simulator", "10.0", "libclang_rt.watchossim.a"),
            ("tvos-simulator", "17.0", "libclang_rt.tvossim.a"),
            ("xros-simulator", "2.0", "libclang_rt.xrossim.a"),
        ):
            dst_rt = darwin_lib_dir / fname
            if not dst_rt.is_file():
                dst_rt.write_bytes(
                    retag_macho_or_ar_platform(
                        sim_rt_bytes, target_platform=plat_sys, minos_version=min_v
                    )
                )
    return local_res


def _render_clang_wrapper(
    *,
    arch: str,
    is_cxx: bool,
    sdk_path: Path,
    deployment_target: str,
    swift_macosx_dir: Path | None,
    clang_rt_path: Path | None,
    cxx_include_dir: Path | None,
    clang_include_dir: Path | None,
    clang_resource_dir: Path | None,
    brew_sysroot_dir: Path | None = None,
) -> str:
    compiler_var = "MACOS_CROSS_CLANGXX" if is_cxx else "MACOS_CROSS_CLANG"
    compiler_stem = "clang++" if is_cxx else "clang"
    q = shlex.quote

    lines = [
        posix_bash_shebang(),
        "set -euo pipefail",
        *_WSL_PATH_SANITIZE_LINES,
        *_LLVM_PROBE_FUNC_LINES,
        f'if [ -n "${{{compiler_var}:-}}" ]; then',
        f'  COMPILER="${{{compiler_var}}}"',
        "else",
        f'  COMPILER="$(_mc_find_llvm {compiler_stem})"',
        "fi",
        f"DEFAULT_SDK={q(str(sdk_path))}",
        'SDK="${MACOSX_SDKROOT:-$DEFAULT_SDK}"',
        f"DEFAULT_DEPLOY={q(deployment_target)}",
        'DEPLOY="${MACOSX_DEPLOYMENT_TARGET:-$DEFAULT_DEPLOY}"',
        f"SWIFT_LIB={q(str(swift_macosx_dir) if swift_macosx_dir else '')}",
        f"DEFAULT_CLANG_RT={q(str(clang_rt_path) if clang_rt_path else '')}",
        'CLANG_RT="${APPLE_CLANG_RT_OSX:-$DEFAULT_CLANG_RT}"',
        f"CXX_INC={q(str(cxx_include_dir) if (is_cxx and cxx_include_dir) else '')}",
        f"CLANG_INC={q(str(clang_include_dir) if clang_include_dir else '')}",
        f"CLANG_RES_DIR={q(str(clang_resource_dir) if clang_resource_dir else '')}",
        f"BREW_SYSROOT={q(str(brew_sysroot_dir) if brew_sysroot_dir else '')}",
        'LLVM_BIN_DIR="$(_mc_find_llvm_bin_dir)"',
        "",
        '_PROG_NAME=""',
        "_NEXT_IS_PROG=0",
        'for arg in "$@"; do',
        '  if [ "$_NEXT_IS_PROG" -eq 1 ]; then',
        '    _PROG_NAME="$arg"',
        "    _NEXT_IS_PROG=0",
        "    continue",
        "  fi",
        '  case "$arg" in',
        "    --print-prog-name|-print-prog-name)",
        "      _NEXT_IS_PROG=1 ;;",
        "    --print-prog-name=*|-print-prog-name=*)",
        '      _PROG_NAME="${arg#*=}" ;;',
        "  esac",
        "done",
        'if [ -n "$_PROG_NAME" ]; then',
        '  _MAPPED=""',
        '  case "$_PROG_NAME" in',
        '    strip) _MAPPED="$(_mc_find_llvm llvm-strip)" ;;',
        '    dsymutil) _MAPPED="$(_mc_find_llvm dsymutil)" ;;',
        '    ar) _MAPPED="$(_mc_find_llvm llvm-ar)" ;;',
        '    ranlib) _MAPPED="$(_mc_find_llvm llvm-ranlib)" ;;',
        '    lipo) _MAPPED="$(_mc_find_llvm llvm-lipo)" ;;',
        '    install_name_tool) _MAPPED="$(_mc_find_llvm llvm-install-name-tool)" ;;',
        "  esac",
        '  if [ -n "$_MAPPED" ] && command -v "$_MAPPED" >/dev/null 2>&1; then',
        '    printf \'%s\\n\' "$_MAPPED"',
        "    exit 0",
        "  fi",
        '  exec "$COMPILER" "$@"',
        "fi",
        "",
        "IS_INFO=0",
        "IS_COMPILE_ONLY=0",
        "HAS_MIN_VER=0",
        "HAS_TARGET=0",
        "HAS_SYSROOT=0",
        "HAS_CLANG_RT=0",
        'if [ "$#" -eq 1 ] && [ "$1" = "-v" ]; then',
        "  IS_INFO=1",
        "fi",
        'for arg in "$@"; do',
        '  case "$arg" in',
        "    --version|-dumpversion|-dumpmachine|-print-*|--print-*)",
        "      IS_INFO=1 ;;",
        "    -c|-E|-S|-M|-MM|-fsyntax-only)",
        "      IS_COMPILE_ONLY=1 ;;",
        "    -mmacosx-version-min=*|-mmacos-version-min=*|-mtargetos=*)",
        "      HAS_MIN_VER=1 ;;",
        "    -target|--target|--target=*)",
        "      HAS_TARGET=1 ;;",
        "    -isysroot|--sysroot|--sysroot=*)",
        "      HAS_SYSROOT=1 ;;",
        "    *libclang_rt.osx.a)",
        "      HAS_CLANG_RT=1 ;;",
        "  esac",
        "done",
        "",
        'if [ "$IS_INFO" -eq 1 ]; then',
        '  exec "$COMPILER" "$@"',
        "fi",
        "",
        "COMMON_ARGS=()",
        'if [ "$HAS_TARGET" -eq 0 ]; then',
        '  if [ "$HAS_MIN_VER" -eq 1 ]; then',
        f'    COMMON_ARGS+=("-target" "{arch}-apple-darwin")',
        "  else",
        f'    COMMON_ARGS+=("-target" "{arch}-apple-macos${{DEPLOY}}")',
        "  fi",
        "fi",
        'if [ "$HAS_SYSROOT" -eq 0 ]; then',
        '  COMMON_ARGS+=("-isysroot" "$SDK")',
        "fi",
        'COMMON_ARGS+=("-iframework" "$SDK/System/Library/Frameworks")',
        "_APPLIED_RES_DIR=0",
        'if [ -n "$CLANG_RES_DIR" ] && [ -d "$CLANG_RES_DIR/include" ]; then',
        '  if [ ! -f "$CLANG_RES_DIR/.origin_resource_dir" ] || [ "$("$COMPILER" -print-resource-dir 2>/dev/null || true)" = "$(tr -d "\r\n" < "$CLANG_RES_DIR/.origin_resource_dir")" ]; then',
        '    COMMON_ARGS+=("-resource-dir" "$CLANG_RES_DIR")',
        "    _APPLIED_RES_DIR=1",
        "  fi",
        "fi",
        'if [ -n "$CXX_INC" ] && [ -d "$CXX_INC" ]; then',
        '  COMMON_ARGS+=("-idirafter" "$CXX_INC")',
        "fi",
        'if [ -n "$CLANG_INC" ] && [ -d "$CLANG_INC" ]; then',
        '  _HOST_RES="$("$COMPILER" -print-resource-dir 2>/dev/null || true)"',
        '  if [ "$_APPLIED_RES_DIR" -eq 0 ] && { [ -z "$_HOST_RES" ] || [ ! -f "$_HOST_RES/include/stdarg.h" ]; }; then',
        '    COMMON_ARGS+=("-idirafter" "$CLANG_INC")',
        "  fi",
        "fi",
        'if [ -n "$BREW_SYSROOT" ] && [ -d "$BREW_SYSROOT/include" ]; then',
        '  COMMON_ARGS+=("-isystem" "$BREW_SYSROOT/include")',
        "fi",
        "",
        'if [ "$IS_COMPILE_ONLY" -eq 1 ]; then',
        '  exec "$COMPILER" "${COMMON_ARGS[@]}" "$@"',
        "fi",
        "",
        'LINK_ARGS=("-fuse-ld=lld")',
        'if [ -n "$LLVM_BIN_DIR" ] && [ -d "$LLVM_BIN_DIR" ]; then',
        '  LINK_ARGS+=("-B$LLVM_BIN_DIR")',
        "fi",
        'LINK_ARGS+=("-F$SDK/System/Library/Frameworks" "-L$SDK/usr/lib")',
        'if [ -n "$SWIFT_LIB" ] && [ -d "$SWIFT_LIB" ]; then',
        '  LINK_ARGS+=("-L$SWIFT_LIB")',
        "fi",
        'if [ -n "$BREW_SYSROOT" ] && [ -d "$BREW_SYSROOT/lib" ]; then',
        '  LINK_ARGS+=("-L$BREW_SYSROOT/lib")',
        "fi",
        "",
        "TAIL_ARGS=()",
        'if [ "$HAS_CLANG_RT" -eq 0 ] && [ -n "$CLANG_RT" ] && [ -f "$CLANG_RT" ]; then',
        '  TAIL_ARGS+=("-x" "none" "$CLANG_RT")',
        "fi",
        "",
        'exec "$COMPILER" "${COMMON_ARGS[@]}" "${LINK_ARGS[@]}" "$@" "${TAIL_ARGS[@]}"',
        "",
    ]
    return "\n".join(lines)


def _render_ld64_wrapper(
    *,
    sdk_path: Path,
    swift_macosx_dir: Path | None,
    clang_rt_path: Path | None,
    brew_sysroot_arm64: Path | None = None,
    brew_sysroot_x64: Path | None = None,
    lld_supports_threads: bool = False,
    lld_supports_thinlto_jobs: bool = False,
    lld_threads: int = 0,
) -> str:
    q = shlex.quote
    eff_threads = lld_threads if lld_threads > 0 else max(1, min(os.cpu_count() or 4, 16))
    lines = [
        posix_bash_shebang(),
        "set -euo pipefail",
        *_WSL_PATH_SANITIZE_LINES,
        *_LLVM_PROBE_FUNC_LINES,
        'if [ -n "${MACOS_CROSS_LD64:-}" ]; then',
        '  LINKER="${MACOS_CROSS_LD64}"',
        "else",
        '  LINKER="$(_mc_find_llvm ld64.lld)"',
        "fi",
        f"DEFAULT_SDK={q(str(sdk_path))}",
        'SDK="${MACOSX_SDKROOT:-$DEFAULT_SDK}"',
        f"SWIFT_LIB={q(str(swift_macosx_dir) if swift_macosx_dir else '')}",
        f"DEFAULT_CLANG_RT={q(str(clang_rt_path) if clang_rt_path else '')}",
        'CLANG_RT="${APPLE_CLANG_RT_OSX:-$DEFAULT_CLANG_RT}"',
        f"BREW_ARM64={q(str(brew_sysroot_arm64) if brew_sysroot_arm64 else '')}",
        f"BREW_X64={q(str(brew_sysroot_x64) if brew_sysroot_x64 else '')}",
        f"LLD_SUP_THREADS={1 if lld_supports_threads else 0}",
        f"LLD_SUP_THINLTO={1 if lld_supports_thinlto_jobs else 0}",
        f"LLD_THREADS={eff_threads}",
        "",
        "HAS_SYSROOT=0",
        "HAS_THREADS=0",
        "HAS_THINLTO=0",
        "IS_PROBE_OR_R=0",
        'TARGET_ARCH=""',
        "_NEXT_ARCH=0",
        'for arg in "$@"; do',
        '  if [ "$_NEXT_ARCH" -eq 1 ]; then',
        '    TARGET_ARCH="$arg"',
        "    _NEXT_ARCH=0",
        "    continue",
        "  fi",
        '  case "$arg" in',
        "    -syslibroot) HAS_SYSROOT=1 ;;",
        "    -arch) _NEXT_ARCH=1 ;;",
        "    --threads|--threads=*) HAS_THREADS=1 ;;",
        "    --thinlto-jobs|--thinlto-jobs=*) HAS_THINLTO=1 ;;",
        "    -r|--version|-v|-V|--help|-h) IS_PROBE_OR_R=1 ;;",
        "  esac",
        "done",
        "",
        "EXTRA_ARGS=()",
        'if [ "$IS_PROBE_OR_R" -eq 0 ] && [ "${APPLE_CROSS_DISABLE_LLD_THREADS:-0}" != "1" ]; then',
        '  if [ "$LLD_SUP_THREADS" -eq 1 ] && [ "$HAS_THREADS" -eq 0 ]; then',
        '    EXTRA_ARGS+=("--threads=${LLD_THREADS}")',
        "  fi",
        '  if [ "$LLD_SUP_THINLTO" -eq 1 ] && [ "$HAS_THINLTO" -eq 0 ]; then',
        '    EXTRA_ARGS+=("--thinlto-jobs=${LLD_THREADS}")',
        "  fi",
        "fi",
        'if [ "$HAS_SYSROOT" -eq 0 ]; then',
        '  EXTRA_ARGS+=("-syslibroot" "$SDK")',
        "fi",
        'EXTRA_ARGS+=("-F$SDK/System/Library/Frameworks" "-L$SDK/usr/lib")',
        'if [ -n "$SWIFT_LIB" ] && [ -d "$SWIFT_LIB" ]; then',
        '  EXTRA_ARGS+=("-L$SWIFT_LIB")',
        "fi",
        'if [ "$TARGET_ARCH" = "x86_64" ] && [ -n "$BREW_X64" ] && [ -d "$BREW_X64/lib" ]; then',
        '  EXTRA_ARGS+=("-L$BREW_X64/lib")',
        'elif [ -n "$BREW_ARM64" ] && [ -d "$BREW_ARM64/lib" ]; then',
        '  EXTRA_ARGS+=("-L$BREW_ARM64/lib")',
        "fi",
        "",
        "TAIL_ARGS=()",
        'if [ -n "$CLANG_RT" ] && [ -f "$CLANG_RT" ]; then',
        '  TAIL_ARGS+=("$CLANG_RT")',
        "fi",
        "",
        'exec "$LINKER" "${EXTRA_ARGS[@]}" "$@" "${TAIL_ARGS[@]}"',
        "",
    ]
    return "\n".join(lines)


def _create_go_helper_bin(work_dir: Path) -> Path:
    """Create a Go-private helper dir exposing `strip -> llvm-strip` (21->18) for Go CGO."""
    go_bin_dir = work_dir / "go-bin"
    go_bin_dir.mkdir(parents=True, exist_ok=True)
    resolved_strip = find_llvm_tool("llvm-strip") or "llvm-strip-18"
    strip_wrapper = go_bin_dir / "strip"
    strip_wrapper.write_text(
        "\n".join(
            [
                posix_bash_shebang(),
                "set -euo pipefail",
                *_LLVM_PROBE_FUNC_LINES,
                f"DEFAULT_STRIP={shlex.quote(resolved_strip)}",
                'if [ -n "${MACOS_CROSS_LLVM_STRIP:-}" ]; then',
                '  STRIP_BIN="${MACOS_CROSS_LLVM_STRIP}"',
                'elif command -v "$DEFAULT_STRIP" >/dev/null 2>&1; then',
                '  STRIP_BIN="$DEFAULT_STRIP"',
                "else",
                '  STRIP_BIN="$(_mc_find_llvm llvm-strip)"',
                "fi",
                'exec "$STRIP_BIN" "$@"',
                "",
            ]
        ),
        encoding="utf-8",
        newline="\n",
    )
    ensure_executable([strip_wrapper])
    return go_bin_dir


def _render_go_wrapper(
    *,
    goarch: str,
    cc_wrapper: Path,
    cxx_wrapper: Path,
    sdk_path: Path,
    deployment_target: str,
    swift_macosx_dir: Path | None,
    go_bin_dir: Path,
) -> str:
    q = shlex.quote
    cgo_cflags = (
        f"-isysroot {sdk_path} "
        f"-mmacosx-version-min={deployment_target} "
        f"-iframework {sdk_path / 'System' / 'Library' / 'Frameworks'} "
        "-Wno-overriding-option"
    )
    cgo_ldflags_parts = [
        f"-isysroot {sdk_path}",
        f"-mmacosx-version-min={deployment_target}",
        f"-F{sdk_path / 'System' / 'Library' / 'Frameworks'}",
        f"-L{sdk_path / 'usr' / 'lib'}",
        "-Wno-overriding-option",
    ]
    if swift_macosx_dir and swift_macosx_dir.is_dir():
        cgo_ldflags_parts.append(f"-L{swift_macosx_dir}")
    cgo_ldflags = " ".join(cgo_ldflags_parts)

    lines = [
        posix_bash_shebang(),
        "set -euo pipefail",
        *_WSL_PATH_SANITIZE_LINES,
        f"GO_HELPER_BIN={q(str(go_bin_dir))}",
        'export PATH="${GO_HELPER_BIN}:${PATH:-}"',
        "export GOOS=darwin",
        f"export GOARCH={goarch}",
        "export CGO_ENABLED=1",
        f"export CC={q(str(cc_wrapper))}",
        f"export CXX={q(str(cxx_wrapper))}",
        f"DEFAULT_DEPLOY={q(deployment_target)}",
        'export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-$DEFAULT_DEPLOY}"',
        f"EXTRA_CGO_CFLAGS={q(cgo_cflags)}",
        f"EXTRA_CGO_LDFLAGS={q(cgo_ldflags)}",
        'export CGO_CFLAGS="${CGO_CFLAGS:+$CGO_CFLAGS }${EXTRA_CGO_CFLAGS}"',
        'export CGO_CXXFLAGS="${CGO_CXXFLAGS:+$CGO_CXXFLAGS }${EXTRA_CGO_CFLAGS}"',
        'export CGO_LDFLAGS="${CGO_LDFLAGS:+$CGO_LDFLAGS }${EXTRA_CGO_LDFLAGS}"',
        "",
        "# Go's darwin machoCombineDwarf appends LC_SEGMENT_64(__DWARF) after LC_SEGMENT_64(__LINKEDIT)",
        "# in the load commands table, causing rcodesign to fail with '__LINKEDIT isn't final Mach-O segment'.",
        "# Ensure -w is present in -ldflags on link subcommands so __LINKEDIT stays the final segment.",
        'if [ "${MACOS_CROSS_GO_KEEP_DWARF:-0}" = "1" ] || [ "$#" -eq 0 ]; then',
        '  exec go "$@"',
        "fi",
        'SUBCMD="$1"',
        'case "$SUBCMD" in',
        "  build|install|run|test)",
        "    shift",
        "    _GO_IS_WIN=0",
        '    case "$(uname -s 2>/dev/null || echo "${OS:-}")" in MINGW*|MSYS*|CYGWIN*|Windows_NT) _GO_IS_WIN=1 ;; esac',
        "    NEW_ARGS=()",
        "    FOUND_LDFLAGS=0",
        "    END_OF_FLAGS=0",
        '    while [ "$#" -gt 0 ]; do',
        '      arg="$1"',
        "      shift",
        '      if [ "$END_OF_FLAGS" -eq 1 ]; then',
        '        NEW_ARGS+=("$arg")',
        "        continue",
        "      fi",
        '      case "$arg" in',
        "        --)",
        "          END_OF_FLAGS=1",
        '          NEW_ARGS+=("$arg") ;;',
        "        -ldflags=*|--ldflags=*)",
        "          FOUND_LDFLAGS=1",
        '          flag_key="${arg%%=*}"',
        '          flag_val="${arg#*=}"',
        '          case " $flag_val " in *" -w "*) ;; *) flag_val="${flag_val:+${flag_val} }-w" ;; esac',
        '          if [ "$_GO_IS_WIN" -eq 1 ]; then case " $flag_val " in *" -B "*|*" -B="*) ;; *) flag_val="${flag_val:+${flag_val} }-B none" ;; esac; fi',
        '          NEW_ARGS+=("${flag_key}=${flag_val}") ;;',
        "        -ldflags|--ldflags)",
        "          FOUND_LDFLAGS=1",
        '          if [ "$#" -gt 0 ]; then',
        '            flag_val="$1"',
        "            shift",
        '            case " $flag_val " in *" -w "*) ;; *) flag_val="${flag_val:+${flag_val} }-w" ;; esac',
        '            if [ "$_GO_IS_WIN" -eq 1 ]; then case " $flag_val " in *" -B "*|*" -B="*) ;; *) flag_val="${flag_val:+${flag_val} }-B none" ;; esac; fi',
        '            NEW_ARGS+=("$arg" "$flag_val")',
        "          else",
        '            NEW_ARGS+=("$arg")',
        "          fi ;;",
        "        *)",
        '          NEW_ARGS+=("$arg") ;;',
        "      esac",
        "    done",
        '    if [ "$FOUND_LDFLAGS" -eq 0 ]; then',
        '      if [ "$_GO_IS_WIN" -eq 1 ]; then _GO_WFLAGS="-w -B none"; else _GO_WFLAGS="-w"; fi',
        '      exec go "$SUBCMD" "-ldflags=${_GO_WFLAGS}" "${NEW_ARGS[@]}"',
        "    else",
        '      exec go "$SUBCMD" "${NEW_ARGS[@]}"',
        "    fi ;;",
        "  *)",
        '    exec go "$@" ;;',
        "esac",
        "",
    ]
    return "\n".join(lines)


def _darwin_kernel_version(deployment_target: str) -> str:
    """Map macOS deployment target (e.g. '13.0', '15.0', '26.0') to Darwin kernel version."""
    parts = deployment_target.strip().split(".")
    try:
        major = int(parts[0])
    except (ValueError, IndexError):
        major = 13
    if major >= 26:
        darwin_major = major - 1
    elif major >= 11:
        darwin_major = major + 9
    else:
        darwin_major = 22
    return f"{darwin_major}.0.0"


def _render_cmake_darwin_rules() -> str:
    """Render CMake user make rules override loaded after Platform/Darwin.cmake."""
    return "\n".join(
        [
            "# Auto-generated CMake Darwin rules override (loaded via CMAKE_USER_MAKE_RULES_OVERRIDE)",
            "# Ensures @rpath works when cross-compiling from Linux (where sw_vers is absent).",
            'set(CMAKE_SHARED_LIBRARY_RUNTIME_C_FLAG "-Wl,-rpath,")',
            'set(CMAKE_SHARED_LIBRARY_RUNTIME_C_FLAG_SEP "")',
            'set(CMAKE_SHARED_LIBRARY_RUNTIME_CXX_FLAG "-Wl,-rpath,")',
            'set(CMAKE_SHARED_LIBRARY_RUNTIME_CXX_FLAG_SEP "")',
            'set(CMAKE_SHARED_LIBRARY_RUNTIME_OBJC_FLAG "-Wl,-rpath,")',
            'set(CMAKE_SHARED_LIBRARY_RUNTIME_OBJC_FLAG_SEP "")',
            'set(CMAKE_SHARED_LIBRARY_RUNTIME_OBJCXX_FLAG "-Wl,-rpath,")',
            'set(CMAKE_SHARED_LIBRARY_RUNTIME_OBJCXX_FLAG_SEP "")',
            "if(NOT DEFINED CMAKE_MACOSX_RPATH)",
            "  set(CMAKE_MACOSX_RPATH ON)",
            "endif()",
            "",
        ]
    )


def _resolve_llvm_or_staged(stem: str, bin_dir: Path | None = None) -> str:
    found = find_llvm_tool(stem)
    if found:
        return found
    if bin_dir is not None:
        cand = bin_dir / (f"{stem}.exe" if os.name == "nt" else stem)
        if cand.is_file():
            return str(cand)
    if os.name == "nt":
        from src.host_adapter import discover_windows_tools

        wt = discover_windows_tools()
        if stem in wt:
            return wt[stem]
        return f"{stem}.exe"
    return f"{stem}-18"


_HARMONYOS_CMAKE_BREW_ISOLATION_LINES: tuple[str, ...] = (
    'if(CMAKE_HOST_SYSTEM_NAME MATCHES "HarmonyOS|OpenHarmony")',
    '  set(CMAKE_HOST_SYSTEM_NAME "Linux")',
    "endif()",
    "# Isolate HarmonyOS Harmonybrew host prefix so Platform/Darwin.cmake never pulls ohos-musl paths or hangs on zsh brew",
    'if(CMAKE_HOST_SYSTEM_NAME MATCHES "HarmonyOS|OpenHarmony" OR DEFINED ENV{APPLE_CROSS_HARMONYOS} OR DEFINED ENV{HARMONYBREW_PREFIX})',
    '  set(HOMEBREW_PREFIX "" CACHE PATH "" FORCE)',
    '  set(BREW_EXECUTABLE "BREW_EXECUTABLE-NOTFOUND" CACHE FILEPATH "" FORCE)',
    "  set(CMAKE_FIND_USE_SYSTEM_ENVIRONMENT_PATH OFF)",
    '  list(APPEND CMAKE_IGNORE_PREFIX_PATH "/storage/Users/currentUser/.harmonybrew")',
    '  list(APPEND CMAKE_SYSTEM_IGNORE_PREFIX_PATH "/storage/Users/currentUser/.harmonybrew")',
    '  if(DEFINED ENV{HARMONYBREW_PREFIX} AND NOT "$ENV{HARMONYBREW_PREFIX}" STREQUAL "")',
    '    list(APPEND CMAKE_IGNORE_PREFIX_PATH "$ENV{HARMONYBREW_PREFIX}")',
    '    list(APPEND CMAKE_SYSTEM_IGNORE_PREFIX_PATH "$ENV{HARMONYBREW_PREFIX}")',
    "  endif()",
    '  if(DEFINED ENV{APPLE_CROSS_HARMONYBREW_ROOT} AND NOT "$ENV{APPLE_CROSS_HARMONYBREW_ROOT}" STREQUAL "")',
    '    list(APPEND CMAKE_IGNORE_PREFIX_PATH "$ENV{APPLE_CROSS_HARMONYBREW_ROOT}")',
    '    list(APPEND CMAKE_SYSTEM_IGNORE_PREFIX_PATH "$ENV{APPLE_CROSS_HARMONYBREW_ROOT}")',
    "  endif()",
    "endif()",
)


def _install_harmonyos_brew_isolation_shim(bin_dir: Path) -> Path:
    """Install a no-op `brew` shim in `bin_dir` on HarmonyOS so CMake `Platform/Darwin.cmake` never hangs on zsh `brew --prefix`."""
    shim = bin_dir / "brew"
    shim.write_text(
        "\n".join(
            [
                posix_bash_shebang(),
                "# Auto-generated HarmonyOS Apple cross-compile isolation shim.",
                "# Prevents CMake Platform/Darwin.cmake `brew --prefix` from invoking Harmonybrew zsh or polluting Darwin search paths.",
                "exit 1",
                "",
            ]
        ),
        encoding="utf-8",
        newline="\n",
    )
    ensure_executable([shim])
    return shim


def _render_cmake_toolchain(
    *,
    arch: str,
    cc_wrapper: Path,
    cxx_wrapper: Path,
    sdk_path: Path,
    deployment_target: str,
    brew_sysroot_dir: Path | None = None,
    rules_override_path: Path | None = None,
    bin_dir: Path | None = None,
) -> str:
    llvm_ar = _resolve_llvm_or_staged("llvm-ar", bin_dir)
    llvm_ranlib = _resolve_llvm_or_staged("llvm-ranlib", bin_dir)
    llvm_strip = _resolve_llvm_or_staged("llvm-strip", bin_dir)
    llvm_install_name_tool = _resolve_llvm_or_staged("llvm-install-name-tool", bin_dir)
    triple = f"{arch}-apple-darwin"
    darwin_ver = _darwin_kernel_version(deployment_target)

    def _cmake_path(val: str | Path) -> str:
        return str(val).replace("\\", "/")

    find_roots = [_cmake_path(sdk_path)]
    extra_lines: list[str] = []
    if brew_sysroot_dir is not None:
        brew_posix = _cmake_path(brew_sysroot_dir)
        find_roots.append(brew_posix)
        extra_lines.append(f'list(APPEND CMAKE_PREFIX_PATH "{brew_posix}")')

    rules_lines: list[str] = []
    if rules_override_path is not None:
        rules_posix = _cmake_path(rules_override_path)
        rules_lines = [
            f'set(CMAKE_USER_MAKE_RULES_OVERRIDE "{rules_posix}" CACHE FILEPATH "" FORCE)',
            f'set(CMAKE_USER_MAKE_RULES_OVERRIDE_C "{rules_posix}" CACHE FILEPATH "" FORCE)',
            f'set(CMAKE_USER_MAKE_RULES_OVERRIDE_CXX "{rules_posix}" CACHE FILEPATH "" FORCE)',
            f'set(CMAKE_USER_MAKE_RULES_OVERRIDE_OBJC "{rules_posix}" CACHE FILEPATH "" FORCE)',
            f'set(CMAKE_USER_MAKE_RULES_OVERRIDE_OBJCXX "{rules_posix}" CACHE FILEPATH "" FORCE)',
            "",
        ]

    roots_str = " ".join(f'"{r}"' for r in find_roots)
    return "\n".join(
        [
            f"# Auto-generated CMake toolchain file for macOS ({arch})",
            *_HARMONYOS_CMAKE_BREW_ISOLATION_LINES,
            "set(CMAKE_SYSTEM_NAME Darwin)",
            f"set(CMAKE_SYSTEM_VERSION {darwin_ver})",
            f"set(CMAKE_SYSTEM_PROCESSOR {arch})",
            f'set(CMAKE_OSX_ARCHITECTURES "{arch}" CACHE STRING "" FORCE)',
            f'set(CMAKE_OSX_DEPLOYMENT_TARGET "{deployment_target}" CACHE STRING "" FORCE)',
            f'set(CMAKE_OSX_SYSROOT "{_cmake_path(sdk_path)}" CACHE PATH "" FORCE)',
            "",
            *rules_lines,
            "# Ensure @rpath works on Linux 6.x hosts and OBJC-only projects without enabling C",
            'set(CMAKE_SHARED_LIBRARY_RUNTIME_C_FLAG "-Wl,-rpath," CACHE STRING "" FORCE)',
            'set(CMAKE_SHARED_LIBRARY_RUNTIME_C_FLAG_SEP "" CACHE STRING "" FORCE)',
            'set(CMAKE_SHARED_LIBRARY_RUNTIME_CXX_FLAG "-Wl,-rpath," CACHE STRING "" FORCE)',
            'set(CMAKE_SHARED_LIBRARY_RUNTIME_CXX_FLAG_SEP "" CACHE STRING "" FORCE)',
            'set(CMAKE_SHARED_LIBRARY_RUNTIME_OBJC_FLAG "-Wl,-rpath," CACHE STRING "" FORCE)',
            'set(CMAKE_SHARED_LIBRARY_RUNTIME_OBJC_FLAG_SEP "" CACHE STRING "" FORCE)',
            'set(CMAKE_SHARED_LIBRARY_RUNTIME_OBJCXX_FLAG "-Wl,-rpath," CACHE STRING "" FORCE)',
            'set(CMAKE_SHARED_LIBRARY_RUNTIME_OBJCXX_FLAG_SEP "" CACHE STRING "" FORCE)',
            "",
            f'set(CMAKE_C_COMPILER "{_cmake_path(cc_wrapper)}")',
            f'set(CMAKE_CXX_COMPILER "{_cmake_path(cxx_wrapper)}")',
            f'set(CMAKE_OBJC_COMPILER "{_cmake_path(cc_wrapper)}")',
            f'set(CMAKE_OBJCXX_COMPILER "{_cmake_path(cxx_wrapper)}")',
            f'set(CMAKE_C_COMPILER_TARGET "{triple}")',
            f'set(CMAKE_CXX_COMPILER_TARGET "{triple}")',
            f'set(CMAKE_OBJC_COMPILER_TARGET "{triple}")',
            f'set(CMAKE_OBJCXX_COMPILER_TARGET "{triple}")',
            "",
            f'set(CMAKE_AR "{_cmake_path(llvm_ar)}" CACHE FILEPATH "" FORCE)',
            f'set(CMAKE_RANLIB "{_cmake_path(llvm_ranlib)}" CACHE FILEPATH "" FORCE)',
            f'set(CMAKE_STRIP "{_cmake_path(llvm_strip)}" CACHE FILEPATH "" FORCE)',
            f'set(CMAKE_INSTALL_NAME_TOOL "{_cmake_path(llvm_install_name_tool)}" CACHE FILEPATH "" FORCE)',
            "",
            f"set(CMAKE_FIND_ROOT_PATH {roots_str})",
            *extra_lines,
            "set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)",
            "set(CMAKE_FIND_ROOT_PATH_MODE_LIBRARY ONLY)",
            "set(CMAKE_FIND_ROOT_PATH_MODE_INCLUDE ONLY)",
            "set(CMAKE_FIND_ROOT_PATH_MODE_PACKAGE ONLY)",
            "",
        ]
    )


def _render_meson_cross_file(
    *,
    arch: str,
    cc_wrapper: Path,
    cxx_wrapper: Path,
    sdk_path: Path,
    brew_sysroot_dir: Path | None = None,
    bin_dir: Path | None = None,
) -> str:
    llvm_ar = _resolve_llvm_or_staged("llvm-ar", bin_dir)
    llvm_strip = _resolve_llvm_or_staged("llvm-strip", bin_dir)
    pkgconfig = which_linux_tool("pkg-config") or "pkg-config"
    cpu_family = "aarch64" if arch == "arm64" else "x86_64"
    cpu = "arm64" if arch == "arm64" else "x86_64"

    def _ini_str(val: str | Path) -> str:
        escaped = str(val).replace("\\", "/").replace("'", "\\'")
        return f"'{escaped}'"

    prop_lines = [
        "needs_exe_wrapper = true",
    ]
    if brew_sysroot_dir is not None:
        # Omit sys_root when brew_sysroot_dir is active so Meson does not pass
        # PKG_CONFIG_SYSROOT_DIR=<sdk_path> and double-prefix relocated .pc paths.
        pc_dirs = [
            str(d).replace("\\", "/")
            for d in (
                brew_sysroot_dir / "lib" / "pkgconfig",
                brew_sysroot_dir / "share" / "pkgconfig",
            )
            if d.is_dir()
        ]
        if not pc_dirs:
            pc_dirs = [str(brew_sysroot_dir / "lib" / "pkgconfig").replace("\\", "/")]
        prop_lines.append(f"pkg_config_libdir = {_ini_str(':'.join(pc_dirs))}")
        prop_lines.append(f"cmake_prefix_path = [{_ini_str(brew_sysroot_dir)}]")
    else:
        prop_lines.append(f"sys_root = {_ini_str(sdk_path)}")

    return "\n".join(
        [
            f"# Auto-generated Meson cross file for macOS ({arch})",
            "[binaries]",
            f"c = {_ini_str(cc_wrapper)}",
            f"cpp = {_ini_str(cxx_wrapper)}",
            f"objc = {_ini_str(cc_wrapper)}",
            f"objcpp = {_ini_str(cxx_wrapper)}",
            f"ar = {_ini_str(llvm_ar)}",
            f"strip = {_ini_str(llvm_strip)}",
            f"pkgconfig = {_ini_str(pkgconfig)}",
            "",
            "[properties]",
            *prop_lines,
            "",
            "[host_machine]",
            "system = 'darwin'",
            f"cpu_family = '{cpu_family}'",
            f"cpu = '{cpu}'",
            "endian = 'little'",
            "",
        ]
    )


def _render_codesign_shim_wrapper() -> str:
    repo_root = Path(__file__).resolve().parent.parent
    q = shlex.quote
    lines = [
        posix_bash_shebang(),
        "set -euo pipefail",
        *_WSL_PATH_SANITIZE_LINES,
        f"REPO_ROOT={q(str(repo_root))}",
        'if [ -n "${PYTHONPATH:-}" ]; then',
        '  export PYTHONPATH="${REPO_ROOT}:${PYTHONPATH}"',
        "else",
        '  export PYTHONPATH="${REPO_ROOT}"',
        "fi",
        'PYTHON_BIN="${MACOS_CROSS_PYTHON:-}"',
        'if [ -z "$PYTHON_BIN" ]; then',
        '  if command -v python3 >/dev/null 2>&1 && python3 --version >/dev/null 2>&1; then',
        '    PYTHON_BIN="python3"',
        "  else",
        '    PYTHON_BIN="python"',
        "  fi",
        "fi",
        'exec "$PYTHON_BIN" -m src.codesign_shim "$@"',
        "",
    ]
    return "\n".join(lines)


def _create_llvm_tool_symlinks(bin_dir: Path) -> None:
    """Ensure unversioned LLVM tool names (ld64.lld, llvm-lipo, etc.) exist in bin_dir."""
    import shutil
    from src.host_adapter import discover_windows_tools, safe_symlink_or_copy

    stems = (
        "ld64.lld",
        "llvm-ar",
        "llvm-ranlib",
        "llvm-strip",
        "llvm-lipo",
        "llvm-install-name-tool",
        "dsymutil",
    )
    if os.name == "nt":
        win_tools = discover_windows_tools()
        multicall_fallbacks = {
            "ld64.lld": ("ld.lld", "lld"),
            "llvm-strip": ("llvm-objcopy",),
            "llvm-install-name-tool": ("llvm-objcopy",),
            "llvm-ranlib": ("llvm-ar",),
        }
        for stem in stems:
            cands: list[str] = []
            for probe_stem in (stem, *multicall_fallbacks.get(stem, ())):
                for hit in (find_llvm_tool(probe_stem), win_tools.get(probe_stem)):
                    if not hit:
                        continue
                    hp = Path(hit)
                    if not hp.is_file():
                        continue
                    inner = hp.parent / f"{hp.stem}-bin" / hp.name
                    eff = str(inner) if inner.is_file() else str(hp)
                    if eff not in cands:
                        cands.append(eff)
            target = cands[0] if cands else None
            if not target:
                continue
            dst_exe = bin_dir / f"{stem}.exe"
            if not dst_exe.exists():
                try:
                    shutil.copy2(target, dst_exe)
                except OSError:
                    pass
        return

    for stem in stems:
        target = find_llvm_tool(stem)
        if not target:
            continue
        link_path = bin_dir / stem
        if not link_path.exists() and not link_path.is_symlink():
            safe_symlink_or_copy(Path(target), link_path, target_is_directory=False)


def _create_ios_ld_bin_dir(work_dir: Path) -> Path:
    """Create a shim dir exposing `ld64.lld` -> `src/ld64_wrapper.py` for zero-warning iOS links."""
    ios_ld_dir = work_dir / "ios-ld-bin"
    ios_ld_dir.mkdir(parents=True, exist_ok=True)
    wrapper_py = Path(__file__).resolve().parent / "ld64_wrapper.py"
    shim = ios_ld_dir / "ld64.lld"
    shim.write_text(
        "\n".join(
            [
                posix_bash_shebang(),
                "set -euo pipefail",
                *_WSL_PATH_SANITIZE_LINES,
                'PYTHON_BIN="${MACOS_CROSS_PYTHON:-}"',
                'if [ -z "$PYTHON_BIN" ]; then',
                '  if command -v python3 >/dev/null 2>&1 && python3 --version >/dev/null 2>&1; then',
                '    PYTHON_BIN="python3"',
                "  else",
                '    PYTHON_BIN="python"',
                "  fi",
                "fi",
                f'exec "$PYTHON_BIN" {shlex.quote(str(wrapper_py))} "$@"',
                "",
            ]
        ),
        encoding="utf-8",
        newline="\n",
    )
    from src.host_adapter import detect_host_environment, write_windows_native_wrapper_bundle

    ensure_executable([shim])
    host = detect_host_environment()
    if host.is_windows or (
        os.environ.get("APPLE_CROSS_EMIT_WINDOWS_SHIMS", "").strip().lower() in ("1", "true", "yes")
    ):
        write_windows_native_wrapper_bundle(
            bin_dir=ios_ld_dir,
            stem="ld64.lld",
            driver_config={"mode": "ld64-wrapper"},
        )
    return ios_ld_dir


def _render_ios_clang_wrapper(
    *,
    is_cxx: bool,
    is_sim: bool,
    sdk_path: Path,
    ios_deployment_target: str,
    clang_rt_path: Path | None,
    cxx_include_dir: Path | None,
    clang_include_dir: Path | None,
    clang_resource_dir: Path | None,
    ios_ld_bin_dir: Path,
    llvm_sys: str = "ios",
    sdk_env_var_override: str = "",
    deploy_env_var_override: str = "",
    rt_env_var_override: str = "",
) -> str:
    compiler_var = "MACOS_CROSS_CLANGXX" if is_cxx else "MACOS_CROSS_CLANG"
    compiler_stem = "clang++" if is_cxx else "clang"
    sdk_env_var = sdk_env_var_override or ("IPHONESIMULATOR_SDKROOT" if is_sim else "IPHONEOS_SDKROOT")
    deploy_env_var = deploy_env_var_override or "IPHONEOS_DEPLOYMENT_TARGET"
    rt_env_var = rt_env_var_override or ("APPLE_CLANG_RT_IOSSIM" if is_sim else "APPLE_CLANG_RT_IOS")
    triple_suffix = "-simulator" if is_sim else ""
    q = shlex.quote
    lines = [
        posix_bash_shebang(),
        "set -euo pipefail",
        *_WSL_PATH_SANITIZE_LINES,
        *_LLVM_PROBE_FUNC_LINES,
        f'if [ -n "${{{compiler_var}:-}}" ]; then',
        f'  COMPILER="${{{compiler_var}}}"',
        "else",
        f'  COMPILER="$(_mc_find_llvm {compiler_stem})"',
        "fi",
        f"DEFAULT_SDK={q(str(sdk_path))}",
        f'SDK="${{{sdk_env_var}:-$DEFAULT_SDK}}"',
        f"DEFAULT_DEPLOY={q(ios_deployment_target)}",
        f'DEPLOY="${{{deploy_env_var}:-$DEFAULT_DEPLOY}}"',
        f"DEFAULT_CLANG_RT={q(str(clang_rt_path) if clang_rt_path else '')}",
        f'CLANG_RT="${{{rt_env_var}:-$DEFAULT_CLANG_RT}}"',
        f"CXX_INC={q(str(cxx_include_dir) if (is_cxx and cxx_include_dir) else '')}",
        f"CLANG_INC={q(str(clang_include_dir) if clang_include_dir else '')}",
        f"CLANG_RES_DIR={q(str(clang_resource_dir) if clang_resource_dir else '')}",
        f"IOS_LD_BIN_DIR={q(str(ios_ld_bin_dir))}",
        f"XCFW_RESOLVER_PY={q(str(Path(__file__).resolve().parent / 'xcframework_resolver.py'))}",
        'PYTHON_BIN="${APPLE_CROSS_PYTHON:-${MACOS_CROSS_PYTHON:-}}"',
        'if [ -z "$PYTHON_BIN" ]; then',
        '  if command -v python3 >/dev/null 2>&1 && python3 --version >/dev/null 2>&1; then PYTHON_BIN="python3"; else PYTHON_BIN="python"; fi',
        "fi",
        "",
        "IS_INFO=0",
        "IS_COMPILE_ONLY=0",
        "HAS_TARGET=0",
        "HAS_SYSROOT=0",
        "HAS_CLANG_RT=0",
        'if [ "$#" -eq 1 ] && [ "$1" = "-v" ]; then IS_INFO=1; fi',
        "EXPANDED_ARGS=()",
        "EXPECT_XCFW=0",
        "EXPECT_ISYSROOT=0",
        'for arg in "$@"; do',
        '  if [ "$EXPECT_ISYSROOT" -eq 1 ]; then',
        "    EXPECT_ISYSROOT=0",
        '    case "$arg" in',
        '      *MacOSX*.sdk|*MacOSX*.sdk/) EXPANDED_ARGS+=("$SDK") ;;',
        '      *) EXPANDED_ARGS+=("$arg") ;;',
        "    esac",
        "    continue",
        "  fi",
        '  if [ "$EXPECT_XCFW" -eq 1 ]; then',
        "    EXPECT_XCFW=0",
        f'    while IFS= read -r _xf_line; do if [ -n "$_xf_line" ]; then EXPANDED_ARGS+=("$_xf_line"); fi; done < <("$PYTHON_BIN" "$XCFW_RESOLVER_PY" "$arg" --platform {llvm_sys} --arch arm64 {"--simulator" if is_sim else ""} --clang-flags)',
        "    continue",
        "  fi",
        '  case "$arg" in',
        "    -xcframework)",
        "      EXPECT_XCFW=1 ; continue ;;",
        "    --version|-dumpversion|-dumpmachine|-print-*|--print-*)",
        "      IS_INFO=1 ;;",
        "    -c|-E|-S|-M|-MM|-fsyntax-only)",
        "      IS_COMPILE_ONLY=1 ;;",
        "    -target|--target|--target=*)",
        "      HAS_TARGET=1 ;;",
        "    -isysroot)",
        '      HAS_SYSROOT=1 ; EXPECT_ISYSROOT=1 ; EXPANDED_ARGS+=("$arg") ; continue ;;',
        "    --sysroot|--sysroot=*)",
        "      HAS_SYSROOT=1 ;;",
        "    *libclang_rt.*.a)",
        "      HAS_CLANG_RT=1 ;;",
        "  esac",
        '  EXPANDED_ARGS+=("$arg")',
        "done",
        'if [ "$IS_INFO" -eq 1 ]; then exec "$COMPILER" "$@"; fi',
        "",
        "COMMON_ARGS=()",
        'if [ "$HAS_TARGET" -eq 0 ]; then',
        f'  COMMON_ARGS+=("-target" "arm64-apple-{llvm_sys}${{DEPLOY}}{triple_suffix}")',
        "fi",
        'if [ "$HAS_SYSROOT" -eq 0 ]; then',
        '  COMMON_ARGS+=("-isysroot" "$SDK")',
        "fi",
        'COMMON_ARGS+=("-iframework" "$SDK/System/Library/Frameworks")',
        "_APPLIED_RES_DIR=0",
        'if [ -n "$CLANG_RES_DIR" ] && [ -d "$CLANG_RES_DIR/include" ]; then',
        '  if [ ! -f "$CLANG_RES_DIR/.origin_resource_dir" ] || [ "$("$COMPILER" -print-resource-dir 2>/dev/null || true)" = "$(tr -d "\r\n" < "$CLANG_RES_DIR/.origin_resource_dir")" ]; then',
        '    COMMON_ARGS+=("-resource-dir" "$CLANG_RES_DIR")',
        "    _APPLIED_RES_DIR=1",
        "  fi",
        "fi",
        'if [ -n "$CXX_INC" ] && [ -d "$CXX_INC" ]; then',
        '  COMMON_ARGS+=("-idirafter" "$CXX_INC")',
        "fi",
        'if [ -n "$CLANG_INC" ] && [ -d "$CLANG_INC" ]; then',
        '  _HOST_RES="$("$COMPILER" -print-resource-dir 2>/dev/null || true)"',
        '  if [ "$_APPLIED_RES_DIR" -eq 0 ] && { [ -z "$_HOST_RES" ] || [ ! -f "$_HOST_RES/include/stdarg.h" ]; }; then',
        '    COMMON_ARGS+=("-idirafter" "$CLANG_INC")',
        "  fi",
        "fi",
        'if [ "$IS_COMPILE_ONLY" -eq 1 ]; then',
        '  exec "$COMPILER" "${COMMON_ARGS[@]}" "${EXPANDED_ARGS[@]}"',
        "fi",
        "",
        'LINK_ARGS=("-fuse-ld=lld" "-B$IOS_LD_BIN_DIR" "-F$SDK/System/Library/Frameworks" "-L$SDK/usr/lib")',
        "TAIL_ARGS=()",
        'if [ "$HAS_CLANG_RT" -eq 0 ] && [ -n "$CLANG_RT" ] && [ -f "$CLANG_RT" ]; then',
        '  TAIL_ARGS+=("-x" "none" "$CLANG_RT")',
        "fi",
        'exec "$COMPILER" "${COMMON_ARGS[@]}" "${LINK_ARGS[@]}" "${EXPANDED_ARGS[@]}" "${TAIL_ARGS[@]}"',
        "",
    ]
    return "\n".join(lines)


def _render_ios_go_wrapper(
    *,
    cc_wrapper: Path,
    cxx_wrapper: Path,
    sdk_path: Path,
    ios_deployment_target: str,
    go_bin_dir: Path,
) -> str:
    q = shlex.quote
    cgo_cflags = (
        f"-isysroot {sdk_path} "
        f"-miphoneos-version-min={ios_deployment_target} "
        f"-iframework {sdk_path / 'System' / 'Library' / 'Frameworks'} "
        "-Wno-overriding-option"
    )
    cgo_ldflags = (
        f"-isysroot {sdk_path} "
        f"-F{sdk_path / 'System' / 'Library' / 'Frameworks'} "
        f"-L{sdk_path / 'usr' / 'lib'} "
        "-Wno-overriding-option"
    )
    lines = [
        posix_bash_shebang(),
        "set -euo pipefail",
        *_WSL_PATH_SANITIZE_LINES,
        f"GO_HELPER_BIN={q(str(go_bin_dir))}",
        'export PATH="${GO_HELPER_BIN}:${PATH:-}"',
        "export GOOS=ios",
        "export GOARCH=arm64",
        "export CGO_ENABLED=1",
        f"export CC={q(str(cc_wrapper))}",
        f"export CXX={q(str(cxx_wrapper))}",
        f"DEFAULT_DEPLOY={q(ios_deployment_target)}",
        'export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-$DEFAULT_DEPLOY}"',
        f"EXTRA_CGO_CFLAGS={q(cgo_cflags)}",
        f"EXTRA_CGO_LDFLAGS={q(cgo_ldflags)}",
        'export CGO_CFLAGS="${CGO_CFLAGS:+$CGO_CFLAGS }${EXTRA_CGO_CFLAGS}"',
        'export CGO_CXXFLAGS="${CGO_CXXFLAGS:+$CGO_CXXFLAGS }${EXTRA_CGO_CFLAGS}"',
        'export CGO_LDFLAGS="${CGO_LDFLAGS:+$CGO_LDFLAGS }${EXTRA_CGO_LDFLAGS}"',
        'if [ "${MACOS_CROSS_GO_KEEP_DWARF:-0}" = "1" ] || [ "$#" -eq 0 ]; then',
        '  exec go "$@"',
        "fi",
        'SUBCMD="$1"',
        'case "$SUBCMD" in',
        "  build|install|run|test)",
        "    shift",
        '    case "$(uname -s 2>/dev/null || echo "${OS:-}")" in MINGW*|MSYS*|CYGWIN*|Windows_NT) _GO_WFLAGS="-w -B none" ;; *) _GO_WFLAGS="-w" ;; esac',
        '    exec go "$SUBCMD" "-ldflags=${_GO_WFLAGS}" "$@" ;;',
        "  *)",
        '    exec go "$@" ;;',
        "esac",
        "",
    ]
    return "\n".join(lines)


def _render_ios_cmake_toolchain(
    *,
    cc_wrapper: Path,
    cxx_wrapper: Path,
    sdk_path: Path,
    ios_deployment_target: str,
    rules_override_path: Path,
    bin_dir: Path | None = None,
) -> str:
    llvm_ar = _resolve_llvm_or_staged("llvm-ar", bin_dir)
    llvm_ranlib = _resolve_llvm_or_staged("llvm-ranlib", bin_dir)
    llvm_strip = _resolve_llvm_or_staged("llvm-strip", bin_dir)
    llvm_install_name_tool = _resolve_llvm_or_staged("llvm-install-name-tool", bin_dir)
    triple = f"arm64-apple-ios{ios_deployment_target}"

    def _p(val: str | Path) -> str:
        return str(val).replace("\\", "/")

    return "\n".join(
        [
            "# Auto-generated CMake toolchain file for iOS (arm64)",
            *_HARMONYOS_CMAKE_BREW_ISOLATION_LINES,
            "set(CMAKE_SYSTEM_NAME iOS)",
            "set(CMAKE_SYSTEM_PROCESSOR arm64)",
            'set(CMAKE_OSX_ARCHITECTURES "arm64" CACHE STRING "" FORCE)',
            f'set(CMAKE_OSX_DEPLOYMENT_TARGET "{ios_deployment_target}" CACHE STRING "" FORCE)',
            f'set(CMAKE_OSX_SYSROOT "{_p(sdk_path)}" CACHE PATH "" FORCE)',
            f'set(CMAKE_USER_MAKE_RULES_OVERRIDE "{_p(rules_override_path)}")',
            f'set(CMAKE_USER_MAKE_RULES_OVERRIDE_C "{_p(rules_override_path)}")',
            f'set(CMAKE_USER_MAKE_RULES_OVERRIDE_CXX "{_p(rules_override_path)}")',
            f'set(CMAKE_USER_MAKE_RULES_OVERRIDE_OBJC "{_p(rules_override_path)}")',
            f'set(CMAKE_USER_MAKE_RULES_OVERRIDE_OBJCXX "{_p(rules_override_path)}")',
            f'set(CMAKE_C_COMPILER "{_p(cc_wrapper)}")',
            f'set(CMAKE_CXX_COMPILER "{_p(cxx_wrapper)}")',
            f'set(CMAKE_OBJC_COMPILER "{_p(cc_wrapper)}")',
            f'set(CMAKE_OBJCXX_COMPILER "{_p(cxx_wrapper)}")',
            f'set(CMAKE_C_COMPILER_TARGET "{triple}")',
            f'set(CMAKE_CXX_COMPILER_TARGET "{triple}")',
            f'set(CMAKE_OBJC_COMPILER_TARGET "{triple}")',
            f'set(CMAKE_OBJCXX_COMPILER_TARGET "{triple}")',
            f'set(CMAKE_AR "{_p(llvm_ar)}" CACHE FILEPATH "" FORCE)',
            f'set(CMAKE_RANLIB "{_p(llvm_ranlib)}" CACHE FILEPATH "" FORCE)',
            f'set(CMAKE_STRIP "{_p(llvm_strip)}" CACHE FILEPATH "" FORCE)',
            f'set(CMAKE_INSTALL_NAME_TOOL "{_p(llvm_install_name_tool)}" CACHE FILEPATH "" FORCE)',
            f'set(CMAKE_FIND_ROOT_PATH "{_p(sdk_path)}")',
            "set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)",
            "set(CMAKE_FIND_ROOT_PATH_MODE_LIBRARY ONLY)",
            "set(CMAKE_FIND_ROOT_PATH_MODE_INCLUDE ONLY)",
            "set(CMAKE_FIND_ROOT_PATH_MODE_PACKAGE ONLY)",
            "",
        ]
    )


def _render_ios_meson_cross_file(
    *,
    cc_wrapper: Path,
    cxx_wrapper: Path,
    sdk_path: Path,
    bin_dir: Path | None = None,
) -> str:
    llvm_ar = _resolve_llvm_or_staged("llvm-ar", bin_dir)
    llvm_strip = _resolve_llvm_or_staged("llvm-strip", bin_dir)
    pkgconfig = which_linux_tool("pkg-config") or "pkg-config"

    def _s(val: str | Path) -> str:
        return "'" + str(val).replace("\\", "/").replace("'", "\\'") + "'"

    return "\n".join(
        [
            "# Auto-generated Meson cross file for iOS (arm64)",
            "[binaries]",
            f"c = {_s(cc_wrapper)}",
            f"cpp = {_s(cxx_wrapper)}",
            f"objc = {_s(cc_wrapper)}",
            f"objcpp = {_s(cxx_wrapper)}",
            f"ar = {_s(llvm_ar)}",
            f"strip = {_s(llvm_strip)}",
            f"pkgconfig = {_s(pkgconfig)}",
            "",
            "[properties]",
            "needs_exe_wrapper = true",
            f"sys_root = {_s(sdk_path)}",
            "",
            "[host_machine]",
            "system = 'darwin'",
            "subsystem = 'ios'",
            "cpu_family = 'aarch64'",
            "cpu = 'arm64'",
            "endian = 'little'",
            "",
        ]
    )


def export_toolchain_env(
    *,
    work_dir: Path,
    staged: SDKStageResult,
    deployment_target: str = "13.0",
    ios_deployment_target: str = "16.0",
    watchos_deployment_target: str = "10.0",
    tvos_deployment_target: str = "17.0",
    visionos_deployment_target: str = "2.0",
    rcodesign_path: Path | None = None,
    dmg_path: Path | None = None,
    write_github_files: bool = True,
    install_codesign_shim: bool = True,
    nsh_detected: bool = False,
    brew_sysroot_arm64: Path | None = None,
    brew_sysroot_x64: Path | None = None,
) -> ExportedToolchain:
    """Create wrapper scripts, CMake/Meson toolchains, and export all env vars to GITHUB_ENV/PATH."""
    from src.host_adapter import (
        detect_host_environment,
        discover_harmonyos_tools,
        is_path_noexec,
        resolve_executable_work_dir,
        write_windows_native_wrapper_bundle,
    )

    host = detect_host_environment()
    exec_work_dir = work_dir
    if host.is_harmonyos and is_path_noexec(work_dir):
        exec_work_dir = resolve_executable_work_dir(work_dir)
    bin_dir = exec_work_dir / "bin"
    toolchains_dir = work_dir / "toolchains"
    bin_dir.mkdir(parents=True, exist_ok=True)
    toolchains_dir.mkdir(parents=True, exist_ok=True)

    _create_llvm_tool_symlinks(bin_dir)
    univ_osx_rt = _ensure_universal_osx_clang_rt(staged.clang_rt_path, work_dir)
    if univ_osx_rt is not None and univ_osx_rt != staged.clang_rt_path:
        staged = dataclasses.replace(staged, clang_rt_path=univ_osx_rt)
        swift_res_rt = work_dir / "swift-darwin-resource-dir" / "clang" / "lib" / "darwin" / "libclang_rt.osx.a"
        if swift_res_rt.parent.is_dir():
            try:
                if swift_res_rt.is_symlink():
                    swift_res_rt.unlink()
                import shutil as _shutil
                _shutil.copy2(univ_osx_rt, swift_res_rt)
            except OSError:
                pass
    _swift_roots: list[Path] = [work_dir / "swift-darwin-resource-dir"]
    if staged.swift_macosx_dir is not None and staged.swift_macosx_dir.parent.is_dir():
        _swift_roots.append(staged.swift_macosx_dir.parent)
    _ensure_swift_compat_archives(tuple(_swift_roots), work_dir)
    clang_res_dir = _prepare_clang_resource_dir(
        work_dir,
        staged.clang_rt_path,
        clang_rt_ios_path=staged.clang_rt_ios_path,
        clang_rt_iossim_path=staged.clang_rt_iossim_path,
    )

    wrappers: dict[str, Path] = {}
    for label, arch, is_cxx, brew_dir in (
        ("macos-arm64-clang", "arm64", False, brew_sysroot_arm64),
        ("macos-arm64-clang++", "arm64", True, brew_sysroot_arm64),
        ("macos-x64-clang", "x86_64", False, brew_sysroot_x64),
        ("macos-x64-clang++", "x86_64", True, brew_sysroot_x64),
    ):
        script_path = bin_dir / label
        content = _render_clang_wrapper(
            arch=arch,
            is_cxx=is_cxx,
            sdk_path=staged.sdk_path,
            deployment_target=deployment_target,
            swift_macosx_dir=staged.swift_macosx_dir,
            clang_rt_path=staged.clang_rt_path,
            cxx_include_dir=staged.cxx_include_dir,
            clang_include_dir=staged.clang_include_dir,
            clang_resource_dir=clang_res_dir,
            brew_sysroot_dir=brew_dir,
        )
        script_path.write_text(content, encoding="utf-8", newline="\n")
        wrappers[label] = script_path

    _initial_ld64_bin = os.environ.get("LD64_LLD_BIN", "").strip() or (find_llvm_tool("ld64.lld") or "")
    if host.is_windows and not _initial_ld64_bin:
        from src.host_adapter import discover_windows_tools as _dwt_init

        _wt_init = _dwt_init()
        _initial_ld64_bin = str(
            bin_dir / "ld64.lld.exe" if (bin_dir / "ld64.lld.exe").is_file() else _wt_init.get("ld64.lld", "")
        )
    _lld_probe = probe_ld64_lld_parallel_flags(_initial_ld64_bin)
    _lld_sup_threads = bool(_lld_probe.get("supports_threads", False))
    _lld_sup_thinlto = bool(_lld_probe.get("supports_thinlto_jobs", False))
    _lld_threads = int(_lld_probe.get("threads") or max(1, min(os.cpu_count() or 4, 16)))

    ld64_path = bin_dir / "macos-ld64"
    ld64_path.write_text(
        _render_ld64_wrapper(
            sdk_path=staged.sdk_path,
            swift_macosx_dir=staged.swift_macosx_dir,
            clang_rt_path=staged.clang_rt_path,
            brew_sysroot_arm64=brew_sysroot_arm64,
            brew_sysroot_x64=brew_sysroot_x64,
            lld_supports_threads=_lld_sup_threads,
            lld_supports_thinlto_jobs=_lld_sup_thinlto,
            lld_threads=_lld_threads,
        ),
        encoding="utf-8",
        newline="\n",
    )
    wrappers["macos-ld64"] = ld64_path

    go_bin_dir = _create_go_helper_bin(work_dir)

    go_arm64_path = bin_dir / "macos-go-arm64"
    go_arm64_path.write_text(
        _render_go_wrapper(
            goarch="arm64",
            cc_wrapper=wrappers["macos-arm64-clang"],
            cxx_wrapper=wrappers["macos-arm64-clang++"],
            sdk_path=staged.sdk_path,
            deployment_target=deployment_target,
            swift_macosx_dir=staged.swift_macosx_dir,
            go_bin_dir=go_bin_dir,
        ),
        encoding="utf-8",
        newline="\n",
    )
    wrappers["macos-go-arm64"] = go_arm64_path

    go_x64_path = bin_dir / "macos-go-x64"
    go_x64_path.write_text(
        _render_go_wrapper(
            goarch="amd64",
            cc_wrapper=wrappers["macos-x64-clang"],
            cxx_wrapper=wrappers["macos-x64-clang++"],
            sdk_path=staged.sdk_path,
            deployment_target=deployment_target,
            swift_macosx_dir=staged.swift_macosx_dir,
            go_bin_dir=go_bin_dir,
        ),
        encoding="utf-8",
        newline="\n",
    )
    wrappers["macos-go-x64"] = go_x64_path

    codesign_shim_path: Path | None = None
    if install_codesign_shim:
        codesign_shim_path = bin_dir / "codesign"
        codesign_shim_path.write_text(
            _render_codesign_shim_wrapper(),
            encoding="utf-8",
            newline="\n",
        )
        wrappers["codesign"] = codesign_shim_path

    ensure_executable(wrappers.values())

    emit_win = host.is_windows or (
        os.environ.get("APPLE_CROSS_EMIT_WINDOWS_SHIMS", "").strip().lower() in ("1", "true", "yes")
    )
    if emit_win:
        for label, arch, is_cxx, brew_dir in (
            ("macos-arm64-clang", "arm64", False, brew_sysroot_arm64),
            ("macos-arm64-clang++", "arm64", True, brew_sysroot_arm64),
            ("macos-x64-clang", "x86_64", False, brew_sysroot_x64),
            ("macos-x64-clang++", "x86_64", True, brew_sysroot_x64),
        ):
            exe_p, _cmd_p, _py_p = write_windows_native_wrapper_bundle(
                bin_dir=bin_dir,
                stem=label,
                driver_config={
                    "mode": "macos-clang",
                    "arch": arch,
                    "is_cxx": is_cxx,
                    "sdk_path": str(staged.sdk_path),
                    "deployment_target": deployment_target,
                    "swift_macosx_dir": str(staged.swift_macosx_dir) if staged.swift_macosx_dir else "",
                    "clang_rt_path": str(staged.clang_rt_path) if staged.clang_rt_path else "",
                    "cxx_include_dir": str(staged.cxx_include_dir) if (is_cxx and staged.cxx_include_dir) else "",
                    "clang_include_dir": str(staged.clang_include_dir) if staged.clang_include_dir else "",
                    "clang_resource_dir": str(clang_res_dir) if clang_res_dir else "",
                    "brew_sysroot_dir": str(brew_dir) if brew_dir else "",
                    "bin_dir": str(bin_dir),
                },
            )
            if host.is_windows:
                wrappers[label] = exe_p

        ld_exe, _ld_cmd, _ld_py = write_windows_native_wrapper_bundle(
            bin_dir=bin_dir,
            stem="macos-ld64",
            driver_config={
                "mode": "macos-ld64",
                "sdk_path": str(staged.sdk_path),
                "swift_macosx_dir": str(staged.swift_macosx_dir) if staged.swift_macosx_dir else "",
                "clang_rt_path": str(staged.clang_rt_path) if staged.clang_rt_path else "",
                "brew_sysroot_arm64": str(brew_sysroot_arm64) if brew_sysroot_arm64 else "",
                "brew_sysroot_x64": str(brew_sysroot_x64) if brew_sysroot_x64 else "",
                "bin_dir": str(bin_dir),
                "lld_supports_threads": _lld_sup_threads,
                "lld_supports_thinlto_jobs": _lld_sup_thinlto,
                "lld_threads": _lld_threads,
            },
        )
        if host.is_windows:
            wrappers["macos-ld64"] = ld_exe

        if install_codesign_shim:
            cs_exe, _cs_cmd, _cs_py = write_windows_native_wrapper_bundle(
                bin_dir=bin_dir,
                stem="codesign",
                driver_config={"mode": "codesign"},
            )
            if host.is_windows:
                codesign_shim_path = cs_exe
                wrappers["codesign"] = cs_exe

    cmake_darwin_rules = toolchains_dir / "macos-darwin-rules.cmake"
    cmake_darwin_rules.write_text(
        _render_cmake_darwin_rules(),
        encoding="utf-8",
        newline="\n",
    )

    cmake_arm64 = toolchains_dir / "macos-arm64.cmake"
    cmake_arm64.write_text(
        _render_cmake_toolchain(
            arch="arm64",
            cc_wrapper=wrappers["macos-arm64-clang"],
            cxx_wrapper=wrappers["macos-arm64-clang++"],
            sdk_path=staged.sdk_path,
            deployment_target=deployment_target,
            brew_sysroot_dir=brew_sysroot_arm64,
            rules_override_path=cmake_darwin_rules,
            bin_dir=bin_dir,
        ),
        encoding="utf-8",
        newline="\n",
    )

    cmake_x64 = toolchains_dir / "macos-x86_64.cmake"
    cmake_x64.write_text(
        _render_cmake_toolchain(
            arch="x86_64",
            cc_wrapper=wrappers["macos-x64-clang"],
            cxx_wrapper=wrappers["macos-x64-clang++"],
            sdk_path=staged.sdk_path,
            deployment_target=deployment_target,
            brew_sysroot_dir=brew_sysroot_x64,
            rules_override_path=cmake_darwin_rules,
            bin_dir=bin_dir,
        ),
        encoding="utf-8",
        newline="\n",
    )

    meson_arm64 = toolchains_dir / "macos-arm64.meson.ini"
    meson_arm64.write_text(
        _render_meson_cross_file(
            arch="arm64",
            cc_wrapper=wrappers["macos-arm64-clang"],
            cxx_wrapper=wrappers["macos-arm64-clang++"],
            sdk_path=staged.sdk_path,
            brew_sysroot_dir=brew_sysroot_arm64,
            bin_dir=bin_dir,
        ),
        encoding="utf-8",
        newline="\n",
    )

    meson_x64 = toolchains_dir / "macos-x86_64.meson.ini"
    meson_x64.write_text(
        _render_meson_cross_file(
            arch="x86_64",
            cc_wrapper=wrappers["macos-x64-clang"],
            cxx_wrapper=wrappers["macos-x64-clang++"],
            sdk_path=staged.sdk_path,
            brew_sysroot_dir=brew_sysroot_x64,
            bin_dir=bin_dir,
        ),
        encoding="utf-8",
        newline="\n",
    )

    frameworks_dir = staged.sdk_path / "System" / "Library" / "Frameworks"
    usr_lib_dir = staged.sdk_path / "usr" / "lib"

    rustflags_parts = [
        f"-C link-arg=-isysroot -C link-arg={staged.sdk_path}",
        f"-C link-arg=-F{frameworks_dir}",
        f"-C link-arg=-L{usr_lib_dir}",
    ]
    if staged.swift_macosx_dir:
        rustflags_parts.append(f"-C link-arg=-L{staged.swift_macosx_dir}")
    if staged.clang_rt_path:
        rustflags_parts.append(f"-C link-arg={staged.clang_rt_path}")
    rustflags = " ".join(rustflags_parts)

    arm64_cflags = (
        f"-target arm64-apple-macos{deployment_target} "
        f"-isysroot {staged.sdk_path} -iframework {frameworks_dir}"
    )
    x64_cflags = (
        f"-target x86_64-apple-macos{deployment_target} "
        f"-isysroot {staged.sdk_path} -iframework {frameworks_dir}"
    )
    arm64_bindgen = (
        f"--target=arm64-apple-macos{deployment_target} "
        f"-isysroot {staged.sdk_path} -iframework {frameworks_dir}"
    )
    x64_bindgen = (
        f"--target=x86_64-apple-macos{deployment_target} "
        f"-isysroot {staged.sdk_path} -iframework {frameworks_dir}"
    )

    llvm_ar = _resolve_llvm_or_staged("llvm-ar", bin_dir)

    zig_sdk_parts = [
        f"-isysroot {staged.sdk_path}",
        f"-F{frameworks_dir}",
        f"-L{usr_lib_dir}",
    ]
    zig_cc_sdk_parts = [
        f"-isysroot {staged.sdk_path}",
        f"-iframework {frameworks_dir}",
        f"-F {frameworks_dir}",
        f"-L {usr_lib_dir}",
    ]
    if staged.swift_macosx_dir:
        zig_sdk_parts.append(f"-L{staged.swift_macosx_dir}")
        zig_cc_sdk_parts.append(f"-L {staged.swift_macosx_dir}")
    zig_macos_sdk_args = " ".join(zig_sdk_parts)
    zig_cc_macos_sdk_args = " ".join(zig_cc_sdk_parts)

    env_vars: dict[str, str] = {
        "SDKROOT": str(staged.sdk_path),
        "MACOSX_SDKROOT": str(staged.sdk_path),
        "MACOSX_DEPLOYMENT_TARGET": deployment_target,
        "BASH_ENV": "",
        "APPLE_CLANG_RT_OSX": str(staged.clang_rt_path) if staged.clang_rt_path else "",
        "CMAKE_TOOLCHAIN_MACOS_ARM64": str(cmake_arm64),
        "CMAKE_TOOLCHAIN_MACOS_X86_64": str(cmake_x64),
        "MESON_CROSS_MACOS_ARM64": str(meson_arm64),
        "MESON_CROSS_MACOS_X86_64": str(meson_x64),
        "CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER": str(wrappers["macos-arm64-clang"]),
        "CARGO_TARGET_X86_64_APPLE_DARWIN_LINKER": str(wrappers["macos-x64-clang"]),
        "CARGO_TARGET_AARCH64_APPLE_DARWIN_RUSTFLAGS": rustflags,
        "CARGO_TARGET_X86_64_APPLE_DARWIN_RUSTFLAGS": rustflags,
        "CC_aarch64_apple_darwin": str(wrappers["macos-arm64-clang"]),
        "CXX_aarch64_apple_darwin": str(wrappers["macos-arm64-clang++"]),
        "CC_x86_64_apple_darwin": str(wrappers["macos-x64-clang"]),
        "CXX_x86_64_apple_darwin": str(wrappers["macos-x64-clang++"]),
        "AR_aarch64_apple_darwin": llvm_ar,
        "AR_x86_64_apple_darwin": llvm_ar,
        "CFLAGS_aarch64_apple_darwin": arm64_cflags,
        "CFLAGS_x86_64_apple_darwin": x64_cflags,
        "OBJCFLAGS_aarch64_apple_darwin": arm64_cflags,
        "OBJCFLAGS_x86_64_apple_darwin": x64_cflags,
        "BINDGEN_EXTRA_CLANG_ARGS_aarch64_apple_darwin": arm64_bindgen,
        "BINDGEN_EXTRA_CLANG_ARGS_x86_64_apple_darwin": x64_bindgen,
        "ZIG_MACOS_SDK_ARGS": zig_macos_sdk_args,
        "ZIG_CC_MACOS_SDK_ARGS": zig_cc_macos_sdk_args,
        "PYO3_CROSS_MACOS_SDKROOT": str(staged.sdk_path),
        "ARCHFLAGS_MACOS_ARM64": "-arch arm64",
        "ARCHFLAGS_MACOS_X86_64": "-arch x86_64",
        "_PYTHON_HOST_PLATFORM": f"macosx-{deployment_target}-arm64",
        "_PYTHON_HOST_PLATFORM_ARM64": f"macosx-{deployment_target}-arm64",
        "_PYTHON_HOST_PLATFORM_X86_64": f"macosx-{deployment_target}-x86_64",
        "APPLE_CROSS_LLD_SUPPORTS_THREADS": "1" if _lld_sup_threads else "0",
        "APPLE_CROSS_LLD_SUPPORTS_THINLTO_JOBS": "1" if _lld_sup_thinlto else "0",
        "APPLE_CROSS_LLD_THREADS": str(_lld_threads),
    }
    if not os.environ.get("CARGO_PROFILE_DEV_SPLIT_DEBUGINFO", "").strip():
        env_vars["CARGO_PROFILE_DEV_SPLIT_DEBUGINFO"] = "unpacked"
    if host.is_termux and host.termux_prefix and not os.environ.get("GOROOT", "").strip():
        termux_goroot = host.termux_prefix / "lib" / "go"
        if (termux_goroot / "src").is_dir():
            env_vars["GOROOT"] = str(termux_goroot)
    harmonyos_tools: dict[str, object] = {}
    harmonyos_ld_paths: list[str] = []
    if host.is_harmonyos:
        harmonyos_tools = discover_harmonyos_tools()
        env_vars["APPLE_CROSS_HARMONYOS"] = "1"
        _install_harmonyos_brew_isolation_shim(bin_dir)
        env_vars["APPLE_CROSS_BREW_ISOLATED"] = "1"
        env_vars["HOMEBREW_PREFIX"] = ""
        ignore_prefixes: list[str] = []
        for raw_hb in (
            str(host.harmonybrew_prefix) if host.harmonybrew_prefix else "",
            os.environ.get("HARMONYBREW_PREFIX", "").strip(),
            os.environ.get("APPLE_CROSS_HARMONYBREW_ROOT", "").strip(),
            "/storage/Users/currentUser/.harmonybrew",
        ):
            if raw_hb and raw_hb not in ignore_prefixes:
                ignore_prefixes.append(raw_hb)
        if ignore_prefixes:
            env_vars["CMAKE_IGNORE_PREFIX_PATH"] = ";".join(ignore_prefixes)
        raw_hb_libs: list[str] = []
        for p_item in harmonyos_tools.get("ld_library_paths", ()):  # type: ignore[union-attr]
            s_item = str(p_item).strip()
            if s_item and s_item not in raw_hb_libs:
                raw_hb_libs.append(s_item)
        for p_item in host.ld_library_paths:
            s_item = str(p_item).strip()
            if s_item and s_item not in raw_hb_libs:
                raw_hb_libs.append(s_item)
        harmonyos_ld_paths = raw_hb_libs
        if harmonyos_ld_paths:
            joined_hb = ":".join(harmonyos_ld_paths)
            env_vars["APPLE_CROSS_HARMONYOS_LD_LIBRARY_PATH"] = joined_hb
            existing_ld = os.environ.get("LD_LIBRARY_PATH", "").strip()
            env_vars["LD_LIBRARY_PATH"] = f"{joined_hb}:{existing_ld}" if existing_ld else joined_hb
    if host.is_ashell or host.uses_wasi:
        env_vars["APPLE_CROSS_USES_WASI"] = "1"
        if host.wasi_runtime:
            env_vars["APPLE_CROSS_WASI_RUNTIME"] = host.wasi_runtime
        if host.max_concurrency:
            env_vars["APPLE_CROSS_MAX_CONCURRENCY"] = str(host.max_concurrency)
    if host.is_ashell:
        env_vars["APPLE_CROSS_ASHELL"] = "1"
        env_vars["APPLE_CROSS_NO_FORK"] = "1"
        env_vars["APPLE_CROSS_GIT_FALLBACK"] = host.git_fallback or "lg2"
    if nsh_detected:
        env_vars["MACOS_CROSS_NSH_DETECTED"] = "true"
    if staged.swift_macosx_dir:
        env_vars["APPLE_SWIFT_MACOSX_LIB"] = str(staged.swift_macosx_dir)
        env_vars["APPLE_SWIFT_LIB_DIR"] = str(staged.swift_macosx_dir)
    if staged.cxx_include_dir:
        env_vars["APPLE_CXX_INCLUDE_DIR"] = str(staged.cxx_include_dir)
    if staged.iphoneos_sdk_path:
        env_vars["IPHONEOS_SDKROOT"] = str(staged.iphoneos_sdk_path)
    if staged.iphonesimulator_sdk_path:
        env_vars["IPHONESIMULATOR_SDKROOT"] = str(staged.iphonesimulator_sdk_path)
    if staged.clang_rt_ios_path:
        env_vars["APPLE_CLANG_RT_IOS"] = str(staged.clang_rt_ios_path)
    if staged.clang_rt_iossim_path:
        env_vars["APPLE_CLANG_RT_IOSSIM"] = str(staged.clang_rt_iossim_path)
    if getattr(staged, "watchos_sdk_path", None):
        env_vars["WATCHOS_SDKROOT"] = str(staged.watchos_sdk_path)
        env_vars["WATCHOS_DEPLOYMENT_TARGET"] = watchos_deployment_target
    if getattr(staged, "watchsimulator_sdk_path", None):
        env_vars["WATCHSIMULATOR_SDKROOT"] = str(staged.watchsimulator_sdk_path)
    if getattr(staged, "appletvos_sdk_path", None):
        env_vars["APPLETVOS_SDKROOT"] = str(staged.appletvos_sdk_path)
        env_vars["TVOS_DEPLOYMENT_TARGET"] = tvos_deployment_target
    if getattr(staged, "appletvsimulator_sdk_path", None):
        env_vars["APPLETVSIMULATOR_SDKROOT"] = str(staged.appletvsimulator_sdk_path)
    if getattr(staged, "xros_sdk_path", None):
        env_vars["XROS_SDKROOT"] = str(staged.xros_sdk_path)
        env_vars["VISIONOS_SDKROOT"] = str(staged.xros_sdk_path)
        env_vars["XROS_DEPLOYMENT_TARGET"] = visionos_deployment_target
    if getattr(staged, "xrsimulator_sdk_path", None):
        env_vars["XRSIMULATOR_SDKROOT"] = str(staged.xrsimulator_sdk_path)

    cmake_ios_arm64: Path | None = None
    meson_ios_arm64: Path | None = None
    if staged.iphoneos_sdk_path:
        ios_ld_bin_dir = _create_ios_ld_bin_dir(work_dir)
        ios_wrappers: dict[str, Path] = {}
        for label, is_cxx, is_sim, sdk_p, rt_p in (
            ("ios-arm64-clang", False, False, staged.iphoneos_sdk_path, staged.clang_rt_ios_path),
            ("ios-arm64-clang++", True, False, staged.iphoneos_sdk_path, staged.clang_rt_ios_path),
            (
                "ios-sim-arm64-clang",
                False,
                True,
                staged.iphonesimulator_sdk_path or staged.iphoneos_sdk_path,
                staged.clang_rt_iossim_path,
            ),
            (
                "ios-sim-arm64-clang++",
                True,
                True,
                staged.iphonesimulator_sdk_path or staged.iphoneos_sdk_path,
                staged.clang_rt_iossim_path,
            ),
        ):
            wp = bin_dir / label
            wp.write_text(
                _render_ios_clang_wrapper(
                    is_cxx=is_cxx,
                    is_sim=is_sim,
                    sdk_path=sdk_p,
                    ios_deployment_target=ios_deployment_target,
                    clang_rt_path=rt_p,
                    cxx_include_dir=staged.cxx_include_dir,
                    clang_include_dir=staged.clang_include_dir,
                    clang_resource_dir=clang_res_dir,
                    ios_ld_bin_dir=ios_ld_bin_dir,
                ),
                encoding="utf-8",
                newline="\n",
            )
            ios_wrappers[label] = wp

        ios_go_arm64 = bin_dir / "ios-go-arm64"
        ios_go_arm64.write_text(
            _render_ios_go_wrapper(
                cc_wrapper=ios_wrappers["ios-arm64-clang"],
                cxx_wrapper=ios_wrappers["ios-arm64-clang++"],
                sdk_path=staged.iphoneos_sdk_path,
                ios_deployment_target=ios_deployment_target,
                go_bin_dir=go_bin_dir,
            ),
            encoding="utf-8",
            newline="\n",
        )
        ios_wrappers["ios-go-arm64"] = ios_go_arm64
        ensure_executable(ios_wrappers.values())
        if emit_win:
            for label, is_cxx, is_sim, sdk_p, rt_p in (
                ("ios-arm64-clang", False, False, staged.iphoneos_sdk_path, staged.clang_rt_ios_path),
                ("ios-arm64-clang++", True, False, staged.iphoneos_sdk_path, staged.clang_rt_ios_path),
                (
                    "ios-sim-arm64-clang",
                    False,
                    True,
                    staged.iphonesimulator_sdk_path or staged.iphoneos_sdk_path,
                    staged.clang_rt_iossim_path,
                ),
                (
                    "ios-sim-arm64-clang++",
                    True,
                    True,
                    staged.iphonesimulator_sdk_path or staged.iphoneos_sdk_path,
                    staged.clang_rt_iossim_path,
                ),
            ):
                exe_p, _cmd_p, _py_p = write_windows_native_wrapper_bundle(
                    bin_dir=bin_dir,
                    stem=label,
                    driver_config={
                        "mode": "ios-clang",
                        "arch": "arm64",
                        "is_cxx": is_cxx,
                        "is_sim": is_sim,
                        "sdk_path": str(sdk_p),
                        "deployment_target": ios_deployment_target,
                        "clang_rt_path": str(rt_p) if rt_p else "",
                        "cxx_include_dir": str(staged.cxx_include_dir) if (is_cxx and staged.cxx_include_dir) else "",
                        "clang_include_dir": str(staged.clang_include_dir) if staged.clang_include_dir else "",
                        "clang_resource_dir": str(clang_res_dir) if clang_res_dir else "",
                        "ld_bin_dir": str(ios_ld_bin_dir),
                        "bin_dir": str(bin_dir),
                    },
                )
                if host.is_windows:
                    ios_wrappers[label] = exe_p
        wrappers.update(ios_wrappers)

        cmake_ios_arm64 = toolchains_dir / "ios-arm64.cmake"
        cmake_ios_arm64.write_text(
            _render_ios_cmake_toolchain(
                cc_wrapper=ios_wrappers["ios-arm64-clang"],
                cxx_wrapper=ios_wrappers["ios-arm64-clang++"],
                sdk_path=staged.iphoneos_sdk_path,
                ios_deployment_target=ios_deployment_target,
                rules_override_path=cmake_darwin_rules,
                bin_dir=bin_dir,
            ),
            encoding="utf-8",
            newline="\n",
        )
        meson_ios_arm64 = toolchains_dir / "ios-arm64.meson.ini"
        meson_ios_arm64.write_text(
            _render_ios_meson_cross_file(
                cc_wrapper=ios_wrappers["ios-arm64-clang"],
                cxx_wrapper=ios_wrappers["ios-arm64-clang++"],
                sdk_path=staged.iphoneos_sdk_path,
                bin_dir=bin_dir,
            ),
            encoding="utf-8",
            newline="\n",
        )

        ios_fw_dir = staged.iphoneos_sdk_path / "System" / "Library" / "Frameworks"
        ios_lib_dir = staged.iphoneos_sdk_path / "usr" / "lib"
        ios_rust_parts = [
            f"-C link-arg=-isysroot -C link-arg={staged.iphoneos_sdk_path}",
            f"-C link-arg=-F{ios_fw_dir}",
            f"-C link-arg=-L{ios_lib_dir}",
        ]
        if staged.clang_rt_ios_path:
            ios_rust_parts.append(f"-C link-arg={staged.clang_rt_ios_path}")
        ios_sim_sdk = staged.iphonesimulator_sdk_path or staged.iphoneos_sdk_path
        ios_sim_parts = [
            f"-C link-arg=-isysroot -C link-arg={ios_sim_sdk}",
            f"-C link-arg=-F{ios_sim_sdk / 'System' / 'Library' / 'Frameworks'}",
            f"-C link-arg=-L{ios_sim_sdk / 'usr' / 'lib'}",
        ]
        if staged.clang_rt_iossim_path:
            ios_sim_parts.append(f"-C link-arg={staged.clang_rt_iossim_path}")
        ios_cflags = (
            f"-target arm64-apple-ios{ios_deployment_target} "
            f"-isysroot {staged.iphoneos_sdk_path} -iframework {ios_fw_dir}"
        )
        ios_bindgen = (
            f"--target=arm64-apple-ios{ios_deployment_target} "
            f"-isysroot {staged.iphoneos_sdk_path} -iframework {ios_fw_dir}"
        )
        from src.ios_scene_bridge import compile_ios_scene_bridge_artifacts

        bridge_dir = work_dir / "ios-scene-bridge"
        bridge_env = dict(os.environ)
        bridge_env["MACOS_CROSS_BIN"] = str(bin_dir)
        sep = ";" if os.name == "nt" else ":"
        bridge_env["PATH"] = f"{bin_dir}{sep}{bridge_env.get('PATH', '')}"
        if os.name == "nt" and (bin_dir / "ld64.lld.exe").is_file():
            bridge_env["LD64_LLD_BIN"] = str(bin_dir / "ld64.lld.exe")
        if staged.clang_rt_ios_path:
            bridge_env["APPLE_CLANG_RT_IOS"] = str(staged.clang_rt_ios_path)
        if staged.clang_rt_iossim_path:
            bridge_env["APPLE_CLANG_RT_IOSSIM"] = str(staged.clang_rt_iossim_path)
        ios_br_obj, ios_br_dylib = compile_ios_scene_bridge_artifacts(
            sdk_path=staged.iphoneos_sdk_path,
            is_sim=False,
            deployment_target=ios_deployment_target,
            clang_wrapper=ios_wrappers["ios-arm64-clang"],
            out_dir=bridge_dir,
            env=bridge_env,
        )
        sim_br_obj, sim_br_dylib = compile_ios_scene_bridge_artifacts(
            sdk_path=staged.iphonesimulator_sdk_path or staged.iphoneos_sdk_path,
            is_sim=True,
            deployment_target=ios_deployment_target,
            clang_wrapper=ios_wrappers["ios-sim-arm64-clang"],
            out_dir=bridge_dir,
            env=bridge_env,
        )
        if ios_br_obj:
            env_vars["APPLE_CROSS_IOS_SCENE_BRIDGE_OBJ"] = str(ios_br_obj)
        if ios_br_dylib:
            env_vars["APPLE_CROSS_IOS_SCENE_BRIDGE_DYLIB"] = str(ios_br_dylib)
        if sim_br_obj:
            env_vars["APPLE_CROSS_IOSSIM_SCENE_BRIDGE_OBJ"] = str(sim_br_obj)
        if sim_br_dylib:
            env_vars["APPLE_CROSS_IOSSIM_SCENE_BRIDGE_DYLIB"] = str(sim_br_dylib)

        env_vars.update(
            {
                "IPHONEOS_DEPLOYMENT_TARGET": ios_deployment_target,
                "CMAKE_TOOLCHAIN_IOS_ARM64": str(cmake_ios_arm64),
                "MESON_CROSS_IOS_ARM64": str(meson_ios_arm64),
                "CARGO_TARGET_AARCH64_APPLE_IOS_LINKER": str(ios_wrappers["ios-arm64-clang"]),
                "CARGO_TARGET_AARCH64_APPLE_IOS_RUSTFLAGS": " ".join(ios_rust_parts),
                "CARGO_TARGET_AARCH64_APPLE_IOS_SIM_LINKER": str(ios_wrappers["ios-sim-arm64-clang"]),
                "CARGO_TARGET_AARCH64_APPLE_IOS_SIM_RUSTFLAGS": " ".join(ios_sim_parts),
                "CC_aarch64_apple_ios": str(ios_wrappers["ios-arm64-clang"]),
                "CXX_aarch64_apple_ios": str(ios_wrappers["ios-arm64-clang++"]),
                "AR_aarch64_apple_ios": llvm_ar,
                "CFLAGS_aarch64_apple_ios": ios_cflags,
                "OBJCFLAGS_aarch64_apple_ios": ios_cflags,
                "BINDGEN_EXTRA_CLANG_ARGS_aarch64_apple_ios": ios_bindgen,
                "ZIG_IOS_SDK_ARGS": f"-isysroot {staged.iphoneos_sdk_path} -F{ios_fw_dir} -L{ios_lib_dir}",
                "ZIG_CC_IOS_SDK_ARGS": (
                    f"-isysroot {staged.iphoneos_sdk_path} -iframework {ios_fw_dir} "
                    f"-F {ios_fw_dir} -L {ios_lib_dir}"
                ),
            }
        )

    extra_apple_families = (
        (
            "watchos",
            "watchos",
            getattr(staged, "watchos_sdk_path", None),
            getattr(staged, "watchsimulator_sdk_path", None),
            watchos_deployment_target,
            "WATCHOS_SDKROOT",
            "WATCHSIMULATOR_SDKROOT",
            "WATCHOS_DEPLOYMENT_TARGET",
            "libclang_rt.watchos.a",
            "libclang_rt.watchossim.a",
            "APPLE_CLANG_RT_WATCHOS",
            "APPLE_CLANG_RT_WATCHOSSIM",
        ),
        (
            "tvos",
            "tvos",
            getattr(staged, "appletvos_sdk_path", None),
            getattr(staged, "appletvsimulator_sdk_path", None),
            tvos_deployment_target,
            "APPLETVOS_SDKROOT",
            "APPLETVSIMULATOR_SDKROOT",
            "TVOS_DEPLOYMENT_TARGET",
            "libclang_rt.tvos.a",
            "libclang_rt.tvossim.a",
            "APPLE_CLANG_RT_TVOS",
            "APPLE_CLANG_RT_TVOSSIM",
        ),
        (
            "visionos",
            "xros",
            getattr(staged, "xros_sdk_path", None),
            getattr(staged, "xrsimulator_sdk_path", None),
            visionos_deployment_target,
            "XROS_SDKROOT",
            "XRSIMULATOR_SDKROOT",
            "XROS_DEPLOYMENT_TARGET",
            "libclang_rt.xros.a",
            "libclang_rt.xrossim.a",
            "APPLE_CLANG_RT_XROS",
            "APPLE_CLANG_RT_XROSSIM",
        ),
    )
    if any(fam[2] is not None for fam in extra_apple_families):
        shared_ld_bin_dir = _create_ios_ld_bin_dir(work_dir)
        darwin_rt_dir = clang_res_dir / "lib" / "darwin" if clang_res_dir else None
        for (
            prefix_label,
            llvm_sys,
            dev_sdk,
            sim_sdk,
            fam_deploy,
            dev_sdk_env,
            sim_sdk_env,
            dep_env,
            dev_rt_leaf,
            sim_rt_leaf,
            dev_rt_env,
            sim_rt_env,
        ) in extra_apple_families:
            if dev_sdk is None:
                continue
            dev_rt_p = (darwin_rt_dir / dev_rt_leaf) if (darwin_rt_dir and (darwin_rt_dir / dev_rt_leaf).is_file()) else None
            sim_rt_p = (darwin_rt_dir / sim_rt_leaf) if (darwin_rt_dir and (darwin_rt_dir / sim_rt_leaf).is_file()) else None
            if dev_rt_p:
                env_vars[dev_rt_env] = str(dev_rt_p)
            if sim_rt_p:
                env_vars[sim_rt_env] = str(sim_rt_p)
            env_vars[f"ZIG_{prefix_label.upper()}_SDK_ARGS"] = (
                f"-isysroot {dev_sdk} -F{dev_sdk / 'System' / 'Library' / 'Frameworks'} "
                f"-L{dev_sdk / 'usr' / 'lib'}"
            )
            fam_wrappers: dict[str, Path] = {}
            for w_label, is_cxx, is_sim, sdk_p, rt_p, s_env, r_env in (
                (f"{prefix_label}-arm64-clang", False, False, dev_sdk, dev_rt_p, dev_sdk_env, dev_rt_env),
                (f"{prefix_label}-arm64-clang++", True, False, dev_sdk, dev_rt_p, dev_sdk_env, dev_rt_env),
                (
                    f"{prefix_label}-sim-arm64-clang",
                    False,
                    True,
                    sim_sdk or dev_sdk,
                    sim_rt_p,
                    sim_sdk_env,
                    sim_rt_env,
                ),
                (
                    f"{prefix_label}-sim-arm64-clang++",
                    True,
                    True,
                    sim_sdk or dev_sdk,
                    sim_rt_p,
                    sim_sdk_env,
                    sim_rt_env,
                ),
            ):
                wp = bin_dir / w_label
                wp.write_text(
                    _render_ios_clang_wrapper(
                        is_cxx=is_cxx,
                        is_sim=is_sim,
                        sdk_path=sdk_p,
                        ios_deployment_target=fam_deploy,
                        clang_rt_path=rt_p,
                        cxx_include_dir=staged.cxx_include_dir,
                        clang_include_dir=staged.clang_include_dir,
                        clang_resource_dir=clang_res_dir,
                        ios_ld_bin_dir=shared_ld_bin_dir,
                        llvm_sys=llvm_sys,
                        sdk_env_var_override=s_env,
                        deploy_env_var_override=dep_env,
                        rt_env_var_override=r_env,
                    ),
                    encoding="utf-8",
                    newline="\n",
                )
                fam_wrappers[w_label] = wp
                if emit_win:
                    exe_p, _c_p, _p_p = write_windows_native_wrapper_bundle(
                        bin_dir=bin_dir,
                        stem=w_label,
                        driver_config={
                            "mode": "ios-clang",
                            "llvm_sys": llvm_sys,
                            "sdk_env_key": s_env,
                            "deploy_env_key": dep_env,
                            "rt_env_key": r_env,
                            "arch": "arm64",
                            "is_cxx": is_cxx,
                            "is_sim": is_sim,
                            "sdk_path": str(sdk_p),
                            "deployment_target": fam_deploy,
                            "clang_rt_path": str(rt_p) if rt_p else "",
                            "cxx_include_dir": str(staged.cxx_include_dir) if (is_cxx and staged.cxx_include_dir) else "",
                            "clang_include_dir": str(staged.clang_include_dir) if staged.clang_include_dir else "",
                            "clang_resource_dir": str(clang_res_dir) if clang_res_dir else "",
                            "ld_bin_dir": str(shared_ld_bin_dir),
                            "bin_dir": str(bin_dir),
                        },
                    )
                    if host.is_windows:
                        fam_wrappers[w_label] = exe_p
            ensure_executable([p for p in fam_wrappers.values() if p.suffix != ".exe"])
            wrappers.update(fam_wrappers)

    # Emit Apple build-tool compatibility shims (libtool, lipo, xcrun, xcodebuild) on non-macOS hosts
    if (sys.platform != "darwin" or host.is_ios_native or host.is_ashell) and not host.is_windows:
        repo_root_q = shlex.quote(str(Path(__file__).resolve().parent.parent))
        py_bin_q = shlex.quote(sys.executable or "python3")
        xb_p = bin_dir / "xcodebuild"
        xb_p.write_text(
            f"{posix_bash_shebang()}\nPYTHONPATH={repo_root_q}:${{PYTHONPATH:-}} exec {py_bin_q} -m src.xcodebuild_shim \"$@\"\n",
            encoding="utf-8",
            newline="\n",
        )
        xc_p = bin_dir / "xcrun"
        xc_p.write_text(
            f"{posix_bash_shebang()}\nPYTHONPATH={repo_root_q}:${{PYTHONPATH:-}} exec {py_bin_q} -m src.xcodebuild_shim --xcrun-mode \"$@\"\n",
            encoding="utf-8",
            newline="\n",
        )
        lt_bin = find_llvm_tool("llvm-libtool-darwin")
        shimmed_bins = [xb_p, xc_p]
        if lt_bin:
            lt_p = bin_dir / "libtool"
            lt_p.write_text(
                f"{posix_bash_shebang()}\nexec {shlex.quote(lt_bin)} \"$@\"\n",
                encoding="utf-8",
                newline="\n",
            )
            shimmed_bins.append(lt_p)
            wrappers["libtool"] = lt_p
        lp_bin = find_llvm_tool("llvm-lipo")
        if lp_bin:
            lp_p = bin_dir / "lipo"
            lp_p.write_text(
                f"{posix_bash_shebang()}\nexec {shlex.quote(lp_bin)} \"$@\"\n",
                encoding="utf-8",
                newline="\n",
            )
            shimmed_bins.append(lp_p)
            wrappers["lipo"] = lp_p
        ensure_executable(shimmed_bins)
        wrappers["xcodebuild"] = xb_p
        wrappers["xcrun"] = xc_p

    if brew_sysroot_arm64 is not None:
        pc_arm64 = ":".join(
            str(d)
            for d in (
                brew_sysroot_arm64 / "lib" / "pkgconfig",
                brew_sysroot_arm64 / "share" / "pkgconfig",
            )
            if d.is_dir()
        ) or str(brew_sysroot_arm64 / "lib" / "pkgconfig")
        env_vars["BREW_SYSROOT_ARM64"] = str(brew_sysroot_arm64)
        env_vars["PKG_CONFIG_SYSROOT_DIR_ARM64"] = str(brew_sysroot_arm64)
        env_vars["PKG_CONFIG_LIBDIR_ARM64"] = pc_arm64
        env_vars["PKG_CONFIG_PATH"] = pc_arm64
    if brew_sysroot_x64 is not None:
        pc_x64 = ":".join(
            str(d)
            for d in (
                brew_sysroot_x64 / "lib" / "pkgconfig",
                brew_sysroot_x64 / "share" / "pkgconfig",
            )
            if d.is_dir()
        ) or str(brew_sysroot_x64 / "lib" / "pkgconfig")
        env_vars["BREW_SYSROOT_X86_64"] = str(brew_sysroot_x64)
        env_vars["PKG_CONFIG_SYSROOT_DIR_X86_64"] = str(brew_sysroot_x64)
        env_vars["PKG_CONFIG_LIBDIR_X86_64"] = pc_x64

    rust_bin_dir: Path | None = None
    try:
        import json as _json
        from src.rust_core import get_rust_core_binary, install_rust_multicall_driver

        _host_clang = os.environ.get("MACOS_CROSS_CLANG", "").strip() or (find_llvm_tool("clang") or "")
        _host_clangxx = os.environ.get("MACOS_CROSS_CLANGXX", "").strip() or (find_llvm_tool("clang++") or "")
        _host_ld64 = os.environ.get("LD64_LLD_BIN", "").strip() or (find_llvm_tool("ld64.lld") or "")
        if host.is_harmonyos and harmonyos_tools:
            _host_clang = os.environ.get("MACOS_CROSS_CLANG", "").strip() or str(harmonyos_tools.get("clang", "") or _host_clang)
            _host_clangxx = os.environ.get("MACOS_CROSS_CLANGXX", "").strip() or str(harmonyos_tools.get("clang++", "") or _host_clangxx)
            _host_ld64 = os.environ.get("LD64_LLD_BIN", "").strip() or str(harmonyos_tools.get("ld64.lld", "") or _host_ld64)
        if host.is_windows and (not _host_clang or not _host_ld64):
            from src.host_adapter import discover_windows_tools as _dwt

            _wt = _dwt()
            _host_clang = _host_clang or _wt.get("clang", "")
            _host_clangxx = _host_clangxx or _wt.get("clang++", "")
            _host_ld64 = _host_ld64 or str(bin_dir / "ld64.lld.exe" if (bin_dir / "ld64.lld.exe").is_file() else _wt.get("ld64.lld", ""))
        if _host_ld64 and _host_ld64 != _initial_ld64_bin:
            _lld_probe = probe_ld64_lld_parallel_flags(_host_ld64)
            _lld_sup_threads = bool(_lld_probe.get("supports_threads", False))
            _lld_sup_thinlto = bool(_lld_probe.get("supports_thinlto_jobs", False))
            _lld_threads = int(_lld_probe.get("threads") or _lld_threads)
            env_vars["APPLE_CROSS_LLD_SUPPORTS_THREADS"] = "1" if _lld_sup_threads else "0"
            env_vars["APPLE_CROSS_LLD_SUPPORTS_THINLTO_JOBS"] = "1" if _lld_sup_thinlto else "0"
            env_vars["APPLE_CROSS_LLD_THREADS"] = str(_lld_threads)
        _driver_cfgs: dict[str, dict[str, object]] = {}
        for _lbl, _arch, _is_cxx, _brew in (
            ("macos-arm64-clang", "arm64", False, brew_sysroot_arm64),
            ("macos-arm64-clang++", "arm64", True, brew_sysroot_arm64),
            ("macos-x64-clang", "x86_64", False, brew_sysroot_x64),
            ("macos-x64-clang++", "x86_64", True, brew_sysroot_x64),
        ):
            _driver_cfgs[_lbl] = {
                "mode": "macos-clang",
                "arch": _arch,
                "is_cxx": _is_cxx,
                "compiler_path": _host_clangxx if _is_cxx else _host_clang,
                "sdk_path": str(staged.sdk_path),
                "deployment_target": deployment_target,
                "swift_macosx_dir": str(staged.swift_macosx_dir) if staged.swift_macosx_dir else "",
                "clang_rt_path": str(staged.clang_rt_path) if staged.clang_rt_path else "",
                "cxx_include_dir": str(staged.cxx_include_dir) if (_is_cxx and staged.cxx_include_dir) else "",
                "clang_include_dir": str(staged.clang_include_dir) if staged.clang_include_dir else "",
                "clang_resource_dir": str(clang_res_dir) if clang_res_dir else "",
                "brew_sysroot_dir": str(_brew) if _brew else "",
                "bin_dir": str(bin_dir),
                "lld_supports_threads": _lld_sup_threads,
                "lld_supports_thinlto_jobs": _lld_sup_thinlto,
                "lld_threads": _lld_threads,
            }
        _driver_cfgs["macos-ld64"] = {
            "mode": "macos-ld64",
            "linker_path": _host_ld64,
            "sdk_path": str(staged.sdk_path),
            "swift_macosx_dir": str(staged.swift_macosx_dir) if staged.swift_macosx_dir else "",
            "clang_rt_path": str(staged.clang_rt_path) if staged.clang_rt_path else "",
            "brew_sysroot_arm64": str(brew_sysroot_arm64) if brew_sysroot_arm64 else "",
            "brew_sysroot_x64": str(brew_sysroot_x64) if brew_sysroot_x64 else "",
            "bin_dir": str(bin_dir),
            "lld_supports_threads": _lld_sup_threads,
            "lld_supports_thinlto_jobs": _lld_sup_thinlto,
            "lld_threads": _lld_threads,
        }
        _ld64_wrap_cfg: dict[str, object] = {
            "mode": "ld64-wrapper",
            "linker_path": _host_ld64,
            "macosx_sdk": str(staged.sdk_path),
            "iphoneos_sdk": str(staged.iphoneos_sdk_path) if staged.iphoneos_sdk_path else "",
            "iphonesimulator_sdk": str(staged.iphonesimulator_sdk_path) if staged.iphonesimulator_sdk_path else "",
            "watchos_sdk": str(staged.watchos_sdk_path) if staged.watchos_sdk_path else "",
            "watchsimulator_sdk": str(staged.watchsimulator_sdk_path) if staged.watchsimulator_sdk_path else "",
            "appletvos_sdk": str(staged.appletvos_sdk_path) if staged.appletvos_sdk_path else "",
            "appletvsimulator_sdk": str(staged.appletvsimulator_sdk_path) if staged.appletvsimulator_sdk_path else "",
            "xros_sdk": str(staged.xros_sdk_path) if staged.xros_sdk_path else "",
            "xrsimulator_sdk": str(staged.xrsimulator_sdk_path) if staged.xrsimulator_sdk_path else "",
            "swift_lib_dir": str(staged.swift_macosx_dir) if staged.swift_macosx_dir else "",
            "clang_rt_osx": str(staged.clang_rt_path) if staged.clang_rt_path else "",
            "clang_rt_ios": str(staged.clang_rt_ios_path) if staged.clang_rt_ios_path else "",
            "clang_rt_iossim": str(staged.clang_rt_iossim_path) if staged.clang_rt_iossim_path else "",
            "ios_scene_bridge_obj": env_vars.get("APPLE_CROSS_IOS_SCENE_BRIDGE_OBJ", ""),
            "iossim_scene_bridge_obj": env_vars.get("APPLE_CROSS_IOSSIM_SCENE_BRIDGE_OBJ", ""),
            "lld_supports_threads": _lld_sup_threads,
            "lld_supports_thinlto_jobs": _lld_sup_thinlto,
            "lld_threads": _lld_threads,
        }
        if staged.iphoneos_sdk_path:
            _ios_ld_d = work_dir / "ios-ld-bin"
            for _lbl, _is_cxx, _is_sim, _sdk_p, _rt_p in (
                ("ios-arm64-clang", False, False, staged.iphoneos_sdk_path, staged.clang_rt_ios_path),
                ("ios-arm64-clang++", True, False, staged.iphoneos_sdk_path, staged.clang_rt_ios_path),
                ("ios-sim-arm64-clang", False, True, staged.iphonesimulator_sdk_path or staged.iphoneos_sdk_path, staged.clang_rt_iossim_path),
                ("ios-sim-arm64-clang++", True, True, staged.iphonesimulator_sdk_path or staged.iphoneos_sdk_path, staged.clang_rt_iossim_path),
            ):
                _driver_cfgs[_lbl] = {
                    "mode": "ios-clang",
                    "arch": "arm64",
                    "is_cxx": _is_cxx,
                    "is_sim": _is_sim,
                    "compiler_path": _host_clangxx if _is_cxx else _host_clang,
                    "sdk_path": str(_sdk_p),
                    "deployment_target": ios_deployment_target,
                    "clang_rt_path": str(_rt_p) if _rt_p else "",
                    "cxx_include_dir": str(staged.cxx_include_dir) if (_is_cxx and staged.cxx_include_dir) else "",
                    "clang_include_dir": str(staged.clang_include_dir) if staged.clang_include_dir else "",
                    "clang_resource_dir": str(clang_res_dir) if clang_res_dir else "",
                    "ld_bin_dir": str(_ios_ld_d),
                    "bin_dir": str(bin_dir),
                    "lld_supports_threads": _lld_sup_threads,
                    "lld_supports_thinlto_jobs": _lld_sup_thinlto,
                    "lld_threads": _lld_threads,
                }
        if harmonyos_ld_paths:
            for _cfg_obj in _driver_cfgs.values():
                _cfg_obj["ld_library_paths"] = list(harmonyos_ld_paths)
            _ld64_wrap_cfg["ld_library_paths"] = list(harmonyos_ld_paths)
        (bin_dir / ".apple-cross-drivers.json").write_text(
            _json.dumps({"drivers": _driver_cfgs}, indent=2, sort_keys=True) + "\n",
            encoding="utf-8",
            newline="\n",
        )
        _core_bin = get_rust_core_binary()
        if _core_bin is not None:
            env_vars["APPLE_CROSS_RUST_CORE_BIN"] = str(_core_bin)
            rust_bin_dir = exec_work_dir / "rust-bin"
            rust_bin_dir.mkdir(parents=True, exist_ok=True)
            rust_ios_ld_dir: Path | None = None
            if staged.iphoneos_sdk_path:
                rust_ios_ld_dir = exec_work_dir / "rust-ios-ld-bin"
                rust_ios_ld_dir.mkdir(parents=True, exist_ok=True)
                install_rust_multicall_driver(rust_ios_ld_dir, "ld64.lld", _ld64_wrap_cfg, binary=_core_bin)
                install_rust_multicall_driver(rust_bin_dir, "ld64.lld", _ld64_wrap_cfg, binary=_core_bin)
                env_vars["APPLE_CROSS_RUST_IOS_LD_BIN"] = str(rust_ios_ld_dir)
            for _stem, _dcfg in _driver_cfgs.items():
                _rust_dcfg = dict(_dcfg)
                if rust_ios_ld_dir is not None and _rust_dcfg.get("mode") == "ios-clang":
                    _rust_dcfg["ld_bin_dir"] = str(rust_ios_ld_dir)
                install_rust_multicall_driver(rust_bin_dir, _stem, _rust_dcfg, binary=_core_bin)
            env_vars["APPLE_CROSS_RUST_BIN"] = str(rust_bin_dir)
    except Exception:
        rust_bin_dir = None

    if write_github_files:
        for key, val in env_vars.items():
            append_github_env(key, val)

        append_github_path(bin_dir)
        if rust_bin_dir is not None and rust_bin_dir.is_dir():
            append_github_path(rust_bin_dir)
        if host.is_windows:
            from src.host_adapter import discover_windows_tools

            win_clang = discover_windows_tools().get("clang", "")
            if win_clang:
                append_github_path(Path(win_clang).parent)
        if rcodesign_path is not None:
            append_github_path(rcodesign_path.parent)
        if dmg_path is not None:
            append_github_path(dmg_path.parent)

    log_info(
        f"Exported macOS cross-compilation environment (SDKROOT={staged.sdk_path}, "
        f"MACOSX_DEPLOYMENT_TARGET={deployment_target})"
    )

    return ExportedToolchain(
        bin_dir=bin_dir,
        cmake_toolchain_arm64=cmake_arm64,
        cmake_toolchain_x64=cmake_x64,
        wrappers=wrappers,
        env_vars=env_vars,
        codesign_shim_path=codesign_shim_path,
        meson_cross_arm64=meson_arm64,
        meson_cross_x64=meson_x64,
        cmake_toolchain_ios_arm64=cmake_ios_arm64,
        meson_cross_ios_arm64=meson_ios_arm64,
    )
