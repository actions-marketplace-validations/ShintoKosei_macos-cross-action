# SPDX-License-Identifier: Apache-2.0
"""Regression & live compiler/packaging verification suite for v2.1.0 Auto-Multi-PCH and zero-fork BundleVfs."""

from __future__ import annotations

import os
import plistlib
import shutil
import struct
from pathlib import Path

import pytest

import src
from src import package_ios, rust_core, udif_dmg_writer, verify_artifacts


def _build_ios_arm64_macho(filetype: int = 2) -> bytes:
    """Build a valid 64-bit arm64 iOS Mach-O with intentionally misaligned stroff for F24 auto-align."""
    text_sz = 0x4000
    c_text = bytearray(72 + 80)
    struct.pack_into("<II16sQQQQIIII", c_text, 0, 0x19, 152, b"__TEXT", 0x100000000, text_sz, 0, text_sz, 5, 5, 1, 0)
    struct.pack_into("<16s16sQQIIIIIIII", c_text, 72, b"__text", b"__TEXT", 0x100000400, 0x100, 0x400, 2, 0, 0, 0x80000400, 0, 0, 0)

    c_bv = struct.pack("<IIIIII", 0x32, 24, 2, 0x00100000, 0x00100000, 0)  # PLATFORM_IOS = 2
    # LC_LOAD_DYLIB -> /usr/lib/libSystem.B.dylib
    dylib_name = b"/usr/lib/libSystem.B.dylib\x00"
    dylib_cmdsize = (24 + len(dylib_name) + 7) & ~7
    c_dy = bytearray(dylib_cmdsize)
    struct.pack_into("<IIIIII", c_dy, 0, 0x0C, dylib_cmdsize, 24, 2, 0x00010000, 0x00010000)
    c_dy[24 : 24 + len(dylib_name)] = dylib_name

    symoff = text_sz
    stroff = symoff + 19  # intentionally non-8B-aligned to verify automatic F24 alignment
    strtab = b"\x00_main\x00"
    le_fs = (stroff - symoff) + len(strtab)
    c_le = struct.pack("<II16sQQQQIIII", 0x19, 72, b"__LINKEDIT", 0x100000000 + text_sz, 0x4000, text_sz, le_fs, 1, 1, 0, 0)
    c_sym = struct.pack("<IIIIII", 0x02, 24, symoff, 1, stroff, len(strtab))

    cmds = bytes(c_text) + c_bv + bytes(c_dy) + c_le + c_sym
    hdr = struct.pack("<IIIIIIII", 0xFEEDFACF, 0x0100000C, 0, filetype, 5, len(cmds), 0x00200085, 0)
    buf = bytearray(text_sz + le_fs)
    buf[0 : len(hdr)] = hdr
    buf[len(hdr) : len(hdr) + len(cmds)] = cmds
    buf[stroff : stroff + len(strtab)] = strtab
    return bytes(buf)


def test_v210_version_and_subcommands_contract() -> None:
    assert src.__version__ == "2.1.0"
    core_bin = rust_core.get_rust_core_binary()
    if core_bin is None:
        pytest.skip("Rust core disabled/unavailable")
    assert core_bin.is_file()


