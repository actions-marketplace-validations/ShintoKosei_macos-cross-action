"""Host-agnostic execution layer for Linux, WSL2, Pure Native Windows, and Android Termux.

Provides:
- `detect_host_environment()`: normalizes `linux`, `wsl2`, `windows`, and `android-termux`.
- Android Termux (`aarch64` Bionic) TLS CA bundle auto-wiring (`$PREFIX/etc/tls/cert.pem`),
  shebang resolution (`$PREFIX/bin/bash` when `/usr/bin/env` is absent), FUSE `/sdcard`
  non-exec/no-symlink cache redirection, and `stage_ipa_for_local_idroid()`.
- Non-admin Windows symlink-free SDK extraction & synthesis (`DeferredSymlinkQueue`,
  `can_create_symlinks()`, `flatten_symlink_tree()`).
- Pure-Python deterministic x86_64 Windows PE32+ console `.exe` shim builder
  (`build_win64_pe_shim_exe()`) + structural parser (`parse_pe32plus_shim_metadata()`),
  bypassing `cmd.exe` metacharacter parsing so Ninja, CMake, Cargo, Go, and SwiftDriver
  spawn cross-compilers directly via Win32 `CreateProcessW`.
- Cross-platform Python compiler/linker/swiftc/codesign driver with automatic UTF-8
  `@response.rsp` spilling when command lines exceed 7,000 characters.
"""

from __future__ import annotations

import dataclasses
import json
import os
import posixpath
import re
import shlex
import shutil
import struct
import subprocess
import sys
import tempfile
import uuid
import zipfile
from pathlib import Path
from typing import Any, Mapping, Sequence

from src.common import (
    DEFAULT_HARMONYBREW_ROOT,
    LLVM_PREFERRED_VERSIONS,
    ensure_executable,
    find_llvm_tool,
    find_wasi_runtime,
    get_host_arch,
    is_ashell_environment,
    is_drvfs_or_9p_path,
    is_harmonyos_environment,
    is_wsl_environment,
    log_info,
    log_warn,
    sanitize_wsl_path,
)

DEFAULT_TERMUX_PREFIX = "/data/data/com.termux/files/usr"
DEFAULT_PROCURSUS_PREFIX = "/var/jb"
DEFAULT_RSP_THRESHOLD_CHARS = 24000

_ANDROID_FUSE_PREFIXES: tuple[str, ...] = (
    "/sdcard",
    "/storage/emulated",
    "/storage/self",
    "/mnt/sdcard",
    "/mnt/runtime",
    "/mnt/media_rw",
    "/mnt/pass_through",
)

_ANDROID_FUSE_FSTYPES: tuple[str, ...] = (
    "fuse",
    "sdcardfs",
    "esdfs",
    "vfat",
    "exfat",
    "msdos",
)


@dataclasses.dataclass(frozen=True)
class HostInfo:
    """Normalized execution host capabilities and paths."""

    host_kind: str  # "linux" | "wsl2" | "windows" | "android-termux" | "harmonyos" | "ios-ashell" | "ios-native"
    arch: str
    is_windows: bool
    is_wsl: bool
    is_termux: bool
    exe_suffix: str
    termux_prefix: Path | None = None
    tls_ca_bundle: Path | None = None
    is_harmonyos: bool = False
    uses_musl: bool = False
    host_os: str = ""
    host_tag: str = ""
    harmonybrew_prefix: Path | None = None
    ld_library_paths: tuple[Path, ...] = ()
    is_ashell: bool = False
    uses_wasi: bool = False
    wasi_runtime: str = ""
    max_concurrency: int = 0
    allow_fork: bool = True
    git_fallback: str = ""
    is_ios_native: bool = False
    ios_track: str = ""  # "ashell-wasi" | "ios-native" | ""
    procursus_prefix: Path | None = None
    is_idroid: bool = False

    def __post_init__(self) -> None:
        if not self.host_os:
            object.__setattr__(self, "host_os", "ios" if (self.is_ashell or self.is_ios_native) else self.host_kind)
        if not self.host_tag:
            if self.is_ios_native:
                arch_tag = "arm64" if self.arch in ("aarch64", "arm64") else self.arch
                object.__setattr__(self, "host_tag", f"ios-native-{arch_tag}")
            elif self.is_ashell:
                object.__setattr__(self, "host_tag", "ios-ashell-wasi")
            else:
                arch_tag = "arm64" if self.arch in ("aarch64", "arm64") and self.is_harmonyos else self.arch
                object.__setattr__(self, "host_tag", f"{self.host_os}-{arch_tag}")
        if not self.ios_track:
            if self.is_ios_native:
                object.__setattr__(self, "ios_track", "ios-native")
            elif self.is_ashell:
                object.__setattr__(self, "ios_track", "ashell-wasi")
        if self.is_windows and self.allow_fork:
            object.__setattr__(self, "allow_fork", False)


def is_termux_environment(
    environ: Mapping[str, str] | None = None,
    *,
    bionic_linker_path: str | Path = "/system/bin/linker64",
    default_prefix_path: str | Path = DEFAULT_TERMUX_PREFIX,
) -> bool:
    """Return True when running inside Android Termux (`aarch64` / `x86_64` Bionic)."""
    env = os.environ if environ is None else environ
    override = env.get("APPLE_CROSS_HOST_OVERRIDE", "").strip().lower()
    if override:
        return override in ("android-termux", "termux", "android")

    if env.get("TERMUX_VERSION", "").strip():
        return True
    if env.get("TERMUX_APP_PID", "").strip() or env.get("TERMUX_APK_RELEASE", "").strip():
        return True

    prefix = env.get("PREFIX", "").strip().replace("\\", "/")
    if "com.termux" in prefix:
        return True

    try:
        if Path(bionic_linker_path).exists() and Path(default_prefix_path).is_dir():
            return True
    except OSError:
        pass
    return False


def resolve_host_tls_ca_file(
    environ: Mapping[str, str] | None = None,
    *,
    termux_prefix: str | Path | None = None,
) -> Path | None:
    """Locate a valid PEM CA bundle, prioritizing SSL_CERT_FILE and Termux `$PREFIX/etc/tls/cert.pem`."""
    env = os.environ if environ is None else environ
    for env_key in ("SSL_CERT_FILE", "CURL_CA_BUNDLE"):
        explicit = env.get(env_key, "").strip()
        if explicit:
            p = Path(explicit)
            if p.is_file():
                return p

    candidates: list[Path] = []
    if termux_prefix is not None:
        candidates.append(Path(termux_prefix) / "etc" / "tls" / "cert.pem")
    env_prefix = env.get("PREFIX", "").strip()
    if env_prefix:
        candidates.append(Path(env_prefix) / "etc" / "tls" / "cert.pem")
    candidates.extend(
        [
            Path(DEFAULT_TERMUX_PREFIX) / "etc" / "tls" / "cert.pem",
            Path("/etc/ssl/certs/ca-certificates.crt"),
            Path("/etc/pki/tls/certs/ca-bundle.crt"),
            Path("/etc/ssl/cert.pem"),
        ]
    )
    for cand in candidates:
        try:
            if cand.is_file():
                return cand
        except OSError:
            continue
    return None


def configure_host_tls(environ: dict[str, str] | None = None) -> str | None:
    """Wire `SSL_CERT_FILE` and `CURL_CA_BUNDLE` automatically on Android Termux."""
    target_env = os.environ if environ is None else environ
    if not is_termux_environment(target_env):
        existing = target_env.get("SSL_CERT_FILE", "").strip()
        return existing if (existing and Path(existing).is_file()) else None

    prefix = target_env.get("PREFIX", "").strip() or DEFAULT_TERMUX_PREFIX
    ca_file = resolve_host_tls_ca_file(target_env, termux_prefix=prefix)
    if ca_file is None:
        return None
    ca_str = str(ca_file)
    if not target_env.get("SSL_CERT_FILE", "").strip():
        target_env["SSL_CERT_FILE"] = ca_str
    if not target_env.get("CURL_CA_BUNDLE", "").strip():
        target_env["CURL_CA_BUNDLE"] = ca_str
    return ca_str


def _detect_idroid_markers(
    env: Mapping[str, str],
    *,
    uname_sysname: str | None = None,
    uname_release: str | None = None,
    idroid_marker_paths: Sequence[str | Path] = ("/etc/idroid-release", "/var/idroid"),
) -> bool:
    for key in ("IDROID_ROOT", "IDROID_KERNEL", "IKERNEL", "APPLE_CROSS_IDROID"):
        if env.get(key, "").strip().lower() not in ("", "0", "false", "no", "off"):
            return True
    parts = [uname_sysname or "", uname_release or ""]
    if not any(parts) and hasattr(os, "uname"):
        try:
            un = os.uname()
            parts = [un.sysname, un.release, un.version]
        except OSError:
            pass
    joined = " ".join(parts).lower()
    if "ikernel" in joined or "idroid" in joined:
        return True
    for mp in idroid_marker_paths:
        try:
            if Path(mp).exists():
                return True
        except OSError:
            continue
    return False


def _has_ashell_sandbox_markers(
    env: Mapping[str, str],
    *,
    home_dir: str | Path | None = None,
    cwd: str | Path | None = None,
) -> bool:
    """Return True if process env/paths exhibit unjailbroken `a-Shell` app-sandbox markers (ASHELL-HOST-05)."""
    if (
        env.get("APP_SANDBOX_CONTAINER_ID", "").strip()
        or env.get("ASHELL_ENV", "").strip()
        or env.get("ASHELL_VERSION", "").strip()
        or env.get("IOS_SYSTEM", "").strip()
    ):
        return True
    if "wasm32-wasip1" in env.get("CCC_OVERRIDE_OPTIONS", ""):
        return True
    if "a-Shell" in env.get("PYTHONHOME", "") or "a-Shell" in env.get("TMPDIR", ""):
        return True
    for candidate in (
        env.get("HOME", ""),
        env.get("PWD", ""),
        env.get("TMPDIR", ""),
        str(home_dir) if home_dir is not None else "",
        str(cwd) if cwd is not None else "",
    ):
        if "/Containers/Data/Application/" in candidate.replace("\\", "/"):
            return True
    return False


_DEFAULT_SYSTEM_VERSION_PLIST = "/System/Library/CoreServices/SystemVersion.plist"


def _read_system_version_is_macos(plist_path: Path) -> bool:
    """Return True if an Apple SystemVersion.plist exists and identifies macOS / Mac OS X."""
    import plistlib

    try:
        if not plist_path.is_file():
            return False
        raw = plist_path.read_bytes()
    except OSError:
        return False
    try:
        parsed = plistlib.loads(raw)
        if isinstance(parsed, dict):
            prod = str(parsed.get("ProductName") or "").strip().lower()
            if prod:
                return ("macos" in prod) or ("mac os x" in prod)
    except Exception:
        pass
    text = raw.decode("utf-8", errors="ignore").lower()
    return ("macos" in text) or ("mac os x" in text)


def _probe_darwin_hw_machine(
    uname_machine: str | None,
    hw_machine: str | None,
    *,
    real_is_darwin: bool,
) -> str:
    if hw_machine is not None and hw_machine.strip():
        return hw_machine.strip()
    if uname_machine and uname_machine.strip():
        return uname_machine.strip()
    if hasattr(os, "uname"):
        try:
            m = os.uname().machine.strip()
            if m:
                if m.startswith(("iPhone", "iPad", "iPod")) or not real_is_darwin:
                    return m
        except OSError:
            pass
    if real_is_darwin:
        try:
            res = subprocess.run(
                ["sysctl", "-n", "hw.machine"],
                capture_output=True,
                text=True,
                timeout=2,
                check=False,
            )
            if res.returncode == 0 and res.stdout.strip():
                return res.stdout.strip()
        except (OSError, subprocess.SubprocessError):
            pass
    return ""


def is_ios_native_environment(
    environ: Mapping[str, str] | None = None,
    *,
    sys_platform: str | None = None,
    uname_sysname: str | None = None,
    uname_release: str | None = None,
    uname_machine: str | None = None,
    hw_machine: str | None = None,
    jb_root_path: str | Path = DEFAULT_PROCURSUS_PREFIX,
    procursus_bin_path: str | Path = "/var/jb/usr/bin",
    system_version_plist: str | Path = _DEFAULT_SYSTEM_VERSION_PLIST,
    idroid_marker_paths: Sequence[str | Path] = ("/etc/idroid-release", "/var/idroid"),
    home_dir: str | Path | None = None,
    cwd: str | Path | None = None,
) -> bool:
    """Return True for Sixth Host Track B: Jailbroken iOS/iPadOS (Procursus/OpenSSH) or iDroid Root POSIX."""
    env = os.environ if environ is None else environ
    override = env.get("APPLE_CROSS_HOST_OVERRIDE", "").strip().lower()
    if override:
        return override in (
            "ios-native",
            "ios-jailbroken",
            "ios-root",
            "ios-ssh",
            "ios-procursus",
            "idroid",
            "idroid-ios",
        )

    native_flag = env.get("APPLE_CROSS_IOS_NATIVE", "").strip().lower()
    if native_flag in ("1", "true", "yes", "on"):
        return True
    if native_flag in ("0", "false", "no", "off"):
        return False

    ashell_flag = env.get("APPLE_CROSS_ASHELL", "").strip().lower()
    if ashell_flag in ("1", "true", "yes", "on"):
        return False

    # Inside an unjailbroken App Store a-Shell container (even when running inside iDroid), stay on Track A WASI
    if _has_ashell_sandbox_markers(env, home_dir=home_dir, cwd=cwd):
        return False

    eff_plat = (sys.platform if sys_platform is None else sys_platform).strip().lower()
    if eff_plat.startswith("win"):
        return False

    if eff_plat == "ios":
        return True

    if _detect_idroid_markers(
        env,
        uname_sysname=uname_sysname,
        uname_release=uname_release,
        idroid_marker_paths=idroid_marker_paths,
    ):
        return True

    has_procursus = False
    for cand_dir in (
        Path(env["PROCURSUS_PREFIX"]) if env.get("PROCURSUS_PREFIX", "").strip() else None,
        Path(jb_root_path) if jb_root_path else None,
        Path(procursus_bin_path) if procursus_bin_path else None,
    ):
        if cand_dir is None:
            continue
        try:
            if cand_dir.is_dir():
                has_procursus = True
                break
        except OSError:
            continue
    if has_procursus:
        return True

    real_sysname = ""
    if hasattr(os, "uname"):
        try:
            real_sysname = os.uname().sysname
        except OSError:
            real_sysname = ""
    real_is_darwin = real_sysname == "Darwin" or sys.platform == "darwin"
    eff_sysname = uname_sysname if uname_sysname is not None else real_sysname
    is_darwin = eff_sysname == "Darwin" or eff_plat == "darwin"

    if is_darwin:
        machine = _probe_darwin_hw_machine(uname_machine, hw_machine, real_is_darwin=real_is_darwin)
        if machine.startswith(("iPhone", "iPad", "iPod")):
            return True
        sv_explicit = str(system_version_plist) != _DEFAULT_SYSTEM_VERSION_PLIST
        if real_is_darwin or sv_explicit:
            if not _read_system_version_is_macos(Path(system_version_plist)):
                return True

    return False


