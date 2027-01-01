# SPDX-License-Identifier: Apache-2.0
"""Unit & integration tests for v1.8.0 Rust core bridge, shared-spm cache/GC, 5-OS ZIG_*_SDK_ARGS, and APPSTORE_* compat."""

from __future__ import annotations

import base64
import json
import os
import plistlib
import struct
import subprocess
import sys
import time
from pathlib import Path

import pytest

_REPO_ROOT = str(Path(__file__).resolve().parents[1])
if _REPO_ROOT not in sys.path:
    sys.path.insert(0, _REPO_ROOT)

from src import (
    export_env,
    fetch_apple_clt,
    macho_align,
    package_ios,
    package_macos,
    rust_core,
    setup_tools,
    swiftpm_dep_builder,
    udif_dmg_writer,
    verify_artifacts,
)


def test_rust_core_disable_switch_and_source_hash(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    rust_core.clear_rust_core_cache()
    monkeypatch.setenv("APPLE_CROSS_DISABLE_RUST_CORE", "1")
    assert rust_core.is_rust_core_disabled() is True
    assert rust_core.ensure_rust_core_binary(tool_cache_dir=tmp_path) is None
    assert rust_core.get_rust_core_binary(tool_cache_dir=tmp_path) is None

    fake_crate = tmp_path / "crate"
    (fake_crate / "src").mkdir(parents=True)
    (fake_crate / "Cargo.toml").write_text('[package]\nname = "demo"\nversion = "0.1.0"\n', encoding="utf-8")
    (fake_crate / "src" / "main.rs").write_text("fn main() {}\n", encoding="utf-8")
    h1 = rust_core.compute_crate_source_hash(fake_crate)
    assert len(h1) == 64
    (fake_crate / "src" / "main.rs").write_text("fn main() { println!(\"hi\"); }\n", encoding="utf-8")
    h2 = rust_core.compute_crate_source_hash(fake_crate)
    assert h1 != h2

    monkeypatch.delenv("APPLE_CROSS_DISABLE_RUST_CORE", raising=False)
    monkeypatch.delenv("APPLE_CROSS_RUST_CORE_BIN", raising=False)
    monkeypatch.setattr(rust_core, "get_crate_dir", lambda: fake_crate)
    monkeypatch.setattr(rust_core, "resolve_cargo_bin", lambda _env=None: None)
    rust_core.clear_rust_core_cache()
    assert rust_core.ensure_rust_core_binary(tool_cache_dir=tmp_path / "tc") is None


def test_resolve_cargo_bin_searches_path_without_env_overrides(tmp_path: Path) -> None:
    bin_dir = tmp_path / "bin"
    bin_dir.mkdir()
    cargo_name = "cargo.exe" if os.name == "nt" else "cargo"
    fake_cargo = bin_dir / cargo_name
    fake_cargo.write_text("#!/bin/sh\n", encoding="utf-8")
    if os.name != "nt":
        fake_cargo.chmod(0o755)
    found = rust_core.resolve_cargo_bin({"PATH": str(bin_dir)})
    assert found is not None and Path(found).resolve() == fake_cargo.resolve()


def test_setup_tools_install_rust_core_respects_disable_and_explicit_bin(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    rust_core.clear_rust_core_cache()
    monkeypatch.setenv("APPLE_CROSS_DISABLE_RUST_CORE", "1")
    assert setup_tools.install_rust_core(tool_cache_dir=tmp_path) is None

    monkeypatch.delenv("APPLE_CROSS_DISABLE_RUST_CORE", raising=False)
    fake_bin = tmp_path / ("apple-cross-core.exe" if os.name == "nt" else "apple-cross-core")
    fake_bin.write_bytes(b"MZ")
    monkeypatch.setenv("APPLE_CROSS_RUST_CORE_BIN", str(fake_bin))
    rust_core.clear_rust_core_cache()
    found = setup_tools.install_rust_core(tool_cache_dir=tmp_path)
    assert found == fake_bin.resolve()


def test_install_rust_multicall_driver_falls_back_when_os_link_missing(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Android Bionic Python (Termux) omits os.link due to SELinux; fallback to shutil.copy2 must succeed."""
    fake_core = tmp_path / ("apple-cross-core.exe" if os.name == "nt" else "apple-cross-core")
    fake_core.write_bytes(b"FAKE-CORE-BIN")
    monkeypatch.delattr(os, "link", raising=False)
    out_dir = tmp_path / "termux-rust-bin"
    dst = rust_core.install_rust_multicall_driver(
        out_dir,
        "ios-arm64-clang",
        {"mode": "ios-clang", "arch": "arm64"},
        binary=fake_core,
    )
    assert dst is not None and dst.is_file()
    assert dst.read_bytes() == b"FAKE-CORE-BIN"
    manifest = json.loads((out_dir / ".apple-cross-drivers.json").read_text(encoding="utf-8"))
    assert manifest["drivers"]["ios-arm64-clang"]["mode"] == "ios-clang"


def test_shared_spm_cache_key_lock_and_lru_gc(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    src_a = tmp_path / "Foo.swift"
    hdr_a = tmp_path / "Foo.h"
    mm_a = tmp_path / "module.modulemap"
    src_a.write_text("public let x = 1\n", encoding="utf-8")
    hdr_a.write_text("#define FOO 1\n", encoding="utf-8")
    mm_a.write_text('module Foo { header "Foo.h" }\n', encoding="utf-8")
    k1 = swiftpm_dep_builder.compute_spm_target_cache_key(
        pkg_name="DemoPkg",
        target_name="Foo",
        platform="ios",
        arch="arm64",
        deployment_target="16.0",
        swift_version="6|Swift version 6.2.1",
        swift_flags=["-DFOO"],
        c_flags=[],
        source_files=[src_a],
        extra_files=[hdr_a, mm_a],
    )
    hdr_a.write_text("#define FOO 2\n", encoding="utf-8")
    k_hdr = swiftpm_dep_builder.compute_spm_target_cache_key(
        pkg_name="DemoPkg",
        target_name="Foo",
        platform="ios",
        arch="arm64",
        deployment_target="16.0",
        swift_version="6|Swift version 6.2.1",
        swift_flags=["-DFOO"],
        c_flags=[],
        source_files=[src_a],
        extra_files=[hdr_a, mm_a],
    )
    k_sv = swiftpm_dep_builder.compute_spm_target_cache_key(
        pkg_name="DemoPkg",
        target_name="Foo",
        platform="ios",
        arch="arm64",
        deployment_target="16.0",
        swift_version="6|Swift version 6.3.0",
        swift_flags=["-DFOO"],
        c_flags=[],
        source_files=[src_a],
        extra_files=[hdr_a, mm_a],
    )
    src_a.write_text("public let x = 2\n", encoding="utf-8")
    k2 = swiftpm_dep_builder.compute_spm_target_cache_key(
        pkg_name="DemoPkg",
        target_name="Foo",
        platform="ios",
        arch="arm64",
        deployment_target="16.0",
        swift_version="6|Swift version 6.2.1",
        swift_flags=["-DFOO"],
        c_flags=[],
        source_files=[src_a],
        extra_files=[hdr_a, mm_a],
    )
    assert len({k1, k_hdr, k_sv, k2}) == 4 and len(k1) == 24
    assert swiftpm_dep_builder._is_pid_alive(os.getpid()) is True
    assert swiftpm_dep_builder._is_pid_alive(99999999) is False

    monkeypatch.setenv("APPLE_CROSS_DISABLE_RUST_CORE", "1")
    cache_root = tmp_path / "shared-spm"
    cache_root.mkdir()
    now = time.time()

    u_old = cache_root / "pkg_old_ios_arm64_aaaa"
    u_locked = cache_root / "pkg_locked_ios_arm64_bbbb"
    u_new = cache_root / "pkg_new_ios_arm64_cccc"
    for u, payload_sz, age_s in ((u_old, 8000, 300), (u_locked, 8000, 200), (u_new, 4000, 10)):
        u.mkdir()
        (u / "lib.a").write_bytes(b"X" * payload_sz)
        lu = u / ".last_used"
        lu.write_text("1\n", encoding="utf-8")
        os.utime(lu, (now - age_s, now - age_s))

    with swiftpm_dep_builder._SharedUnitLock(cache_root / f"{u_locked.name}.lock"):
        stats = swiftpm_dep_builder.run_shared_spm_cache_gc(
            cache_root,
            max_size_bytes=12500,
            max_unused_secs=86400,
        )
    assert stats["ok"] is True
    assert stats["skipped_locked_units"] >= 1
    assert u_locked.is_dir()
    assert not u_old.exists()
    assert u_new.is_dir()
    assert stats["reclaimed_bytes"] >= 8000


def test_export_env_emits_all_five_zig_sdk_args_and_drivers_manifest(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("APPLE_CROSS_DISABLE_RUST_CORE", "1")
    sdks: dict[str, Path] = {}
    for name in ("MacOSX.sdk", "iPhoneOS.sdk", "iPhoneSimulator.sdk", "WatchOS.sdk", "WatchSimulator.sdk", "AppleTVOS.sdk", "AppleTVSimulator.sdk", "XROS.sdk", "XRSimulator.sdk"):
        d = tmp_path / name
        (d / "System" / "Library" / "Frameworks").mkdir(parents=True)
        (d / "usr" / "lib").mkdir(parents=True)
        (d / "SDKSettings.json").write_text('{"Version":"27.3"}', encoding="utf-8")
        sdks[name] = d

    staged = fetch_apple_clt.SDKStageResult(
        sdk_path=sdks["MacOSX.sdk"],
        sdk_version="27.3",
        iphoneos_sdk_path=sdks["iPhoneOS.sdk"],
        iphonesimulator_sdk_path=sdks["iPhoneSimulator.sdk"],
        watchos_sdk_path=sdks["WatchOS.sdk"],
        watchsimulator_sdk_path=sdks["WatchSimulator.sdk"],
        appletvos_sdk_path=sdks["AppleTVOS.sdk"],
        appletvsimulator_sdk_path=sdks["AppleTVSimulator.sdk"],
        xros_sdk_path=sdks["XROS.sdk"],
        xrsimulator_sdk_path=sdks["XRSimulator.sdk"],
    )
    exported = export_env.export_toolchain_env(
        work_dir=tmp_path / "work",
        staged=staged,
        write_github_files=False,
    )
    for key in (
        "ZIG_MACOS_SDK_ARGS",
        "ZIG_IOS_SDK_ARGS",
        "ZIG_WATCHOS_SDK_ARGS",
        "ZIG_TVOS_SDK_ARGS",
        "ZIG_VISIONOS_SDK_ARGS",
    ):
        assert key in exported.env_vars, f"Missing {key}"
        assert "-isysroot " in exported.env_vars[key]
        assert "-F" in exported.env_vars[key]
        assert "-L" in exported.env_vars[key]
    assert (exported.bin_dir / ".apple-cross-drivers.json").is_file()


def test_appstore_env_credentials_resolved_and_masked(monkeypatch: pytest.MonkeyPatch) -> None:
    masked: list[str] = []
    monkeypatch.setattr(package_macos, "_mask_secret", lambda v: masked.append(str(v)) if v else None)
    monkeypatch.setenv("APPSTORE_ISSUER_ID", "issuer-uuid-1234")
    monkeypatch.setenv("APPSTORE_API_KEY_ID", "KEYID5678")
    monkeypatch.setenv("APPSTORE_API_PRIVATE_KEY", "-----BEGIN PRIVATE KEY-----TEST-----END PRIVATE KEY-----")
    monkeypatch.setenv("APPSTORE_CERTIFICATES_FILE_BASE64", "MIIFakeP12Base64==")
    monkeypatch.setenv("APPSTORE_CERTIFICATES_PASSWORD", "super-secret-pass")

    creds = package_macos.resolve_appstore_env_credentials()
    assert creds["asc_issuer_id"] == "issuer-uuid-1234"
    assert creds["asc_key_id"] == "KEYID5678"
    assert "BEGIN PRIVATE KEY" in creds["asc_private_key"]
    assert creds["p12_base64"] == "MIIFakeP12Base64=="
    assert creds["p12_password"] == "super-secret-pass"
    for val in creds.values():
        assert val in masked


def test_package_ios_reads_appstore_certificate_env_and_masks(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    masked: list[str] = []
    monkeypatch.setattr(package_macos, "_mask_secret", lambda v: masked.append(str(v)) if v else None)
    monkeypatch.setattr(package_ios, "mask_secret", lambda v: masked.append(str(v)) if v else None)
    fake_b64 = base64.b64encode(b"FAKE-P12-PAYLOAD").decode("ascii")
    monkeypatch.setenv("APPSTORE_CERTIFICATES_FILE_BASE64", fake_b64)
    monkeypatch.setenv("APPSTORE_CERTIFICATES_PASSWORD", "ios-secret-pw")

    fake_rc = tmp_path / "rcodesign"
    fake_rc.write_text("#!/bin/sh\n", encoding="utf-8")
    monkeypatch.setenv("RCODESIGN_PATH", str(fake_rc))

    captured: list[tuple[list[str], dict | None]] = []
    monkeypatch.setenv("RCODESIGN_BIN", str(fake_rc))
    monkeypatch.setattr(package_ios, "run_cmd", lambda cmd, **kw: captured.append((list(cmd), kw.get("env"))))

    app_dir = tmp_path / "Demo.app"
    app_dir.mkdir()
    package_ios.sign_ios_app_bundle(app_dir, work_dir=tmp_path / "work")

    assert fake_b64 in masked
    assert "ios-secret-pw" in masked
    assert captured and "--p12-file" in captured[0][0] and "--p12-password-file" in captured[0][0]
    assert "ios-secret-pw" not in " ".join(captured[0][0])
    child_env = captured[0][1]
    assert isinstance(child_env, dict)
    assert "RCODESIGN_PATH" not in child_env and "RCODESIGN_BIN" not in child_env


def test_compress_raw_image_to_udzo_pure_python_fallback_roundtrip(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("APPLE_CROSS_DISABLE_RUST_CORE", "1")
    app_dir = tmp_path / "Mini.app"
    (app_dir / "Contents" / "MacOS").mkdir(parents=True)
    (app_dir / "Contents" / "MacOS" / "Mini").write_bytes(b"\xcf\xfa\xed\xfe" + b"\x00" * 64)
    (app_dir / "Contents" / "Info.plist").write_bytes(
        plistlib.dumps({"CFBundleExecutable": "Mini", "CFBundleIdentifier": "com.example.mini"})
    )

    tree = udif_dmg_writer.build_app_filesystem_tree(app_dir)
    iso_img = udif_dmg_writer.IsoRockRidgeImage(volume_name="Mini", root_node=tree)
    raw_iso = tmp_path / "mini.iso"
    with open(raw_iso, "wb") as fh:
        for sec in iso_img.iter_iso_sectors():
            fh.write(sec)

    out_dmg = tmp_path / "Mini.dmg"
    udif_dmg_writer.compress_raw_image_to_udzo(raw_iso, out_dmg, volume_name="Mini")
    ver = udif_dmg_writer.verify_udzo_payload(out_dmg)
    assert ver.volume_id == "MINI"
    assert ver.chunk_count >= 1

    # > 1 MiB all-zero raw image must clamp first compressed block to DEFAULT_CHUNK_SECTORS (2048)
    zero_iso = tmp_path / "zero_2_5m.iso"
    zero_iso.write_bytes(b"\x00" * (2560 * 1024))
    zero_dmg = tmp_path / "Zero.dmg"
    udif_dmg_writer.compress_raw_image_to_udzo(zero_iso, zero_dmg, volume_name="Zero")
    raw_bytes = zero_dmg.read_bytes()
    xml_off, xml_len = struct.unpack_from(">QQ", raw_bytes[-512:], 216)
    mish = plistlib.loads(raw_bytes[xml_off : xml_off + xml_len])["resource-fork"]["blkx"][0]["Data"]
    n_runs = struct.unpack_from(">I", mish, 200)[0]
    first_type, _, _, first_cnt, _, _ = struct.unpack_from(">IIQQQQ", mish, 204)
    assert first_type == udif_dmg_writer.BLKX_ZLIB
    assert first_cnt <= udif_dmg_writer.DEFAULT_CHUNK_SECTORS
    assert n_runs >= 3  # 1 MiB zlib + remaining zero-fill + terminator


def test_cli_run_setup_invokes_install_rust_core_before_stage_sdk(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    from src import cli

    order: list[str] = []
    fake_core = tmp_path / ("apple-cross-core.exe" if os.name == "nt" else "apple-cross-core")
    fake_core.write_bytes(b"MZ")
    cache_dir = tmp_path / "sdk-cache"
    work_dir = tmp_path / "work"
    mac_sdk = tmp_path / "MacOSX.sdk"
    (mac_sdk / "System" / "Library" / "Frameworks").mkdir(parents=True)
    (mac_sdk / "usr" / "lib").mkdir(parents=True)
    (mac_sdk / "SDKSettings.json").write_text('{"Version":"27.3"}', encoding="utf-8")

    monkeypatch.setenv("INPUT_ACCEPT_APPLE_SDK_LICENSE", "true")
    monkeypatch.setenv("INPUT_SDK_CACHE_DIR", str(cache_dir))
    monkeypatch.setenv("INPUT_WORK_DIR", str(work_dir))
    monkeypatch.setenv("INPUT_LOCAL_SDK_PATH", str(mac_sdk))
    monkeypatch.setenv("INPUT_INSTALL_CODESIGN_SHIM", "false")
    monkeypatch.setenv("APPLE_CROSS_TOOL_CACHE", "")
    monkeypatch.setenv("APPLE_CROSS_RUST_CORE_BIN", "")
    monkeypatch.delenv("APPLE_CROSS_TOOL_CACHE", raising=False)
    monkeypatch.delenv("APPLE_CROSS_RUST_CORE_BIN", raising=False)

    monkeypatch.setattr(cli, "install_apt_packages", lambda **_kw: order.append("apt"))

    def _fake_install_rust(*, tool_cache_dir=None, work_dir=None, **_kw):
        order.append("rust_core")
        assert tool_cache_dir == cache_dir.resolve() / "tools"
        return fake_core

    def _fake_stage_sdk(*_a, **_kw):
        order.append("stage_sdk")
        assert os.environ.get("APPLE_CROSS_TOOL_CACHE") == str(cache_dir.resolve() / "tools")
        assert os.environ.get("APPLE_CROSS_RUST_CORE_BIN") == str(fake_core)
        return fetch_apple_clt.SDKStageResult(sdk_path=mac_sdk, sdk_version="27.3")

    monkeypatch.setattr(cli, "install_rust_core", _fake_install_rust)
    monkeypatch.setattr(cli, "stage_sdk", _fake_stage_sdk)
    monkeypatch.setattr(cli, "install_rcodesign", lambda **_kw: None)
    monkeypatch.setattr(cli, "install_libdmg_hfsplus", lambda **_kw: None)
    from types import SimpleNamespace

    monkeypatch.setattr(
        cli,
        "export_toolchain_env",
        lambda **_kw: SimpleNamespace(
            bin_dir=work_dir / "bin",
            env_vars={"SDKROOT": str(mac_sdk)},
            cmake_toolchain_arm64=work_dir / "arm64.cmake",
            cmake_toolchain_x64=work_dir / "x64.cmake",
            meson_cross_arm64=None,
            meson_cross_x64=None,
            codesign_shim_path=None,
            cmake_toolchain_ios_arm64=None,
            meson_cross_ios_arm64=None,
        ),
    )
    monkeypatch.setattr(cli, "set_github_output", lambda *_a, **_kw: None)

    cli.run_setup()
    assert order[:3] == ["apt", "rust_core", "stage_sdk"]


def test_live_rust_core_roundtrip_or_clean_disable_fallback(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    """Exercise all 5 Rust hot paths when enabled, or verify clean None fallback when disabled."""
    if rust_core.is_rust_core_disabled():
        assert rust_core.run_rust_synth_sdks(macos_sdk=tmp_path, output_dir=tmp_path / "out") is None
        assert rust_core.run_rust_macho_align([tmp_path]) is None
        assert rust_core.run_rust_macho_verify([tmp_path]) is None
        assert rust_core.run_rust_udzo_compress(input_image=tmp_path / "a.iso", output_dmg=tmp_path / "a.dmg") is None
        assert rust_core.run_rust_cache_gc(cache_dir=tmp_path) is None
        return

    core_bin = rust_core.get_rust_core_binary()
    assert core_bin is not None and core_bin.is_file()

    # 1. version contract
    ver_out = subprocess.check_output([str(core_bin), "version"], text=True).strip()
    ver_doc = json.loads(ver_out.splitlines()[-1])
    assert ver_doc["ok"] is True
    assert ver_doc["schema_version"] == 40

    # 2. multicall driver dry-run
    drv_dir = tmp_path / "drv"
    drv_exe = rust_core.install_rust_multicall_driver(
        drv_dir,
        "macos-arm64-clang",
        {
            "mode": "macos-clang",
            "arch": "arm64",
            "is_cxx": False,
            "compiler_path": "clang",
            "sdk_path": str(tmp_path / "MacOSX.sdk"),
            "deployment_target": "13.0",
            "bin_dir": str(drv_dir),
        },
        binary=core_bin,
    )
    assert drv_exe is not None and drv_exe.is_file()
    dry = subprocess.run(
        [str(drv_exe), "-c", "foo.c", "-o", "foo.o"],
        env={**os.environ, "APPLE_CROSS_DRIVER_DRY_RUN": "1"},
        capture_output=True,
        text=True,
        check=True,
    )
    dry_doc = json.loads(dry.stdout.strip().splitlines()[-1])
    assert dry_doc["ok"] is True
    assert dry_doc["stem"] == "macos-arm64-clang"
    assert any("arm64-apple-macos13.0" in a for a in dry_doc["args"])

    # 2b. export_env installs dedicated rust-ios-ld-bin/ld64.lld and wires ios-clang ld_bin_dir to it
    mac_sdk = tmp_path / "MacOSX.sdk"
    ios_sdk = tmp_path / "iPhoneOS.sdk"
    for d in (mac_sdk, ios_sdk):
        (d / "System" / "Library" / "Frameworks").mkdir(parents=True)
        (d / "usr" / "lib").mkdir(parents=True)
        (d / "SDKSettings.json").write_text('{"Version":"27.3"}', encoding="utf-8")
    exp_rust = export_env.export_toolchain_env(
        work_dir=tmp_path / "exp-rust",
        staged=fetch_apple_clt.SDKStageResult(
            sdk_path=mac_sdk,
            sdk_version="27.3",
            iphoneos_sdk_path=ios_sdk,
            iphonesimulator_sdk_path=ios_sdk,
        ),
        write_github_files=False,
    )
    rust_ios_ld_dir = Path(exp_rust.env_vars["APPLE_CROSS_RUST_IOS_LD_BIN"])
    rust_bin_dir = Path(exp_rust.env_vars["APPLE_CROSS_RUST_BIN"])
    exe_suf = ".exe" if os.name == "nt" else ""
    assert (rust_ios_ld_dir / f"ld64.lld{exe_suf}").is_file()
    assert (rust_ios_ld_dir / ".apple-cross-drivers.json").is_file()
    rust_manifest = json.loads((rust_bin_dir / ".apple-cross-drivers.json").read_text(encoding="utf-8"))
    assert rust_manifest["drivers"]["ios-arm64-clang"]["ld_bin_dir"] == str(rust_ios_ld_dir)
    # Original Python fallback ios-ld-bin must remain untouched
    py_manifest = json.loads((exp_rust.bin_dir / ".apple-cross-drivers.json").read_text(encoding="utf-8"))
    assert py_manifest["drivers"]["ios-arm64-clang"]["ld_bin_dir"] == str((tmp_path / "exp-rust") / "ios-ld-bin")

    # 3. udzo-compress + verify_udzo_payload parity (explicitly assert Rust branch executed)
    app_dir = tmp_path / "RustMini.app"
    (app_dir / "Contents" / "MacOS").mkdir(parents=True)
    (app_dir / "Contents" / "MacOS" / "RustMini").write_bytes(b"\xcf\xfa\xed\xfe" + b"\x00" * 64)
    (app_dir / "Contents" / "Info.plist").write_bytes(
        plistlib.dumps({"CFBundleExecutable": "RustMini", "CFBundleIdentifier": "com.example.rustmini"})
    )
    tree = udif_dmg_writer.build_app_filesystem_tree(app_dir)
    iso_img = udif_dmg_writer.IsoRockRidgeImage(volume_name="RustMini", root_node=tree)
    raw_iso = tmp_path / "rustmini.iso"
    with open(raw_iso, "wb") as fh:
        for sec in iso_img.iter_iso_sectors():
            fh.write(sec)
    dmg_out = tmp_path / "RustMini.dmg"
    udzo_calls: list[dict] = []
    _orig_run_rust_udzo = rust_core.run_rust_udzo_compress

    def _spy_run_rust_udzo(*args, **kwargs):
        res = _orig_run_rust_udzo(*args, **kwargs)
        udzo_calls.append(res or {})
        return res

    monkeypatch.setattr(rust_core, "run_rust_udzo_compress", _spy_run_rust_udzo)
    udif_dmg_writer.compress_raw_image_to_udzo(raw_iso, dmg_out, volume_name="RustMini")
    assert len(udzo_calls) == 1 and udzo_calls[0].get("ok") is True
    udzo_ver = udif_dmg_writer.verify_udzo_payload(dmg_out)
    assert udzo_ver.volume_id == "RUSTMINI"

    # 4. cache-gc via Rust core
    gc_dir = tmp_path / "gc"
    gc_dir.mkdir()
    now = time.time()
    for name, sz, age in (("unit_old", 6000, 400), ("unit_new", 3000, 5)):
        u = gc_dir / name
        u.mkdir()
        (u / "lib.a").write_bytes(b"Z" * sz)
        lu = u / ".last_used"
        lu.write_text("1\n", encoding="utf-8")
        os.utime(lu, (now - age, now - age))
    gc_res = swiftpm_dep_builder.run_shared_spm_cache_gc(gc_dir, max_size_bytes=4000, max_unused_secs=86400)
    assert gc_res["ok"] is True
    assert gc_res["evicted_units"] == 1
    assert not (gc_dir / "unit_old").exists()
    assert (gc_dir / "unit_new").is_dir()

    # 5. macho-verify via verify_artifacts / run_rust_macho_verify (F25 rejection on iOS)
    cmds_bad = [
        struct.pack("<II16sQQQQIIII", verify_artifacts.LC_SEGMENT_64, 72, b"__TEXT".ljust(16, b"\x00"), 0x100000000, 0x4000, 0, 0x1000, 5, 5, 0, 0),
        struct.pack("<IIIIII", verify_artifacts.LC_BUILD_VERSION, 24, verify_artifacts.PLATFORM_IOS, 0x00100000, 0x001B0300, 0),
    ]
    nb = b"/System/Library/Frameworks/ApplicationServices.framework/ApplicationServices\x00"
    csz = ((24 + len(nb) + 7) // 8) * 8
    cmds_bad.append(struct.pack("<IIIIII", verify_artifacts.LC_LOAD_DYLIB, csz, 24, 2, 0x10000, 0x10000) + nb + b"\x00" * (csz - 24 - len(nb)))
    raw_cmds = b"".join(cmds_bad)
    buf = bytearray(0x1000)
    buf[0:32] = struct.pack("<IIIIIIII", verify_artifacts.MH_MAGIC_64, verify_artifacts.CPU_TYPE_ARM64, 0, verify_artifacts.MH_EXECUTE, len(cmds_bad), len(raw_cmds), 0, 0)
    buf[32 : 32 + len(raw_cmds)] = raw_cmds
    bad_bin = tmp_path / "BadRustF25"
    bad_bin.write_bytes(bytes(buf))
    mv_res = rust_core.run_rust_macho_verify([bad_bin], platform="ios", require_codesign=False, check_linkage=True, binary=core_bin)
    assert isinstance(mv_res, dict) and mv_res.get("ok") is False
    assert any("ApplicationServices" in str(e) for e in (mv_res.get("errors") or []))