def test_v210_auto_multi_pch_clusters_across_subdirs_and_compiles_with_clang(tmp_path: Path) -> None:
    clang = shutil.which("clang-19") or shutil.which("clang")
    if not clang or rust_core.get_rust_core_binary() is None:
        pytest.skip("clang or apple-cross-core unavailable")

    shared_inc = tmp_path / "shared_include"
    shared_inc.mkdir()
    (shared_inc / "shared_api.h").write_text(
        "#pragma once\n#include <stdint.h>\n#include <stddef.h>\nstatic inline int shared_mul(int a, int b) { return a * b; }\n",
        encoding="utf-8",
    )

    units: list[dict[str, object]] = []
    sources: list[Path] = []
    for idx in range(6):
        sub = tmp_path / f"sub_{idx}"
        sub.mkdir()
        (sub / f"priv_{idx}.h").write_text(f"#define PRIV_VAL_{idx} {idx + 10}\n", encoding="utf-8")
        c_src = sub / f"mod_{idx}.c"
        c_src.write_text(
            f"/* unit {idx} */\n"
            "#include <stdio.h>\n"
            "#include <stdlib.h>\n"
            '#include "shared_api.h"\n'
            f'#include "priv_{idx}.h"\n'
            f"int compute_{idx}(int x) {{ return shared_mul(x, PRIV_VAL_{idx}); }}\n",
            encoding="utf-8",
        )
        sources.append(c_src)
        units.append(
            {
                "id": f"u_{idx}",
                "source": str(c_src),
                "compiler": clang,
                "args": ["-O2", f"-I{shared_inc}", f"-I{sub}"],
            }
        )

    from src.common import run_cmd

    pch_dir = tmp_path / "pch_out"
    pch_map = rust_core.plan_and_compile_auto_pch(
        units,
        pch_dir=pch_dir,
        compile_runner=run_cmd,
        max_workers=4,
        min_tu_count=4,
    )
    assert len(pch_map) == 6
    pch_path = Path(next(iter(pch_map.values())))
    assert pch_path.is_file()

    # Compile every TU with `-include-pch <pch>` PLUS its private `-Isub_{idx}` and verify identical behavior
    obj_dir = tmp_path / "objs"
    obj_dir.mkdir()
    for idx, src_p in enumerate(sources):
        out_o = obj_dir / f"mod_{idx}.o"
        u_args = list(units[idx]["args"])  # type: ignore[arg-type]
        run_cmd([clang, *u_args, "-include-pch", str(pch_path), "-c", str(src_p), "-o", str(out_o)])
        assert out_o.is_file() and out_o.stat().st_size > 0


def test_v210_zero_iso_dmg_pack_passes_all_8_udzo_gates(tmp_path: Path) -> None:
    if rust_core.get_rust_core_binary() is None:
        pytest.skip("apple-cross-core unavailable")

    app = tmp_path / "ZeroIso.app"
    macos_dir = app / "Contents" / "MacOS"
    fw_ver_a = app / "Contents" / "Frameworks" / "DemoKit.framework" / "Versions" / "A" / "Resources"
    macos_dir.mkdir(parents=True)
    fw_ver_a.mkdir(parents=True)
    (app / "Contents" / "Info.plist").write_bytes(
        plistlib.dumps({"CFBundleIdentifier": "com.example.zeroiso", "CFBundleExecutable": "ZeroIso"})
    )
    (macos_dir / "ZeroIso").write_bytes(_build_ios_arm64_macho(2))
    (fw_ver_a.parent / "DemoKit").write_bytes(_build_ios_arm64_macho(6))
    (fw_ver_a / "Info.plist").write_bytes(plistlib.dumps({"CFBundleIdentifier": "com.example.demokit"}))
    # Add a flattened shallow duplicate to verify virtual symlink restoration suppresses it
    (app / "Contents" / "Frameworks" / "DemoKit.framework" / "DemoKit").write_bytes(b"DUPLICATE")

    dmg_out = tmp_path / "out" / "ZeroIso.dmg"
    udif_dmg_writer.create_udzo_dmg(app, dmg_out, volume_name="ZeroIsoVol")
    assert dmg_out.is_file()
    # Confirm zero leftover .raw.iso files exist
    assert list(dmg_out.parent.glob("*.iso")) == []

    audit = udif_dmg_writer.verify_udzo_payload(dmg_out, expected_app_name="ZeroIso.app")
    assert audit.entries["/Applications"].symlink_target == "/Applications"
    assert audit.entries["/ZeroIso.app/Contents/Frameworks/DemoKit.framework/DemoKit"].symlink_target == "Versions/Current/DemoKit"