def discover_ios_native_tools(
    environ: Mapping[str, str] | None = None,
    *,
    procursus_prefix: str | Path | None = None,
    home_dir: str | Path | None = None,
) -> dict[str, str]:
    """Discover native `aarch64-apple-ios` Mach-O `apple-cross-core` and Procursus/local tools."""
    env = os.environ if environ is None else environ
    prefix = (
        Path(procursus_prefix)
        if procursus_prefix is not None
        else Path(env.get("PROCURSUS_PREFIX", "").strip() or DEFAULT_PROCURSUS_PREFIX)
    )
    home = Path(home_dir) if home_dir is not None else Path.home()
    search_dirs: list[Path] = [
        prefix / "usr" / "local" / "bin",
        prefix / "usr" / "bin",
        prefix / "bin",
        home / ".local" / "bin",
        home / "Library" / "bin",
        Path("/usr/local/bin"),
        Path("/usr/bin"),
        Path("/bin"),
    ]
    for raw_p in env.get("PATH", "").split(os.pathsep):
        if raw_p.strip():
            cand = Path(raw_p.strip())
            if cand not in search_dirs:
                search_dirs.append(cand)

    found: dict[str, str] = {}
    for explicit_key in ("APPLE_CROSS_RUST_CORE_BIN", "APPLE_CROSS_IOS_CORE_BIN"):
        exp = env.get(explicit_key, "").strip()
        if exp and Path(exp).is_file():
            found["apple-cross-core"] = exp
            break

    tool_names = (
        "apple-cross-core",
        "clang",
        "clang++",
        "ld64.lld",
        "ld",
        "llvm-ar",
        "llvm-lipo",
        "llvm-strip",
        "ar",
        "lipo",
        "strip",
        "codesign",
        "ldid",
        "git",
        "python3",
        "sshd",
    )
    for stem in tool_names:
        if stem in found:
            continue
        aliases = ("apple-cross-core-ios-arm64", stem) if stem == "apple-cross-core" else (stem,)
        for d in search_dirs:
            hit_path: Path | None = None
            for nm in aliases:
                p = d / nm
                try:
                    if p.is_file():
                        hit_path = p
                        break
                except OSError:
                    continue
            if hit_path is not None:
                found[stem] = str(hit_path)
                break
    return found


def _build_ios_native_host_info(
    arch: str,
    env: Mapping[str, str],
    *,
    jb_root_path: str | Path = DEFAULT_PROCURSUS_PREFIX,
    procursus_bin_path: str | Path = "/var/jb/usr/bin",
    is_idroid: bool = False,
) -> HostInfo:
    procursus_pref: Path | None = None
    env_pref = env.get("PROCURSUS_PREFIX", "").strip()
    if env_pref and Path(env_pref).is_dir():
        procursus_pref = Path(env_pref)
    elif jb_root_path and Path(jb_root_path).is_dir():
        procursus_pref = Path(jb_root_path)
    elif procursus_bin_path and Path(procursus_bin_path).is_dir():
        procursus_pref = Path(procursus_bin_path).parent.parent
    tag_arch = "arm64" if arch in ("aarch64", "arm64") else arch
    return HostInfo(
        host_kind="ios-native",
        arch=arch or "arm64",
        is_windows=False,
        is_wsl=False,
        is_termux=False,
        exe_suffix="",
        tls_ca_bundle=resolve_host_tls_ca_file(env),
        is_harmonyos=False,
        uses_musl=False,
        host_os="ios",
        host_tag=f"ios-native-{tag_arch}",
        is_ashell=False,
        uses_wasi=False,
        wasi_runtime="",
        max_concurrency=0,
        allow_fork=True,
        git_fallback="git",
        is_ios_native=True,
        ios_track="ios-native",
        procursus_prefix=procursus_pref,
        is_idroid=is_idroid,
    )


def _build_ashell_host_info(
    arch: str,
    env: Mapping[str, str],
) -> HostInfo:
    raw_engine = env.get("ASHELL_WASI_ENGINE", "").strip().lower()
    default_rt = "ashell-wasmkit" if raw_engine in ("wasmkit", "wasmkitcommand", "native-wasmkit") else "ashell-wkwebview"
    return HostInfo(
        host_kind="ios-ashell",
        arch=arch or "arm64",
        is_windows=False,
        is_wsl=False,
        is_termux=False,
        exe_suffix="",
        tls_ca_bundle=resolve_host_tls_ca_file(env),
        is_harmonyos=False,
        uses_musl=False,
        host_os="ios",
        host_tag="ios-ashell-wasi",
        is_ashell=True,
        uses_wasi=True,
        wasi_runtime=env.get("APPLE_CROSS_WASI_RUNTIME", "").strip() or default_rt,
        max_concurrency=2,
        allow_fork=False,
        git_fallback="lg2",
        is_ios_native=False,
        ios_track="ashell-wasi",
    )


def _build_harmonyos_host_info(
    arch: str,
    env: Mapping[str, str],
) -> HostInfo:
    hb_root: Path | None = None
    for raw_r in (
        env.get("APPLE_CROSS_HARMONYBREW_ROOT", "").strip(),
        env.get("HARMONYBREW_PREFIX", "").strip(),
        DEFAULT_HARMONYBREW_ROOT,
        str(Path(env.get("HOME", "").strip()) / ".harmonybrew") if env.get("HOME", "").strip() else "",
    ):
        if raw_r:
            rp = Path(raw_r)
            try:
                if rp.is_dir():
                    hb_root = rp
                    break
            except OSError:
                continue
    if hb_root is None:
        hb_root = Path(DEFAULT_HARMONYBREW_ROOT)

    lib_dirs: list[Path] = []
    for rel in ("opt/llvm/lib", "opt/lld/lib", "musl-compat", "lib/musl-compat", "lib"):
        cand = hb_root / rel
        try:
            if cand.is_dir() and cand not in lib_dirs:
                lib_dirs.append(cand)
        except OSError:
            continue

    # HarmonyOS Phone WASI fallback: when native LLVM 19+ clang or ld64.lld is absent,
    # detect wasmtime / iwasm and automatically enable llvm-apple-wasi + apple-cross-core.wasm.
    hb_tools = discover_harmonyos_tools(env, probe_versions=False)
    native_clang = str(hb_tools.get("clang", "") or "")
    native_ld64 = str(hb_tools.get("ld64.lld", "") or "")
    has_native_llvm19 = bool(
        native_clang
        and native_ld64
        and not _is_ohos_sdk_legacy_path(Path(native_clang))
        and not _is_ohos_sdk_legacy_path(Path(native_ld64))
    )
    force_wasi = env.get("APPLE_CROSS_FORCE_WASI", "").strip().lower() in ("1", "true", "yes")
    wasi_rt = find_wasi_runtime(env) or ""
    uses_wasi = (not has_native_llvm19 and bool(wasi_rt)) or force_wasi
    if uses_wasi and not wasi_rt:
        wasi_rt = "wasmtime"

    tag_arch = "arm64" if arch in ("aarch64", "arm64") else arch
    return HostInfo(
        host_kind="harmonyos",
        arch=arch,
        is_windows=False,
        is_wsl=False,
        is_termux=False,
        exe_suffix="",
        tls_ca_bundle=resolve_host_tls_ca_file(env),
        is_harmonyos=True,
        uses_musl=True,
        host_os="harmonyos",
        host_tag=f"harmonyos-{tag_arch}",
        harmonybrew_prefix=hb_root,
        ld_library_paths=tuple(lib_dirs),
        is_ashell=False,
        uses_wasi=uses_wasi,
        wasi_runtime=wasi_rt if uses_wasi else "",
        max_concurrency=2 if uses_wasi else 0,
        allow_fork=True,
    )


def detect_host_environment(
    environ: Mapping[str, str] | None = None,
    *,
    os_name: str | None = None,
    sys_platform: str | None = None,
    uname_sysname: str | None = None,
    uname_release: str | None = None,
    uname_machine: str | None = None,
    hw_machine: str | None = None,
    interop_path: str | Path = "/proc/sys/fs/binfmt_misc/WSLInterop",
    proc_version_path: str | Path = "/proc/version",
    harmonybrew_path: str | Path = DEFAULT_HARMONYBREW_ROOT,
    system_param_dir: str | Path = "/system/etc/param",
    jb_root_path: str | Path = DEFAULT_PROCURSUS_PREFIX,
    procursus_bin_path: str | Path = "/var/jb/usr/bin",
    system_version_plist: str | Path = _DEFAULT_SYSTEM_VERSION_PLIST,
    idroid_marker_paths: Sequence[str | Path] = ("/etc/idroid-release", "/var/idroid"),
    home_dir: str | Path | None = None,
    cwd: str | Path | None = None,
) -> HostInfo:
    """Detect Linux, WSL2, Native Windows, Android Termux, HarmonyOS, or Sixth Host Dual-Track iOS."""
    env = os.environ if environ is None else environ
    eff_os_name = os.name if os_name is None else os_name
    eff_platform = sys.platform if sys_platform is None else sys_platform
    arch = get_host_arch()
    override = env.get("APPLE_CROSS_HOST_OVERRIDE", "").strip().lower()

    if override in ("windows", "win32", "windows-native"):
        return HostInfo(
            host_kind="windows",
            arch=arch,
            is_windows=True,
            is_wsl=False,
            is_termux=False,
            exe_suffix=".exe",
            host_os="windows",
            host_tag=f"windows-{arch}",
        )
    if override in ("ios-native", "ios-jailbroken", "ios-root", "ios-ssh", "ios-procursus", "idroid", "idroid-ios"):
        return _build_ios_native_host_info(
            arch,
            env,
            jb_root_path=jb_root_path,
            procursus_bin_path=procursus_bin_path,
            is_idroid=override in ("idroid", "idroid-ios")
            or _detect_idroid_markers(
                env,
                uname_sysname=uname_sysname,
                uname_release=uname_release,
                idroid_marker_paths=idroid_marker_paths,
            ),
        )
    if not override and env.get("APPLE_CROSS_IOS_NATIVE", "").strip().lower() in ("1", "true", "yes", "on"):
        return _build_ios_native_host_info(
            arch,
            env,
            jb_root_path=jb_root_path,
            procursus_bin_path=procursus_bin_path,
            is_idroid=_detect_idroid_markers(
                env,
                uname_sysname=uname_sysname,
                uname_release=uname_release,
                idroid_marker_paths=idroid_marker_paths,
            ),
        )
    if override in ("ios-ashell", "ios-ashell-wasi", "ashell", "a-shell"):
        return _build_ashell_host_info(arch, env)
    if not override and env.get("APPLE_CROSS_ASHELL", "").strip().lower() in ("1", "true", "yes", "on"):
        return _build_ashell_host_info(arch, env)
    if override in ("harmonyos", "openharmony", "harmonyos-arm64", "ohos"):
        return _build_harmonyos_host_info(arch, env)
    if not override and env.get("APPLE_CROSS_HARMONYOS", "").strip().lower() in ("1", "true", "yes", "on"):
        return _build_harmonyos_host_info(arch, env)
    if override in ("android-termux", "termux", "android"):
        prefix = Path(env.get("PREFIX", "").strip() or DEFAULT_TERMUX_PREFIX)
        ca = resolve_host_tls_ca_file(env, termux_prefix=prefix)
        return HostInfo(
            host_kind="android-termux",
            arch=arch,
            is_windows=False,
            is_wsl=False,
            is_termux=True,
            exe_suffix="",
            termux_prefix=prefix,
            tls_ca_bundle=ca,
            host_os="android-termux",
            host_tag=f"android-termux-{arch}",
        )
    if override in ("wsl", "wsl2"):
        return HostInfo(
            host_kind="wsl2",
            arch=arch,
            is_windows=False,
            is_wsl=True,
            is_termux=False,
            exe_suffix="",
            host_os="wsl2",
            host_tag=f"wsl2-{arch}",
        )
    if override == "linux":
        return HostInfo(
            host_kind="linux",
            arch=arch,
            is_windows=False,
            is_wsl=False,
            is_termux=False,
            exe_suffix="",
            host_os="linux",
            host_tag=f"linux-{arch}",
        )

    if eff_os_name == "nt" or eff_platform.startswith("win"):
        return HostInfo(
            host_kind="windows",
            arch=arch,
            is_windows=True,
            is_wsl=False,
            is_termux=False,
            exe_suffix=".exe",
            host_os="windows",
            host_tag=f"windows-{arch}",
        )

    # ASHELL-HOST-05: prioritize a-Shell app-sandbox markers ahead of generic iOS/iDroid checks
    # so `a-Shell` running inside `iDroid` always classifies as Track A (`ios-ashell`).
    if _has_ashell_sandbox_markers(env, home_dir=home_dir, cwd=cwd):
        return _build_ashell_host_info(arch, env)

    if is_ios_native_environment(
        env,
        sys_platform=eff_platform,
        uname_sysname=uname_sysname,
        uname_release=uname_release,
        uname_machine=uname_machine,
        hw_machine=hw_machine,
        jb_root_path=jb_root_path,
        procursus_bin_path=procursus_bin_path,
        system_version_plist=system_version_plist,
        idroid_marker_paths=idroid_marker_paths,
        home_dir=home_dir,
        cwd=cwd,
    ):
        return _build_ios_native_host_info(
            arch,
            env,
            jb_root_path=jb_root_path,
            procursus_bin_path=procursus_bin_path,
            is_idroid=_detect_idroid_markers(
                env,
                uname_sysname=uname_sysname,
                uname_release=uname_release,
                idroid_marker_paths=idroid_marker_paths,
            ),
        )

    if is_ashell_environment(env, sys_platform=eff_platform):
        return _build_ashell_host_info(arch, env)

    if is_harmonyos_environment(
        env,
        sys_platform=eff_platform,
        uname_sysname=uname_sysname,
        harmonybrew_path=harmonybrew_path,
        system_param_dir=system_param_dir,
    ):
        return _build_harmonyos_host_info(arch, env)

    if is_termux_environment(env):
        prefix = Path(env.get("PREFIX", "").strip() or DEFAULT_TERMUX_PREFIX)
        ca = resolve_host_tls_ca_file(env, termux_prefix=prefix)
        return HostInfo(
            host_kind="android-termux",
            arch=arch,
            is_windows=False,
            is_wsl=False,
            is_termux=True,
            exe_suffix="",
            termux_prefix=prefix,
            tls_ca_bundle=ca,
            host_os="android-termux",
            host_tag=f"android-termux-{arch}",
        )

    if is_wsl_environment(
        env, interop_path=interop_path, proc_version_path=proc_version_path
    ):
        return HostInfo(
            host_kind="wsl2",
            arch=arch,
            is_windows=False,
            is_wsl=True,
            is_termux=False,
            exe_suffix="",
            host_os="wsl2",
            host_tag=f"wsl2-{arch}",
        )

    return HostInfo(
        host_kind="linux",
        arch=arch,
        is_windows=False,
        is_wsl=False,
        is_termux=False,
        exe_suffix="",
        tls_ca_bundle=resolve_host_tls_ca_file(env),
        host_os="linux",
        host_tag=f"linux-{arch}",
    )


def posix_bash_shebang(
    host: HostInfo | None = None,
    *,
    environ: Mapping[str, str] | None = None,
) -> str:
    """Return a kernel-safe bash shebang (`#!$PREFIX/bin/bash` on Termux where `/usr/bin/env` is absent)."""
    info = host or detect_host_environment(environ)
    if info.is_termux:
        candidates: list[Path] = []
        if info.termux_prefix is not None:
            candidates.append(info.termux_prefix / "bin" / "bash")
            candidates.append(info.termux_prefix / "bin" / "env")
        candidates.append(Path(DEFAULT_TERMUX_PREFIX) / "bin" / "bash")
        for cand in candidates:
            if cand.name == "bash" and cand.is_file():
                return f"#!{cand}"
            if cand.name == "env" and cand.is_file():
                return f"#!{cand} bash"
        found_bash = shutil.which("bash")
        if found_bash and not Path("/usr/bin/env").exists():
            return f"#!{found_bash}"
    return "#!/usr/bin/env bash"


