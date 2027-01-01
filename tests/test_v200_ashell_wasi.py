# SPDX-License-Identifier: Apache-2.0
"""Unit tests for Sixth Host `src/ashell_wasi_driver.py` (iOS/iPadOS a-Shell & HarmonyOS WASI)."""

from __future__ import annotations

import hashlib
import io
import json
import os
import shutil
import subprocess
import tarfile
import threading
import time
from pathlib import Path
from typing import Any
from urllib.error import HTTPError

import pytest

from src import ashell_wasi_driver as wasi


def _make_valid_wasm_bytes(tag: bytes = b"smoke") -> bytes:
    return wasi.WASM_MAGIC + b"\x01\x00\x00\x00" + tag


def _make_resource_headers_tar(dest: Path, *, include_traversal: bool = False) -> bytes:
    buf = io.BytesIO()
    with tarfile.open(fileobj=buf, mode="w:gz") as tf:
        dot = tarfile.TarInfo(name=".")
        dot.type = tarfile.DIRTYPE
        tf.addfile(dot)
        h_bytes = b"#pragma once\ntypedef int my_int32_t;\n"
        ti = tarfile.TarInfo(name="./include/stddef.h")
        ti.size = len(h_bytes)
        tf.addfile(ti, io.BytesIO(h_bytes))
        if include_traversal:
            bad = tarfile.TarInfo(name="../escape.h")
            bad.size = 2
            tf.addfile(bad, io.BytesIO(b"//"))
    raw = buf.getvalue()
    dest.write_bytes(raw)
    return raw


def test_ashell_detection_and_runtime_selection(tmp_path: Path) -> None:
    # 1. Explicit iOS platform and env markers trigger a-Shell detection
    assert wasi.is_ashell_environment({}, platform_override="ios") is True
    assert wasi.is_ashell_environment({"APPLE_CROSS_ASHELL": "1"}, platform_override="linux") is True
    assert wasi.is_ashell_environment({"ASHELL_ENV": "1"}, platform_override="darwin") is True
    assert wasi.is_ashell_environment({"APPLE_CROSS_HOST_OVERRIDE": "ios-ashell-wasi"}) is True
    assert wasi.is_ashell_environment({"APPLE_CROSS_HOST_OVERRIDE": "linux"}) is False

    # APP_SANDBOX_CONTAINER_ID + ~/Library/bin on darwin/ios triggers detection
    fake_home = tmp_path / "home"
    (fake_home / "Library" / "bin").mkdir(parents=True)
    assert (
        wasi.is_ashell_environment(
            {"APP_SANDBOX_CONTAINER_ID": "org.holzschu.a-Shell"},
            platform_override="darwin",
            home_dir=fake_home,
        )
        is True
    )
    assert wasi.is_ashell_environment({}, platform_override="linux", home_dir=fake_home) is False

    # 2. a-Shell runtime chooses ~/Library/bin, max_concurrency <= 2, lg2 git fallback, port 8443
    rt_ashell = wasi.detect_wasi_runtime(
        {"APPLE_CROSS_ASHELL": "1"},
        home_dir=fake_home,
        which_fn=lambda name: "/usr/bin/lg2" if name == "lg2" else None,
    )
    assert rt_ashell.is_ashell is True
    assert rt_ashell.runtime_kind == "ashell-webview"
    assert rt_ashell.tools_dir == fake_home / "Library" / "bin"
    assert rt_ashell.max_concurrency <= 2
    assert rt_ashell.git_command == "lg2"
    assert rt_ashell.wasm_jit_port == 8443
    assert rt_ashell.relay_port == 8765

    # 3. Non-a-Shell host detects wasmtime or iwasm (HarmonyOS phone WASI fallback)
    rt_wt = wasi.detect_wasi_runtime(
        {},
        platform_override="linux",
        home_dir=fake_home,
        which_fn=lambda name: "/usr/local/bin/wasmtime" if name == "wasmtime" else None,
    )
    assert rt_wt.is_ashell is False
    assert rt_wt.runtime_kind == "wasmtime"
    assert rt_wt.runtime_bin == Path("/usr/local/bin/wasmtime")

    rt_iw = wasi.detect_wasi_runtime(
        {},
        platform_override="linux",
        home_dir=fake_home,
        which_fn=lambda name: "/opt/bin/iwasm" if name == "iwasm" else None,
    )
    assert rt_iw.runtime_kind == "iwasm"
    assert rt_iw.runtime_bin == Path("/opt/bin/iwasm")