def test_v210_bundle_pipeline_ipa_tipa_and_isolated_appex_entitlements(tmp_path: Path) -> None:
    if rust_core.get_rust_core_binary() is None:
        pytest.skip("apple-cross-core unavailable")

    src_app = tmp_path / "Stage.app"
    appex = src_app / "PlugIns" / "WidgetExt.appex"
    appex.mkdir(parents=True)
    (src_app / "Info.plist").write_bytes(
        plistlib.dumps(
            {
                "CFBundleIdentifier": "com.example.hostapp",
                "CFBundleExecutable": "HostApp",
                "CFBundleName": "HostApp",
                "CFBundleShortVersionString": "2.1.0",
                "CFBundleVersion": "210",
                "MinimumOSVersion": "16.0",
            }
        )
    )
    (src_app / "HostApp").write_bytes(_build_ios_arm64_macho(2))
    (appex / "Info.plist").write_bytes(
        plistlib.dumps(
            {
                "CFBundleIdentifier": "com.example.hostapp.widget",
                "CFBundleExecutable": "WidgetExt",
                "CFBundleName": "WidgetExt",
                "NSExtension": {"NSExtensionPointIdentifier": "com.apple.widgetkit-extension"},
            }
        )
    )
    (appex / "WidgetExt").write_bytes(_build_ios_arm64_macho(2))

    host_ent = tmp_path / "host.entitlements"
    ext_ent = tmp_path / "widget.entitlements"
    host_ent.write_bytes(
        plistlib.dumps({"com.apple.security.application-groups": ["group.com.example.hostonly"]})
    )
    ext_ent.write_bytes(
        plistlib.dumps({"com.apple.security.application-groups": ["group.com.example.widgetonly"]})
    )

    out_dir = tmp_path / "dist-ios"
    res = package_ios.package_ios(
        app_name="HostApp",
        bundle_id="com.example.hostapp",
        source_app_bundle=str(src_app),
        strip_symbols=False,
        entitlements_path=str(host_ent),
        extension_entitlements={"WidgetExt.appex": ext_ent},
        package_format="both",
        output_dir=str(out_dir),
        check_linkage=True,
    )
    ipa_p = Path(str(res["ipa-path"]))
    tipa_p = Path(str(res["tipa-path"]))
    assert ipa_p.is_file() and tipa_p.is_file()
    assert ipa_p.read_bytes() == tipa_p.read_bytes()

    # Verify strict Mach-O + signature + nested bundle audit passes on emitted .ipa
    verify_artifacts.verify_artifact_path(
        ipa_p,
        expected_arches=["arm64"],
        require_signed=True,
        check_linkage=True,
        check_nested=True,
    )

    # Verify extension Mach-O received widgetonly group, NOT hostonly group
    packaged_ext_bin = (out_dir / "HostApp.app" / "PlugIns" / "WidgetExt.appex" / "WidgetExt").read_bytes()
    assert b"group.com.example.widgetonly" in packaged_ext_bin
    assert b"group.com.example.hostonly" not in packaged_ext_bin