def is_android_fuse_path(
    path: str | Path,
    mounts_text: str | None = None,
) -> bool:
    """Return True when `path` resides on Android FUSE / sdcardfs shared storage (`/sdcard`, `/storage/emulated/*`)."""
    raw = str(path).strip().replace("\\", "/")
    if not raw:
        return False
    expanded = os.path.expanduser(raw).replace("\\", "/")
    norm = posixpath.normpath(expanded) if expanded.startswith("/") else expanded

    for prefix in _ANDROID_FUSE_PREFIXES:
        if norm == prefix or norm.startswith(prefix + "/"):
            return True

    if mounts_text:
        if not norm.startswith("/"):
            return False
        best_mp = ""
        best_fs = ""
        for raw_line in mounts_text.splitlines():
            line = raw_line.strip()
            if not line or line.startswith("#"):
                continue
            if " - " in line:
                left, right = line.split(" - ", 1)
                lp, rp = left.split(), right.split()
                if len(lp) >= 5 and len(rp) >= 1:
                    mp, fs = posixpath.normpath(lp[4].replace("\\040", " ")), rp[0].lower()
                else:
                    continue
            else:
                parts = line.split()
                if len(parts) >= 3:
                    mp, fs = posixpath.normpath(parts[1].replace("\\040", " ")), parts[2].lower()
                else:
                    continue
            matched = True if mp == "/" else (norm == mp or norm.startswith(mp + "/"))
            if matched and len(mp) >= len(best_mp):
                best_mp = mp
                best_fs = fs
        if best_fs in _ANDROID_FUSE_FSTYPES and (
            best_mp.startswith(("/storage", "/sdcard", "/mnt"))
        ):
            return True
    return False


# ---------------------------------------------------------------------------
# Non-Admin Symlink-Free SDK Staging & Materialization
# ---------------------------------------------------------------------------


def is_flat_sdk_requested(environ: Mapping[str, str] | None = None) -> bool:
    """Return True when `APPLE_CROSS_FLAT_SDK=1` forces zero-symlink SDK materialization."""
    env = os.environ if environ is None else environ
    raw = env.get("APPLE_CROSS_FLAT_SDK", "").strip().lower()
    return raw in ("1", "true", "yes", "on")


def can_create_symlinks(
    probe_dir: str | Path | None = None,
    *,
    environ: Mapping[str, str] | None = None,
) -> bool:
    """Probe whether the current user & filesystem allow creating symlinks (False on non-admin Windows)."""
    if is_flat_sdk_requested(environ):
        return False
    base = Path(probe_dir) if probe_dir is not None else Path(tempfile.gettempdir())
    try:
        base.mkdir(parents=True, exist_ok=True)
    except OSError:
        return False
    probe_link = base / f".apple-cross-symprobe-{uuid.uuid4().hex[:10]}"
    try:
        os.symlink("symprobe_target", probe_link)
        return True
    except (OSError, NotImplementedError):
        return False
    finally:
        try:
            if probe_link.is_symlink() or probe_link.exists():
                probe_link.unlink()
        except OSError:
            pass


def _remove_lexisting_path(dst: Path) -> None:
    if not os.path.lexists(dst):
        return
    if dst.is_symlink():
        try:
            dst.unlink()
        except (PermissionError, IsADirectoryError, OSError):
            os.rmdir(dst)
    elif dst.is_dir():
        shutil.rmtree(dst)
    else:
        dst.unlink()


def _copy_materialized_path(src: Path, dst: Path) -> bool:
    """Copy a resolved file or directory into `dst` without creating symlinks."""
    if not src.exists():
        return False
    dst.parent.mkdir(parents=True, exist_ok=True)
    _remove_lexisting_path(dst)
    if src.is_dir():
        shutil.copytree(src, dst, symlinks=False, dirs_exist_ok=True)
    else:
        shutil.copy2(src, dst)
    return True


def safe_symlink_or_copy(
    src: str | Path,
    dst: Path,
    *,
    target_is_directory: bool = False,
    allow_symlinks: bool | None = None,
    resolve_base: Path | None = None,
) -> str:
    """Create a symlink at `dst -> src`, or materialize a real copy when symlinks are unavailable."""
    dst.parent.mkdir(parents=True, exist_ok=True)
    _remove_lexisting_path(dst)

    use_symlinks = (not is_flat_sdk_requested()) if allow_symlinks is None else allow_symlinks
    if use_symlinks:
        try:
            if os.name == "nt":
                os.symlink(str(src), dst, target_is_directory=target_is_directory)
            else:
                os.symlink(str(src), dst)
            return "symlink"
        except (OSError, NotImplementedError):
            pass

    src_path = Path(src)
    if not src_path.is_absolute():
        anchor = resolve_base if resolve_base is not None else dst.parent
        src_path = (anchor / src_path).resolve()
    else:
        src_path = src_path.resolve()

    if _copy_materialized_path(src_path, dst):
        return "copy"
    return "unresolved"


class DeferredSymlinkQueue:
    """Collects archive symlinks that could not be created inline and materializes them post-extraction."""

    def __init__(self) -> None:
        self._items: list[tuple[Path, str]] = []

    def __len__(self) -> int:
        return len(self._items)

    def add(self, link_path: Path, raw_target: str) -> None:
        self._items.append((link_path, raw_target))

    def materialize_all(self, root_dir: Path, *, max_passes: int = 12) -> int:
        """Resolve multi-hop intra-tree symlinks bottom-up (`AE.framework` before `CoreServices.framework`)."""
        if not self._items:
            return 0

        root_resolved = root_dir.resolve()
        # Sort deepest paths first so nested subframework symlinks materialize before parent copies.
        pending = sorted(
            self._items,
            key=lambda pair: (-len(pair[0].parts), pair[0].as_posix()),
        )
        materialized = 0
        lookup_map: dict[Path, str] = {p.resolve() if p.parent.exists() else p: t for p, t in pending}

        for pass_idx in range(max_passes):
            if not pending:
                break
            pending_ancestors: set[Path] = set()
            for pend_link, _pend_target in pending:
                anc = pend_link.parent
                while anc != anc.parent:
                    if anc in pending_ancestors:
                        break
                    pending_ancestors.add(anc)
                    if anc == root_resolved:
                        break
                    anc = anc.parent
            next_pending: list[tuple[Path, str]] = []
            progressed = 0

            for link_path, raw_target in pending:
                clean_target = raw_target.replace("\\", "/").strip()
                if not clean_target or clean_target.startswith("/"):
                    continue
                # Expand intermediate virtual symlinks in target path segments if not yet materialized
                candidate = link_path.parent / Path(*[seg for seg in clean_target.split("/") if seg])
                hop_guard = 0
                while not candidate.exists() and hop_guard < 8:
                    hop_guard += 1
                    replaced = False
                    # Check if any prefix of candidate is a pending virtual symlink
                    probes: list[Path] = [candidate]
                    cur_p = candidate
                    while cur_p != root_resolved and cur_p.parent != cur_p:
                        cur_p = cur_p.parent
                        probes.append(cur_p)
                        if cur_p == root_resolved:
                            break
                    for prefix_p in reversed(probes):
                        mapped = lookup_map.get(prefix_p)
                        if mapped and not mapped.startswith("/"):
                            rel_tail = candidate.relative_to(prefix_p)
                            rebased = prefix_p.parent / Path(*[s for s in mapped.replace("\\", "/").split("/") if s])
                            candidate = (rebased / rel_tail) if str(rel_tail) != "." else rebased
                            try:
                                candidate = Path(os.path.normpath(str(candidate)))
                            except OSError:
                                pass
                            replaced = True
                            break
                    if not replaced:
                        break

                try:
                    resolved_src = candidate.resolve()
                except OSError:
                    next_pending.append((link_path, raw_target))
                    continue

                if not resolved_src.is_relative_to(root_resolved):
                    continue
                if resolved_src == link_path:
                    continue

                if resolved_src.exists():
                    if (
                        pass_idx < max_passes - 1
                        and resolved_src.is_dir()
                        and resolved_src in pending_ancestors
                    ):
                        next_pending.append((link_path, raw_target))
                        continue
                    if _copy_materialized_path(resolved_src, link_path):
                        materialized += 1
                        progressed += 1
                        continue
                next_pending.append((link_path, raw_target))

            pending = next_pending
            if progressed == 0:
                break

        return materialized


def flatten_symlink_tree(root_dir: Path) -> int:
    """Replace all intra-tree symlinks under `root_dir` with materialized file/directory copies."""
    root_resolved = root_dir.resolve()
    links: list[tuple[Path, str]] = []
    for cur_str, dirnames, filenames in os.walk(root_resolved, followlinks=False):
        cur = Path(cur_str)
        for name in [*dirnames, *filenames]:
            cand = cur / name
            if cand.is_symlink():
                try:
                    links.append((cand, os.readlink(cand)))
                except OSError:
                    continue
    if not links:
        return 0
    queue = DeferredSymlinkQueue()
    for lp, target in links:
        lp.unlink(missing_ok=True)
        queue.add(lp, target)
    return queue.materialize_all(root_resolved)


# ---------------------------------------------------------------------------
# Native Tool Discovery (Windows Win64 & Android Termux Bionic)
# ---------------------------------------------------------------------------


def _iter_windows_search_dirs(environ: Mapping[str, str] | None = None) -> list[Path]:
    env = os.environ if environ is None else environ
    dirs: list[Path] = []

    def _add(p: Path) -> None:
        if p not in dirs:
            dirs.append(p)

    explicit_swift = env.get("APPLE_CROSS_HOST_SWIFT_BIN", "").strip()
    if explicit_swift:
        _add(Path(explicit_swift))
    explicit_llvm = env.get("APPLE_CROSS_HOST_LLVM_BIN", "").strip()
    if explicit_llvm:
        _add(Path(explicit_llvm))

    raw_path = env.get("PATH", "")
    sep = ";" if ";" in raw_path else os.pathsep
    for entry in raw_path.split(sep):
        cleaned = entry.strip().strip('"')
        if cleaned:
            _add(Path(cleaned))

    local_app = env.get("LOCALAPPDATA", "").strip()
    if local_app:
        la = Path(local_app)
        tc_root = la / "Programs" / "Swift" / "Toolchains"
        if tc_root.is_dir():
            for tc in sorted(tc_root.iterdir(), reverse=True):
                cand = tc / "usr" / "bin"
                if cand.is_dir():
                    _add(cand)
        rt_root = la / "Programs" / "Swift" / "Runtimes"
        if rt_root.is_dir():
            for rt in sorted(rt_root.iterdir(), reverse=True):
                cand = rt / "usr" / "bin"
                if cand.is_dir():
                    _add(cand)
        _add(la / "Programs" / "LLVM" / "bin")

    for env_key in ("ProgramFiles", "ProgramFiles(x86)"):
        pf = env.get(env_key, "").strip()
        if pf:
            _add(Path(pf) / "LLVM" / "bin")
            _add(Path(pf) / "Swift" / "Toolchains" / "0.0.0+Asserts" / "usr" / "bin")

    user_profile = env.get("USERPROFILE", "").strip()
    if user_profile:
        up = Path(user_profile)
        _add(up / "scoop" / "apps" / "llvm" / "current" / "bin")
        _add(up / "scoop" / "shims")

    return dirs


def discover_windows_tools(environ: Mapping[str, str] | None = None) -> dict[str, str]:
    """Locate native Win64 Clang/LLD/LLVM, Swift, rcodesign, and Python binaries."""
    search_dirs = _iter_windows_search_dirs(environ)
    stems = (
        "clang",
        "clang++",
        "ld64.lld",
        "lld",
        "llvm-ar",
        "llvm-ranlib",
        "llvm-lipo",
        "llvm-objcopy",
        "llvm-strip",
        "llvm-install-name-tool",
        "dsymutil",
        "swift",
        "swiftc",
        "rcodesign",
        "python",
    )
    found: dict[str, str] = {}
    for stem in stems:
        names = (f"{stem}.exe", stem)
        for d in search_dirs:
            hit: Path | None = None
            for nm in names:
                cand = d / nm
                try:
                    if cand.is_file():
                        hit = cand
                        break
                except OSError:
                    continue
            if hit is not None:
                found[stem] = str(hit)
                break
    return found


def discover_termux_tools(environ: Mapping[str, str] | None = None) -> dict[str, str]:
    """Locate native Android Termux Bionic LLVM 21+, Swift 6.4+, rcodesign, and Python."""
    env = os.environ if environ is None else environ
    prefix = Path(env.get("PREFIX", "").strip() or DEFAULT_TERMUX_PREFIX)
    search_dirs: list[Path] = []
    explicit_swift = env.get("APPLE_CROSS_HOST_SWIFT_BIN", "").strip()
    if explicit_swift:
        search_dirs.append(Path(explicit_swift))
    if (prefix / "bin").is_dir():
        search_dirs.append(prefix / "bin")
    for entry in env.get("PATH", "").split(":"):
        cleaned = entry.strip()
        if cleaned:
            p = Path(cleaned)
            if p not in search_dirs:
                search_dirs.append(p)

    stems = (
        "clang",
        "clang++",
        "ld64.lld",
        "llvm-ar",
        "llvm-ranlib",
        "llvm-lipo",
        "llvm-objcopy",
        "llvm-strip",
        "llvm-install-name-tool",
        "dsymutil",
        "swift",
        "swiftc",
        "rcodesign",
        "python3",
        "bash",
    )
    found: dict[str, str] = {}
    for stem in stems:
        for d in search_dirs:
            cand = d / stem
            try:
                if cand.is_file() and os.access(cand, os.X_OK):
                    found[stem] = str(cand)
                    break
            except OSError:
                continue
        if stem not in found:
            for ver in LLVM_PREFERRED_VERSIONS:
                for d in search_dirs:
                    cand = d / f"{stem}-{ver}"
                    try:
                        if cand.is_file() and os.access(cand, os.X_OK):
                            found[stem] = str(cand)
                            break
                    except OSError:
                        continue
                if stem in found:
                    break
    return found


def _probe_llvm_major_version(tool_path: Path, *, ld_library_path: str = "") -> int:
    """Return the major LLVM version of `tool_path` (e.g. 21, 19, 15), or 0 if unknown."""
    m = re.search(r"-(\d+)$", tool_path.name)
    if m:
        return int(m.group(1))
    m_dir = re.search(r"llvm@?(\d+)", str(tool_path).replace("\\", "/"), re.IGNORECASE)
    if m_dir:
        return int(m_dir.group(1))
    env = dict(os.environ)
    if ld_library_path:
        cur = env.get("LD_LIBRARY_PATH", "").strip()
        env["LD_LIBRARY_PATH"] = f"{ld_library_path}:{cur}" if cur else ld_library_path
    try:
        res = subprocess.run(
            [str(tool_path), "--version"],
            env=env,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=5,
            check=False,
        )
        out = f"{res.stdout}\n{res.stderr}"
        for pat in (
            r"(?:clang|LLD|LLVM)\s+version\s+(\d+)\.",
            r"version\s+(\d+)\.\d+\.\d+",
        ):
            vm = re.search(pat, out, re.IGNORECASE)
            if vm:
                return int(vm.group(1))
    except OSError:
        pass
    except subprocess.TimeoutExpired:
        pass
    return 0


