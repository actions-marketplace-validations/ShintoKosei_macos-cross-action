# SPDX-License-Identifier: Apache-2.0
"""Unit tests for v2.0.1: tool targets, PBXCopyFilesBuildPhase, embedded Info.plist, entitlement isolation, AppIntents, and .lproj preservation."""

from __future__ import annotations

import json
import os
import plistlib
import struct
from pathlib import Path
from typing import Any

import pytest

import src
from src import package_macos as pkg
from src import verify_artifacts as va
from src import xcodeproj_builder as xb


def _build_synthetic_macho64(
    *,
    cputype: int = va.CPU_TYPE_ARM64,
    filetype: int = va.MH_EXECUTE,
    embedded_info_plist: bytes | None = None,
) -> bytes:
    """Build a minimal valid 64-bit Mach-O, optionally embedding `__TEXT,__info_plist`."""
    if embedded_info_plist is None:
        header = struct.pack("<IIIIIIII", 0xFEEDFACF, cputype, 0, filetype, 0, 0, 0, 0)
        return header + b"\x00" * 64

    # Single LC_SEGMENT_64 (72 bytes) + 1 section_64 (80 bytes) = 152 bytes load command
    seg_cmd_size = 72 + 80
    header_size = 32
    payload_offset = (header_size + seg_cmd_size + 15) & ~15
    plist_len = len(embedded_info_plist)
    total_size = payload_offset + plist_len

    header = struct.pack(
        "<IIIIIIII",
        0xFEEDFACF,
        cputype,
        0,
        filetype,
        1,
        seg_cmd_size,
        0,
        0,
    )
    seg_cmd = struct.pack(
        "<II16sQQQQIIII",
        0x19,  # LC_SEGMENT_64
        seg_cmd_size,
        b"__TEXT".ljust(16, b"\x00"),
        0x100000000,
        total_size,
        0,
        total_size,
        5,
        5,
        1,
        0,
    )
    sect_hdr = struct.pack(
        "<16s16sQQIIIIIIII",
        b"__info_plist".ljust(16, b"\x00"),
        b"__TEXT".ljust(16, b"\x00"),
        0x100000000 + payload_offset,
        plist_len,
        payload_offset,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
    )
    pad = b"\x00" * (payload_offset - (header_size + seg_cmd_size))
    return header + seg_cmd + sect_hdr + pad + embedded_info_plist


def _build_synthetic_universal2(arm64_slice: bytes, x64_slice: bytes) -> bytes:
    """Fuse two thin Mach-O slices into a minimal Universal2 fat binary (`0xCAFEBABE`)."""
    off1 = 4096
    off2 = (off1 + len(arm64_slice) + 4095) & ~4095
    hdr = struct.pack(">II", 0xCAFEBABE, 2)
    arch1 = struct.pack(">IIIII", va.CPU_TYPE_ARM64, 0, off1, len(arm64_slice), 12)
    arch2 = struct.pack(">IIIII", va.CPU_TYPE_X86_64, 3, off2, len(x64_slice), 12)
    buf = bytearray(off2 + len(x64_slice))
    buf[0 : len(hdr) + len(arch1) + len(arch2)] = hdr + arch1 + arch2
    buf[off1 : off1 + len(arm64_slice)] = arm64_slice
    buf[off2 : off2 + len(x64_slice)] = x64_slice
    return bytes(buf)


def test_version_bumped_to_2_0_1() -> None:
    assert tuple(int(x) for x in src.__version__.split(".")) >= (2, 0, 1)


def test_extract_macho_embedded_info_plist_bundle_id_thin_and_universal(tmp_path: Path) -> None:
    info_xml = plistlib.dumps(
        {
            "CFBundleIdentifier": "com.example.demo.helper",
            "CFBundleName": "demo-helper",
            "CFBundleVersion": "42",
        },
        fmt=plistlib.FMT_XML,
        sort_keys=True,
    )
    arm_slice = _build_synthetic_macho64(cputype=va.CPU_TYPE_ARM64, embedded_info_plist=info_xml)
    x64_slice = _build_synthetic_macho64(cputype=va.CPU_TYPE_X86_64, embedded_info_plist=info_xml)

    thin_path = tmp_path / "helper-thin"
    thin_path.write_bytes(arm_slice)
    assert pkg._extract_macho_embedded_info_plist_bundle_id(thin_path) == "com.example.demo.helper"

    uni_path = tmp_path / "helper-uni"
    uni_path.write_bytes(_build_synthetic_universal2(arm_slice, x64_slice))
    assert pkg._extract_macho_embedded_info_plist_bundle_id(uni_path) == "com.example.demo.helper"

    plain_path = tmp_path / "plain-cli"
    plain_path.write_bytes(_build_synthetic_macho64())
    assert pkg._extract_macho_embedded_info_plist_bundle_id(plain_path) == ""

    trunc_path = tmp_path / "truncated"
    trunc_path.write_bytes(b"\xcf\xfa\xed\xfe" + b"\x00" * 12)
    assert pkg._extract_macho_embedded_info_plist_bundle_id(trunc_path) == ""