def test_v210_gpu_probe_bench_compile_swift_scan_and_hybrid_ld64_link(tmp_path: Path) -> None:
    if rust_core.get_rust_core_binary() is None:
        pytest.skip("apple-cross-core unavailable")

    probe = rust_core.run_rust_gpu_probe(gpu_backend="auto")
    assert probe is not None and probe["ok"] is True
    backend = "vulkan" if probe.get("vulkan_available") else "cpu"

    bench = rust_core.run_rust_gpu_bench(gpu_backend=backend, tu_count=8, macho_mb=1)
    assert bench is not None and bench["ok"] is True
    assert bench["l1_dfa_monoid_4mb"]["bit_exact_parity"] is True
    assert bench["l1_sha256_macho_pages"]["bit_exact_parity"] is True

    # L2 v2 expanded C99 (structs, arrays, enums, switch, do/while, globals, function-like macros)
    # + full Apple arm64 non-fragile Objective-C class/@property/[super init]/ivar -> Mach-O .o compile!
    hdr_p = tmp_path / "bridge_types.h"
    hdr_p.write_text(
        """
        #pragma once
        #define MIX_STEP(acc, v) (((acc) << 4) + (acc) + (v))
        typedef enum {
            MODE_NOP = 0,
            MODE_LINEAR = 1
        } BridgeMode;
        typedef struct BridgePacket {
            int code;
            int mode;
            long lanes[2];
        } BridgePacket;
        """,
        encoding="utf-8",
    )
    objc_src = tmp_path / "gpu_bridge.m"
    objc_o = tmp_path / "gpu_bridge.o"
    objc_src.write_text(
        """
        #import "bridge_types.h"
        #if defined(__APPLE__) && (__LP64__ == 1)
        #define ABI_TAG_OFFSET 10
        #else
        #define ABI_TAG_OFFSET 0
        #endif

        static long g_weights[2] = { 3, 7 };
        const char *g_engine_label = "gpu-l2-v2";
        static int dead_helper(int v) { return v * 99; }

        static void init_packet(BridgePacket *p, int c, long a, long b) {
            p->code = c;
            p->mode = MODE_LINEAR;
            p->lanes[0] = a;
            p->lanes[1] = b;
        }

        @interface GpuBridgeEngine : NSObject {
            long _seed;
        }
        @property (nonatomic, assign) long scale;
        - (id)initWithSeed:(long)s;
        - (long)evalPacket:(BridgePacket *)pkt;
        @end

        @implementation GpuBridgeEngine
        - (id)initWithSeed:(long)s {
            self = [super init];
            if (self) {
                _seed = s;
                self.scale = 4;
            }
            return self;
        }
        - (long)evalPacket:(BridgePacket *)pkt {
            unsigned int u = 128u;
            int lut[] = { 1, 2, 3 };
            long acc = _seed + (long)(u / 16u) + g_weights[1] + (long)sizeof(BridgePacket);
            int i = 0;
            do {
                acc = MIX_STEP(acc, lut[i]);
                i++;
            } while (i < 3);
            switch (pkt->mode) {
                case MODE_NOP:
                    acc += 1;
                    break;
                case MODE_LINEAR:
                    acc += (pkt->lanes[0] + pkt->lanes[1]) * self.scale;
                    break;
                default:
                    break;
            }
            return acc + ABI_TAG_OFFSET;
        }
        @end

        long gpu_bridge_eval(const char *tag, int x) {
            BridgePacket pkt = { .code = x, .mode = 0 };
            init_packet(&pkt, x, 11, 13);
            GpuBridgeEngine *eng = [[GpuBridgeEngine alloc] initWithSeed:5];
            eng.scale = 6;
            id s = [NSString stringWithUTF8String:tag];
            return [eng evalPacket:&pkt] + (long)[s length];
        }
        """,
        encoding="utf-8",
    )
    crep = rust_core.run_rust_gpu_compile(
        objc_src,
        objc_o,
        platform="ios",
        deployment_target="16.0",
        gpu_backend=backend,
    )
    assert crep is not None and crep["ok"] is True
    assert crep["objc_classes_registered"] == 1
    assert crep["globals_emitted"] == 2
    assert crep["functions_compiled"] == 6
    assert crep["dead_static_functions_pruned"] == 1
    raw_o = objc_o.read_bytes()
    assert raw_o[:4] == b"\xcf\xfa\xed\xfe"
    for expected_sec in (b"__objc_data", b"__objc_const", b"__objc_ivar", b"__objc_classlist", b"__data"):
        assert expected_sec in raw_o

    # L3 Swift DAG & Macro Trigger GPU Scan
    sw_root = tmp_path / "Sources"
    (sw_root / "DataLayer").mkdir(parents=True)
    (sw_root / "AppLayer").mkdir(parents=True)
    (sw_root / "DataLayer" / "Item.swift").write_text(
        "import Foundation\nimport SwiftData\n@Model final class Item {}\n",
        encoding="utf-8",
    )
    (sw_root / "AppLayer" / "Main.swift").write_text(
        "import SwiftUI\nimport DataLayer\n/* import IgnoredInComment */\n@main struct AppMain {}\n",
        encoding="utf-8",
    )
    srep = rust_core.run_rust_gpu_swift_scan([sw_root], gpu_backend=backend)
    assert srep is not None and srep["ok"] is True
    assert srep["requires_macro_plugins"] is True
    assert srep["build_waves"] == [["DataLayer"], ["AppLayer"]]

    # L3 Hybrid GPU (C99) + Clang (C++20) partitioner
    clangxx = shutil.which("clang++-19") or shutil.which("clang++")
    clang = shutil.which("clang-19") or shutil.which("clang")
    if clang and clangxx:
        c_tu = tmp_path / "fast_lane.c"
        cpp_tu = tmp_path / "cxx_lane.cpp"
        c_tu.write_text("long fast_c_fn(long x) { return x * 5 + 1; }\n", encoding="utf-8")
        cpp_tu.write_text(
            'template <typename T> constexpr T sq(T v) { return v * v; }\nextern "C" long cxx_fn(long x) { return sq(x); }\n',
            encoding="utf-8",
        )
        hrep = rust_core.run_rust_gpu_hybrid_compile(
            {
                "work_dir": str(tmp_path / "hyb_out"),
                "clang_bin": clang,
                "clangxx_bin": clangxx,
                "platform": "macos",
                "deployment_target": "15.0",
                "gpu_backend": backend,
                "tus": [
                    {"source": str(c_tu), "object": str(tmp_path / "hyb_out/fast_lane.o")},
                    {
                        "source": str(cpp_tu),
                        "object": str(tmp_path / "hyb_out/cxx_lane.o"),
                        "clang_args": ["-std=c++20", "-O2"],
                    },
                ],
            }
        )
        assert hrep is not None and hrep["ok"] is True
        assert hrep["gpu_compiled_tus"] == 1
        assert hrep["clang_pch_compiled_tus"] == 1