def _is_ohos_sdk_legacy_path(path: Path) -> bool:
    norm = str(path).replace("\\", "/").lower()
    return "ohos-sdk" in norm or "/native/llvm/bin" in norm


def discover_harmonyos_tools(
    environ: Mapping[str, str] | None = None,
    *,
    roots: Sequence[str | Path] | None = None,
    probe_versions: bool = True,
) -> dict[str, Any]:
    """Locate HarmonyOS 7 (`ohos-musl`) split Harmonybrew LLVM 19+ / LLD / Rust / Node / Python tools.

    Scans `/storage/Users/currentUser/.harmonybrew` and `~/.harmonybrew` (`opt/llvm/bin`,
    `opt/lld/bin`, `bin`), supporting split `llvm` + `lld` installations, prioritizing
    LLVM 19+ over older `ohos-sdk` LLVM 15, and returning `ld_library_paths` (`opt/llvm/lib`,
    `musl-compat`, `lib`) required when spawning host tools on HarmonyOS.
    """
    env = os.environ if environ is None else environ
    hb_roots: list[Path] = []
    if roots is not None:
        raw_roots = [str(r) for r in roots if str(r).strip()]
    else:
        home_dir = env.get("HOME", "").strip()
        raw_roots = [
            env.get("APPLE_CROSS_HARMONYBREW_ROOT", "").strip(),
            env.get("HARMONYBREW_PREFIX", "").strip(),
            DEFAULT_HARMONYBREW_ROOT,
            str(Path(home_dir) / ".harmonybrew") if home_dir else "",
            str(Path.home() / ".harmonybrew"),
        ]
    for raw_r in raw_roots:
        if not raw_r:
            continue
        rp = Path(raw_r)
        if rp not in hb_roots:
            try:
                if rp.is_dir():
                    hb_roots.append(rp)
            except OSError:
                continue

    ld_library_paths: list[str] = []
    for extra_lib in env.get("APPLE_CROSS_HARMONYOS_LIB_DIRS", "").split(os.pathsep):
        cleaned = extra_lib.strip()
        if cleaned and Path(cleaned).is_dir() and cleaned not in ld_library_paths:
            ld_library_paths.append(cleaned)
    for root in hb_roots:
        for rel in ("opt/llvm/lib", "opt/lld/lib", "musl-compat", "lib/musl-compat", "lib"):
            cand = root / rel
            try:
                if cand.is_dir():
                    cs = str(cand)
                    if cs not in ld_library_paths:
                        ld_library_paths.append(cs)
            except OSError:
                continue
        # Also include versioned opt/llvm@*/lib directories (newest first)
        opt_dir = root / "opt"
        try:
            if opt_dir.is_dir():
                for child in sorted(opt_dir.iterdir(), reverse=True):
                    if child.name.startswith(("llvm@", "lld@")) and (child / "lib").is_dir():
                        cs = str(child / "lib")
                        if cs not in ld_library_paths:
                            ld_library_paths.append(cs)
        except OSError:
            continue

    ld_path_str = ":".join(ld_library_paths)

    hb_bin_dirs: list[Path] = []
    for root in hb_roots:
        opt_dir = root / "opt"
        try:
            if opt_dir.is_dir():
                for child in sorted(opt_dir.iterdir(), reverse=True):
                    if child.name.startswith(("llvm@", "lld@")) and (child / "bin").is_dir():
                        b = child / "bin"
                        if b not in hb_bin_dirs:
                            hb_bin_dirs.append(b)
        except OSError:
            continue
        for rel in ("opt/llvm/bin", "opt/lld/bin", "bin"):
            b = root / rel
            try:
                if b.is_dir() and b not in hb_bin_dirs:
                    hb_bin_dirs.append(b)
            except OSError:
                continue

    path_dirs: list[Path] = []
    for entry in env.get("PATH", "").split(os.pathsep):
        cleaned = entry.strip()
        if cleaned:
            p = Path(cleaned)
            if p not in hb_bin_dirs and p not in path_dirs:
                path_dirs.append(p)

    # Search Harmonybrew bins first, then non-ohos-sdk PATH dirs, then legacy ohos-sdk dirs last
    regular_path_dirs = [p for p in path_dirs if not _is_ohos_sdk_legacy_path(p)]
    legacy_path_dirs = [p for p in path_dirs if _is_ohos_sdk_legacy_path(p)]
    ordered_dirs = [*hb_bin_dirs, *regular_path_dirs, *legacy_path_dirs]

    llvm_stems = {
        "clang",
        "clang++",
        "ld64.lld",
        "lld",
        "llvm-ar",
        "llvm-ranlib",
        "llvm-lipo",
        "llvm-objcopy",
        "llvm-strip",
        "llvm-install-name-tool",
        "dsymutil",
    }
    all_stems = (
        "clang",
        "clang++",
        "ld64.lld",
        "lld",
        "llvm-ar",
        "llvm-ranlib",
        "llvm-lipo",
        "llvm-objcopy",
        "llvm-strip",
        "llvm-install-name-tool",
        "dsymutil",
        "cmake",
        "ninja",
        "cargo",
        "rustc",
        "python3",
        "node",
        "rcodesign",
        "bash",
    )

    def _is_exec(p: Path) -> bool:
        try:
            if not p.is_file():
                return False
            return True if os.name == "nt" else os.access(p, os.X_OK)
        except OSError:
            return False

    found: dict[str, Any] = {}
    for stem in all_stems:
        candidates: list[tuple[int, int, int, str]] = []
        for idx, d in enumerate(ordered_dirs):
            names = [f"{stem}-{v}" for v in LLVM_PREFERRED_VERSIONS] + [stem] if stem in llvm_stems else [stem]
            for nm in names:
                cand = d / nm
                if not _is_exec(cand):
                    continue
                is_legacy = _is_ohos_sdk_legacy_path(cand)
                is_hb = d in hb_bin_dirs
                ver = 0
                if stem in llvm_stems:
                    if probe_versions:
                        ver = _probe_llvm_major_version(cand, ld_library_path=ld_path_str)
                    else:
                        m = re.search(r"-(\d+)$", cand.name)
                        ver = int(m.group(1)) if m else (15 if is_legacy else (20 if is_hb else 0))
                # Rank: prefer LLVM >= 19 over < 19, prefer Harmonybrew over non-HB, prefer higher version, avoid legacy ohos-sdk
                tier_19_plus = 1 if (stem not in llvm_stems or ver >= 19 or (ver == 0 and not is_legacy)) else 0
                not_legacy = 0 if is_legacy else 1
                candidates.append((tier_19_plus, not_legacy, ver * 10 + (1 if is_hb else 0), -idx, str(cand)))
                break
        if candidates:
            candidates.sort(reverse=True)
            found[stem] = candidates[0][4]

    found["ld_library_paths"] = ld_library_paths
    found["harmonybrew_root"] = str(hb_roots[0]) if hb_roots else ""
    found["bin_dirs"] = [str(d) for d in hb_bin_dirs]
    return found


def is_path_noexec(
    path: str | Path,
    *,
    mounts_text: str | None = None,
    run_exec_probe: bool = True,
) -> bool:
    """Return True if `path` resides on a `noexec` mount (inspected via `/proc/mounts` + exec probe)."""
    raw = str(path).strip()
    if not raw:
        return False

    if mounts_text is None and os.name == "nt":
        return False

    text = mounts_text
    if text is None:
        for cand in ("/proc/self/mountinfo", "/proc/mounts"):
            try:
                cp = Path(cand)
                if cp.is_file():
                    text = cp.read_text(encoding="utf-8", errors="ignore")
                    break
            except OSError:
                continue

    if text:
        expanded = os.path.expanduser(raw).replace("\\", "/")
        norm = posixpath.normpath(expanded) if expanded.startswith("/") else posixpath.normpath(os.path.abspath(expanded).replace("\\", "/"))
        best_mp = ""
        best_opts: list[str] = []
        for raw_line in text.splitlines():
            line = raw_line.strip()
            if not line or line.startswith("#"):
                continue
            if " - " in line:
                left, right = line.split(" - ", 1)
                lp = left.split()
                rp = right.split()
                if len(lp) >= 6:
                    mp = posixpath.normpath(lp[4].replace("\\040", " "))
                    opts = [o.strip() for o in lp[5].split(",") if o.strip()]
                    if len(rp) >= 3:
                        opts.extend(o.strip() for o in rp[2].split(",") if o.strip())
                else:
                    continue
            else:
                parts = line.split()
                if len(parts) >= 4:
                    mp = posixpath.normpath(parts[1].replace("\\040", " "))
                    opts = [o.strip() for o in parts[3].split(",") if o.strip()]
                else:
                    continue
            matched = True if mp == "/" else (norm == mp or norm.startswith(mp + "/"))
            if matched and len(mp) >= len(best_mp):
                best_mp = mp
                best_opts = opts
        if "noexec" in best_opts:
            return True

    if run_exec_probe and os.name != "nt" and mounts_text is None:
        probe_dir = Path(raw)
        try:
            target_dir = probe_dir if probe_dir.is_dir() else probe_dir.parent
            if not target_dir.is_dir():
                target_dir.mkdir(parents=True, exist_ok=True)
            probe_file = target_dir / f".apple-cross-execprobe-{uuid.uuid4().hex[:10]}.sh"
            try:
                shebang = "#!/bin/sh\n" if Path("/bin/sh").exists() else f"{posix_bash_shebang()}\n"
                probe_file.write_text(f"{shebang}exit 0\n", encoding="utf-8", newline="\n")
                probe_file.chmod(0o755)
                res = subprocess.run([str(probe_file)], capture_output=True, timeout=5, check=False)
                if res.returncode == 126:
                    return True
            except PermissionError:
                return True
            except OSError as exc:
                if getattr(exc, "errno", None) in (13, 1):
                    return True
            finally:
                try:
                    probe_file.unlink(missing_ok=True)
                except OSError:
                    pass
        except OSError:
            pass

    return False


def resolve_executable_work_dir(
    preferred: str | Path,
    fallbacks: Sequence[str | Path] = (),
    *,
    mounts_text: str | None = None,
    run_exec_probe: bool = True,
) -> Path:
    """Return the first executable (`not is_path_noexec`) directory among `preferred` and `fallbacks`."""
    candidates: list[Path] = [Path(preferred)]
    for fb in fallbacks:
        p = Path(fb)
        if p not in candidates:
            candidates.append(p)
    default_fallbacks = [
        Path.home() / ".cache" / "apple-cross-exec",
        Path(tempfile.gettempdir()) / "apple-cross-exec",
    ]
    for df in default_fallbacks:
        if df not in candidates:
            candidates.append(df)

    for cand in candidates:
        if is_path_noexec(cand, mounts_text=mounts_text, run_exec_probe=run_exec_probe):
            continue
        try:
            cand.mkdir(parents=True, exist_ok=True)
            return cand
        except OSError:
            continue
    return Path(preferred)


def discover_host_swift_toolchain(
    host: HostInfo | None = None,
    *,
    environ: Mapping[str, str] | None = None,
) -> tuple[Path, Path] | None:
    """Locate a pre-installed host-native Swift `(bin_dir, lib_root_dir)` on Windows or Termux.

    Termux lays out Swift at `$PREFIX/bin/swiftc` + `$PREFIX/lib/swift` (and `$PREFIX/lib/clang`),
    whereas Windows / swift.org toolchains lay out `usr/bin/swiftc(.exe)` + `usr/lib/swift`.
    Returns `(swift_bin_dir, usr_or_prefix_lib_dir)` where `<lib_dir>/swift` exists.
    """
    env = os.environ if environ is None else environ
    info = host or detect_host_environment(env)

    explicit_bin = env.get("APPLE_CROSS_HOST_SWIFT_BIN", "").strip()
    use_host_flag = env.get("APPLE_CROSS_USE_HOST_SWIFT", "").strip().lower() in (
        "1",
        "true",
        "yes",
    )
    if not (info.is_windows or info.is_termux or explicit_bin or use_host_flag):
        return None

    candidates: list[Path] = []
    if explicit_bin:
        candidates.append(Path(explicit_bin))
    if info.is_windows:
        win_tools = discover_windows_tools(env)
        if "swiftc" in win_tools:
            candidates.append(Path(win_tools["swiftc"]).parent)
    elif info.is_termux:
        t_tools = discover_termux_tools(env)
        if "swiftc" in t_tools:
            candidates.append(Path(t_tools["swiftc"]).parent)
        if info.termux_prefix is not None:
            candidates.append(info.termux_prefix / "bin")
    else:
        found_swiftc = shutil.which("swiftc", path=env.get("PATH"))
        if found_swiftc:
            candidates.append(Path(found_swiftc).parent)

    for bin_dir in candidates:
        if info.is_windows:
            swiftc_cand = bin_dir / "swiftc.exe"
        else:
            swiftc_cand = (
                bin_dir / "swiftc.exe"
                if (bin_dir / "swiftc.exe").is_file()
                else (bin_dir / "swiftc")
            )
        if not swiftc_cand.is_file():
            continue
        parent = bin_dir.parent
        for lib_dir in (parent / "lib", parent / "usr" / "lib"):
            if (lib_dir / "swift").is_dir():
                return (bin_dir, lib_dir)
        # Windows Swift toolchains sometimes store `usr/lib/swift` under Developer/Platforms or sibling Runtimes
        if (parent / "lib").is_dir():
            return (bin_dir, parent / "lib")
    return None


def stage_host_swift_overlay(
    *,
    host_swift_bin_dir: Path,
    host_swift_lib_dir: Path,
    overlay_dir: Path,
    allow_symlinks: bool | None = None,
) -> Path:
    """Create a writable `usr/{bin,lib}` overlay around a host Windows or Termux Swift installation.

    Avoids mutating system `$PREFIX/lib/swift` on Termux or `%LocalAppData%\\Programs\\Swift` on Windows
    while exposing a canonical `<overlay>/usr/bin` and `<overlay>/usr/lib/{swift,clang}` tree.
    """
    usr_bin = overlay_dir / "usr" / "bin"
    usr_lib_swift = overlay_dir / "usr" / "lib" / "swift"
    usr_lib_clang = overlay_dir / "usr" / "lib" / "clang"
    usr_bin.mkdir(parents=True, exist_ok=True)
    usr_lib_swift.mkdir(parents=True, exist_ok=True)

    can_sym = can_create_symlinks(overlay_dir) if allow_symlinks is None else allow_symlinks

    for entry in sorted(host_swift_bin_dir.iterdir()):
        low = entry.name.lower()
        if low.startswith(("swift", "sourcekit", "plutil")) or low in (
            "clang",
            "clang++",
            "clang.exe",
            "clang++.exe",
            "ld64.lld",
            "ld64.lld.exe",
        ):
            dst = usr_bin / entry.name
            if not dst.exists() and not dst.is_symlink():
                safe_symlink_or_copy(
                    entry,
                    dst,
                    target_is_directory=entry.is_dir(),
                    allow_symlinks=can_sym,
                )

    src_swift = host_swift_lib_dir / "swift"
    if src_swift.is_dir():
        for name in ("shims", "clang", "bridging", "swiftToCxx", "host", "macosx"):
            cand = src_swift / name
            if cand.exists() or cand.is_symlink():
                resolved = cand.resolve() if cand.exists() else cand
                dst = usr_lib_swift / name
                if not dst.exists() and not dst.is_symlink():
                    safe_symlink_or_copy(
                        resolved,
                        dst,
                        target_is_directory=resolved.is_dir(),
                        allow_symlinks=can_sym,
                    )

    src_clang = host_swift_lib_dir / "clang"
    if src_clang.is_dir():
        usr_lib_clang.mkdir(parents=True, exist_ok=True)
        for child in sorted(src_clang.iterdir()):
            if not child.is_dir():
                continue
            dst_ver = usr_lib_clang / child.name
            dst_ver.mkdir(parents=True, exist_ok=True)
            inc = child / "include"
            if inc.is_dir() and not (dst_ver / "include").exists():
                safe_symlink_or_copy(
                    inc.resolve(),
                    dst_ver / "include",
                    target_is_directory=True,
                    allow_symlinks=can_sym,
                )

    return overlay_dir