def test_resolve_copy_files_destination_specs_and_traversal_guards() -> None:
    assert xb.resolve_copy_files_destination(1, "CustomDir", platform="macos") == Path("CustomDir")
    assert xb.resolve_copy_files_destination(6, "", platform="macos") == Path("Contents/MacOS")
    assert xb.resolve_copy_files_destination(7, "Sub", platform="macos") == Path("Contents/Resources/Sub")
    assert xb.resolve_copy_files_destination(10, "", platform="macos") == Path("Contents/Frameworks")
    assert xb.resolve_copy_files_destination(11, "", platform="macos") == Path("Contents/SharedFrameworks")
    assert xb.resolve_copy_files_destination(12, "", platform="macos") == Path("Contents/SharedSupport")
    assert xb.resolve_copy_files_destination(13, "", platform="macos") == Path("Contents/PlugIns")
    assert xb.resolve_copy_files_destination(15, "", platform="macos") == Path("Contents/Java")
    assert xb.resolve_copy_files_destination(16, "Contents/Helpers", platform="macos") == Path("Contents/Helpers")
    assert xb.resolve_copy_files_destination(16, "Helpers", platform="macos") == Path("Contents/Helpers")
    assert xb.resolve_copy_files_destination(
        16, "Contents/Library/$(DAEMON_DIR)", platform="macos", settings={"DAEMON_DIR": "LaunchDaemons"}
    ) == Path("Contents/Library/LaunchDaemons")

    # Flat iOS bundle mapping
    assert xb.resolve_copy_files_destination(6, "", platform="ios") == Path(".")
    assert xb.resolve_copy_files_destination(10, "", platform="ios") == Path("Frameworks")
    assert xb.resolve_copy_files_destination(13, "", platform="ios") == Path("PlugIns")

    for bad_dst in ("../escape", "Contents/../../etc", "/etc/passwd", "C:/Windows/System32"):
        with pytest.raises(xb.XcodeprojBuildError):
            xb.resolve_copy_files_destination(16, bad_dst, platform="macos")