def test_v210_shader_matrix_and_glsl_to_metallib_and_cuda_ptx(tmp_path: Path) -> None:
    if rust_core.get_rust_core_binary() is None and rust_core.get_rust_core_wasm() is None:
        pytest.skip("Rust core disabled/unavailable")
    from src.rust_core import run_rust_shader_compile, run_rust_shader_matrix

    mat = run_rust_shader_matrix(run_self_test=True)
    assert mat is not None and mat["ok"] is True
    assert mat["all_chains_verified"] is True
    assert len(mat["host_matrix"]) == 6
    assert len(mat["self_tests"]) == 6

    glsl_file = tmp_path / "compute_mix.glsl"
    glsl_file.write_text(
        "#version 450\n"
        "layout(local_size_x = 64) in;\n"
        "layout(set = 0, binding = 0, std430) readonly buffer A { uint data[]; } src_a;\n"
        "layout(set = 0, binding = 1, std430) buffer B { uint data[]; } dst_b;\n"
        "void main() { uint i = gl_GlobalInvocationID.x; if (i < 64u) { dst_b.data[i] = src_a.data[i] * 7u + 3u; } }\n",
        encoding="utf-8",
    )
    ml_out = tmp_path / "default.metallib"
    rep_ml = run_rust_shader_compile(
        chain="glsl-to-metallib",
        input_path=glsl_file,
        output_path=ml_out,
        platform="ios",
        deployment_target="16.0",
    )
    assert rep_ml is not None and rep_ml["ok"] is True
    raw_ml = ml_out.read_bytes()
    assert raw_ml[:4] == b"MTLB" and len(raw_ml) > 200

    cu_file = tmp_path / "vec_scale.cu"
    cu_file.write_text(
        'extern "C" __global__ void vec_scale(const float *x, float *y, unsigned int n) {\n'
        "    unsigned int i = blockIdx.x * blockDim.x + threadIdx.x;\n"
        "    if (i < n) { y[i] = x[i] * 2.5f + 1.0f; }\n"
        "}\n",
        encoding="utf-8",
    )
    ptx_out = tmp_path / "vec_scale.ptx"
    rep_ptx = run_rust_shader_compile(
        chain="cuda-to-ptx",
        input_path=cu_file,
        output_path=ptx_out,
        sm_arch="sm_75",
    )
    assert rep_ptx is not None and rep_ptx["ok"] is True
    ptx_text = ptx_out.read_text(encoding="utf-8")
    assert ".version" in ptx_text and ".target sm_75" in ptx_text and "vec_scale" in ptx_text