# ---------------------------------------------------------------------------
# Response File (`@args.rsp`) Spilling for Windows 8,191 / 32,767 Limits
# ---------------------------------------------------------------------------


def format_llvm_rsp_token(arg: str) -> str:
    """Format a single CLI argument for GNU/LLVM/Swift `@response.rsp` files."""
    if not arg:
        return '""'
    needs_quote = any(ch.isspace() or ch in ('"', "'", "\\", "@", "#") for ch in arg)
    if not needs_quote:
        return arg
    escaped = arg.replace("\\", "\\\\").replace('"', '\\"')
    return f'"{escaped}"'


def maybe_spill_response_file(
    cmd: Sequence[str],
    *,
    threshold_chars: int | None = None,
    rsp_dir: str | Path | None = None,
    prefix: str = "apple-cross-",
) -> tuple[list[str], Path | None]:
    """Spill arguments into a UTF-8 `@response.rsp` file when command length exceeds threshold."""
    argv = [str(x) for x in cmd]
    if len(argv) <= 1:
        return argv, None

    if threshold_chars is None:
        raw_env = os.environ.get("APPLE_CROSS_RSP_THRESHOLD", "").strip()
        threshold = int(raw_env) if raw_env.isdigit() else DEFAULT_RSP_THRESHOLD_CHARS
    else:
        threshold = threshold_chars

    estimated_len = sum(len(tok) + 3 for tok in argv)
    if estimated_len <= threshold:
        return argv, None

    base_dir = Path(rsp_dir) if rsp_dir is not None else Path(tempfile.gettempdir())
    base_dir.mkdir(parents=True, exist_ok=True)
    rsp_path = base_dir / f"{prefix}{uuid.uuid4().hex[:12]}.rsp"
    lines = [format_llvm_rsp_token(tok) for tok in argv[1:]]
    # Write UTF-8 without BOM and pure LF so clang, ld64.lld, and swiftc parse token 0 cleanly.
    rsp_path.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    return [argv[0], f"@{rsp_path}"], rsp_path


# ---------------------------------------------------------------------------
# Deterministic 4 KB Pure-Python x86_64 Windows PE32+ Console `.exe` Shim
# ---------------------------------------------------------------------------


def _align_up(value: int, alignment: int) -> int:
    return (value + alignment - 1) & ~(alignment - 1)


def _assemble_win64_shim_code(
    *,
    text_rva: int,
    iat_rvas: Mapping[str, int],
    prefix_wstr_rva: int,
    si_rva: int,
    pi_rva: int,
    exit_code_rva: int,
    cmd_buf_rva: int,
) -> bytes:
    """Assemble position-independent x86_64 machine code for the Win64 PE32+ console shim.

    Reads the raw Unicode command line via `GetCommandLineW()`, skips `argv[0]` without
    altering user quoting, prepends `prefix_wstr` (`"<python.exe>" "<driver.py>" `),
    spawns the Python driver via `CreateProcessW` with inherited handles, waits for
    completion, and exits with the child's exact 32-bit exit code.
    """
    # Two-pass tiny assembler supporting labels, short relative jumps, and RIP-relative disp32.
    ops: list[tuple[str, Any]] = [
        ("bytes", b"\x48\x83\xEC\x58"),  # sub rsp, 0x58 (aligns RSP to 16 bytes; 32B shadow + 6 stack args)
        ("rip", (b"\xFF\x15", iat_rvas["GetCommandLineW"])),  # call [rip + GetCommandLineW]
        ("bytes", b"\x48\x89\xC6"),  # mov rsi, rax
        ("bytes", b"\x0F\xB7\x06"),  # movzx eax, word ptr [rsi]
        ("bytes", b"\x66\x83\xF8\x22"),  # cmp ax, '"'
        ("jcc8", (0x75, "unquoted_loop")),  # jne unquoted_loop
        ("bytes", b"\x48\x83\xC6\x02"),  # add rsi, 2
        ("label", "quoted_loop"),
        ("bytes", b"\x0F\xB7\x06"),  # movzx eax, word ptr [rsi]
        ("bytes", b"\x66\x85\xC0"),  # test ax, ax
        ("jcc8", (0x74, "skip_ws")),  # jz skip_ws
        ("bytes", b"\x48\x83\xC6\x02"),  # add rsi, 2
        ("bytes", b"\x66\x83\xF8\x22"),  # cmp ax, '"'
        ("jcc8", (0x75, "quoted_loop")),  # jne quoted_loop
        ("jcc8", (0xEB, "skip_ws")),  # jmp skip_ws
        ("label", "unquoted_loop"),
        ("bytes", b"\x0F\xB7\x06"),  # movzx eax, word ptr [rsi]
        ("bytes", b"\x66\x85\xC0"),  # test ax, ax
        ("jcc8", (0x74, "skip_ws")),  # jz skip_ws
        ("bytes", b"\x66\x83\xF8\x20"),  # cmp ax, ' '
        ("jcc8", (0x74, "skip_ws")),  # je skip_ws
        ("bytes", b"\x66\x83\xF8\x09"),  # cmp ax, '\t'
        ("jcc8", (0x74, "skip_ws")),  # je skip_ws
        ("bytes", b"\x48\x83\xC6\x02"),  # add rsi, 2
        ("jcc8", (0xEB, "unquoted_loop")),  # jmp unquoted_loop
        ("label", "skip_ws"),
        ("bytes", b"\x0F\xB7\x06"),  # movzx eax, word ptr [rsi]
        ("bytes", b"\x66\x83\xF8\x20"),  # cmp ax, ' '
        ("jcc8", (0x74, "eat_ws")),  # je eat_ws
        ("bytes", b"\x66\x83\xF8\x09"),  # cmp ax, '\t'
        ("jcc8", (0x75, "copy_start")),  # jne copy_start
        ("label", "eat_ws"),
        ("bytes", b"\x48\x83\xC6\x02"),  # add rsi, 2
        ("jcc8", (0xEB, "skip_ws")),  # jmp skip_ws
        ("label", "copy_start"),
        ("rip", (b"\x48\x8D\x3D", cmd_buf_rva)),  # lea rdi, [rip + cmd_buf]
        ("bytes", b"\x48\x8D\x9F\xF0\xFF\x00\x00"),  # lea rbx, [rdi + 0xFFF0] (32,760 wchar_t cap)
        ("rip", (b"\x48\x8D\x0D", prefix_wstr_rva)),  # lea rcx, [rip + prefix_wstr]
        ("label", "copy_prefix"),
        ("bytes", b"\x0F\xB7\x01"),  # movzx eax, word ptr [rcx]
        ("bytes", b"\x66\x85\xC0"),  # test ax, ax
        ("jcc8", (0x74, "copy_tail")),  # jz copy_tail
        ("bytes", b"\x48\x39\xDF"),  # cmp rdi, rbx
        ("jcc8", (0x73, "write_nul")),  # jae write_nul
        ("bytes", b"\x66\x89\x07"),  # mov word ptr [rdi], ax
        ("bytes", b"\x48\x83\xC1\x02"),  # add rcx, 2
        ("bytes", b"\x48\x83\xC7\x02"),  # add rdi, 2
        ("jcc8", (0xEB, "copy_prefix")),  # jmp copy_prefix
        ("label", "copy_tail"),
        ("bytes", b"\x0F\xB7\x06"),  # movzx eax, word ptr [rsi]
        ("bytes", b"\x66\x85\xC0"),  # test ax, ax
        ("jcc8", (0x74, "write_nul")),  # jz write_nul
        ("bytes", b"\x48\x39\xDF"),  # cmp rdi, rbx
        ("jcc8", (0x73, "write_nul")),  # jae write_nul
        ("bytes", b"\x66\x89\x07"),  # mov word ptr [rdi], ax
        ("bytes", b"\x48\x83\xC6\x02"),  # add rsi, 2
        ("bytes", b"\x48\x83\xC7\x02"),  # add rdi, 2
        ("jcc8", (0xEB, "copy_tail")),  # jmp copy_tail
        ("label", "write_nul"),
        ("bytes", b"\x31\xC0"),  # xor eax, eax
        ("bytes", b"\x66\x89\x07"),  # mov word ptr [rdi], ax
        ("rip", (b"\x4C\x8D\x15", si_rva)),  # lea r10, [rip + si]
        ("bytes", b"\x41\xC7\x02\x68\x00\x00\x00"),  # mov dword ptr [r10], 104 (sizeof(STARTUPINFOW))
        ("rip", (b"\x4C\x8D\x1D", pi_rva)),  # lea r11, [rip + pi]
        ("bytes", b"\x31\xC9"),  # xor ecx, ecx (lpApplicationName = NULL)
        ("rip", (b"\x48\x8D\x15", cmd_buf_rva)),  # lea rdx, [rip + cmd_buf]
        ("bytes", b"\x45\x31\xC0"),  # xor r8d, r8d
        ("bytes", b"\x45\x31\xC9"),  # xor r9d, r9d
        ("bytes", b"\x48\xC7\x44\x24\x20\x01\x00\x00\x00"),  # mov qword ptr [rsp+0x20], 1 (bInheritHandles)
        ("bytes", b"\x48\xC7\x44\x24\x28\x00\x00\x00\x00"),  # mov qword ptr [rsp+0x28], 0
        ("bytes", b"\x48\xC7\x44\x24\x30\x00\x00\x00\x00"),  # mov qword ptr [rsp+0x30], 0
        ("bytes", b"\x48\xC7\x44\x24\x38\x00\x00\x00\x00"),  # mov qword ptr [rsp+0x38], 0
        ("bytes", b"\x4C\x89\x54\x24\x40"),  # mov qword ptr [rsp+0x40], r10 (&si)
        ("bytes", b"\x4C\x89\x5C\x24\x48"),  # mov qword ptr [rsp+0x48], r11 (&pi)
        ("rip", (b"\xFF\x15", iat_rvas["CreateProcessW"])),  # call [rip + CreateProcessW]
        ("bytes", b"\x85\xC0"),  # test eax, eax
        ("jcc8", (0x75, "wait_child")),  # jnz wait_child
        ("bytes", b"\xB9\x7F\x00\x00\x00"),  # mov ecx, 127
        ("rip", (b"\xFF\x15", iat_rvas["ExitProcess"])),  # call [rip + ExitProcess]
        ("label", "wait_child"),
        ("rip", (b"\x48\x8B\x0D", pi_rva)),  # mov rcx, qword ptr [rip + pi.hProcess]
        ("bytes", b"\xBA\xFF\xFF\xFF\xFF"),  # mov edx, 0xFFFFFFFF (INFINITE)
        ("rip", (b"\xFF\x15", iat_rvas["WaitForSingleObject"])),  # call [rip + WaitForSingleObject]
        ("rip", (b"\x48\x8D\x15", exit_code_rva)),  # lea rdx, [rip + exitCode]
        ("bytes", b"\xC7\x02\x01\x00\x00\x00"),  # mov dword ptr [rdx], 1
        ("rip", (b"\x48\x8B\x0D", pi_rva)),  # mov rcx, qword ptr [rip + pi.hProcess]
        ("rip", (b"\xFF\x15", iat_rvas["GetExitCodeProcess"])),  # call [rip + GetExitCodeProcess]
        ("rip", (b"\x8B\x0D", exit_code_rva)),  # mov ecx, dword ptr [rip + exitCode]
        ("rip", (b"\xFF\x15", iat_rvas["ExitProcess"])),  # call [rip + ExitProcess]
        ("bytes", b"\xCC"),  # int3
    ]

    labels: dict[str, int] = {}
    pc = 0
    for kind, payload in ops:
        if kind == "label":
            labels[payload] = pc
        elif kind == "bytes":
            pc += len(payload)
        elif kind == "jcc8":
            pc += 2
        elif kind == "rip":
            prefix_bytes, _target_rva = payload
            pc += len(prefix_bytes) + 4

    out = bytearray()
    pc = 0
    for kind, payload in ops:
        if kind == "label":
            continue
        if kind == "bytes":
            out.extend(payload)
            pc += len(payload)
        elif kind == "jcc8":
            opcode, target_label = payload
            next_pc = pc + 2
            disp = labels[target_label] - next_pc
            if not (-128 <= disp <= 127):
                raise ValueError(f"Short jump out of range for {target_label}: {disp}")
            out.extend(struct.pack("<Bb", opcode, disp))
            pc = next_pc
        elif kind == "rip":
            prefix_bytes, target_rva = payload
            next_pc = pc + len(prefix_bytes) + 4
            next_rva = text_rva + next_pc
            disp32 = target_rva - next_rva
            out.extend(prefix_bytes)
            out.extend(struct.pack("<i", disp32))
            pc = next_pc

    return bytes(out)


def _quote_win32_arg(arg: str) -> str:
    if arg and not any(c in arg for c in (' ', '\t', '"')):
        return arg
    # Standard CommandLineToArgvW quoting
    out: list[str] = ['"']
    bs = 0
    for ch in arg:
        if ch == "\\":
            bs += 1
        elif ch == '"':
            out.append("\\" * (bs * 2 + 1))
            out.append('"')
            bs = 0
        else:
            if bs:
                out.append("\\" * bs)
                bs = 0
            out.append(ch)
    if bs:
        out.append("\\" * (bs * 2))
    out.append('"')
    return "".join(out)