def test_fetch_llvm_apple_wasi_tools_sha256_library_bin_and_tamper_rejection(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    # Prepare simulated ShintoKosei/llvm-apple-wasi Release dist
    dist = tmp_path / "release-dist"
    dist.mkdir()
    artifact_bytes: dict[str, bytes] = {}
    for name in (
        "clang-apple.wasm",
        "ld64-lld.wasm",
        "llvm-ar.wasm",
        "llvm-lipo.wasm",
        "llvm-strip.wasm",
        "apple-cross-core.wasm",
    ):
        raw = _make_valid_wasm_bytes(name.encode("utf-8"))
        (dist / name).write_bytes(raw)
        artifact_bytes[name] = raw

    tar_raw = _make_resource_headers_tar(dist / "clang-resource-headers.tar.gz")
    artifact_bytes["clang-resource-headers.tar.gz"] = tar_raw

    sums_lines = [
        f"{hashlib.sha256(raw).hexdigest()}  {name}" for name, raw in sorted(artifact_bytes.items())
    ]
    sums_text = "\n".join(sums_lines) + "\n"
    (dist / "SHA256SUMS.txt").write_text(sums_text, encoding="utf-8")

    # Verify Release URLs use strict HTTPS pointing at ShintoKosei/llvm-apple-wasi
    urls = wasi.build_wasi_release_urls(release_tag="v19.1.7-wasi.1")
    assert urls["clang-apple.wasm"] == (
        "https://github.com/ShintoKosei/llvm-apple-wasi/releases/download/v19.1.7-wasi.1/clang-apple.wasm"
    )
    assert urls["apple-cross-core.wasm"].startswith("https://github.com/ShintoKosei/llvm-apple-wasi/")

    # Mock download_file to serve from our simulated Release dist into a-Shell ~/Library/bin
    downloaded: list[str] = []

    def _fake_download(url: str, dest: str | Path, expected_sha256: str = "", **kwargs: Any) -> Path:
        fname = url.rsplit("/", 1)[-1]
        downloaded.append(fname)
        src = dist / fname
        assert src.is_file(), f"Unexpected artifact download: {url}"
        if expected_sha256:
            assert hashlib.sha256(src.read_bytes()).hexdigest() == expected_sha256.lower()
        Path(dest).parent.mkdir(parents=True, exist_ok=True)
        Path(dest).write_bytes(src.read_bytes())
        return Path(dest)

    monkeypatch.setattr(wasi, "download_file", _fake_download)

    fake_home = tmp_path / "ios-home"
    tc = wasi.fetch_llvm_apple_wasi_tools(
        repo="ShintoKosei/llvm-apple-wasi",
        release_tag="v19.1.7-wasi.1",
        require_core_wasm=True,
        home_dir=fake_home,
        environ={"APPLE_CROSS_ASHELL": "1"},
    )
    assert tc.tools_dir == fake_home / "Library" / "bin"
    assert tc.clang_wasm.is_file()
    assert tc.ld64_lld_wasm.is_file()
    assert tc.llvm_ar_wasm.is_file()
    assert tc.llvm_lipo_wasm.is_file()
    assert tc.llvm_strip_wasm.is_file()
    assert tc.apple_cross_core_wasm is not None and tc.apple_cross_core_wasm.is_file()
    assert (tc.clang_resource_dir / "include" / "stddef.h").is_file()
    assert not (tc.clang_resource_dir / "include" / "stddef.h").is_symlink()

    # Second fetch hits cache with zero redundant binary downloads
    downloaded.clear()
    tc2 = wasi.fetch_llvm_apple_wasi_tools(
        dest_dir=tc.tools_dir,
        expected_sha256s=tc.sha256sums,
        require_core_wasm=True,
        environ={"APPLE_CROSS_ASHELL": "1"},
    )
    assert tc2.clang_wasm == tc.clang_wasm
    assert downloaded == []

    # Tampered SHA-256 must raise AshellWasiError
    with pytest.raises(wasi.AshellWasiError, match="SHA-256 mismatch"):
        wasi.verify_file_sha256(tc.clang_wasm, "0" * 64)

    # Path traversal inside headers archive must be rejected
    bad_tar = tmp_path / "bad-headers.tar.gz"
    _make_resource_headers_tar(bad_tar, include_traversal=True)
    with pytest.raises(wasi.AshellWasiError, match="Unsafe tar member"):
        wasi._extract_tar_zero_symlink(bad_tar, tmp_path / "bad-out")


def test_ios_system_scheduler_jetsam_cap_pure_lf_rsp_and_path_normalization(tmp_path: Path) -> None:
    # 1. Scheduler enforces hard <= 2 concurrency cap even if caller requests 8 workers
    sched = wasi.AshellScheduler(max_workers=8, is_ashell=True)
    assert sched.max_workers == 2
    concurrent_count = 0
    max_observed = 0
    lock = threading.Lock()

    def _work(x: int) -> int:
        nonlocal concurrent_count, max_observed
        with lock:
            concurrent_count += 1
            if concurrent_count > max_observed:
                max_observed = concurrent_count
        time.sleep(0.02)
        with lock:
            concurrent_count -= 1
        return x * 10

    out = sched.map_ordered(_work, [1, 2, 3, 4, 5, 6])
    assert out == [10, 20, 30, 40, 50, 60]
    assert max_observed <= 2
    assert sched.peak_active <= 2

    # 2. Pure-LF @args.rsp (never CRLF) and /var/mobile -> /private/var/mobile normalization
    rsp = wasi.write_pure_lf_rsp(["-target", "arm64-apple-ios16.0", "/path with spaces/a.c"], tmp_path / "args.rsp")
    raw_rsp = rsp.read_bytes()
    assert b"\r\n" not in raw_rsp
    assert b'"/path with spaces/a.c"\n' in raw_rsp

    assert wasi.normalize_ashell_path("/var/mobile/Containers/Data/app", force_posix=True) == (
        "/private/var/mobile/Containers/Data/app"
    )
    assert wasi.normalize_ashell_path("/var/containers/Bundle/app", force_posix=True) == (
        "/private/var/containers/Bundle/app"
    )


def test_two_step_compile_link_split_all_five_apple_os_families_and_godot_pck(tmp_path: Path) -> None:
    sdk = tmp_path / "iPhoneOS.sdk"
    (sdk / "System" / "Library" / "Frameworks").mkdir(parents=True)
    (sdk / "usr" / "lib").mkdir(parents=True)
    (sdk / "SDKSettings.json").write_text(json.dumps({"Version": "18.2"}), encoding="utf-8")

    # 1. All 5 Apple OS families resolve cleanly
    expected_specs = {
        "macos": ("arm64-apple-macosx13.0", "macos"),
        "ios": ("arm64-apple-ios16.0", "ios"),
        "tvos": ("arm64-apple-tvos16.0", "tvos"),
        "watchos": ("arm64_32-apple-watchos9.0", "watchos"),
        "xros": ("arm64-apple-xros2.0", "xros"),
    }
    for os_name, (exp_triple, exp_plat) in expected_specs.items():
        triple, plat, _arch, _ver = wasi.resolve_apple_target_spec(os_name)
        assert triple == exp_triple
        assert plat == exp_plat

    # 2. Mixed C + ObjC + Godot staticlib + WebKit splits into 2 compile jobs + 1 ld64-lld job
    src_c = tmp_path / "main.c"
    src_m = tmp_path / "bridge.m"
    libgodot = tmp_path / "libgodot.ios.template_release.arm64.a"
    out_bin = tmp_path / "MyApp"

    plan = wasi.split_compile_and_link_args(
        [
            "-O2",
            "-fobjc-arc",
            "-framework",
            "UIKit",
            "-framework",
            "WebKit",
            "-Wl,-weak_framework,MetalFX",
            str(src_c),
            str(src_m),
            str(libgodot),
            "-o",
            str(out_bin),
        ],
        target_os="ios",
        arch="arm64",
        min_os_version="16.0",
        sdk_root=sdk,
        clang_resource_dir=tmp_path / "clang-resource",
        work_dir=tmp_path / "wd",
    )

    assert len(plan.compile_jobs) == 2
    assert all("-c" in j.args for j in plan.compile_jobs)
    assert "-x" in plan.compile_jobs[1].args and "objective-c" in plan.compile_jobs[1].args
    assert plan.link_job is not None
    assert plan.link_job.output_binary == out_bin
    assert "-platform_version" in plan.link_job.args
    assert "-dead_strip_dylibs" in plan.link_job.args
    # F35: WebKit promoted to -needed_framework WebKit under -dead_strip_dylibs
    idx_needed = plan.link_job.args.index("-needed_framework")
    assert plan.link_job.args[idx_needed + 1] == "WebKit"
    assert "-weak_framework" in plan.link_job.args and "MetalFX" in plan.link_job.args
    assert str(libgodot) in plan.link_job.args
    assert "-lSystem" in plan.link_job.args and "-lobjc" in plan.link_job.args

    # 3. Compile-only `-c` produces compile job with link_job == None
    c_only = wasi.split_compile_and_link_args(
        ["-c", str(src_c), "-o", str(tmp_path / "main.o")],
        target_os="macos",
        arch="x86_64",
        min_os_version="13.0",
    )
    assert len(c_only.compile_jobs) == 1
    assert c_only.link_job is None
    assert "-target" in c_only.compile_jobs[0].args and "x86_64-apple-macosx13.0" in c_only.compile_jobs[0].args


def test_wasmtime_and_ashell_invocations_and_end_to_end_compile_link(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    tools_dir = tmp_path / "tools"
    tools_dir.mkdir()
    res_dir = tools_dir / "clang-resource"
    (res_dir / "include").mkdir(parents=True)
    tc = wasi.WasiToolchainPaths(
        tools_dir=tools_dir,
        clang_wasm=tools_dir / "clang-apple.wasm",
        ld64_lld_wasm=tools_dir / "ld64-lld.wasm",
        llvm_ar_wasm=tools_dir / "llvm-ar.wasm",
        llvm_lipo_wasm=tools_dir / "llvm-lipo.wasm",
        llvm_strip_wasm=tools_dir / "llvm-strip.wasm",
        clang_resource_dir=res_dir,
        apple_cross_core_wasm=tools_dir / "apple-cross-core.wasm",
    )
    for p in (tc.clang_wasm, tc.ld64_lld_wasm, tc.apple_cross_core_wasm):
        assert p is not None
        p.write_bytes(_make_valid_wasm_bytes())

    # 1. Verify wasmtime sandbox command construction (preopened --dir, --argv0 ld64.lld, @rsp spill)
    rt_wt = wasi.WasiRuntimeInfo(
        is_ashell=False,
        runtime_kind="wasmtime",
        runtime_bin=Path("/usr/local/bin/wasmtime"),
        tools_dir=tools_dir,
        max_concurrency=2,
        git_command="git",
    )
    inv_lld = wasi.build_wasi_invocation(
        tc.ld64_lld_wasm,
        ["-arch", "arm64", "-o", "app"],
        runtime=rt_wt,
        map_dirs=[tmp_path],
        argv0="ld64.lld",
    )
    assert inv_lld[0] == str(Path("/usr/local/bin/wasmtime"))
    assert "--dir" in inv_lld
    assert "--argv0" in inv_lld and inv_lld[inv_lld.index("--argv0") + 1] == "ld64.lld"

    # Verify Windows drive-letter paths map cleanly to POSIX WASI guest paths (/c/...)
    assert wasi._to_wasi_guest_path(r"C:\work\sdk") == "/c/work/sdk"
    assert wasi._to_wasi_guest_path("/tmp/work/sdk") == "/tmp/work/sdk"
    rewritten = wasi._rewrite_arg_for_wasi_guest(
        r"-IC:\work\sdk\include", [(r"C:/work/sdk", "/c/work/sdk")]
    )
    assert rewritten == "-I/c/work/sdk/include"

    # Oversized args automatically spill to pure-LF @args.rsp
    big_args = [f"-I/very/long/include/path/{i}" for i in range(40)]
    inv_rsp = wasi.build_wasi_invocation(
        tc.clang_wasm,
        big_args,
        runtime=rt_wt,
        map_dirs=[tmp_path],
        rsp_dir=tmp_path / "rsp",
        rsp_threshold=100,
    )
    assert any(tok.startswith("@") and tok.endswith(".rsp") for tok in inv_rsp)

    # a-Shell invocation uses direct command name (zero #!/bin/sh) and -flavor darwin for lld
    rt_ashell = wasi.WasiRuntimeInfo(
        is_ashell=True,
        runtime_kind="ashell-webview",
        runtime_bin=None,
        tools_dir=tools_dir,
        max_concurrency=2,
        git_command="lg2",
    )
    inv_ashell = wasi.build_wasi_invocation(
        tc.ld64_lld_wasm,
        ["-arch", "arm64", "-o", "app"],
        runtime=rt_ashell,
        argv0="ld64.lld",
    )
    assert inv_ashell[:3] == ["ld64-lld.wasm", "-flavor", "darwin"]

    # 2. Full 2-step compile -> link -> macho-align execution trace under wasmtime
    recorded_cmds: list[list[str]] = []

    def _fake_run_cmd(args: list[str], **kwargs: Any) -> subprocess.CompletedProcess[str]:
        recorded_cmds.append(list(args))
        if "-o" in args:
            raw_out = args[args.index("-o") + 1]
            # Map WASI POSIX guest drive path (/c/...) back to host Windows path in mock runner
            if os.name == "nt" and len(raw_out) >= 3 and raw_out[0] == "/" and raw_out[1].isalpha() and raw_out[2] == "/":
                out_p = Path(f"{raw_out[1].upper()}:{raw_out[2:]}")
            else:
                out_p = Path(raw_out)
            out_p.parent.mkdir(parents=True, exist_ok=True)
            out_p.write_bytes(b"\xcf\xfa\xed\xfe" + b"\x00" * 64)
        return subprocess.CompletedProcess(args, 0, '{"ok":true}', "")

    monkeypatch.setattr(wasi, "run_cmd", _fake_run_cmd)
    src1 = tmp_path / "a.c"
    src2 = tmp_path / "b.m"
    src1.write_text("int main(void){return 0;}\n", encoding="utf-8")
    src2.write_text("void f(void){}\n", encoding="utf-8")
    out_exe = tmp_path / "out" / "demo-arm64"

    res = wasi.compile_and_link_apple_wasi(
        [str(src1), str(src2), "-framework", "UIKit", "-o", str(out_exe)],
        toolchain=tc,
        runtime=rt_wt,
        target_os="ios",
        work_dir=tmp_path / "work",
    )
    assert len(res["objects"]) == 2
    assert res["output"] == str(out_exe)
    assert res["peak_concurrency"] <= 2
    assert len(recorded_cmds) == 4  # 2 compiles + 1 link + 1 macho-align
    assert any("clang-apple.wasm" in " ".join(c) and "-c" in c for c in recorded_cmds[:2])
    assert "ld64-lld.wasm" in " ".join(recorded_cmds[2])
    assert "macho-align" in recorded_cmds[3]


def test_ashell_relay_client_https_x_token_and_error_handling(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    # Plain HTTP URLs and empty tokens must be rejected
    with pytest.raises(ValueError):
        wasi.AShellRelayClient("http://192.168.1.50:8765", "tok")
    with pytest.raises(ValueError):
        wasi.AShellRelayClient("https://192.168.1.50:8765", "   ")

    seen: list[dict[str, Any]] = []

    class _FakeResp:
        def __init__(self, body: bytes, status: int = 200) -> None:
            self._body = body
            self.status = status

        def read(self) -> bytes:
            return self._body

        def __enter__(self) -> "_FakeResp":
            return self

        def __exit__(self, *exc: Any) -> None:
            return None

    def _fake_urlopen(req: Any, timeout: int = 30, context: Any = None) -> _FakeResp:
        hdrs = {k.lower(): v for k, v in req.header_items()}
        seen.append(
            {
                "url": req.full_url,
                "method": req.get_method(),
                "token": hdrs.get("x-token"),
                "cwd": hdrs.get("x-cwd"),
                "content_type": hdrs.get("content-type"),
                "data": req.data,
            }
        )
        if req.full_url.endswith("/run"):
            body_txt = (req.data or b"").decode("utf-8")
            if body_txt == "pwd":
                return _FakeResp(b'{"status":0,"stdout":"/private/var/mobile/Documents\\n","stderr":""}')
            return _FakeResp(b'{"status":0,"stdout":"wasm-ok\\n","stderr":""}')
        if req.get_method() == "PUT" and "/file?" in req.full_url:
            return _FakeResp(b'{"ok":true,"saved":true}')
        if req.get_method() == "GET" and "/file?" in req.full_url:
            return _FakeResp(b"REMOTE_IPA_BYTES")
        raise HTTPError(req.full_url, 404, "Not Found", {}, io.BytesIO(b"missing"))

    monkeypatch.setattr(wasi.urllib.request, "urlopen", _fake_urlopen)

    client = wasi.AShellRelayClient("https://10.10.10.8:8765", "secret-relay-token", allow_self_signed=True)
    h = client.health()
    assert h["ok"] is True and h["status"] == 0
    assert seen[0]["url"].endswith("/run") and seen[0]["data"] == b"pwd"

    ex = client.exec_command("clang-apple.wasm --version", cwd="~/Documents")
    assert ex["returncode"] == 0 and ex["status"] == 0
    assert seen[1]["url"].endswith("/run")
    assert seen[1]["content_type"] == "text/plain; charset=utf-8"
    assert seen[1]["data"] == b"clang-apple.wasm --version"
    assert seen[1]["cwd"] == "~/Documents"
    assert all(entry["token"] == "secret-relay-token" for entry in seen)

    up_file = tmp_path / "payload.txt"
    up_file.write_bytes(b"hello-ios")
    up_res = client.upload_file(up_file, "Documents/payload.txt")
    assert up_res["saved"] is True
    assert "/file?" in seen[2]["url"]

    dl_file = client.download_file("Documents/out.ipa", tmp_path / "out.ipa")
    assert dl_file.read_bytes() == b"REMOTE_IPA_BYTES"
    assert "/file?" in seen[3]["url"]


def test_ashell_wasm_to_wasmkit_auto_fallback_and_env_override(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    wasi.reset_ashell_engine_cache()
    try:
        fake_home = tmp_path / "home"
        tools_dir = fake_home / "Library" / "bin"
        tools_dir.mkdir(parents=True)
        lld_wasm = tools_dir / "ld64-lld.wasm"
        core_wasm = tools_dir / "apple-cross-core.wasm"
        lld_wasm.write_bytes(_make_valid_wasm_bytes(b"lld"))
        core_wasm.write_bytes(_make_valid_wasm_bytes(b"core"))

        # 1. Explicit ASHELL_WASI_ENGINE=wasmkit selects ashell-wasmkit directly
        rt_wk = wasi.detect_wasi_runtime(
            {"APPLE_CROSS_ASHELL": "1", "ASHELL_WASI_ENGINE": "wasmkit"},
            home_dir=fake_home,
        )
        assert rt_wk.is_ashell is True
        assert rt_wk.runtime_kind == "ashell-wasmkit"
        assert rt_wk.ashell_wasm_engine == "wasmkit"
        inv_wk = wasi.build_wasi_invocation(
            lld_wasm, ["-arch", "arm64", "-o", "app"], runtime=rt_wk, argv0="ld64.lld"
        )
        assert inv_wk[:4] == ["wasmkit", str(lld_wasm), "-flavor", "darwin"]

        # 2. Auto probe switches to wasmkit when WebContent JIT probe fails
        def _failing_probe(cmd: list[str]) -> subprocess.CompletedProcess[str]:
            return subprocess.CompletedProcess(cmd, 1, "", "WebContent JIT unsupported in container")

        assert wasi.resolve_ashell_wasm_engine({}, probe_runner=_failing_probe) == "wasmkit"
        wasi.reset_ashell_engine_cache()

        # 3. Runtime auto-fallback: primary WebKit `wasm` fails -> seamlessly retries `wasmkit` & caches
        calls: list[list[str]] = []

        def _flaky_run_cmd(cmd: list[str], **kwargs: Any) -> subprocess.CompletedProcess[str]:
            calls.append(list(cmd))
            if cmd[0] != "wasmkit":
                raise subprocess.CalledProcessError(1, cmd, "", "WKWebView WebContent JIT unavailable")
            return subprocess.CompletedProcess(cmd, 0, '{"ok":true}', "")

        monkeypatch.setattr(wasi, "run_cmd", _flaky_run_cmd)
        rt_auto = wasi.detect_wasi_runtime({"APPLE_CROSS_ASHELL": "1"}, home_dir=fake_home)
        assert rt_auto.runtime_kind == "ashell-webview"

        res1 = wasi.run_wasi_tool(core_wasm, ["version"], runtime=rt_auto, capture_output=True)
        assert res1.returncode == 0
        assert calls[0][0] == "apple-cross-core.wasm"
        assert calls[1][:2] == ["wasmkit", str(core_wasm)]

        # Subsequent call goes straight to wasmkit without re-triggering failing WebKit JIT
        calls.clear()
        res2 = wasi.run_wasi_tool(core_wasm, ["version"], runtime=rt_auto, capture_output=True)
        assert res2.returncode == 0
        assert len(calls) == 1
        assert calls[0][:2] == ["wasmkit", str(core_wasm)]
    finally:
        wasi.reset_ashell_engine_cache()


def test_init_ashell_relay_config_and_cli_subcommands(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], monkeypatch: pytest.MonkeyPatch
) -> None:
    from src import cli as action_cli
    from src import local_cli

    def _parse_cli_json_stdout(raw: str) -> tuple[list[str], dict[str, object]]:
        masks: list[str] = []
        json_lines: list[str] = []
        for line in raw.splitlines():
            if line.startswith("::add-mask::"):
                masks.append(line)
            else:
                json_lines.append(line)
        return masks, json.loads("\n".join(json_lines))

    home_dir = tmp_path / "ios-home"
    out = wasi.init_ashell_relay_config(home_dir=home_dir)
    cfg_path = Path(out["path"])
    assert cfg_path == home_dir / "Documents" / ".relay.json"
    assert out["created"] is True

    raw_bytes = cfg_path.read_bytes()
    assert b"\r" not in raw_bytes
    cfg = json.loads(raw_bytes.decode("utf-8"))
    assert set(cfg.keys()) == {"enabled", "bind", "port", "mutualTLS", "token"}
    assert cfg["enabled"] is True
    assert cfg["bind"] == "127.0.0.1"
    assert cfg["port"] == 8765
    assert cfg["mutualTLS"] is False
    assert isinstance(cfg["token"], str) and len(cfg["token"]) == 48
    assert cfg["token"].isascii() and not any(ch.isspace() for ch in cfg["token"])
    if os.name != "nt":
        assert (cfg_path.stat().st_mode & 0o777) == 0o600

    # Idempotent without force=True
    out_again = wasi.init_ashell_relay_config(home_dir=home_dir)
    assert out_again["created"] is False
    assert out_again["config"]["token"] == cfg["token"]

    # Env override (e.g. a-Shell mini port 8766) with force=True
    out_mini = wasi.init_ashell_relay_config(
        home_dir=home_dir, force=True, environ={"ASHELL_RELAY_PORT": "8766"}
    )
    assert out_mini["created"] is True
    assert out_mini["config"]["port"] == 8766
    assert out_mini["config"]["token"] != cfg["token"]

    # Reject token with whitespace
    with pytest.raises(ValueError, match="whitespace-free"):
        wasi.init_ashell_relay_config(home_dir=home_dir, token="bad token with spaces", force=True)

    # Drain any prior ::add-mask:: lines emitted under GITHUB_ACTIONS=true
    capsys.readouterr()

    # CLI entrypoints: local_cli, action cli, and ashell_wasi_driver
    cli_out1 = tmp_path / "cli1" / ".relay.json"
    assert local_cli.main(["ashell-relay-init", "--output", str(cli_out1), "--port", "8766"]) == 0
    _masks1, parsed1 = _parse_cli_json_stdout(capsys.readouterr().out)
    assert parsed1["config"]["port"] == 8766
    assert len(parsed1["config"]["token"]) == 48

    # Explicitly verify GitHub Actions ::add-mask:: log masking coexists with JSON output
    monkeypatch.setenv("GITHUB_ACTIONS", "true")
    cli_out2 = tmp_path / "cli2" / ".relay.json"
    assert action_cli.main(["ashell-relay-init", "--output", str(cli_out2), "--bind", "127.0.0.1"]) == 0
    masks2, parsed2 = _parse_cli_json_stdout(capsys.readouterr().out)
    assert f"::add-mask::{parsed2['config']['token']}" in masks2
    assert parsed2["config"]["enabled"] is True
    assert parsed2["config"]["mutualTLS"] is False


def test_ashell_relay_client_proxy_bypass_sni_xcwd_and_413_spill(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    import ssl

    # Force proxies in env to prove AShellRelayClient explicitly bypasses them via ProxyHandler({})
    monkeypatch.setenv("HTTP_PROXY", "http://127.0.0.1:7897")
    monkeypatch.setenv("HTTPS_PROXY", "http://127.0.0.1:7897")

    client = wasi.AShellRelayClient(
        "https://127.0.0.1:8765",
        "A" * 48,
        allow_self_signed=True,
        sni_hostname="relay.local",
    )
    assert client._proxy_handler.proxies == {}
    assert client._https_handler.sni_hostname == "relay.local"
    assert client.sni_hostname == "relay.local"

    # Verify _RelaySniHTTPSConnection passes server_hostname="relay.local" to SSLContext.wrap_socket
    captured_sni: list[str] = []

    class _FakeCtx:
        verify_mode = ssl.CERT_NONE
        check_hostname = False

        def wrap_socket(self, sock: Any, *, server_hostname: str = "") -> Any:
            captured_sni.append(server_hostname)
            return sock

    conn = wasi._RelaySniHTTPSConnection(
        "127.0.0.1", 8765, context=_FakeCtx(), sni_hostname="relay.local"  # type: ignore[arg-type]
    )
    monkeypatch.setattr(conn, "_create_connection", lambda *a, **kw: object())
    conn.connect()
    assert captured_sni == ["relay.local"]

    # Verify ca_file triggers strict CERT_REQUIRED + check_hostname=True
    fake_ca = tmp_path / ".relay-cert.pem"
    fake_ca.write_text("-----BEGIN CERTIFICATE-----\nFAKE\n-----END CERTIFICATE-----\n", encoding="utf-8")
    strict_ctx_called: list[str] = []
    real_create_ctx = ssl.create_default_context

    def _mock_create_ctx(*, cafile: str | None = None, **kw: Any) -> ssl.SSLContext:
        if cafile:
            strict_ctx_called.append(cafile)
            return real_create_ctx()
        return real_create_ctx(**kw)

    monkeypatch.setattr(wasi.ssl, "create_default_context", _mock_create_ctx)
    pinned = wasi.AShellRelayClient("https://127.0.0.1:8765", "B" * 48, ca_file=fake_ca)
    assert strict_ctx_called == [str(fake_ca)]
    assert pinned._ssl_ctx.verify_mode == ssl.CERT_REQUIRED
    assert pinned._ssl_ctx.check_hostname is True

    # Verify X-Token + X-Cwd headers and automatic HTTP 413 spill-to-file recovery via self._opener
    seen_reqs: list[dict[str, Any]] = []
    attempt = 0

    class _FakeResp:
        def __init__(self, body: bytes, status: int = 200) -> None:
            self._body = body
            self.status = status

        def read(self) -> bytes:
            return self._body

        def __enter__(self) -> "_FakeResp":
            return self

        def __exit__(self, *exc: Any) -> None:
            return None

    def _fake_open(req: Any, timeout: int = 30) -> _FakeResp:
        nonlocal attempt
        attempt += 1
        hdrs = {k.lower(): v for k, v in req.header_items()}
        seen_reqs.append({"url": req.full_url, "headers": hdrs, "data": req.data})
        if attempt == 1 and req.full_url.endswith("/run"):
            raise HTTPError(req.full_url, 413, "Payload Too Large", {}, io.BytesIO(b"body > 8 MiB"))
        if req.full_url.endswith("/run"):
            return _FakeResp(b'{"status":0,"stdout":"","stderr":""}')
        if "/file?" in req.full_url:
            return _FakeResp(b"LARGE_BUILD_LOG_BYTES")
        raise AssertionError(f"Unexpected URL: {req.full_url}")

    monkeypatch.setattr(client._opener, "open", _fake_open)
    res_413 = client.run_command("clang-apple.wasm -v main.c", cwd="~/Documents/proj")
    assert res_413["ok"] is True and res_413["status"] == 0
    assert res_413["spilled_to_file"] is True
    assert res_413["output_file"].endswith(".log")
    assert seen_reqs[0]["url"].endswith("/run")
    assert seen_reqs[0]["headers"]["x-token"] == "A" * 48
    assert seen_reqs[0]["headers"]["x-cwd"] == "~/Documents/proj"
    assert seen_reqs[0]["headers"]["content-type"] == "text/plain; charset=utf-8"
    assert seen_reqs[0]["data"] == b"clang-apple.wasm -v main.c"
    retry_cmd = seen_reqs[1]["data"].decode("utf-8")
    assert "> " in retry_cmd and "2>&1" in retry_cmd

    # exec_command_to_file runs wrapped command via POST /run and downloads via GET /file
    local_log = tmp_path / "build.log"
    res_file = client.exec_command_to_file("make -j2", local_log, cwd="~/Documents/proj")
    assert local_log.read_bytes() == b"LARGE_BUILD_LOG_BYTES"
    assert res_file["bytes"] == len(b"LARGE_BUILD_LOG_BYTES")


def test_sixth_host_dual_track_routing_and_rust_core_dispatch(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    from src import host_adapter, rust_core

    # 1. Track B via Procursus (/var/jb/usr/bin) skips Wasm sandbox
    fake_jb = tmp_path / "jb"
    (fake_jb / "usr" / "local" / "bin").mkdir(parents=True)
    (fake_jb / "usr" / "bin").mkdir(parents=True)
    fake_core = fake_jb / "usr" / "local" / "bin" / "apple-cross-core"
    fake_core.write_bytes(b"\xcf\xfa\xed\xfe" + b"\x00" * 64)
    fake_clang = fake_jb / "usr" / "bin" / "clang"
    fake_clang.write_bytes(b"\xcf\xfa\xed\xfe" + b"\x00" * 64)

    info_jb = host_adapter.detect_host_environment(
        {"PROCURSUS_PREFIX": str(fake_jb), "SSH_CONNECTION": "10.0.0.2 54321 10.0.0.1 22"},
        os_name="posix",
        sys_platform="ios",
        procursus_bin_path=fake_jb / "usr" / "bin",
        idroid_marker_paths=(),
    )
    assert info_jb.host_kind == "ios-native"
    assert info_jb.host_os == "ios"
    assert info_jb.is_ios_native is True
    assert info_jb.is_ashell is False
    assert info_jb.ios_track == "ios-native"
    assert info_jb.uses_wasi is False
    assert info_jb.allow_fork is True
    assert info_jb.max_concurrency == 0
    assert info_jb.procursus_prefix == fake_jb

    # 2. Track B via iDroid ikernel skips Wasm sandbox and marks is_idroid=True
    info_idroid = host_adapter.detect_host_environment(
        {},
        os_name="posix",
        sys_platform="darwin",
        uname_sysname="Darwin",
        uname_release="27.2.1-ikernel",
        procursus_bin_path=tmp_path / "nonexistent-jb",
        idroid_marker_paths=(),
    )
    assert info_idroid.host_kind == "ios-native"
    assert info_idroid.is_ios_native is True
    assert info_idroid.is_idroid is True
    assert info_idroid.uses_wasi is False

    # 3. Track B via OpenSSH on iOS hardware (no a-Shell sandbox) routes to ios-native;
    #    standard macOS darwin + SSH_CONNECTION must NOT be misclassified as ios-native.
    info_ssh_ios = host_adapter.detect_host_environment(
        {"SSH_CONNECTION": "192.168.1.2 50000 192.168.1.9 22"},
        os_name="posix",
        sys_platform="ios",
        uname_machine="iPhone17,2",
        procursus_bin_path=tmp_path / "nonexistent-jb",
        idroid_marker_paths=(),
    )
    assert info_ssh_ios.is_ios_native is True and info_ssh_ios.uses_wasi is False

    assert (
        host_adapter.is_ios_native_environment(
            {"SSH_CONNECTION": "192.168.1.2 50000 192.168.1.9 22"},
            sys_platform="darwin",
            uname_sysname="Darwin",
            uname_release="24.0.0",
            uname_machine="arm64",
            procursus_bin_path=tmp_path / "nonexistent-jb",
            idroid_marker_paths=(),
        )
        is False
    )

    # 4. Track A inside unjailbroken App Store a-Shell sandbox stays on WASI even if SSH_CONNECTION exists
    info_ashell = host_adapter.detect_host_environment(
        {"APP_SANDBOX_CONTAINER_ID": "org.holzschu.a-Shell", "SSH_CONNECTION": "1.2.3.4 1 2 22"},
        os_name="posix",
        sys_platform="ios",
        procursus_bin_path=tmp_path / "nonexistent-jb",
        idroid_marker_paths=(),
    )
    assert info_ashell.host_kind == "ios-ashell"
    assert info_ashell.is_ashell is True
    assert info_ashell.is_ios_native is False
    assert info_ashell.ios_track == "ashell-wasi"
    assert info_ashell.uses_wasi is True

    # 5. rust_core dual-track dispatch: Track B resolves native Mach-O core & skips Wasm; Track A uses Wasm
    rust_core.clear_rust_core_cache()
    track_b = rust_core.resolve_rust_core_execution_track(
        {"APPLE_CROSS_IOS_NATIVE": "1", "PROCURSUS_PREFIX": str(fake_jb)},
        procursus_prefix=fake_jb,
    )
    assert track_b["track"] == "ios-native"
    assert track_b["skips_wasm"] is True
    assert Path(track_b["binary"]).resolve() == fake_core.resolve()
    assert track_b["wasm_path"] == ""

    fake_wasm_home = tmp_path / "ashell-home"
    (fake_wasm_home / "Library" / "bin").mkdir(parents=True)
    fake_core_wasm = fake_wasm_home / "Library" / "bin" / "apple-cross-core.wasm"
    fake_core_wasm.write_bytes(_make_valid_wasm_bytes(b"core"))
    track_a = rust_core.resolve_rust_core_execution_track(
        {"APPLE_CROSS_ASHELL": "1", "HOME": str(fake_wasm_home)},
    )
    assert track_a["track"] == "ashell-wasi"
    assert track_a["skips_wasm"] is False
    assert track_a["binary"] == ""
    assert Path(track_a["wasm_path"]).resolve() == fake_core_wasm.resolve()

    # 6. Doctor report reflects Track B native iOS tools & recommendation
    doc = host_adapter.collect_doctor_report(
        environ={"APPLE_CROSS_IOS_NATIVE": "1", "PROCURSUS_PREFIX": str(fake_jb), "HOME": str(tmp_path)}
    )
    assert doc["is_ios_native"] is True
    assert doc["ios_track"] == "ios-native"
    assert doc["uses_wasi"] is False
    assert Path(doc["discovered_tools"]["apple-cross-core"]).resolve() == fake_core.resolve()
    assert Path(doc["discovered_tools"]["clang"]).resolve() == fake_clang.resolve()

    # 7. bin/apple-cross shell syntax & Track B routing markers
    launcher = Path(__file__).resolve().parent.parent / "bin" / "apple-cross"
    launcher_text = launcher.read_text(encoding="utf-8")
    assert b"\r" not in launcher.read_bytes()
    assert "APPLE_CROSS_IOS_NATIVE" in launcher_text
    assert "/var/jb" in launcher_text
    bash_exe = shutil.which("bash")
    if bash_exe:
        subprocess.run([bash_exe, "-n", str(launcher)], check=True)


def test_ashell_env03_host05_and_wasm06_real_device_fixes(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Verify ASHELL-ENV-03 (CCC_OVERRIDE_OPTIONS), ASHELL-HOST-05 (a-Shell inside iDroid), ASHELL-WASM-06 (TimeoutExpired)."""
    from src import host_adapter

    wasi.reset_ashell_engine_cache()
    try:
        # 1. ASHELL-ENV-03: CCC_OVERRIDE_OPTIONS is stripped before spawning WASI clang/lld
        dirty_env = {
            "APPLE_CROSS_ASHELL": "1",
            "CCC_OVERRIDE_OPTIONS": "#^--target=wasm32-wasip1 ^-fwasm-exceptions +-lunwind",
            "PATH": os.environ.get("PATH", ""),
        }
        clean = wasi.sanitize_ashell_wasi_env(dirty_env)
        assert "CCC_OVERRIDE_OPTIONS" not in clean
        assert clean["APPLE_CROSS_ASHELL"] == "1"

        seen_envs: list[dict[str, str]] = []
        seen_cmds: list[list[str]] = []

        def _capture_run(cmd: list[str], **kwargs: Any) -> subprocess.CompletedProcess[str]:
            seen_cmds.append(list(cmd))
            seen_envs.append(dict(kwargs.get("env") or {}))
            if cmd[0] != "wasmkit":
                raise subprocess.TimeoutExpired(cmd, timeout=30)
            return subprocess.CompletedProcess(cmd, 0, '{"ok":true}', "")

        monkeypatch.setattr(wasi, "run_cmd", _capture_run)
        fake_home = tmp_path / "ios-home"
        (fake_home / "Library" / "bin").mkdir(parents=True)
        clang_w = fake_home / "Library" / "bin" / "clang-apple.wasm"
        clang_w.write_bytes(_make_valid_wasm_bytes(b"clang"))

        # 2. ASHELL-WASM-06: TimeoutExpired on WebKit wasm triggers auto-fallback to wasmkit + caches
        rt_auto = wasi.detect_wasi_runtime({"APPLE_CROSS_ASHELL": "1"}, home_dir=fake_home)
        res = wasi.run_wasi_tool(clang_w, ["--version"], runtime=rt_auto, environ=dirty_env)
        assert res.returncode == 0
        assert seen_cmds[0] == ["clang-apple.wasm", "--version"]
        assert seen_cmds[1] == ["wasmkit", str(clang_w), "--version"]
        assert all("CCC_OVERRIDE_OPTIONS" not in e for e in seen_envs)

        # Cached fallback skips WebKit wasm on next call
        seen_cmds.clear()
        wasi.run_wasi_tool(clang_w, ["--version"], runtime=rt_auto, environ=dirty_env)
        assert seen_cmds == [["wasmkit", str(clang_w), "--version"]]

        # Probe TimeoutExpired in resolve_ashell_wasm_engine also switches to wasmkit and caches
        wasi.reset_ashell_engine_cache()

        def _timeout_probe(cmd: list[str]) -> subprocess.CompletedProcess[str]:
            raise subprocess.TimeoutExpired(cmd, timeout=30)

        assert wasi.resolve_ashell_wasm_engine({}, probe_runner=_timeout_probe) == "wasmkit"
        assert wasi.resolve_ashell_wasm_engine({}) == "wasmkit"

        # 3. ASHELL-HOST-05: a-Shell inside iDroid (even with ikernel + /var/idroid markers) detects as ios-ashell
        fake_idroid_marker = tmp_path / "idroid-release"
        fake_idroid_marker.write_text("iDroid 27.2.1\n", encoding="utf-8")
        ashell_in_idroid = host_adapter.detect_host_environment(
            {
                "HOME": "/private/var/mobile/Containers/Data/Application/04B66F8A-92CF-4A98-9939-F12B21A792E9",
                "CCC_OVERRIDE_OPTIONS": "#^--target=wasm32-wasip1",
            },
            os_name="posix",
            sys_platform="ios",
            uname_sysname="Darwin",
            uname_release="27.2.0-ikernel",
            procursus_bin_path=tmp_path / "no-jb",
            idroid_marker_paths=(fake_idroid_marker,),
        )
        assert ashell_in_idroid.host_kind == "ios-ashell"
        assert ashell_in_idroid.is_ashell is True
        assert ashell_in_idroid.is_ios_native is False
        assert ashell_in_idroid.uses_wasi is True

        # Meanwhile iDroid root shell WITHOUT a-Shell sandbox markers still detects as Track B ios-native
        idroid_root = host_adapter.detect_host_environment(
            {"HOME": "/private/var/root"},
            os_name="posix",
            sys_platform="ios",
            uname_sysname="Darwin",
            uname_release="27.2.0-ikernel",
            procursus_bin_path=tmp_path / "no-jb",
            idroid_marker_paths=(fake_idroid_marker,),
        )
        assert idroid_root.host_kind == "ios-native"
        assert idroid_root.is_ios_native is True
        assert idroid_root.is_idroid is True
        assert idroid_root.uses_wasi is False
    finally:
        wasi.reset_ashell_engine_cache()


def test_track_b_ios_native_darwin_plist_jb_root_and_xcrun_shim_isolation(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Verify hardened Track B detection (Darwin + iPad + /var/jb, SystemVersion.plist, real macOS negative guard,
    Procursus /var/jb/usr/bin priority, aarch64-apple-ios core preference, and export_env xcrun shim on Darwin ios-native)."""
    import plistlib

    from src import export_env, host_adapter, rust_core
    from src.fetch_apple_clt import SDKStageResult

    no_jb = tmp_path / "no-jb"
    fake_jb = tmp_path / "var-jb"
    (fake_jb / "usr" / "bin").mkdir(parents=True)
    (fake_jb / "usr" / "local" / "bin").mkdir(parents=True)

    # 1. Darwin + iPad + /var/jb -> ios-native with procursus_prefix set
    info_ipad_jb = host_adapter.detect_host_environment(
        {},
        os_name="posix",
        sys_platform="darwin",
        uname_sysname="Darwin",
        hw_machine="iPad14,3",
        jb_root_path=fake_jb,
        procursus_bin_path=fake_jb / "usr" / "bin",
        idroid_marker_paths=(),
    )
    assert info_ipad_jb.host_kind == "ios-native"
    assert info_ipad_jb.is_ios_native is True
    assert info_ipad_jb.procursus_prefix == fake_jb

    # 2. Darwin + sys_platform="ios" (even without /var/jb or SSH) -> ios-native
    info_sys_ios = host_adapter.detect_host_environment(
        {},
        os_name="posix",
        sys_platform="ios",
        uname_sysname="Darwin",
        jb_root_path=no_jb,
        procursus_bin_path=no_jb / "usr" / "bin",
        idroid_marker_paths=(),
    )
    assert info_sys_ios.host_kind == "ios-native"
    assert info_sys_ios.is_ios_native is True

    # 3. Darwin + missing SystemVersion.plist -> ios-native
    missing_plist = tmp_path / "missing-SystemVersion.plist"
    assert (
        host_adapter.is_ios_native_environment(
            {},
            sys_platform="darwin",
            uname_sysname="Darwin",
            uname_machine="arm64",
            jb_root_path=no_jb,
            procursus_bin_path=no_jb / "usr" / "bin",
            system_version_plist=missing_plist,
            idroid_marker_paths=(),
        )
        is True
    )

    # 4. Darwin + non-macOS SystemVersion.plist (ProductName = iPadOS) -> ios-native
    ios_plist = tmp_path / "iPadOS-SystemVersion.plist"
    ios_plist.write_bytes(
        plistlib.dumps({"ProductName": "iPadOS", "ProductVersion": "27.2.1"}, fmt=plistlib.FMT_XML)
    )
    assert (
        host_adapter.is_ios_native_environment(
            {},
            sys_platform="darwin",
            uname_sysname="Darwin",
            uname_machine="arm64",
            jb_root_path=no_jb,
            procursus_bin_path=no_jb / "usr" / "bin",
            system_version_plist=ios_plist,
            idroid_marker_paths=(),
        )
        is True
    )

    # 5. Reverse guard: Darwin + real macOS SystemVersion.plist (ProductName = macOS) + no /var/jb -> NOT ios-native
    macos_plist = tmp_path / "macOS-SystemVersion.plist"
    macos_plist.write_bytes(
        plistlib.dumps({"ProductName": "macOS", "ProductVersion": "15.3"}, fmt=plistlib.FMT_XML)
    )
    assert (
        host_adapter.is_ios_native_environment(
            {},
            sys_platform="darwin",
            uname_sysname="Darwin",
            uname_machine="arm64",
            hw_machine="Mac15,6",
            jb_root_path=no_jb,
            procursus_bin_path=no_jb / "usr" / "bin",
            system_version_plist=macos_plist,
            idroid_marker_paths=(),
        )
        is False
    )

    # 6. discover_ios_native_tools prioritizes /var/jb/usr/bin and prefers apple-cross-core-ios-arm64
    jb_clang = fake_jb / "usr" / "bin" / "clang"
    jb_clang.write_text("#!/bin/sh\n", encoding="utf-8", newline="\n")
    jb_generic_core = fake_jb / "usr" / "bin" / "apple-cross-core"
    jb_generic_core.write_text("#!/bin/sh\n", encoding="utf-8", newline="\n")
    jb_ios_core = fake_jb / "usr" / "bin" / "apple-cross-core-ios-arm64"
    jb_ios_core.write_text("#!/bin/sh\n", encoding="utf-8", newline="\n")
    other_bin = tmp_path / "other-bin"
    other_bin.mkdir()
    (other_bin / "clang").write_text("#!/bin/sh\n", encoding="utf-8", newline="\n")

    tools = host_adapter.discover_ios_native_tools(
        {"PATH": str(other_bin)},
        procursus_prefix=fake_jb,
        home_dir=tmp_path / "empty-home",
    )
    assert Path(tools["clang"]).resolve() == jb_clang.resolve()
    assert Path(tools["apple-cross-core"]).resolve() == jb_ios_core.resolve()

    # 7. export_toolchain_env emits clean-room xcrun/xcodebuild shims on Darwin when host.is_ios_native is True
    sdk = tmp_path / "MacOSX15.2.sdk"
    (sdk / "usr" / "lib").mkdir(parents=True)
    (sdk / "System" / "Library" / "Frameworks").mkdir(parents=True)
    staged = SDKStageResult(sdk_path=sdk, sdk_version="15.2")

    ios_host = host_adapter._build_ios_native_host_info(
        "arm64", {}, jb_root_path=fake_jb, procursus_bin_path=fake_jb / "usr" / "bin"
    )
    monkeypatch.setattr(export_env.sys, "platform", "darwin")
    monkeypatch.setattr(host_adapter, "detect_host_environment", lambda *_a, **_k: ios_host)
    monkeypatch.setattr(export_env, "find_llvm_tool", lambda name: f"/var/jb/usr/bin/{name}")
    monkeypatch.setattr(export_env, "_create_llvm_tool_symlinks", lambda *_a, **_k: None)
    monkeypatch.setattr(export_env, "probe_ld64_lld_parallel_flags", lambda *_a, **_k: {"supports_threads": False, "supports_thinlto_jobs": False, "threads": 4})
    monkeypatch.setattr(rust_core, "get_rust_core_binary", lambda *_a, **_k: None)

    exported = export_env.export_toolchain_env(
        staged=staged,
        work_dir=tmp_path / "work-ios-native",
        write_github_files=False,
    )
    assert (exported.bin_dir / "xcrun").is_file()
    assert (exported.bin_dir / "xcodebuild").is_file()
    assert "xcodebuild_shim" in (exported.bin_dir / "xcrun").read_text(encoding="utf-8")
    assert "xcrun" in exported.wrappers

    # 8. Both bin/apple-cross and bin/macos-cross pass bash -n and stay pure LF
    repo_root = Path(__file__).resolve().parent.parent
    bash_exe = shutil.which("bash")
    for script_name in ("apple-cross", "macos-cross"):
        sp = repo_root / "bin" / script_name
        assert b"\r" not in sp.read_bytes()
        if bash_exe:
            subprocess.run([bash_exe, "-n", str(sp)], check=True)