def test_v210_gpu_mega_compile_float_union_blr_and_objc(tmp_path: Path) -> None:
    if rust_core.get_rust_core_binary() is None:
        pytest.skip("Rust core disabled/unavailable")
    from src.rust_core import run_rust_gpu_mega_compile, run_rust_macho_verify

    c1 = tmp_path / "math_fp.c"
    c2 = tmp_path / "objc_fp.m"
    o1 = tmp_path / "math_fp.o"
    o2 = tmp_path / "objc_fp.o"
    c1.write_text(
        "typedef union { long bits; double val; } Pun64;\n"
        "double apply_cb(double (*fn)(double), double x) {\n"
        "    Pun64 u; u.val = fn(x) * 1.5 + 0.25;\n"
        "    return u.val;\n"
        "}\n",
        encoding="utf-8",
    )
    c2.write_text(
        "@interface GainStage : NSObject\n"
        "@property (nonatomic, assign) CGFloat gain;\n"
        "- (double)amplify:(double)sample;\n"
        "@end\n"
        "@implementation GainStage\n"
        "- (double)amplify:(double)sample { self.gain += 0.5; return sample * self.gain; }\n"
        "@end\n",
        encoding="utf-8",
    )
    res = run_rust_gpu_mega_compile(
        {
            "platform": "ios",
            "deployment_target": "16.0",
            "gpu_backend": "auto",
            "tus": [
                {"input": str(c1), "output": str(o1)},
                {"input": str(c2), "output": str(o2)},
            ],
        },
        work_dir=tmp_path,
    )
    assert res is not None and res["ok"] is True
    assert res["succeeded_tus"] == 2
    assert res["gpu_dispatches"] == 2
    v = run_rust_macho_verify(
        [o1, o2],
        arches=["arm64"],
        platform="ios",
        filetypes=["object"],
        require_codesign=False,
    )
    assert v is not None and v["ok"] is True