def build_win64_pe_shim_exe(
    python_exe: str | Path,
    driver_script: str | Path,
    *,
    extra_args: Sequence[str] = (),
) -> bytes:
    """Build a deterministic x86_64 Windows PE32+ console `.exe` shim launching `driver_script`."""
    prefix_tokens = [_quote_win32_arg(str(python_exe)), _quote_win32_arg(str(driver_script))]
    for item in extra_args:
        prefix_tokens.append(_quote_win32_arg(str(item)))
    prefix_str = " ".join(prefix_tokens) + " "
    prefix_utf16 = prefix_str.encode("utf-16le") + b"\x00\x00"

    file_align = 0x200
    sec_align = 0x1000
    text_rva = 0x1000
    rdata_rva = 0x2000

    imports = (
        "GetCommandLineW",
        "CreateProcessW",
        "WaitForSingleObject",
        "GetExitCodeProcess",
        "ExitProcess",
    )

    # Layout .rdata starting at RVA 0x2000:
    # [0x00..0x28): 2 x IMAGE_IMPORT_DESCRIPTOR (40 bytes)
    # [0x28..0x58): ILT (6 x uint64 = 48 bytes)
    # [0x58..0x88): IAT (6 x uint64 = 48 bytes)
    # [0x88..0x96): "KERNEL32.dll\0\0"
    # [0x96..): Hint/Name entries, 2-byte aligned, followed by UTF-16LE prefix_str
    ilt_offset = 0x28
    iat_offset = 0x58
    dll_name_offset = 0x88
    dll_name_bytes = b"KERNEL32.dll\x00\x00"

    rdata_tail = bytearray()
    hint_rvas: list[int] = []
    base_hint_offset = dll_name_offset + len(dll_name_bytes)
    for fn_name in imports:
        if len(rdata_tail) % 2 != 0:
            rdata_tail.append(0)
        entry_rva = rdata_rva + base_hint_offset + len(rdata_tail)
        hint_rvas.append(entry_rva)
        rdata_tail.extend(b"\x00\x00")  # Hint = 0
        rdata_tail.extend(fn_name.encode("ascii") + b"\x00")
    if len(rdata_tail) % 2 != 0:
        rdata_tail.append(0)

    prefix_offset = base_hint_offset + len(rdata_tail)
    prefix_wstr_rva = rdata_rva + prefix_offset
    rdata_tail.extend(prefix_utf16)

    idt_entry = struct.pack(
        "<IIIII",
        rdata_rva + ilt_offset,  # OriginalFirstThunk (ILT RVA)
        0,  # TimeDateStamp
        0,  # ForwarderChain
        rdata_rva + dll_name_offset,  # Name RVA
        rdata_rva + iat_offset,  # FirstThunk (IAT RVA)
    )
    idt_null = b"\x00" * 20
    thunk_array = b"".join(struct.pack("<Q", rva) for rva in [*hint_rvas, 0])

    rdata_raw = idt_entry + idt_null + thunk_array + thunk_array + dll_name_bytes + bytes(rdata_tail)
    rdata_virtual_size = len(rdata_raw)
    rdata_raw_size = _align_up(rdata_virtual_size, file_align)
    rdata_padded = rdata_raw.ljust(rdata_raw_size, b"\x00")

    bss_rva = rdata_rva + _align_up(rdata_virtual_size, sec_align)
    si_rva = bss_rva + 0x0000  # 104 bytes
    pi_rva = bss_rva + 0x0070  # 24 bytes
    exit_code_rva = bss_rva + 0x0088  # 4 bytes
    cmd_buf_rva = bss_rva + 0x0100  # 65,536 bytes (32,768 wchar_t)
    bss_virtual_size = 0x10200

    iat_rvas = {
        name: rdata_rva + iat_offset + idx * 8
        for idx, name in enumerate(imports)
    }
    code_raw = _assemble_win64_shim_code(
        text_rva=text_rva,
        iat_rvas=iat_rvas,
        prefix_wstr_rva=prefix_wstr_rva,
        si_rva=si_rva,
        pi_rva=pi_rva,
        exit_code_rva=exit_code_rva,
        cmd_buf_rva=cmd_buf_rva,
    )
    text_virtual_size = len(code_raw)
    text_raw_size = _align_up(text_virtual_size, file_align)
    text_padded = code_raw.ljust(text_raw_size, b"\x00")

    headers_size = 0x400
    text_file_ptr = headers_size
    rdata_file_ptr = text_file_ptr + text_raw_size
    size_of_image = bss_rva + _align_up(bss_virtual_size, sec_align)

    # 1. DOS header (64 bytes) + minimal stub up to e_lfanew = 0x80
    dos_hdr = bytearray(0x80)
    dos_hdr[0:2] = b"MZ"
    struct.pack_into("<I", dos_hdr, 0x3C, 0x80)

    # 2. PE signature + COFF File Header (24 bytes)
    coff_hdr = struct.pack(
        "<4sHHIIIHH",
        b"PE\x00\x00",
        0x8664,  # IMAGE_FILE_MACHINE_AMD64
        3,  # NumberOfSections (.text, .rdata, .bss)
        0,  # TimeDateStamp (deterministic)
        0,  # PointerToSymbolTable
        0,  # NumberOfSymbols
        240,  # SizeOfOptionalHeader (PE32+)
        0x0022,  # EXECUTABLE_IMAGE | LARGE_ADDRESS_AWARE
    )

    # 3. PE32+ Optional Header (112 bytes standard/Windows fields + 128 bytes DataDirectory = 240 bytes)
    data_dirs = [(0, 0)] * 16
    data_dirs[1] = (rdata_rva, 40)  # Import Directory
    data_dirs[12] = (rdata_rva + iat_offset, len(thunk_array))  # IAT

    opt_fixed = struct.pack(
        "<HBBIIIIIQIIHHHHHHIIIIHHQQQQII",
        0x020B,  # Magic = PE32+
        14,  # MajorLinkerVersion
        0,  # MinorLinkerVersion
        text_raw_size,  # SizeOfCode
        rdata_raw_size,  # SizeOfInitializedData
        _align_up(bss_virtual_size, file_align),  # SizeOfUninitializedData
        text_rva,  # AddressOfEntryPoint
        text_rva,  # BaseOfCode
        0x0000000140000000,  # ImageBase
        sec_align,  # SectionAlignment
        file_align,  # FileAlignment
        6,  # MajorOperatingSystemVersion
        0,  # MinorOperatingSystemVersion
        0,  # MajorImageVersion
        0,  # MinorImageVersion
        6,  # MajorSubsystemVersion
        0,  # MinorSubsystemVersion
        0,  # Win32VersionValue
        size_of_image,  # SizeOfImage
        headers_size,  # SizeOfHeaders
        0,  # CheckSum
        3,  # Subsystem = IMAGE_SUBSYSTEM_WINDOWS_CUI
        0x8160,  # HIGH_ENTROPY_VA | DYNAMIC_BASE | NX_COMPAT | TERMINAL_SERVER_AWARE
        0x100000,  # SizeOfStackReserve
        0x4000,  # SizeOfStackCommit
        0x100000,  # SizeOfHeapReserve
        0x1000,  # SizeOfHeapCommit
        0,  # LoaderFlags
        16,  # NumberOfRvaAndSizes
    )
    opt_dirs = b"".join(struct.pack("<II", rva, sz) for rva, sz in data_dirs)
    opt_hdr = opt_fixed + opt_dirs
    assert len(opt_hdr) == 240

    def _sec_hdr(
        name: bytes,
        vsize: int,
        vrva: int,
        raw_sz: int,
        raw_ptr: int,
        flags: int,
    ) -> bytes:
        return struct.pack(
            "<8sIIIIIIHHI",
            name.ljust(8, b"\x00"),
            vsize,
            vrva,
            raw_sz,
            raw_ptr,
            0,
            0,
            0,
            0,
            flags,
        )

    sec_table = (
        _sec_hdr(b".text", text_virtual_size, text_rva, text_raw_size, text_file_ptr, 0x60000020)
        + _sec_hdr(b".rdata", rdata_virtual_size, rdata_rva, rdata_raw_size, rdata_file_ptr, 0x40000040)
        + _sec_hdr(b".bss", bss_virtual_size, bss_rva, 0, 0, 0xC0000080)
    )

    header_blob = (bytes(dos_hdr) + coff_hdr + opt_hdr + sec_table).ljust(headers_size, b"\x00")
    return header_blob + text_padded + rdata_padded


def parse_pe32plus_shim_metadata(exe_bytes: bytes) -> dict[str, Any]:
    """Validate and parse a PE32+ `.exe` shim's headers, KERNEL32 imports, and embedded UTF-16LE prefix."""
    if len(exe_bytes) < 0x400 or exe_bytes[:2] != b"MZ":
        raise ValueError("Invalid DOS MZ header")
    e_lfanew = struct.unpack_from("<I", exe_bytes, 0x3C)[0]
    if exe_bytes[e_lfanew : e_lfanew + 4] != b"PE\x00\x00":
        raise ValueError("Invalid PE signature")

    machine, num_sections, _ts, _sym_ptr, _num_syms, opt_size, characteristics = struct.unpack_from(
        "<HHIIIHH", exe_bytes, e_lfanew + 4
    )
    opt_off = e_lfanew + 24
    magic = struct.unpack_from("<H", exe_bytes, opt_off)[0]
    if magic != 0x020B:
        raise ValueError(f"Expected PE32+ magic 0x20B, got {magic:#x}")

    entry_rva = struct.unpack_from("<I", exe_bytes, opt_off + 16)[0]
    image_base = struct.unpack_from("<Q", exe_bytes, opt_off + 24)[0]
    subsystem, dll_chars = struct.unpack_from("<HH", exe_bytes, opt_off + 68)
    import_rva, import_size = struct.unpack_from("<II", exe_bytes, opt_off + 112 + 8)

    sec_off = opt_off + opt_size
    sections: list[dict[str, Any]] = []
    for idx in range(num_sections):
        raw_name, vsize, vrva, rsize, rptr, *_rest, flags = struct.unpack_from(
            "<8sIIIIIIHHI", exe_bytes, sec_off + idx * 40
        )
        sections.append(
            {
                "name": raw_name.rstrip(b"\x00").decode("ascii", errors="replace"),
                "virtual_size": vsize,
                "virtual_address": vrva,
                "raw_size": rsize,
                "raw_ptr": rptr,
                "characteristics": flags,
            }
        )

    def _rva_to_off(rva: int) -> int:
        for s in sections:
            if s["raw_size"] > 0 and s["virtual_address"] <= rva < s["virtual_address"] + max(
                s["virtual_size"], s["raw_size"]
            ):
                return int(s["raw_ptr"] + (rva - s["virtual_address"]))
        raise ValueError(f"Unmapped RVA {rva:#x}")

    imp_off = _rva_to_off(import_rva)
    ilt_rva, _ts2, _fwd, dll_name_rva, iat_rva = struct.unpack_from("<IIIII", exe_bytes, imp_off)
    dll_off = _rva_to_off(dll_name_rva)
    dll_name = exe_bytes[dll_off : exe_bytes.index(b"\x00", dll_off)].decode("ascii")

    imported_funcs: list[str] = []
    cursor = _rva_to_off(ilt_rva)
    last_hint_end = 0
    while True:
        thunk = struct.unpack_from("<Q", exe_bytes, cursor)[0]
        cursor += 8
        if thunk == 0:
            break
        hint_off = _rva_to_off(thunk)
        end_nul = exe_bytes.index(b"\x00", hint_off + 2)
        imported_funcs.append(exe_bytes[hint_off + 2 : end_nul].decode("ascii"))
        last_hint_end = max(last_hint_end, end_nul + 1)

    if last_hint_end % 2 != 0:
        last_hint_end += 1
    # Read UTF-16LE NUL-terminated prefix string immediately following Hint/Name table
    u16_end = last_hint_end
    while u16_end + 1 < len(exe_bytes):
        if exe_bytes[u16_end] == 0 and exe_bytes[u16_end + 1] == 0:
            break
        u16_end += 2
    embedded_prefix = exe_bytes[last_hint_end:u16_end].decode("utf-16le", errors="replace")

    return {
        "machine": machine,
        "characteristics": characteristics,
        "magic": magic,
        "entry_rva": entry_rva,
        "image_base": image_base,
        "subsystem": subsystem,
        "dll_characteristics": dll_chars,
        "import_rva": import_rva,
        "import_size": import_size,
        "iat_rva": iat_rva,
        "dll_name": dll_name,
        "imports": imported_funcs,
        "sections": sections,
        "embedded_prefix": embedded_prefix,
    }


# ---------------------------------------------------------------------------
# Cross-Platform Python Wrapper Driver & Windows `.exe` + `.cmd` Emitter
# ---------------------------------------------------------------------------


def _find_host_llvm_binary(stem: str) -> str:
    found = find_llvm_tool(stem)
    if found:
        return found
    if os.name == "nt":
        win_tools = discover_windows_tools()
        if stem in win_tools:
            return win_tools[stem]
        return f"{stem}.exe"
    return f"{stem}-18"