def test_compile_mixed_and_swift_passes_sectcreate_and_skips_parse_as_library_for_main_swift(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    src_dir = tmp_path / "Sources"
    src_dir.mkdir()
    main_swift = src_dir / "main.swift"
    main_swift.write_text('print("hello")\n', encoding="utf-8")
    helper_swift = src_dir / "Helper.swift"
    helper_swift.write_text("// mentions @main in a comment\nstruct Helper {}\n", encoding="utf-8")
    info_plist = tmp_path / "embedded-info.plist"
    info_plist.write_text("<plist version=\"1.0\"><dict/></plist>\n", encoding="utf-8")

    captured_cmd: list[str] = []

    class _FakeProc:
        def __init__(self, cmd: list[str], **_kwargs: Any) -> None:
            captured_cmd.extend(cmd)
            self.stdout = iter(["ok\n"])
            self.pid = 4242

        def wait(self, timeout: int | None = None) -> int:
            return 0

    monkeypatch.setattr(xb, "which_linux_tool", lambda name: f"/fake/bin/{name}")
    monkeypatch.setattr(xb.setup_tools, "ensure_builtin_macro_plugin_flags", lambda _wd, _sc: [])
    monkeypatch.setattr(xb.subprocess, "Popen", _FakeProc)

    out_bin = tmp_path / "out" / "demo-helper"
    xb._compile_mixed_and_swift(
        sources=[main_swift, helper_swift],
        frameworks=[],
        module_name="demo-helper",
        output_bin=out_bin,
        platform="macos",
        deployment_target="14.0",
        arch="arm64",
        settings={},
        project_root=tmp_path,
        work_dir=tmp_path / "work",
        emit_static_lib=False,
        extra_linker_flags=["-sectcreate", "__TEXT", "__info_plist", str(info_plist)],
    )

    assert "-parse-as-library" not in captured_cmd
    expected_seq = [
        "-Xlinker",
        "-sectcreate",
        "-Xlinker",
        "__TEXT",
        "-Xlinker",
        "__info_plist",
        "-Xlinker",
        str(info_plist),
    ]
    joined = "\0".join(captured_cmd)
    assert "\0".join(expected_seq) in joined


def test_generate_appintents_metadata_and_variant_group_lproj_preservation(tmp_path: Path) -> None:
    src_dir = tmp_path / "Sources"
    src_dir.mkdir()
    plain_swift = src_dir / "Plain.swift"
    plain_swift.write_text("import Foundation\nstruct Plain {}\n", encoding="utf-8")

    res_empty = tmp_path / "res-empty"
    res_empty.mkdir()
    assert xb.generate_appintents_metadata([plain_swift], res_empty, module_name="DemoApp") is None
    assert not (res_empty / "Metadata.appintents").exists()

    intents_swift = src_dir / "AppIntents.swift"
    intents_swift.write_text(
        """import AppIntents

struct ToggleRuleIntent: AppIntent {
    static let title: LocalizedStringResource = "Toggle Rule"
    @Parameter(title: "Rule Name")
    var ruleName: String
    func perform() async throws -> some IntentResult { .result() }
}

struct SelectStatusIntent: WidgetConfigurationIntent {
    static var title: LocalizedStringResource = "Select Status"
    @Parameter var refreshSeconds: Int
}
""",
        encoding="utf-8",
    )

    res_stage = tmp_path / "res-stage"
    res_stage.mkdir()
    meta_dir = xb.generate_appintents_metadata(
        [plain_swift, intents_swift],
        res_stage,
        module_name="DemoApp",
        bundle_id="com.example.demo",
    )
    assert meta_dir == res_stage / "Metadata.appintents"
    ver_raw = (meta_dir / "version.json").read_bytes()
    act_raw = (meta_dir / "extract.actionsdata").read_bytes()
    assert b"\r" not in ver_raw
    assert b"\r" not in act_raw
    ver_json = json.loads(ver_raw.decode("utf-8"))
    act_json = json.loads(act_raw.decode("utf-8"))
    assert ver_json["version"] == "3.0"
    assert act_json["bundleIdentifier"] == "com.example.demo"
    assert "DemoApp.ToggleRuleIntent" in act_json["actions"]
    assert act_json["actions"]["DemoApp.ToggleRuleIntent"]["title"] == {"key": "Toggle Rule"}
    assert act_json["actions"]["DemoApp.ToggleRuleIntent"]["parameters"] == [
        {"name": "ruleName", "isOptional": True}
    ]
    assert "DemoApp.SelectStatusIntent" in act_json["actions"]
    assert "WidgetConfigurationIntent" in act_json["actions"]["DemoApp.SelectStatusIntent"]["protocols"]

    # Verify PBXVariantGroup expands into individual *.lproj/Localizable.strings files and does NOT flatten
    for lang, body in (
        ("en", '"hello" = "Hello";\n'),
        ("de", '"hello" = "Hallo";\n'),
        ("ja", '"hello" = "Konnichiwa";\n'),
    ):
        lproj = src_dir / f"{lang}.lproj"
        lproj.mkdir()
        (lproj / "Localizable.strings").write_text(body, encoding="utf-8")

    objects: dict[str, Any] = {
        "PROJ": {"isa": "PBXProject", "mainGroup": "ROOT"},
        "ROOT": {"isa": "PBXGroup", "children": ["GRP_SRC"], "sourceTree": "<group>"},
        "GRP_SRC": {"isa": "PBXGroup", "path": "Sources", "children": ["VG_LOC"], "sourceTree": "<group>"},
        "VG_LOC": {
            "isa": "PBXVariantGroup",
            "name": "Localizable.strings",
            "children": ["F_EN", "F_DE", "F_JA"],
            "sourceTree": "<group>",
        },
        "F_EN": {"isa": "PBXFileReference", "name": "en", "path": "en.lproj/Localizable.strings", "sourceTree": "<group>"},
        "F_DE": {"isa": "PBXFileReference", "name": "de", "path": "de.lproj/Localizable.strings", "sourceTree": "<group>"},
        "F_JA": {"isa": "PBXFileReference", "name": "ja", "path": "ja.lproj/Localizable.strings", "sourceTree": "<group>"},
        "BF_LOC": {"isa": "PBXBuildFile", "fileRef": "VG_LOC"},
        "PH_RES": {"isa": "PBXResourcesBuildPhase", "files": ["BF_LOC"]},
        "TGT_APP": {"isa": "PBXNativeTarget", "buildPhases": ["PH_RES"]},
    }
    group_paths = xb._build_group_path_map(objects, tmp_path)
    collected = xb._collect_phase_files(objects, objects["TGT_APP"], "PBXResourcesBuildPhase", group_paths, platform="macos")
    assert len(collected) == 3
    assert {p.parent.name for p in collected} == {"en.lproj", "de.lproj", "ja.lproj"}

    lproj_stage = tmp_path / "lproj-stage"
    lproj_stage.mkdir()
    xb._process_target_assets_and_codegen(
        sources=[],
        resources=collected,
        res_stage=lproj_stage,
        codegen_dir=tmp_path / "codegen",
        platform="macos",
        module_name="DemoApp",
        project_root=tmp_path,
        launch_sb_setting="",
        icon_out_dir=tmp_path / "icons",
    )
    assert (lproj_stage / "en.lproj" / "Localizable.strings").read_text(encoding="utf-8") == '"hello" = "Hello";\n'
    assert (lproj_stage / "de.lproj" / "Localizable.strings").read_text(encoding="utf-8") == '"hello" = "Hallo";\n'
    assert (lproj_stage / "ja.lproj" / "Localizable.strings").read_text(encoding="utf-8") == '"hello" = "Konnichiwa";\n'


def test_tool_target_builds_standalone_universal_executable_with_embedded_info_plist_and_copyfiles(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    proj_root = tmp_path / "DemoRepo"
    xproj = proj_root / "DemoApp.xcodeproj"
    xproj.mkdir(parents=True)

    # Create source files, entitlements, LaunchDaemon plist, embedded helper Info.plist, and .lproj strings
    (proj_root / "Sources" / "DemoApp" / "en.lproj").mkdir(parents=True)
    (proj_root / "Sources" / "DemoApp" / "de.lproj").mkdir(parents=True)
    (proj_root / "Sources" / "DemoApp" / "DemoApp.swift").write_text(
        'import SwiftUI\nimport AppIntents\nstruct PingIntent: AppIntent {\n    static let title: LocalizedStringResource = "Ping"\n}\n@main struct DemoApp: App { var body: some Scene { WindowGroup { Text("Hi") } } }\n',
        encoding="utf-8",
    )
    (proj_root / "Sources" / "DemoApp" / "en.lproj" / "Localizable.strings").write_text('"ok" = "OK";\n', encoding="utf-8")
    (proj_root / "Sources" / "DemoApp" / "de.lproj" / "Localizable.strings").write_text('"ok" = "In Ordnung";\n', encoding="utf-8")
    (proj_root / "Sources" / "DemoApp" / "DemoApp.entitlements").write_bytes(
        plistlib.dumps(
            {
                "com.apple.security.app-sandbox": False,
                "com.apple.security.application-groups": ["$(TeamIdentifierPrefix)com.example.demo"],
            },
            fmt=plistlib.FMT_XML,
            sort_keys=True,
        )
    )

    (proj_root / "Sources" / "demo-cli").mkdir(parents=True)
    (proj_root / "Sources" / "demo-cli" / "main.swift").write_text('print("cli")\n', encoding="utf-8")

    (proj_root / "Sources" / "demo-helper").mkdir(parents=True)
    (proj_root / "Sources" / "demo-helper" / "main.swift").write_text('print("helper")\n', encoding="utf-8")
    (proj_root / "Sources" / "demo-helper" / "Info.plist").write_bytes(
        plistlib.dumps(
            {
                "CFBundleIdentifier": "$(PRODUCT_BUNDLE_IDENTIFIER)",
                "CFBundleName": "$(PRODUCT_NAME)",
                "CFBundleShortVersionString": "$(MARKETING_VERSION)",
                "CFBundleVersion": "$(CURRENT_PROJECT_VERSION)",
            },
            fmt=plistlib.FMT_XML,
            sort_keys=True,
        )
    )
    (proj_root / "Sources" / "demo-helper" / "com.example.demo.helper.plist").write_bytes(
        plistlib.dumps(
            {
                "Label": "com.example.demo.helper",
                "BundleProgram": "Contents/MacOS/demo-helper",
            },
            fmt=plistlib.FMT_XML,
            sort_keys=True,
        )
    )

    (proj_root / "Sources" / "DemoWidget").mkdir(parents=True)
    (proj_root / "Sources" / "DemoWidget" / "Widget.swift").write_text(
        'import AppIntents\nstruct WidgetRefreshIntent: WidgetConfigurationIntent {\n    static let title: LocalizedStringResource = "Refresh"\n}\n',
        encoding="utf-8",
    )
    (proj_root / "Sources" / "DemoWidget" / "DemoWidget.entitlements").write_bytes(
        plistlib.dumps(
            {
                "com.apple.security.app-sandbox": True,
                "com.apple.security.application-groups": ["$(TeamIdentifierPrefix)com.example.demo"],
            },
            fmt=plistlib.FMT_XML,
            sort_keys=True,
        )
    )

    pbxproj = """// !$*UTF8*$!
{
    archiveVersion = 1;
    classes = {};
    objectVersion = 56;
    objects = {
        PROJ01 = {
            isa = PBXProject;
            buildConfigurationList = CL_PROJ;
            mainGroup = GRP_ROOT;
            targets = (TGT_APP, TGT_CLI, TGT_HELPER, TGT_WIDGET);
        };
        GRP_ROOT = {
            isa = PBXGroup;
            children = (GRP_SOURCES, GRP_PRODUCTS);
            sourceTree = "<group>";
        };
        GRP_SOURCES = {
            isa = PBXGroup;
            path = Sources;
            children = (GRP_APP, GRP_CLI, GRP_HELPER, GRP_WIDGET);
            sourceTree = "<group>";
        };
        GRP_APP = {
            isa = PBXGroup;
            path = DemoApp;
            children = (FR_APP_SW, VG_LOC);
            sourceTree = "<group>";
        };
        GRP_CLI = {
            isa = PBXGroup;
            path = "demo-cli";
            children = (FR_CLI_SW);
            sourceTree = "<group>";
        };
        GRP_HELPER = {
            isa = PBXGroup;
            path = "demo-helper";
            children = (FR_HELPER_SW, FR_HELPER_DAEMON);
            sourceTree = "<group>";
        };
        GRP_WIDGET = {
            isa = PBXGroup;
            path = DemoWidget;
            children = (FR_WIDGET_SW);
            sourceTree = "<group>";
        };
        GRP_PRODUCTS = {
            isa = PBXGroup;
            name = Products;
            children = (PR_APP, PR_CLI, PR_HELPER, PR_WIDGET);
            sourceTree = "<group>";
        };

        FR_APP_SW = { isa = PBXFileReference; path = DemoApp.swift; sourceTree = "<group>"; };
        FR_CLI_SW = { isa = PBXFileReference; path = main.swift; sourceTree = "<group>"; };
        FR_HELPER_SW = { isa = PBXFileReference; path = main.swift; sourceTree = "<group>"; };
        FR_HELPER_DAEMON = { isa = PBXFileReference; path = com.example.demo.helper.plist; sourceTree = "<group>"; };
        FR_WIDGET_SW = { isa = PBXFileReference; path = Widget.swift; sourceTree = "<group>"; };

        VG_LOC = {
            isa = PBXVariantGroup;
            name = Localizable.strings;
            children = (FR_LOC_EN, FR_LOC_DE);
            sourceTree = "<group>";
        };
        FR_LOC_EN = { isa = PBXFileReference; name = en; path = en.lproj/Localizable.strings; sourceTree = "<group>"; };
        FR_LOC_DE = { isa = PBXFileReference; name = de; path = de.lproj/Localizable.strings; sourceTree = "<group>"; };

        PR_APP = { isa = PBXFileReference; path = DemoApp.app; sourceTree = BUILT_PRODUCTS_DIR; };
        PR_CLI = { isa = PBXFileReference; path = "demo-cli"; sourceTree = BUILT_PRODUCTS_DIR; };
        PR_HELPER = { isa = PBXFileReference; path = "demo-helper"; sourceTree = BUILT_PRODUCTS_DIR; };
        PR_WIDGET = { isa = PBXFileReference; path = DemoWidget.appex; sourceTree = BUILT_PRODUCTS_DIR; };

        BF_APP_SW = { isa = PBXBuildFile; fileRef = FR_APP_SW; };
        BF_APP_LOC = { isa = PBXBuildFile; fileRef = VG_LOC; };
        BF_CLI_SW = { isa = PBXBuildFile; fileRef = FR_CLI_SW; };
        BF_HELPER_SW = { isa = PBXBuildFile; fileRef = FR_HELPER_SW; };
        BF_WIDGET_SW = { isa = PBXBuildFile; fileRef = FR_WIDGET_SW; };

        BF_COPY_CLI = { isa = PBXBuildFile; fileRef = PR_CLI; };
        BF_COPY_HELPER = { isa = PBXBuildFile; fileRef = PR_HELPER; };
        BF_COPY_DAEMON = { isa = PBXBuildFile; fileRef = FR_HELPER_DAEMON; };
        BF_COPY_WIDGET = { isa = PBXBuildFile; fileRef = PR_WIDGET; };

        DEP_CLI = { isa = PBXTargetDependency; target = TGT_CLI; };
        DEP_HELPER = { isa = PBXTargetDependency; target = TGT_HELPER; };
        DEP_WIDGET = { isa = PBXTargetDependency; target = TGT_WIDGET; };

        PH_APP_SRC = { isa = PBXSourcesBuildPhase; files = (BF_APP_SW); };
        PH_APP_RES = { isa = PBXResourcesBuildPhase; files = (BF_APP_LOC); };
        PH_COPY_HELPERS = { isa = PBXCopyFilesBuildPhase; dstPath = Contents/Helpers; dstSubfolderSpec = 16; files = (BF_COPY_CLI); };
        PH_COPY_DAEMON_BIN = { isa = PBXCopyFilesBuildPhase; dstPath = ""; dstSubfolderSpec = 6; files = (BF_COPY_HELPER); };
        PH_COPY_DAEMON_PLIST = { isa = PBXCopyFilesBuildPhase; dstPath = Contents/Library/LaunchDaemons; dstSubfolderSpec = 16; files = (BF_COPY_DAEMON); };
        PH_COPY_PLUGINS = { isa = PBXCopyFilesBuildPhase; dstPath = ""; dstSubfolderSpec = 13; files = (BF_COPY_WIDGET); };

        PH_CLI_SRC = { isa = PBXSourcesBuildPhase; files = (BF_CLI_SW); };
        PH_HELPER_SRC = { isa = PBXSourcesBuildPhase; files = (BF_HELPER_SW); };
        PH_WIDGET_SRC = { isa = PBXSourcesBuildPhase; files = (BF_WIDGET_SW); };

        CFG_PROJ_REL = {
            isa = XCBuildConfiguration;
            name = Release;
            buildSettings = {
                MACOSX_DEPLOYMENT_TARGET = 14.0;
                MARKETING_VERSION = 2.1.0;
                CURRENT_PROJECT_VERSION = 42;
            };
        };
        CL_PROJ = { isa = XCConfigurationList; buildConfigurations = (CFG_PROJ_REL); defaultConfigurationName = Release; };

        CFG_APP_REL = {
            isa = XCBuildConfiguration;
            name = Release;
            buildSettings = {
                PRODUCT_NAME = DemoApp;
                PRODUCT_BUNDLE_IDENTIFIER = com.example.demo;
                CODE_SIGN_ENTITLEMENTS = Sources/DemoApp/DemoApp.entitlements;
            };
        };
        CL_APP = { isa = XCConfigurationList; buildConfigurations = (CFG_APP_REL); defaultConfigurationName = Release; };

        CFG_CLI_REL = {
            isa = XCBuildConfiguration;
            name = Release;
            buildSettings = {
                PRODUCT_NAME = demo;
            };
        };
        CL_CLI = { isa = XCConfigurationList; buildConfigurations = (CFG_CLI_REL); defaultConfigurationName = Release; };

        CFG_HELPER_REL = {
            isa = XCBuildConfiguration;
            name = Release;
            buildSettings = {
                PRODUCT_NAME = "demo-helper";
                PRODUCT_BUNDLE_IDENTIFIER = com.example.demo.helper;
                CREATE_INFOPLIST_SECTION_IN_BINARY = YES;
                INFOPLIST_FILE = "Sources/demo-helper/Info.plist";
            };
        };
        CL_HELPER = { isa = XCConfigurationList; buildConfigurations = (CFG_HELPER_REL); defaultConfigurationName = Release; };

        CFG_WIDGET_REL = {
            isa = XCBuildConfiguration;
            name = Release;
            buildSettings = {
                PRODUCT_NAME = DemoWidget;
                PRODUCT_BUNDLE_IDENTIFIER = com.example.demo.widget;
                CODE_SIGN_ENTITLEMENTS = Sources/DemoWidget/DemoWidget.entitlements;
            };
        };
        CL_WIDGET = { isa = XCConfigurationList; buildConfigurations = (CFG_WIDGET_REL); defaultConfigurationName = Release; };

        TGT_APP = {
            isa = PBXNativeTarget;
            name = DemoApp;
            productType = "com.apple.product-type.application";
            productReference = PR_APP;
            buildConfigurationList = CL_APP;
            dependencies = (DEP_CLI, DEP_HELPER, DEP_WIDGET);
            buildPhases = (PH_APP_SRC, PH_APP_RES, PH_COPY_HELPERS, PH_COPY_DAEMON_BIN, PH_COPY_DAEMON_PLIST, PH_COPY_PLUGINS);
        };
        TGT_CLI = {
            isa = PBXNativeTarget;
            name = "demo-cli";
            productType = "com.apple.product-type.tool";
            productReference = PR_CLI;
            buildConfigurationList = CL_CLI;
            dependencies = ();
            buildPhases = (PH_CLI_SRC);
        };
        TGT_HELPER = {
            isa = PBXNativeTarget;
            name = "demo-helper";
            productType = "com.apple.product-type.tool";
            productReference = PR_HELPER;
            buildConfigurationList = CL_HELPER;
            dependencies = ();
            buildPhases = (PH_HELPER_SRC);
        };
        TGT_WIDGET = {
            isa = PBXNativeTarget;
            name = DemoWidget;
            productType = "com.apple.product-type.app-extension";
            productReference = PR_WIDGET;
            buildConfigurationList = CL_WIDGET;
            dependencies = ();
            buildPhases = (PH_WIDGET_SRC);
        };
    };
    rootObject = PROJ01;
}
"""
    (xproj / "project.pbxproj").write_text(pbxproj, encoding="utf-8")

    compile_calls: list[dict[str, Any]] = []

    def _fake_compile(**kwargs: Any) -> Path:
        compile_calls.append(kwargs)
        out_p = Path(kwargs["output_bin"])
        out_p.parent.mkdir(parents=True, exist_ok=True)
        sl_arch = kwargs.get("arch", "arm64")
        cputype = va.CPU_TYPE_X86_64 if sl_arch == "x86_64" else va.CPU_TYPE_ARM64
        emb_plist_bytes: bytes | None = None
        extra_ld = list(kwargs.get("extra_linker_flags") or [])
        if "-sectcreate" in extra_ld:
            idx = extra_ld.index("-sectcreate")
            emb_plist_bytes = Path(extra_ld[idx + 3]).read_bytes()
        out_p.write_bytes(_build_synthetic_macho64(cputype=cputype, embedded_info_plist=emb_plist_bytes))
        return out_p

    def _fake_fuse(slice_a: Path, slice_b: Path, output_bin: Path) -> Path:
        output_bin.parent.mkdir(parents=True, exist_ok=True)
        output_bin.write_bytes(_build_synthetic_universal2(slice_a.read_bytes(), slice_b.read_bytes()))
        return output_bin

    captured_pkg_kwargs: dict[str, Any] = {}

    def _fake_package_macos(**kwargs: Any) -> dict[str, str]:
        captured_pkg_kwargs.update(kwargs)
        return {
            "app-path": str(tmp_path / "out" / "DemoApp.app"),
            "dmg-universal-path": str(tmp_path / "out" / "DemoApp.dmg"),
        }

    from src import swiftpm_dep_builder as spm_mod

    monkeypatch.setattr(
        spm_mod,
        "build_xcodeproj_swiftpm_dependencies",
        lambda **_kw: spm_mod.SpmBuildArtifacts(),
    )
    monkeypatch.setattr(xb, "_compile_mixed_and_swift", _fake_compile)
    monkeypatch.setattr(xb, "_fuse_macho_universal", _fake_fuse)
    monkeypatch.setattr(xb, "which_linux_tool", lambda _name: None)
    monkeypatch.setattr(pkg, "package_macos", _fake_package_macos)

    res = xb.build_xcodeproj(
        project_path=str(xproj),
        target="DemoApp",
        platform="macos",
        arch="universal",
        output_dir=str(tmp_path / "out"),
        work_dir=tmp_path / "work",
    )
    assert res["dmg-path"].endswith("DemoApp.dmg")

    # 1. Verify tools compiled as standalone executables (never static libs) and never linked into DemoApp
    cli_calls = [c for c in compile_calls if c["module_name"] == "demo"]
    helper_calls = [c for c in compile_calls if c["module_name"] == "demo-helper"]
    app_calls = [c for c in compile_calls if c["module_name"] == "DemoApp"]
    assert len(cli_calls) == 2
    assert len(helper_calls) == 2
    assert len(app_calls) == 2
    assert all(c.get("emit_static_lib") is False for c in cli_calls + helper_calls)
    for ac in app_calls:
        assert not ac.get("extra_link_inputs"), f"Tool binaries must never be linked into main app: {ac}"

    # 2. Verify demo-helper received expanded embedded Info.plist via -sectcreate
    for hc in helper_calls:
        extra_ld = hc.get("extra_linker_flags") or []
        assert extra_ld[:3] == ["-sectcreate", "__TEXT", "__info_plist"]
        emb_plist = Path(extra_ld[3])
        assert emb_plist.is_file()
        parsed_emb = plistlib.loads(emb_plist.read_bytes())
        assert parsed_emb["CFBundleIdentifier"] == "com.example.demo.helper"
        assert parsed_emb["CFBundleName"] == "demo-helper"
        assert parsed_emb["CFBundleShortVersionString"] == "2.1.0"
        assert parsed_emb["CFBundleVersion"] == "42"

    # 3. Verify bundle_root_overlay_dir staged tools, LaunchDaemon plist, and deduplicated .appex
    overlay = Path(captured_pkg_kwargs["bundle_root_overlay_dir"])
    cli_staged = overlay / "Contents" / "Helpers" / "demo"
    helper_staged = overlay / "Contents" / "MacOS" / "demo-helper"
    daemon_plist = overlay / "Contents" / "Library" / "LaunchDaemons" / "com.example.demo.helper.plist"
    widget_staged = overlay / "Contents" / "PlugIns" / "DemoWidget.appex"
    assert cli_staged.is_file()
    assert cli_staged.read_bytes()[:4] == b"\xca\xfe\xba\xbe"  # Universal2
    assert helper_staged.is_file()
    if os.name != "nt":
        assert bool(cli_staged.stat().st_mode & 0o111)
        assert bool(helper_staged.stat().st_mode & 0o111)
    assert pkg._extract_macho_embedded_info_plist_bundle_id(helper_staged) == "com.example.demo.helper"
    assert daemon_plist.is_file()
    assert (widget_staged / "Contents" / "Info.plist").is_file()
    assert (widget_staged / "Contents" / "Resources" / "Metadata.appintents" / "extract.actionsdata").is_file()

    # 4. Verify resources_dir preserved non-flattened .lproj hierarchy AND main AppIntents metadata
    res_dir = Path(captured_pkg_kwargs["resources_dir"])
    assert (res_dir / "en.lproj" / "Localizable.strings").is_file()
    assert (res_dir / "de.lproj" / "Localizable.strings").is_file()
    assert (res_dir / "Metadata.appintents" / "version.json").is_file()
    assert (res_dir / "Metadata.appintents" / "extract.actionsdata").is_file()

    # 5. Verify isolated sanitized entitlements for main app vs widget extension (TeamIdentifierPrefix expanded)
    main_ent_path = Path(captured_pkg_kwargs["signing_cfg"].entitlements_path)
    main_ent = plistlib.loads(main_ent_path.read_bytes())
    assert main_ent["com.apple.security.app-sandbox"] is False
    assert main_ent["com.apple.security.application-groups"] == ["com.example.demo"]

    ext_ent_map = captured_pkg_kwargs["extension_entitlements"]
    assert "DemoWidget.appex" in ext_ent_map
    widget_ent = plistlib.loads(Path(ext_ent_map["DemoWidget.appex"]).read_bytes())
    assert widget_ent["com.apple.security.app-sandbox"] is True
    assert widget_ent["com.apple.security.application-groups"] == ["com.example.demo"]


def test_package_macos_overlay_entitlement_isolation_and_bare_macho_identifier(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    arm_bin = tmp_path / "DemoApp-arm64"
    arm_bin.write_bytes(_build_synthetic_macho64(cputype=va.CPU_TYPE_ARM64))

    main_ent = tmp_path / "main.entitlements"
    main_ent.write_bytes(
        plistlib.dumps({"com.apple.security.app-sandbox": False}, fmt=plistlib.FMT_XML, sort_keys=True)
    )
    widget_ent = tmp_path / "widget.entitlements"
    widget_ent.write_bytes(
        plistlib.dumps({"com.apple.security.app-sandbox": True}, fmt=plistlib.FMT_XML, sort_keys=True)
    )

    overlay = tmp_path / "overlay"
    (overlay / "Contents" / "Helpers").mkdir(parents=True)
    (overlay / "Contents" / "MacOS").mkdir(parents=True)
    (overlay / "Contents" / "Library" / "LaunchDaemons").mkdir(parents=True)
    (overlay / "Contents" / "PlugIns" / "DemoWidget.appex" / "Contents" / "MacOS").mkdir(parents=True)
    (overlay / "Contents" / "PlugIns" / "Unlisted.appex" / "Contents" / "MacOS").mkdir(parents=True)

    (overlay / "Contents" / "Helpers" / "demo").write_bytes(_build_synthetic_macho64())
    helper_info = plistlib.dumps(
        {"CFBundleIdentifier": "com.example.demo.helper"},
        fmt=plistlib.FMT_XML,
        sort_keys=True,
    )
    (overlay / "Contents" / "MacOS" / "demo-helper").write_bytes(
        _build_synthetic_macho64(embedded_info_plist=helper_info)
    )
    (overlay / "Contents" / "Library" / "LaunchDaemons" / "com.example.demo.helper.plist").write_bytes(
        plistlib.dumps({"Label": "com.example.demo.helper"}, fmt=plistlib.FMT_XML)
    )

    for ext_name, ext_bid in (("DemoWidget", "com.example.demo.widget"), ("Unlisted", "com.example.demo.unlisted")):
        ext_root = overlay / "Contents" / "PlugIns" / f"{ext_name}.appex"
        (ext_root / "Contents" / "MacOS" / ext_name).write_bytes(_build_synthetic_macho64())
        (ext_root / "Contents" / "Info.plist").write_bytes(
            plistlib.dumps(
                {
                    "CFBundleExecutable": ext_name,
                    "CFBundleIdentifier": ext_bid,
                    "CFBundlePackageType": "XPC!",
                },
                fmt=plistlib.FMT_XML,
                sort_keys=True,
            )
        )

    # 1. Pure Rust ad-hoc signing path via package_macos()
    rust_calls: list[dict[str, Any]] = []

    def _fake_rust_codesign(target: Path, **kwargs: Any) -> dict[str, Any]:
        rust_calls.append({"target": target.name, "is_dir": target.is_dir(), **kwargs})
        return {"ok": True}

    from src import rust_core as rc_mod

    monkeypatch.setattr(rc_mod, "run_rust_codesign_adhoc", _fake_rust_codesign)
    monkeypatch.setattr(pkg, "verify_app_bundle", lambda *_a, **_kw: {"ok": True})
    monkeypatch.setattr(va, "verify_entitlements_slot", lambda *_a, **_kw: {"ok": True})
    monkeypatch.setattr(pkg, "create_dmg", lambda _app, out, **_kw: (out.write_bytes(b"dmg"), out)[1])

    out_dir = tmp_path / "pkg-out"
    res = pkg.package_macos(
        app_name="DemoApp",
        bundle_id="com.example.demo",
        arm64_binary=str(arm_bin),
        bundle_root_overlay_dir=str(overlay),
        extension_entitlements={"DemoWidget.appex": widget_ent},
        strip_symbols=False,
        check_linkage=False,
        signing_cfg=pkg.SigningConfig(identity="adhoc", entitlements_path=str(main_ent)),
        output_dir=str(out_dir),
        build_dmg=False,
    )

    built_app = Path(res["app-path"])
    assert (built_app / "Contents" / "Helpers" / "demo").is_file()
    assert (built_app / "Contents" / "MacOS" / "demo-helper").is_file()
    assert (built_app / "Contents" / "Library" / "LaunchDaemons" / "com.example.demo.helper.plist").is_file()
    assert (built_app / "Contents" / "PlugIns" / "DemoWidget.appex" / "Contents" / "Info.plist").is_file()

    by_target = {c["target"]: c for c in rust_calls}
    assert by_target["DemoApp.app"]["entitlements_xml_file"] == str(main_ent.resolve())
    assert by_target["DemoWidget.appex"]["entitlements_xml_file"] == str(widget_ent.resolve())
    assert by_target["Unlisted.appex"]["entitlements_xml_file"] == ""
    assert by_target["demo-helper"]["identifier"] == "com.example.demo.helper"
    assert by_target["demo-helper"]["entitlements_xml_file"] == ""
    assert by_target["demo"]["identifier"] == ""
    assert by_target["demo"]["entitlements_xml_file"] == ""

    # 2. rcodesign fallback path (when rust_codesign returns None) verifies --binary-identifier & entitlement isolation
    rcodesign_cmds: list[list[str]] = []
    monkeypatch.setattr(rc_mod, "run_rust_codesign_adhoc", lambda *_a, **_kw: None)
    monkeypatch.setattr(pkg, "_resolve_rcodesign_tool", lambda: "/fake/bin/rcodesign")
    monkeypatch.setattr(pkg, "run_cmd", lambda cmd, **_kw: rcodesign_cmds.append(list(cmd)))

    pkg.sign_app_bundle(
        built_app,
        pkg.SigningConfig(identity="adhoc", entitlements_path=str(main_ent)),
        tmp_path / "sign-work",
        extension_entitlements={"DemoWidget.appex": widget_ent},
    )

    cmd_by_target = {Path(cmd[-1]).name: cmd for cmd in rcodesign_cmds}
    assert "--entitlements-xml-file" in cmd_by_target["DemoApp.app"]
    assert str(main_ent.resolve()) in " ".join(cmd_by_target["DemoApp.app"])
    assert "--entitlements-xml-file" in cmd_by_target["DemoWidget.appex"]
    assert str(widget_ent.resolve()) in " ".join(cmd_by_target["DemoWidget.appex"])
    assert "--entitlements-xml-file" not in cmd_by_target["Unlisted.appex"]
    assert "--binary-identifier" in cmd_by_target["demo-helper"]
    bi_idx = cmd_by_target["demo-helper"].index("--binary-identifier")
    assert cmd_by_target["demo-helper"][bi_idx + 1] == "com.example.demo.helper"
    assert "--binary-identifier" not in cmd_by_target["demo"]

    # 3. Verify Electron auto-V8-JIT fallback still attaches to Electron main & nested helper .app when no main entitlements given
    elec_app = tmp_path / "Elec.app"
    (elec_app / "Contents" / "MacOS").mkdir(parents=True)
    (elec_app / "Contents" / "Frameworks" / "Electron Framework.framework").mkdir(parents=True)
    (elec_app / "Contents" / "Frameworks" / "Elec Helper.app" / "Contents" / "MacOS").mkdir(parents=True)
    (elec_app / "Contents" / "MacOS" / "Elec").write_bytes(_build_synthetic_macho64())
    (elec_app / "Contents" / "Info.plist").write_bytes(
        plistlib.dumps({"CFBundleExecutable": "Elec", "CFBundleIdentifier": "com.example.elec"}, fmt=plistlib.FMT_XML)
    )
    (elec_app / "Contents" / "Frameworks" / "Elec Helper.app" / "Contents" / "MacOS" / "Elec Helper").write_bytes(
        _build_synthetic_macho64()
    )
    (elec_app / "Contents" / "Frameworks" / "Elec Helper.app" / "Contents" / "Info.plist").write_bytes(
        plistlib.dumps(
            {"CFBundleExecutable": "Elec Helper", "CFBundleIdentifier": "com.example.elec.helper"},
            fmt=plistlib.FMT_XML,
        )
    )

    elec_cmds: list[list[str]] = []
    monkeypatch.setattr(pkg, "run_cmd", lambda cmd, **_kw: elec_cmds.append(list(cmd)))
    pkg.sign_app_bundle(elec_app, pkg.SigningConfig(identity="adhoc"), tmp_path / "elec-work")
    elec_by_target = {Path(cmd[-1]).name: cmd for cmd in elec_cmds}
    assert "--entitlements-xml-file" in elec_by_target["Elec.app"]
    assert "electron-v8-jit.entitlements" in " ".join(elec_by_target["Elec.app"])
    assert "--entitlements-xml-file" in elec_by_target["Elec Helper.app"]
    assert "electron-v8-jit.entitlements" in " ".join(elec_by_target["Elec Helper.app"])