def test_v210_compile_commands_ingestion_and_c99_fail_open_safety_fence(tmp_path: Path) -> None:
    import json

    clang_c = shutil.which("clang-19") or shutil.which("clang")
    clang_cxx = shutil.which("clang++-19") or shutil.which("clang++")
    if not clang_c or not clang_cxx or rust_core.get_rust_core_binary() is None:
        pytest.skip("host clang or apple-cross-core unavailable")

    inc_dir = tmp_path / "include"
    src_dir = tmp_path / "src"
    bld_dir = tmp_path / "build"
    inc_dir.mkdir()
    src_dir.mkdir()
    bld_dir.mkdir()

    (inc_dir / "c99_vec.h").write_text(
        "#pragma once\n"
        "#include <stddef.h>\n"
        "#include <stdint.h>\n"
        "#include <stdbool.h>\n"
        "extern const unsigned char g_lut[4];\n"
        "void unused_varargs_helper(const char *fmt, ...);\n"
        "__attribute__((pure)) double vec_len2(double x, double y);\n",
        encoding="utf-8",
    )
    c_pure = src_dir / "c99_vec.c"
    c_pure.write_text(
        "#include <stdlib.h>\n"
        "#include <string.h>\n"
        "#include <math.h>\n"
        "#include <assert.h>\n"
        "#include <c99_vec.h>\n"
        "const unsigned char g_lut[4] = { 1, 2, 3, 4 };\n"
        "double vec_len2(register double x, register double y) {\n"
        "    assert(g_lut[2] == 3);\n"
        "    return sqrt(x * x + y * y) + (double)g_lut[1];\n"
        "}\n"
        "bool str_eq_ci(const char *a, const char *b, size_t n) {\n"
        "    return a != NULL && b != NULL && memcmp(a, b, n) == 0;\n"
        "}\n",
        encoding="utf-8",
    )
    c_uikit = src_dir / "uikit_need_sdk.c"
    c_uikit.write_text(
        "#include <UIKit/UIKit.h>\n"
        "int need_sdk(void) { return 1; }\n",
        encoding="utf-8",
    )
    c_asm = src_dir / "c99_asm_fence.c"
    c_asm.write_text(
        "int asm_fenced_sum(int a, int b) { __asm__ volatile(\"nop\"); return a + b; }\n",
        encoding="utf-8",
    )
    cpp_tu = src_dir / "metric.cpp"
    cpp_tu.write_text(
        "extern \"C\" int cpp_triple(int v) { return v * 3; }\n",
        encoding="utf-8",
    )

    o_pure = bld_dir / "c99_vec.o"
    o_uikit = bld_dir / "uikit_need_sdk.o"
    o_asm = bld_dir / "c99_asm_fence.o"
    o_cpp = bld_dir / "metric.o"

    # 1) Verify partial Mega-Batch writes `c99_vec.o` and Fail-Opens `<UIKit/UIKit.h>` cleanly
    partial = rust_core.run_rust_gpu_mega_compile(
        {
            "platform": "macos",
            "deployment_target": "15.0",
            "gpu_backend": "auto",
            "tus": [
                {"input": str(c_pure), "output": str(o_pure), "include_dirs": [str(inc_dir)]},
                {"input": str(c_uikit), "output": str(o_uikit), "include_dirs": [str(inc_dir)]},
            ],
        },
        work_dir=bld_dir,
        allow_partial=True,
    )
    assert partial is not None
    assert partial["succeeded_tus"] == 1
    assert len(partial["failed_tus"]) == 1
    assert "UIKit/UIKit.h" in partial["failed_tus"][0][1]
    assert o_pure.is_file() and not o_uikit.exists()
    o_pure.unlink()

    # 2) Verify pure-Rust `compile_commands.json` batch compilation end-to-end across all hosts!
    compdb = [
        {
            "directory": str(bld_dir),
            "file": str(c_pure),
            "output": str(o_pure),
            "arguments": [
                clang_c,
                "-target",
                "arm64-apple-macos15.0",
                f"-I{inc_dir}",
                "-O2",
                "-c",
                str(c_pure),
                "-o",
                str(o_pure),
            ],
        },
        {
            "directory": str(bld_dir),
            "file": str(c_asm),
            "output": str(o_asm),
            "arguments": [
                clang_c,
                "-target",
                "arm64-apple-macos15.0",
                "-ffreestanding",
                "-O2",
                "-c",
                str(c_asm),
                "-o",
                str(o_asm),
            ],
        },
        {
            "directory": str(bld_dir),
            "file": str(cpp_tu),
            "output": str(o_cpp),
            "arguments": [
                clang_cxx,
                "-target",
                "arm64-apple-macos15.0",
                "-ffreestanding",
                "-fno-exceptions",
                "-fno-rtti",
                "-std=c++20",
                "-O2",
                "-c",
                str(cpp_tu),
                "-o",
                str(o_cpp),
            ],
        },
    ]
    cc_path = bld_dir / "compile_commands.json"
    cc_path.write_text(json.dumps(compdb, indent=2), encoding="utf-8")

    hyb = rust_core.run_rust_gpu_hybrid_compile(
        compile_commands=cc_path,
        work_dir=bld_dir,
        gpu_backend="auto",
    )
    assert hyb is not None and hyb["ok"] is True
    assert hyb["total_tus"] == 3
    assert hyb["gpu_compiled_tus"] == 1
    assert hyb["clang_pch_compiled_tus"] == 2
    assert hyb["l2_gpu_dispatches"] == 2
    assert hyb["fallback_reasons"].get("cxx_or_objcxx") == 1
    assert hyb["fallback_reasons"].get("gnu_attribute_or_intrinsic") == 1

    v = rust_core.run_rust_macho_verify(
        [o_pure, o_asm, o_cpp],
        arches=["arm64"],
        platform="macos",
        filetypes=["object"],
        require_codesign=False,
    )
    assert v is not None and v["ok"] is True