def execute_cross_driver(config: Mapping[str, Any], user_args: Sequence[str]) -> int:
    """Execute a cross-compilation wrapper invocation (`macos-clang`, `ios-clang`, `macos-ld64`, `swiftc`, `ld64-wrapper`, `codesign`, `dmg`)."""
    mode = str(config.get("mode") or "")
    args = [str(a) for a in user_args]

    if mode == "ld64-wrapper":
        from src.ld64_wrapper import main as ld64_main

        return int(ld64_main(args))

    if mode == "codesign":
        from src.codesign_shim import main as cs_main

        return int(cs_main(args))

    if mode == "dmg":
        from src.udif_dmg_writer import main as udif_main

        return int(udif_main(args))

    if mode == "macro-plugin":
        from src.swift_macro_plugin_server import main as macro_main

        cfg_p = str(config.get("config_path") or "")
        plugin_args = ["--config", cfg_p, *args] if cfg_p else args
        return int(macro_main(plugin_args))

    rsp_path: Path | None = None
    child_env = dict(os.environ)
    if is_wsl_environment(child_env):
        child_env["PATH"] = sanitize_wsl_path(child_env.get("PATH", ""), is_wsl=True)
    configure_host_tls(child_env)

    try:
        if mode in ("macos-clang", "ios-clang"):
            is_ios = mode == "ios-clang"
            is_cxx = bool(config.get("is_cxx", False))
            is_sim = bool(config.get("is_sim", False))
            arch = str(config.get("arch") or "arm64")
            compiler_env_key = "MACOS_CROSS_CLANGXX" if is_cxx else "MACOS_CROSS_CLANG"
            compiler_stem = "clang++" if is_cxx else "clang"
            compiler = child_env.get(compiler_env_key, "").strip() or _find_host_llvm_binary(compiler_stem)

            # Handle --print-prog-name / -print-prog-name
            prog_name = ""
            next_is_prog = False
            for tok in args:
                if next_is_prog:
                    prog_name = tok
                    next_is_prog = False
                    continue
                if tok in ("--print-prog-name", "-print-prog-name"):
                    next_is_prog = True
                elif tok.startswith(("--print-prog-name=", "-print-prog-name=")):
                    prog_name = tok.split("=", 1)[1]
            if prog_name:
                prog_map = {
                    "strip": "llvm-strip",
                    "dsymutil": "dsymutil",
                    "ar": "llvm-ar",
                    "ranlib": "llvm-ranlib",
                    "lipo": "llvm-lipo",
                    "install_name_tool": "llvm-install-name-tool",
                }
                mapped_stem = prog_map.get(prog_name)
                if mapped_stem:
                    cfg_bin_dir = str(config.get("bin_dir") or "")
                    local_cand = (
                        Path(cfg_bin_dir) / (f"{mapped_stem}.exe" if os.name == "nt" else mapped_stem)
                        if cfg_bin_dir
                        else None
                    )
                    resolved_tool = (
                        (str(local_cand) if (local_cand and local_cand.is_file()) else None)
                        or find_llvm_tool(mapped_stem)
                        or (discover_windows_tools(child_env).get(mapped_stem) if os.name == "nt" else None)
                    )
                    if resolved_tool:
                        sys.stdout.write(f"{resolved_tool}\n")
                        sys.stdout.flush()
                        return 0
                return subprocess.run([compiler, *args], env=child_env, check=False).returncode

            is_info = len(args) == 1 and args[0] == "-v"
            is_compile_only = False
            has_min_ver = False
            has_target = False
            has_sysroot = False
            has_clang_rt = False
            expanded_args: list[str] = []
            expect_xcfw = False

            for tok in args:
                if expect_xcfw:
                    expect_xcfw = False
                    from src.xcframework_resolver import resolve_xcframework_clang_flags

                    expanded_args.extend(
                        resolve_xcframework_clang_flags(
                            Path(tok),
                            platform=("ios" if is_ios else "macos"),
                            arch=arch,
                            simulator=is_sim,
                        )
                    )
                    continue
                if tok == "-xcframework":
                    expect_xcfw = True
                    continue
                if tok in ("--version", "-dumpversion", "-dumpmachine") or tok.startswith(
                    ("-print-", "--print-")
                ):
                    is_info = True
                elif tok in ("-c", "-E", "-S", "-M", "-MM", "-fsyntax-only"):
                    is_compile_only = True
                elif tok.startswith(
                    ("-mmacosx-version-min=", "-mmacos-version-min=", "-miphoneos-version-min=", "-mtargetos=")
                ):
                    has_min_ver = True
                elif tok in ("-target", "--target") or tok.startswith("--target="):
                    has_target = True
                elif tok in ("-isysroot", "--sysroot") or tok.startswith("--sysroot="):
                    has_sysroot = True
                elif "libclang_rt." in tok and tok.endswith(".a"):
                    has_clang_rt = True
                expanded_args.append(tok)

            if is_info:
                return subprocess.run([compiler, *args], env=child_env, check=False).returncode

            llvm_sys = str(config.get("llvm_sys") or ("ios" if is_ios else "macos"))
            sdk_env_key = str(config.get("sdk_env_key") or (
                ("IPHONESIMULATOR_SDKROOT" if is_sim else "IPHONEOS_SDKROOT")
                if is_ios
                else "MACOSX_SDKROOT"
            ))
            sdk = child_env.get(sdk_env_key, "").strip() or str(config.get("sdk_path") or "")
            deploy_env_key = str(config.get("deploy_env_key") or (
                "IPHONEOS_DEPLOYMENT_TARGET" if is_ios else "MACOSX_DEPLOYMENT_TARGET"
            ))
            deploy = child_env.get(deploy_env_key, "").strip() or str(config.get("deployment_target") or "13.0")
            rt_env_key = str(config.get("rt_env_key") or (
                ("APPLE_CLANG_RT_IOSSIM" if is_sim else "APPLE_CLANG_RT_IOS")
                if is_ios
                else "APPLE_CLANG_RT_OSX"
            ))
            clang_rt = child_env.get(rt_env_key, "").strip() or str(config.get("clang_rt_path") or "")

            common_args: list[str] = []
            if not has_target:
                if is_ios:
                    sim_suf = "-simulator" if is_sim else ""
                    common_args.extend(["-target", f"arm64-apple-{llvm_sys}{deploy}{sim_suf}"])
                elif has_min_ver:
                    common_args.extend(["-target", f"{arch}-apple-darwin"])
                else:
                    common_args.extend(["-target", f"{arch}-apple-macos{deploy}"])
            if not has_sysroot and sdk:
                common_args.extend(["-isysroot", sdk])
            if sdk:
                common_args.extend(["-iframework", str(Path(sdk) / "System" / "Library" / "Frameworks")])

            clang_res = str(config.get("clang_resource_dir") or "")
            applied_clang_res = bool(clang_res and (Path(clang_res) / "include").is_dir())
            if applied_clang_res:
                common_args.extend(["-resource-dir", clang_res])
            cxx_inc = str(config.get("cxx_include_dir") or "")
            if is_cxx and cxx_inc and Path(cxx_inc).is_dir():
                common_args.extend(["-idirafter", cxx_inc])
            clang_inc = str(config.get("clang_include_dir") or "")
            if (
                not applied_clang_res
                and clang_inc
                and Path(clang_inc).is_dir()
                and not (Path(clang_inc) / "module.modulemap").is_file()
            ):
                common_args.extend(["-idirafter", clang_inc])
            brew_sysroot = str(config.get("brew_sysroot_dir") or "")
            if brew_sysroot and (Path(brew_sysroot) / "include").is_dir():
                common_args.extend(["-isystem", str(Path(brew_sysroot) / "include")])

            if is_compile_only:
                full_cmd = [compiler, *common_args, *expanded_args]
            else:
                link_args = ["-fuse-ld=lld"]
                ld_bin_dir = str(config.get("ld_bin_dir") or "")
                if ld_bin_dir and Path(ld_bin_dir).is_dir():
                    link_args.append(f"-B{ld_bin_dir}")
                    ld_candidates = ("ld64.lld.exe", "ld64.lld") if os.name == "nt" else ("ld64.lld",)
                    for cand_name in ld_candidates:
                        cand_ld = Path(ld_bin_dir) / cand_name
                        if cand_ld.is_file() and (os.name == "nt" or os.access(cand_ld, os.X_OK)):
                            link_args.append(f"--ld-path={cand_ld}")
                            break
                else:
                    cfg_bin_dir = str(config.get("bin_dir") or "")
                    win_local_ld = (
                        Path(cfg_bin_dir) / "ld64.lld.exe"
                        if (os.name == "nt" and cfg_bin_dir)
                        else None
                    )
                    found_ld = (
                        (str(win_local_ld) if (win_local_ld and win_local_ld.is_file()) else None)
                        or find_llvm_tool("ld64.lld")
                        or (discover_windows_tools(child_env).get("ld64.lld") if os.name == "nt" else None)
                    )
                    if found_ld:
                        link_args.append(f"-B{Path(found_ld).parent}")
                        link_args.append(f"--ld-path={found_ld}")

                if sdk:
                    link_args.extend(
                        [
                            f"-F{Path(sdk) / 'System' / 'Library' / 'Frameworks'}",
                            f"-L{Path(sdk) / 'usr' / 'lib'}",
                        ]
                    )
                swift_lib = str(config.get("swift_macosx_dir") or "")
                if not is_ios and swift_lib and Path(swift_lib).is_dir():
                    link_args.append(f"-L{swift_lib}")
                if brew_sysroot and (Path(brew_sysroot) / "lib").is_dir():
                    link_args.append(f"-L{Path(brew_sysroot) / 'lib'}")

                tail_args: list[str] = []
                if not has_clang_rt and clang_rt and Path(clang_rt).is_file():
                    tail_args.extend(["-x", "none", clang_rt])
                full_cmd = [compiler, *common_args, *link_args, *expanded_args, *tail_args]

            spilled_cmd, rsp_path = maybe_spill_response_file(full_cmd)
            return subprocess.run(spilled_cmd, env=child_env, check=False).returncode

        if mode == "macos-ld64":
            explicit_ld = child_env.get("MACOS_CROSS_LD64", "").strip()
            cfg_bin_dir = str(config.get("bin_dir") or "")
            win_local_ld = (
                Path(cfg_bin_dir) / "ld64.lld.exe"
                if (os.name == "nt" and cfg_bin_dir)
                else None
            )
            if explicit_ld:
                linker_cmd = [explicit_ld]
            elif win_local_ld and win_local_ld.is_file():
                linker_cmd = [str(win_local_ld)]
            else:
                found_ld64 = find_llvm_tool("ld64.lld") or (
                    discover_windows_tools(child_env).get("ld64.lld") if os.name == "nt" else None
                )
                if found_ld64:
                    linker_cmd = [found_ld64]
                elif os.name == "nt" and discover_windows_tools(child_env).get("lld"):
                    linker_cmd = [discover_windows_tools(child_env)["lld"], "-flavor", "darwin"]
                else:
                    linker_cmd = [_find_host_llvm_binary("ld64.lld")]
            sdk = child_env.get("MACOSX_SDKROOT", "").strip() or str(config.get("sdk_path") or "")
            clang_rt = child_env.get("APPLE_CLANG_RT_OSX", "").strip() or str(config.get("clang_rt_path") or "")
            swift_lib = str(config.get("swift_macosx_dir") or "")
            brew_arm = str(config.get("brew_sysroot_arm64") or "")
            brew_x64 = str(config.get("brew_sysroot_x64") or "")

            has_sysroot = False
            target_arch = ""
            next_arch = False
            for tok in args:
                if next_arch:
                    target_arch = tok
                    next_arch = False
                    continue
                if tok == "-syslibroot":
                    has_sysroot = True
                elif tok == "-arch":
                    next_arch = True

            extra: list[str] = []
            if not has_sysroot and sdk:
                extra.extend(["-syslibroot", sdk])
            if sdk:
                extra.extend(
                    [
                        f"-F{Path(sdk) / 'System' / 'Library' / 'Frameworks'}",
                        f"-L{Path(sdk) / 'usr' / 'lib'}",
                    ]
                )
            if swift_lib and Path(swift_lib).is_dir():
                extra.append(f"-L{swift_lib}")
            if target_arch == "x86_64" and brew_x64 and (Path(brew_x64) / "lib").is_dir():
                extra.append(f"-L{Path(brew_x64) / 'lib'}")
            elif brew_arm and (Path(brew_arm) / "lib").is_dir():
                extra.append(f"-L{Path(brew_arm) / 'lib'}")

            tail = [clang_rt] if (clang_rt and Path(clang_rt).is_file()) else []
            link_payload = [*extra, *args, *tail]
            if len(linker_cmd) > 1:
                spilled_tail, rsp_path = maybe_spill_response_file([linker_cmd[0], *link_payload])
                spilled_cmd = [*linker_cmd, *spilled_tail[1:]]
            else:
                spilled_cmd, rsp_path = maybe_spill_response_file([*linker_cmd, *link_payload])
            return subprocess.run(spilled_cmd, env=child_env, check=False).returncode

        if mode == "swiftc":
            swiftc_exe = str(config["swiftc_exe"])
            default_target = str(config["default_target"])
            default_sdk = str(config["sdk_path"])
            base_flags = [str(x) for x in (config.get("base_flags") or [])]

            has_target = False
            has_sdk = False
            eff_sdk = default_sdk
            prev_sdk = False
            for tok in args:
                if prev_sdk:
                    eff_sdk = tok
                    prev_sdk = False
                    continue
                if tok in ("-target", "--target") or tok.startswith("-target="):
                    has_target = True
                elif tok in ("-sdk", "--sdk"):
                    has_sdk = True
                    prev_sdk = True
                elif tok.startswith(("-sdk=", "--sdk=")):
                    has_sdk = True
                    eff_sdk = tok.split("=", 1)[1]

            def_args: list[str] = []
            if not has_target:
                def_args.extend(["-target", default_target])
            if not has_sdk:
                def_args.extend(["-sdk", default_sdk])

            child_env["SDKROOT"] = eff_sdk
            full_cmd = [
                swiftc_exe,
                *def_args,
                *base_flags,
                "-Xclang-linker",
                "-isysroot",
                "-Xclang-linker",
                eff_sdk,
                *args,
            ]
            spilled_cmd, rsp_path = maybe_spill_response_file(full_cmd)
            return subprocess.run(spilled_cmd, env=child_env, check=False).returncode

        raise ValueError(f"Unsupported cross driver mode: {mode!r}")
    finally:
        if rsp_path is not None:
            rsp_path.unlink(missing_ok=True)


def write_windows_native_wrapper_bundle(
    *,
    bin_dir: Path,
    stem: str,
    driver_config: Mapping[str, Any],
    python_exe: str | Path | None = None,
) -> tuple[Path, Path, Path]:
    """Emit `<stem>.exe` (PE32+), `<stem>.cmd`, and `.<stem>-driver.py` inside `bin_dir`."""
    bin_dir.mkdir(parents=True, exist_ok=True)
    repo_root = Path(__file__).resolve().parent.parent
    eff_python = str(python_exe or os.environ.get("APPLE_CROSS_PYTHON") or sys.executable or "python.exe")

    driver_py = bin_dir / f".{stem}-driver.py"
    cfg_json = json.dumps(dict(driver_config), sort_keys=True)
    driver_py.write_text(
        "\n".join(
            [
                "from __future__ import annotations",
                "import json",
                "import os",
                "import subprocess",
                "import sys",
                f"REPO_ROOT = {str(repo_root)!r}",
                f"CONFIG = json.loads({cfg_json!r})",
                "def _fast_compile(cfg, args):",
                "    mode = cfg.get('mode', '')",
                "    if mode not in ('macos-clang', 'ios-clang') or '-c' not in args:",
                "        return None",
                "    if os.environ.get('WSL_DISTRO_NAME') or os.environ.get('WSL_INTEROP'):",
                "        return None",
                "    for t in args:",
                "        if t in ('-xcframework', '--print-prog-name', '-print-prog-name', '--version', '-dumpversion', '-dumpmachine') or t.startswith(('--print-', '-print-')):",
                "            return None",
                "    is_cxx = bool(cfg.get('is_cxx', False))",
                "    cc = os.environ.get('MACOS_CROSS_CLANGXX' if is_cxx else 'MACOS_CROSS_CLANG', '').strip()",
                "    if not cc or not cc.lower().endswith('.exe') or not os.path.isfile(cc):",
                "        return None",
                "    is_ios = mode == 'ios-clang'",
                "    is_sim = bool(cfg.get('is_sim', False))",
                "    arch = str(cfg.get('arch') or 'arm64')",
                "    llvm_sys = str(cfg.get('llvm_sys') or ('ios' if is_ios else 'macos'))",
                "    sdk_k = str(cfg.get('sdk_env_key') or (('IPHONESIMULATOR_SDKROOT' if is_sim else 'IPHONEOS_SDKROOT') if is_ios else 'MACOSX_SDKROOT'))",
                "    sdk = os.environ.get(sdk_k, '').strip() or str(cfg.get('sdk_path') or '')",
                "    dep_k = str(cfg.get('deploy_env_key') or ('IPHONEOS_DEPLOYMENT_TARGET' if is_ios else 'MACOSX_DEPLOYMENT_TARGET'))",
                "    dep = os.environ.get(dep_k, '').strip() or str(cfg.get('deployment_target') or '13.0')",
                "    has_t = any(t in ('-target', '--target') or t.startswith('--target=') for t in args)",
                "    has_s = any(t in ('-isysroot', '--sysroot') or t.startswith('--sysroot=') for t in args)",
                "    has_m = any(t.startswith(('-mmacosx-version-min=', '-mmacos-version-min=', '-miphoneos-version-min=', '-mtargetos=')) for t in args)",
                "    ca = []",
                "    if not has_t:",
                "        if is_ios:",
                "            sim = '-simulator' if is_sim else ''",
                "            ca.extend(['-target', f'arm64-apple-{llvm_sys}{dep}{sim}'])",
                "        elif has_m:",
                "            ca.extend(['-target', f'{arch}-apple-darwin'])",
                "        else:",
                "            ca.extend(['-target', f'{arch}-apple-macos{dep}'])",
                "    if not has_s and sdk:",
                "        ca.extend(['-isysroot', sdk])",
                "    if sdk:",
                "        ca.extend(['-iframework', os.path.join(sdk, 'System', 'Library', 'Frameworks')])",
                "    cr = str(cfg.get('clang_resource_dir') or '')",
                "    _has_cr = bool(cr and os.path.isdir(os.path.join(cr, 'include')))",
                "    if _has_cr:",
                "        ca.extend(['-resource-dir', cr])",
                "    cx = str(cfg.get('cxx_include_dir') or '')",
                "    if is_cxx and cx and os.path.isdir(cx):",
                "        ca.extend(['-idirafter', cx])",
                "    ci = str(cfg.get('clang_include_dir') or '')",
                "    if (not _has_cr) and ci and os.path.isdir(ci) and (not os.path.isfile(os.path.join(ci, 'module.modulemap'))):",
                "        ca.extend(['-idirafter', ci])",
                "    br = str(cfg.get('brew_sysroot_dir') or '')",
                "    if br and os.path.isdir(os.path.join(br, 'include')):",
                "        ca.extend(['-isystem', os.path.join(br, 'include')])",
                "    cmd = [cc, *ca, *args]",
                "    _rt = os.environ.get('APPLE_CROSS_RSP_THRESHOLD', '').strip()",
                "    _thr = int(_rt) if _rt.isdigit() else 24000",
                "    if sum(len(x) + 3 for x in cmd) >= _thr:",
                "        return None",
                "    return subprocess.run(cmd, check=False).returncode",
                "if __name__ == '__main__':",
                "    _rc = _fast_compile(CONFIG, sys.argv[1:])",
                "    if _rc is not None:",
                "        raise SystemExit(_rc)",
                "    if REPO_ROOT not in sys.path:",
                "        sys.path.insert(0, REPO_ROOT)",
                "    from src.host_adapter import execute_cross_driver",
                "    raise SystemExit(execute_cross_driver(CONFIG, sys.argv[1:]))",
                "",
            ]
        ),
        encoding="utf-8",
        newline="\n",
    )
    ensure_executable([driver_py])

    cmd_path = bin_dir / f"{stem}.cmd"
    cmd_path.write_text(
        "@echo off\r\n"
        "setlocal\r\n"
        f'"{eff_python}" "{driver_py}" %*\r\n'
        "exit /b %ERRORLEVEL%\r\n",
        encoding="utf-8",
        newline="",
    )

    exe_path = bin_dir / f"{stem}.exe"
    exe_path.write_bytes(build_win64_pe_shim_exe(eff_python, driver_py))
    return exe_path, cmd_path, driver_py