def test_v210_gpu_prelink_function_pointers_and_daemon_lifecycle(tmp_path: Path) -> None:
    import json
    import subprocess

    core_bin = rust_core.get_rust_core_binary()
    if core_bin is None:
        pytest.skip("apple-cross-core native binary unavailable")

    c1 = tmp_path / "fp_mod.c"
    c2 = tmp_path / "fp_entry.c"
    c1.write_text(
        """#include <stdint.h>
typedef int (*op_t)(int, int);
static int f_add(int a, int b) { return a + b; }
static int f_mul(int a, int b) { return a * b; }
int eval_vtable(uint32_t id, int x) {
    static op_t tbl[2] = { [0] = f_add, [1] = f_mul };
    op_t fn = tbl[id & 1];
    return (*fn)(x, 7);
}
""",
        encoding="utf-8",
    )
    c2.write_text(
        """extern int eval_vtable(unsigned int id, int x);
int main(void) { return eval_vtable(1, 6) == 42 ? 0 : 1; }
""",
        encoding="utf-8",
    )

    state_file = tmp_path / "daemon-state.json"
    d_env = os.environ.copy()
    d_env["APPLE_CROSS_DAEMON_STATE"] = str(state_file)
    d_env["APPLE_CROSS_GPU_DAEMON"] = "1"

    try:
        st_p = subprocess.run(
            [str(core_bin), "gpu-daemon", "start", "--gpu-backend", "cpu", "--idle-timeout-sec", "60"],
            env=d_env,
            capture_output=True,
            text=True,
            check=True,
        )
        st_info = json.loads(st_p.stdout)
        assert st_info["ok"] is True

        o1 = tmp_path / "fp_mod.o"
        o2 = tmp_path / "fp_entry.o"
        for cf, of in [(c1, o1), (c2, o2)]:
            subprocess.run(
                [str(core_bin), "gpu-compile", "--input", str(cf), "--output", str(of), "--gpu-backend", "cpu", "--daemon"],
                env=d_env,
                capture_output=True,
                text=True,
                check=True,
            )
        # Re-run `c1` to verify resident RAM cache hit!
        subprocess.run(
            [str(core_bin), "gpu-compile", "--input", str(c1), "--output", str(o1), "--gpu-backend", "cpu", "--daemon"],
            env=d_env,
            capture_output=True,
            text=True,
            check=True,
        )
        ping_p = subprocess.run(
            [str(core_bin), "gpu-daemon", "status"],
            env=d_env,
            capture_output=True,
            text=True,
            check=True,
        )
        pinfo = json.loads(ping_p.stdout)
        assert pinfo["running"] is True
        assert pinfo["cache_hits"] >= 1

        merged_o = tmp_path / "merged.o"
        pl_p = subprocess.run(
            [str(core_bin), "gpu-prelink", "--output", str(merged_o), "--gpu-backend", "cpu", "--daemon", str(o1), str(o2)],
            env=d_env,
            capture_output=True,
            text=True,
            check=True,
        )
        pl_info = json.loads(pl_p.stdout)
        assert pl_info["ok"] is True
        assert pl_info["object_members_merged"] == 2
        assert merged_o.is_file()

        v = rust_core.run_rust_macho_verify(
            [merged_o],
            arches=["arm64"],
            platform="macos",
            filetypes=["object"],
            require_codesign=False,
        )
        assert v is not None and v["ok"] is True
    finally:
        subprocess.run([str(core_bin), "gpu-daemon", "stop"], env=d_env, capture_output=True)