# ---------------------------------------------------------------------------
# Rooted Android Local `iDroid` Container Deployment Bridge
# ---------------------------------------------------------------------------


def is_elf_static_et_exec(path: str | Path) -> bool:
    """Return True for non-PIE static ELF binaries (`e_type == 2`, no `PT_INTERP`)."""
    p = Path(path)
    try:
        with p.open("rb") as fh:
            hdr = fh.read(64)
            if len(hdr) < 52 or hdr[:4] != b"\x7fELF":
                return False
            ei_class = hdr[4]
            endian = "<" if hdr[5] == 1 else (">" if hdr[5] == 2 else "")
            if not endian:
                return False
            e_type = struct.unpack_from(f"{endian}H", hdr, 16)[0]
            if e_type != 2:  # ET_EXEC
                return False
            if ei_class == 2:  # ELF64
                if len(hdr) < 64:
                    return False
                e_phoff = struct.unpack_from(f"{endian}Q", hdr, 32)[0]
                e_phentsize, e_phnum = struct.unpack_from(f"{endian}HH", hdr, 54)
            elif ei_class == 1:  # ELF32
                e_phoff = struct.unpack_from(f"{endian}I", hdr, 28)[0]
                e_phentsize, e_phnum = struct.unpack_from(f"{endian}HH", hdr, 42)
            else:
                return False
            if e_phoff == 0 or e_phentsize < 4 or e_phnum == 0 or e_phnum > 128:
                return True
            fh.seek(e_phoff)
            for _ in range(e_phnum):
                ph = fh.read(e_phentsize)
                if len(ph) < 4:
                    break
                p_type = struct.unpack_from(f"{endian}I", ph, 0)[0]
                if p_type == 3:  # PT_INTERP (dynamically linked)
                    return False
            return True
    except OSError:
        return False


def wrap_termux_static_et_exec(
    binary_path: str | Path,
    *,
    force_termux: bool | None = None,
) -> bool:
    """Wrap a static `ET_EXEC` ELF with a clean-env `/system/bin/sh` trampoline on Android Termux.

    On Android 16 Termux, `LD_PRELOAD=libtermux-exec.so` intercepts `execve()` in-process and routes
    static non-PIE `ET_EXEC` (`e_type=2`, no `PT_INTERP`) binaries such as `rcodesign` through
    `/system/bin/linker64`, which rejects them with `unexpected e_type: 2`.
    """
    is_t = is_termux_environment() if force_termux is None else force_termux
    if not is_t:
        return False
    bin_path = Path(binary_path)
    real_path = bin_path.with_name(f"{bin_path.name}.real")
    if real_path.is_file() or not bin_path.is_file():
        return False
    if not is_elf_static_et_exec(bin_path):
        return False
    bin_path.rename(real_path)
    py_shebang = f"#!{Path(DEFAULT_TERMUX_PREFIX) / 'bin' / 'python3'}"
    if sys.executable and "com.termux" in sys.executable.replace("\\", "/"):
        py_shebang = f"#!{sys.executable}"
    wrapper_src = (
        f"{py_shebang}\n"
        "import os, shlex, subprocess, sys\n"
        f"REAL = {str(real_path)!r}\n"
        "clean_env = {k: v for k, v in os.environ.items() "
        "if k != 'LD_PRELOAD' and not k.startswith('TERMUX_EXEC__')}\n"
        f"clean_env.setdefault('PATH', '/system/bin:{DEFAULT_TERMUX_PREFIX}/bin')\n"
        "cmd = 'exec ' + ' '.join(shlex.quote(a) for a in [REAL, *sys.argv[1:]])\n"
        "raise SystemExit(subprocess.call(['/system/bin/sh', '-c', cmd], env=clean_env))\n"
    )
    bin_path.write_text(wrapper_src, encoding="utf-8", newline="\n")
    try:
        os.chmod(real_path, 0o755)
        os.chmod(bin_path, 0o755)
    except OSError:
        pass
    return True


def stage_ipa_for_local_idroid(
    ipa_path: str | Path,
    *,
    idroid_root: str | Path = "/data/local/idroid",
    bundle_id_override: str = "",
    rcodesign_path: str | Path | None = None,
    app_uuid: str = "",
    dry_run: bool = False,
) -> dict[str, str]:
    """Unpack an `.ipa`/`.tipa` and stage `<App>.app` into an Android `iDroid` container layout.

    Auto-detects both `dev.idroid.panel` (`private/var/containers/Bundle/Application/<UUID>`) and
    legacy (`data/Containers/Bundle/Application/<UUID>`) container layouts.
    """
    import plistlib

    src_ipa = Path(ipa_path).resolve()
    if not src_ipa.is_file():
        raise FileNotFoundError(f"IPA/TIPA archive not found: {src_ipa}")

    container_uuid = (app_uuid.strip() or str(uuid.uuid4())).upper()
    root_path = Path(idroid_root)
    if (root_path / "private" / "var" / "containers").is_dir():
        bundle_container = (
            root_path / "private" / "var" / "containers" / "Bundle" / "Application" / container_uuid
        )
    else:
        bundle_container = (
            root_path / "data" / "Containers" / "Bundle" / "Application" / container_uuid
        )

    with tempfile.TemporaryDirectory(prefix="apple-cross-idroid-") as tmp_str:
        tmp_dir = Path(tmp_str)
        with zipfile.ZipFile(src_ipa, "r") as zf:
            for member in zf.infolist():
                norm_name = member.filename.replace("\\", "/")
                if norm_name.startswith("/") or ".." in norm_name.split("/"):
                    raise ValueError(f"Unsafe path in IPA archive: {member.filename!r}")
            zf.extractall(tmp_dir)

        payload_dir = tmp_dir / "Payload"
        app_dirs = sorted(payload_dir.glob("*.app")) if payload_dir.is_dir() else []
        if not app_dirs:
            raise ValueError(f"No Payload/<App>.app bundle found inside {src_ipa}")
        extracted_app = app_dirs[0]

        info_plist_path = extracted_app / "Info.plist"
        if not info_plist_path.is_file():
            raise ValueError(f"Missing Info.plist inside {extracted_app.name}")
        plist_data = plistlib.loads(info_plist_path.read_bytes())
        bundle_id = bundle_id_override.strip() or str(
            plist_data.get("CFBundleIdentifier") or "com.example.app"
        )
        exe_name = str(plist_data.get("CFBundleExecutable") or extracted_app.stem)
        idroid_ident = f"IDROIDAPPS.{bundle_id}"

        main_bin = extracted_app / exe_name
        if main_bin.is_file():
            ensure_executable([main_bin])

        eff_rcodesign = (
            str(rcodesign_path)
            if rcodesign_path and Path(rcodesign_path).is_file()
            else (
                discover_termux_tools().get("rcodesign")
                or shutil.which("rcodesign")
                or ""
            )
        )
        resigned = False
        if eff_rcodesign and not dry_run:
            res = subprocess.run(
                [
                    eff_rcodesign,
                    "sign",
                    "--binary-identifier",
                    f"{bundle_id}={idroid_ident}",
                    str(extracted_app),
                ],
                capture_output=True,
                text=True,
                check=False,
            )
            if res.returncode == 0:
                resigned = True
            else:
                # Fallback to standard ad-hoc sign if `--binary-identifier` syntax differs by version
                res2 = subprocess.run(
                    [eff_rcodesign, "sign", str(extracted_app)],
                    capture_output=True,
                    text=True,
                    check=False,
                )
                resigned = res2.returncode == 0

        dest_app = bundle_container / extracted_app.name
        metadata_plist_path = bundle_container / ".com.apple.mobile_container_manager.metadata.plist"
        manifest_path = bundle_container / "idroid-install-manifest.json"

        if not dry_run:
            bundle_container.mkdir(parents=True, exist_ok=True)
            if dest_app.exists():
                shutil.rmtree(dest_app)
            shutil.copytree(extracted_app, dest_app, symlinks=True)
            if (dest_app / exe_name).is_file():
                ensure_executable([dest_app / exe_name])

            mcm_meta = {
                "MCMMetadataIdentifier": bundle_id,
                "MCMMetadataUUID": container_uuid,
                "MCMMetadataContentDataClass": 1,
            }
            metadata_plist_path.write_bytes(
                plistlib.dumps(mcm_meta, fmt=plistlib.FMT_XML, sort_keys=True)
            )
            manifest = {
                "app_name": extracted_app.stem,
                "bundle_id": bundle_id,
                "idroid_identifier": idroid_ident,
                "executable": exe_name,
                "container_uuid": container_uuid,
                "app_path": str(dest_app),
                "resigned": resigned,
            }
            manifest_path.write_text(
                json.dumps(manifest, indent=2, sort_keys=True) + "\n",
                encoding="utf-8",
                newline="\n",
            )

    return {
        "bundle_id": bundle_id,
        "idroid_identifier": idroid_ident,
        "container_uuid": container_uuid,
        "app_path": str(dest_app),
        "manifest_path": str(manifest_path),
        "resigned": "true" if resigned else "false",
        "dry_run": "true" if dry_run else "false",
    }


def collect_doctor_report(
    *,
    cache_dir: Path | None = None,
    environ: Mapping[str, str] | None = None,
) -> dict[str, Any]:
    """Build a structured multi-host diagnostic report for `apple-cross doctor`."""
    env = os.environ if environ is None else environ
    host = detect_host_environment(env)
    probe_target = cache_dir if (cache_dir and cache_dir.exists()) else None
    symlinks_ok = can_create_symlinks(probe_target, environ=env)

    if host.is_windows:
        tools = discover_windows_tools(env)
    elif host.is_termux:
        tools = discover_termux_tools(env)
    elif host.is_harmonyos:
        raw_hb = discover_harmonyos_tools(env, probe_versions=False)
        tools = {k: str(v) for k, v in raw_hb.items() if isinstance(v, str)}
    elif host.is_ios_native:
        tools = discover_ios_native_tools(env, procursus_prefix=host.procursus_prefix)
    elif host.is_ashell:
        tools = {"wasi_runtime": host.wasi_runtime, "git": host.git_fallback or "lg2"}
    else:
        tools = {}
        for stem in ("clang", "clang++", "ld64.lld", "llvm-ar", "llvm-lipo", "llvm-strip", "dsymutil"):
            hit = find_llvm_tool(stem)
            if hit:
                tools[stem] = hit
        for extra in ("swift", "swiftc", "rcodesign"):
            hit = shutil.which(extra, path=env.get("PATH"))
            if hit:
                tools[extra] = hit

    host_swift = discover_host_swift_toolchain(host, environ=env)
    recommendations: list[str] = []
    has_linker = ("ld64.lld" in tools) or ("lld" in tools)
    if host.is_ios_native:
        recommendations.append(
            "Using Track B native iOS/iPadOS POSIX fast-path (OpenSSH/Procursus/iDroid): bypassing Wasm sandbox and invoking native aarch64-apple-ios Mach-O `apple-cross-core` directly."
        )
    elif host.is_ashell:
        recommendations.append(
            "Using Track A unjailbroken iOS/iPadOS a-Shell WASI sandbox (`llvm-apple-wasi` + `apple-cross-core.wasm`, auto `wasm`->`wasmkit` fallback, max_concurrency=2, zero fork, lg2 fallback)."
        )
    elif host.is_harmonyos and host.uses_wasi:
        recommendations.append(
            f"Native Harmonybrew LLVM 19+ absent; falling back to WASI toolchain via {host.wasi_runtime} (`llvm-apple-wasi` + `apple-cross-core.wasm`)."
        )
    elif "clang" not in tools or not has_linker:
        if host.is_windows:
            recommendations.append(
                "Install native Win64 LLVM/Swift via `winget install Swift.Toolchain` or `winget install LLVM.LLVM`."
            )
        elif host.is_termux:
            recommendations.append(
                "Install native Termux Bionic toolchain via `pkg install clang lld llvm swift python`."
            )
        elif host.is_harmonyos:
            recommendations.append(
                "Install Harmonybrew LLVM 19+ (`brew install llvm lld`) or install `wasmtime`/`iwasm` for WASI fallback."
            )
        else:
            recommendations.append(
                "Run `apple-cross setup --accept-apple-sdk-license` to provision LLVM 21-18 and SDK caches."
            )
    if host.is_termux and host.tls_ca_bundle is None:
        recommendations.append(
            "Install Termux CA certificates via `pkg install ca-certificates` so `$PREFIX/etc/tls/cert.pem` is present."
        )

    return {
        "host_kind": host.host_kind,
        "host_os": host.host_os,
        "host_tag": host.host_tag,
        "arch": host.arch,
        "python_version": platform_python_version(),
        "is_windows": host.is_windows,
        "is_wsl": host.is_wsl,
        "is_termux": host.is_termux,
        "is_harmonyos": host.is_harmonyos,
        "is_ashell": host.is_ashell,
        "is_ios_native": host.is_ios_native,
        "ios_track": host.ios_track,
        "is_idroid": host.is_idroid,
        "procursus_prefix": str(host.procursus_prefix) if host.procursus_prefix else "",
        "uses_musl": host.uses_musl,
        "uses_wasi": host.uses_wasi,
        "wasi_runtime": host.wasi_runtime,
        "max_concurrency": host.max_concurrency,
        "allow_fork": host.allow_fork,
        "git_fallback": host.git_fallback,
        "symlinks_supported": symlinks_ok,
        "sdk_layout_mode": "symlink" if symlinks_ok else "flattened-copy (zero-admin)",
        "tls_ca_bundle": str(host.tls_ca_bundle) if host.tls_ca_bundle else "",
        "host_swift_toolchain": (
            {"bin_dir": str(host_swift[0]), "lib_dir": str(host_swift[1])}
            if host_swift is not None
            else None
        ),
        "udif_dmg_engine": "pure-python-udzo (zlib + ISO9660/RockRidge + koly/mish)",
        "cache_dir": str(cache_dir) if cache_dir is not None else "",
        "discovered_tools": tools,
        "recommendations": recommendations,
    }


def platform_python_version() -> str:
    return f"{sys.version_info.major}.{sys.version_info.minor}.{sys.version_info.micro}"
