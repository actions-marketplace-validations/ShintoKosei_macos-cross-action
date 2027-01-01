// SPDX-License-Identifier: Apache-2.0
//! End-to-end CLI and `argv[0]` multicall integration tests for `apple-cross-core`.

use apple_cross_core::cache_gc::{lock_exclusive, unlock_file};
use serde_json::{json, Value};
use std::fs::{self, File, OpenOptions};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::thread;
use std::time::{Duration, SystemTime};

fn bin_path() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_apple-cross-core"))
}

/// Stage an `argv[0]` alias of the compiled `apple-cross-core` test binary without
/// triggering Linux multithreaded `fork()` + `fs::copy()` `ETXTBSY` races:
/// on Unix prefer `hard_link` (never opens `dst` writable), falling back to `copy`.
fn stage_test_alias_binary(src: &Path, dst: &Path) {
    #[cfg(unix)]
    {
        if fs::hard_link(src, dst).is_ok() {
            return;
        }
    }
    fs::copy(src, dst).unwrap();
}

/// Execute `cmd.output()` with short backoff retry on Linux `ETXTBSY`
/// (`ExecutableFileBusy` / errno 26) in case a cross-device copy collided with
/// a concurrent `fork()` in another test thread.
fn run_command_retry_etxtbsy(cmd: &mut Command) -> Output {
    for attempt in 0..30 {
        match cmd.output() {
            Ok(out) => return out,
            Err(e)
                if (e.kind() == ErrorKind::ExecutableFileBusy || e.raw_os_error() == Some(26))
                    && attempt < 29 =>
            {
                thread::sleep(Duration::from_millis(15));
            }
            Err(e) => panic!("failed spawning test command {cmd:?}: {e}"),
        }
    }
    unreachable!()
}

fn make_tmp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "apple-cross-cli-int-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn cli_version_reports_schema_40_and_all_subcommands() {
    let out = Command::new(bin_path()).arg("version").output().unwrap();
    assert!(out.status.success());
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(v["name"], "apple-cross-core");
    assert_eq!(v["version"], "2.1.0");
    assert_eq!(v["schema_version"], 40);
    let subs: Vec<&str> = v["subcommands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap())
        .collect();
    for expected in [
        "synth-sdks",
        "driver",
        "macho-align",
        "macho-verify",
        "udzo-compress",
        "cache-gc",
        "entitlements-sanitize",
        "certs-inspect",
        "fetch-clt-range",
        "doctor",
        "framework-symlinks",
        "zip-pack",
        "codesign",
        "codesign-adhoc",
        "asc-jwt",
        "plan-pch",
        "dmg-pack",
        "bundle-pipeline",
        "gpu-probe",
        "gpu-bench",
        "gpu-compile",
        "gpu-swift-scan",
        "gpu-mega-compile",
        "gpu-hybrid-compile",
        "gpu-prelink",
        "gpu-build-project",
        "gpu-daemon",
        "shader-compile",
        "shader-matrix",
    ] {
        assert!(subs.contains(&expected), "missing subcommand {expected}");
    }
    assert_eq!(subs.len(), 29);
}

#[test]
fn cli_argv0_multicall_dispatches_via_shared_drivers_json() {
    let tmp = make_tmp_dir("multicall");
    let exe_suffix = if cfg!(windows) { ".exe" } else { "" };

    let clang_alias = tmp.join(format!("ios-arm64-clang{exe_suffix}"));
    let ld_alias = tmp.join(format!("ld64.lld{exe_suffix}"));
    stage_test_alias_binary(&bin_path(), &clang_alias);
    stage_test_alias_binary(&bin_path(), &ld_alias);

    let sdk_dir = tmp.join("iPhoneOS.sdk");
    fs::create_dir_all(sdk_dir.join("usr/lib")).unwrap();
    fs::create_dir_all(sdk_dir.join("System/Library/Frameworks")).unwrap();

    let drivers_json = json!({
        "ios-arm64-clang": {
            "mode": "ios-clang",
            "arch": "arm64",
            "is_cxx": false,
            "is_sim": false,
            "llvm_sys": "ios",
            "sdk_path": sdk_dir.to_string_lossy(),
            "deployment_target": "16.0",
            "compiler_path": "/fake/bin/clang"
        },
        "ld64.lld": {
            "mode": "ld64-wrapper",
            "linker_path": "/fake/bin/real-ld64.lld",
            "iphoneos_sdk": sdk_dir.to_string_lossy()
        }
    });
    fs::write(
        tmp.join(".apple-cross-drivers.json"),
        serde_json::to_string_pretty(&drivers_json).unwrap(),
    )
    .unwrap();

    // 1. Invoke copied ios-arm64-clang directly (argv[0] multicall!)
    let mut cc_cmd = Command::new(&clang_alias);
    cc_cmd
        .env("APPLE_CROSS_DRIVER_DRY_RUN", "1")
        .args(["-c", "main.c", "-o", "main.o"]);
    let out_cc = run_command_retry_etxtbsy(&mut cc_cmd);
    assert!(
        out_cc.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out_cc.stderr)
    );
    let cc_json: Value = serde_json::from_slice(&out_cc.stdout).unwrap();
    assert_eq!(cc_json["stem"], "ios-arm64-clang");
    assert_eq!(cc_json["program"], "/fake/bin/clang");
    let cc_args: Vec<&str> = cc_json["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(cc_args.contains(&"arm64-apple-ios16.0"));
    assert!(cc_args.contains(&"-isysroot"));

    // 2. Invoke copied ld64.lld directly with ApplicationServices (F25 remap!)
    let mut ld_cmd = Command::new(&ld_alias);
    ld_cmd.env("APPLE_CROSS_DRIVER_DRY_RUN", "1").args([
        "-arch",
        "arm64",
        "-platform_version",
        "ios",
        "16.0",
        "18.0",
        "-framework",
        "ApplicationServices",
        "-framework",
        "Cocoa",
        "main.o",
    ]);
    let out_ld = run_command_retry_etxtbsy(&mut ld_cmd);
    assert!(
        out_ld.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out_ld.stderr)
    );
    let ld_json: Value = serde_json::from_slice(&out_ld.stdout).unwrap();
    assert_eq!(ld_json["program"], "/fake/bin/real-ld64.lld");
    let ld_args: Vec<&str> = ld_json["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(!ld_args.contains(&"ApplicationServices"));
    assert!(!ld_args.contains(&"Cocoa"));
    assert!(ld_args.contains(&"CoreGraphics"));
    assert!(ld_args.contains(&"CoreText"));
    assert!(ld_args.contains(&"ImageIO"));
    assert!(ld_args.contains(&"-dead_strip_dylibs"));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_platform_suffixed_core_stem_runs_cli_not_driver() {
    let tmp = make_tmp_dir("platform-stem");
    let exe_suffix = if cfg!(windows) { ".exe" } else { "" };
    let ios_named = tmp.join(format!("apple-cross-core-ios-arm64{exe_suffix}"));
    stage_test_alias_binary(&bin_path(), &ios_named);

    let mut ver_cmd = Command::new(&ios_named);
    ver_cmd.arg("version");
    let out = run_command_retry_etxtbsy(&mut ver_cmd);
    assert!(
        out.status.success(),
        "platform-suffixed core stem must not enter multicall driver; stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(v["version"], "2.1.0");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_udzo_compress_and_cache_gc_and_synth_sdks() {
    let tmp = make_tmp_dir("subcmds");

    // 1. udzo-compress CLI
    let raw_img = tmp.join("disk.iso");
    let mut raw = vec![0u8; 20 * 2048];
    raw.extend((0..16384).map(|i| ((i * 13) & 0xFF) as u8));
    fs::write(&raw_img, &raw).unwrap();
    let dmg_out = tmp.join("out.dmg");
    let u_out = Command::new(bin_path())
        .args([
            "udzo-compress",
            "--input",
            raw_img.to_str().unwrap(),
            "--output",
            dmg_out.to_str().unwrap(),
            "--volume-name",
            "TestVol",
        ])
        .output()
        .unwrap();
    assert!(u_out.status.success());
    let uv: Value = serde_json::from_slice(&u_out.stdout).unwrap();
    assert_eq!(uv["ok"], true);
    assert_eq!(uv["zero_chunks"], 1);
    assert_eq!(uv["zlib_chunks"], 1);
    assert_eq!(uv["output_sha256"].as_str().unwrap().len(), 64);

    // 2. cache-gc CLI
    let cache = tmp.join("shared-spm");
    fs::create_dir_all(cache.join("old-pkg")).unwrap();
    fs::write(cache.join("old-pkg/lib.a"), vec![1u8; 5000]).unwrap();
    let old_marker = File::create(cache.join("old-pkg/.last_used")).unwrap();
    let _ = old_marker.set_modified(SystemTime::now() - Duration::from_secs(10 * 86400));

    fs::create_dir_all(cache.join("active-pkg")).unwrap();
    fs::write(cache.join("active-pkg/lib.a"), vec![2u8; 5000]).unwrap();
    let active_marker = File::create(cache.join("active-pkg/.last_used")).unwrap();
    let _ = active_marker.set_modified(SystemTime::now() - Duration::from_secs(10 * 86400));
    let lock_fh = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(cache.join("active-pkg.lock"))
        .unwrap();
    lock_exclusive(&lock_fh).unwrap();

    let gc_out = Command::new(bin_path())
        .args([
            "cache-gc",
            "--cache-dir",
            cache.to_str().unwrap(),
            "--max-size-gib",
            "20",
            "--max-unused-days",
            "7",
        ])
        .output()
        .unwrap();
    assert!(gc_out.status.success());
    let gcv: Value = serde_json::from_slice(&gc_out.stdout).unwrap();
    assert_eq!(gcv["ok"], true);
    assert_eq!(gcv["evicted_units"], 1);
    assert_eq!(gcv["skipped_locked_units"], 1);
    assert_eq!(gcv["reclaimed_bytes"], 5000);
    assert!(!cache.join("old-pkg").exists());
    assert!(cache.join("active-pkg").exists());
    let _ = unlock_file(&lock_fh);
    drop(lock_fh);

    // 3. synth-sdks CLI (single platform check)
    let mac = tmp.join("MacOSX15.2.sdk");
    fs::create_dir_all(mac.join("usr/include")).unwrap();
    fs::create_dir_all(mac.join("System/Library/Frameworks/Foundation.framework/Headers")).unwrap();
    fs::write(mac.join("SDKSettings.json"), r#"{"Version":"15.2"}"#).unwrap();
    fs::write(
        mac.join("System/Library/Frameworks/Foundation.framework/Foundation.tbd"),
        "--- !tapi-tbd\ntbd-version: 4\ntargets: [ arm64-macos ]\n...\n",
    )
    .unwrap();
    let synth_out_root = tmp.join("sdks");
    let s_out = Command::new(bin_path())
        .args([
            "synth-sdks",
            "--macos-sdk",
            mac.to_str().unwrap(),
            "--output-dir",
            synth_out_root.to_str().unwrap(),
            "--platforms",
            "iphoneos,iphonesimulator",
            "--flat",
        ])
        .output()
        .unwrap();
    assert!(s_out.status.success());
    let sv: Value = serde_json::from_slice(&s_out.stdout).unwrap();
    assert_eq!(sv["ok"], true);
    assert_eq!(sv["schema_version"], 40);
    assert!(synth_out_root.join("iPhoneOS.sdk/SDKSettings.json").is_file());
    assert!(synth_out_root
        .join("iPhoneSimulator.sdk/SDKSettings.json")
        .is_file());

    // Verify 100% pure LF in generated .tbd and zero symlinks/reparse points in --flat output
    let found_tbd = synth_out_root
        .join("iPhoneOS.sdk/System/Library/Frameworks/Foundation.framework/Foundation.tbd");
    let tbd_bytes = fs::read(&found_tbd).unwrap();
    assert!(!tbd_bytes.contains(&b'\r'), "generated .tbd must be pure LF");
    fn assert_no_reparse_points(dir: &std::path::Path) {
        for ent in fs::read_dir(dir).unwrap() {
            let ent = ent.unwrap();
            let p = ent.path();
            let meta = fs::symlink_metadata(&p).unwrap();
            assert!(!meta.file_type().is_symlink(), "unexpected symlink: {}", p.display());
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
                assert_eq!(
                    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT,
                    0,
                    "unexpected NTFS ReparsePoint: {}",
                    p.display()
                );
            }
            if meta.is_dir() {
                assert_no_reparse_points(&p);
            }
        }
    }
    assert_no_reparse_points(&synth_out_root);

    let _ = fs::remove_dir_all(&tmp);
}

fn build_cli_test_macho64(
    platform: u32,
    stroff_misalign: usize,
    dylibs: &[&str],
) -> Vec<u8> {
    let page_sz = 0x4000u64;
    let linkedit_off = 0x2000usize;
    let mut cur = linkedit_off;
    let mut blobs: Vec<(usize, Vec<u8>)> = Vec::new();

    let sym_off = cur;
    blobs.push((cur, vec![0u8; 16]));
    cur += 16;

    while (cur % 8) != (stroff_misalign % 8) {
        cur += 1;
    }
    let str_blob = b"\x00_main\x00".to_vec();
    let str_off = cur;
    let str_sz = str_blob.len();
    blobs.push((cur, str_blob));
    cur += str_sz;

    if cur % 16 != 0 {
        cur += 16 - (cur % 16);
    }
    let mut cd = Vec::new();
    cd.extend_from_slice(&0xFADE_0C02u32.to_be_bytes());
    cd.extend_from_slice(&44u32.to_be_bytes());
    cd.resize(44, 0);
    let sb_len = (12 + 8 + cd.len()) as u32;
    let mut sb = Vec::new();
    sb.extend_from_slice(&0xFADE_0CC0u32.to_be_bytes());
    sb.extend_from_slice(&sb_len.to_be_bytes());
    sb.extend_from_slice(&1u32.to_be_bytes());
    sb.extend_from_slice(&0u32.to_be_bytes());
    sb.extend_from_slice(&20u32.to_be_bytes());
    sb.extend_from_slice(&cd);
    let cs_off = cur;
    let cs_sz = sb.len();
    blobs.push((cur, sb));
    cur += cs_sz;

    let le_filesz = (cur - linkedit_off) as u64;
    let le_vmsz = le_filesz.div_ceil(page_sz) * page_sz;

    let mut cmds: Vec<Vec<u8>> = Vec::new();
    // __TEXT
    let mut c_text = vec![0u8; 72];
    c_text[0..4].copy_from_slice(&0x19u32.to_le_bytes());
    c_text[4..8].copy_from_slice(&72u32.to_le_bytes());
    c_text[8..14].copy_from_slice(b"__TEXT");
    c_text[24..32].copy_from_slice(&0x1_0000_0000u64.to_le_bytes());
    c_text[32..40].copy_from_slice(&page_sz.to_le_bytes());
    c_text[48..56].copy_from_slice(&(linkedit_off as u64).to_le_bytes());
    cmds.push(c_text);

    // __LINKEDIT
    let mut c_le = vec![0u8; 72];
    c_le[0..4].copy_from_slice(&0x19u32.to_le_bytes());
    c_le[4..8].copy_from_slice(&72u32.to_le_bytes());
    c_le[8..18].copy_from_slice(b"__LINKEDIT");
    c_le[24..32].copy_from_slice(&(0x1_0000_0000u64 + page_sz).to_le_bytes());
    c_le[32..40].copy_from_slice(&le_vmsz.to_le_bytes());
    c_le[40..48].copy_from_slice(&(linkedit_off as u64).to_le_bytes());
    c_le[48..56].copy_from_slice(&le_filesz.to_le_bytes());
    cmds.push(c_le);

    // LC_BUILD_VERSION
    let mut c_bv = vec![0u8; 24];
    c_bv[0..4].copy_from_slice(&0x32u32.to_le_bytes());
    c_bv[4..8].copy_from_slice(&24u32.to_le_bytes());
    c_bv[8..12].copy_from_slice(&platform.to_le_bytes());
    c_bv[12..16].copy_from_slice(&0x0010_0000u32.to_le_bytes());
    c_bv[16..20].copy_from_slice(&0x0012_0000u32.to_le_bytes());
    cmds.push(c_bv);

    // LC_SYMTAB
    let mut c_sym = vec![0u8; 24];
    c_sym[0..4].copy_from_slice(&0x02u32.to_le_bytes());
    c_sym[4..8].copy_from_slice(&24u32.to_le_bytes());
    c_sym[8..12].copy_from_slice(&(sym_off as u32).to_le_bytes());
    c_sym[12..16].copy_from_slice(&1u32.to_le_bytes());
    c_sym[16..20].copy_from_slice(&(str_off as u32).to_le_bytes());
    c_sym[20..24].copy_from_slice(&(str_sz as u32).to_le_bytes());
    cmds.push(c_sym);

    // LC_CODE_SIGNATURE
    let mut c_cs = vec![0u8; 16];
    c_cs[0..4].copy_from_slice(&0x1Du32.to_le_bytes());
    c_cs[4..8].copy_from_slice(&16u32.to_le_bytes());
    c_cs[8..12].copy_from_slice(&(cs_off as u32).to_le_bytes());
    c_cs[12..16].copy_from_slice(&(cs_sz as u32).to_le_bytes());
    cmds.push(c_cs);

    for dl in dylibs {
        let nb = dl.as_bytes();
        let csz = (24 + nb.len() + 1).div_ceil(8) * 8;
        let mut c_dl = vec![0u8; csz];
        c_dl[0..4].copy_from_slice(&0x0Cu32.to_le_bytes());
        c_dl[4..8].copy_from_slice(&(csz as u32).to_le_bytes());
        c_dl[8..12].copy_from_slice(&24u32.to_le_bytes());
        c_dl[24..24 + nb.len()].copy_from_slice(nb);
        cmds.push(c_dl);
    }

    let mut all_cmds = Vec::new();
    for c in &cmds {
        all_cmds.extend_from_slice(c);
    }
    let mut buf = vec![0u8; cur];
    buf[0..4].copy_from_slice(&0xFEED_FACFu32.to_le_bytes());
    buf[4..8].copy_from_slice(&0x0100_000Cu32.to_le_bytes()); // arm64
    buf[12..16].copy_from_slice(&0x2u32.to_le_bytes()); // MH_EXECUTE
    buf[16..20].copy_from_slice(&(cmds.len() as u32).to_le_bytes());
    buf[20..24].copy_from_slice(&(all_cmds.len() as u32).to_le_bytes());
    buf[32..32 + all_cmds.len()].copy_from_slice(&all_cmds);
    for (off, blob) in blobs {
        buf[off..off + blob.len()].copy_from_slice(&blob);
    }
    buf
}

#[test]
fn cli_macho_align_and_verify_f24_and_f25() {
    let tmp = make_tmp_dir("macho-cli");

    // 1. Misaligned iOS binary -> verify fails -> align --check-only reports 1 -> align repairs -> verify passes
    let ios_bin = tmp.join("IosDemo");
    fs::write(
        &ios_bin,
        build_cli_test_macho64(2, 4, &["/System/Library/Frameworks/UIKit.framework/UIKit"]),
    )
    .unwrap();

    let v_fail = Command::new(bin_path())
        .args([
            "macho-verify",
            ios_bin.to_str().unwrap(),
            "--arch",
            "arm64",
            "--platform",
            "ios",
            "--require-codesign",
            "--strict-codesign",
            "--check-linkage",
        ])
        .output()
        .unwrap();
    assert!(!v_fail.status.success());
    let vf_json: Value = serde_json::from_slice(&v_fail.stdout).unwrap();
    assert_eq!(vf_json["ok"], false);
    assert!(vf_json["errors"][0]
        .as_str()
        .unwrap()
        .contains("mis-aligned LINKEDIT string pool"));

    let check_out = Command::new(bin_path())
        .args(["macho-align", "--check-only", ios_bin.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(check_out.status.success());
    let ck_json: Value = serde_json::from_slice(&check_out.stdout).unwrap();
    assert_eq!(ck_json["ok"], true);
    assert_eq!(ck_json["aligned_count"], 1);

    let align_out = Command::new(bin_path())
        .args(["macho-align", ios_bin.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(align_out.status.success());
    let al_json: Value = serde_json::from_slice(&align_out.stdout).unwrap();
    assert_eq!(al_json["ok"], true);
    assert_eq!(al_json["aligned_count"], 1);

    let v_ok = Command::new(bin_path())
        .args([
            "macho-verify",
            ios_bin.to_str().unwrap(),
            "--arch",
            "arm64",
            "--platform",
            "ios",
            "--require-codesign",
            "--strict-codesign",
            "--check-linkage",
        ])
        .output()
        .unwrap();
    assert!(
        v_ok.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&v_ok.stderr)
    );
    let vo_json: Value = serde_json::from_slice(&v_ok.stdout).unwrap();
    assert_eq!(vo_json["ok"], true);
    assert_eq!(vo_json["files"][0]["slices"][0]["stroff_aligned"], true);
    assert_eq!(vo_json["files"][0]["signed"], true);

    // 2. F25 rejection on iOS linking ApplicationServices.framework
    let f25_bin = tmp.join("IosBadF25");
    fs::write(
        &f25_bin,
        build_cli_test_macho64(
            2,
            0,
            &["/System/Library/Frameworks/ApplicationServices.framework/ApplicationServices"],
        ),
    )
    .unwrap();
    let v_f25 = Command::new(bin_path())
        .args([
            "macho-verify",
            f25_bin.to_str().unwrap(),
            "--platform",
            "ios",
            "--check-linkage",
        ])
        .output()
        .unwrap();
    assert!(!v_f25.status.success());
    let f25_json: Value = serde_json::from_slice(&v_f25.stdout).unwrap();
    assert_eq!(f25_json["ok"], false);
    assert!(f25_json["errors"][0].as_str().unwrap().contains("F25"));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_v200_entitlements_doctor_and_authentic_ui() {
    let tmp = make_tmp_dir("v200-cli");

    // 1. entitlements-sanitize CLI (adhoc mode)
    let raw_ent = tmp.join("raw.entitlements");
    let out_ent = tmp.join("sanitized.entitlements");
    fs::write(
        &raw_ent,
        "<plist version=\"1.0\"><dict>\
         <key>aps-environment</key><string>development</string>\
         <key>com.apple.security.application-groups</key><array><string>group.$(CFBundleIdentifier)</string></array>\
         <key>keychain-access-groups</key><array><string>$(AppIdentifierPrefix)$(PRODUCT_BUNDLE_IDENTIFIER)</string></array>\
         </dict></plist>\n",
    )
    .unwrap();
    let e_out = Command::new(bin_path())
        .args([
            "entitlements-sanitize",
            "--input",
            raw_ent.to_str().unwrap(),
            "--output",
            out_ent.to_str().unwrap(),
            "--mode",
            "adhoc",
            "--bundle-id",
            "io.element.elementx",
        ])
        .output()
        .unwrap();
    assert!(
        e_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&e_out.stderr)
    );
    let ev: Value = serde_json::from_slice(&e_out.stdout).unwrap();
    assert_eq!(ev["ok"], true);
    assert_eq!(ev["application_groups"][0], "group.io.element.elementx");
    assert_eq!(ev["keychain_access_groups"][0], "io.element.elementx");
    assert!(ev["stripped_keys"]
        .as_array()
        .unwrap()
        .iter()
        .any(|k| k == "aps-environment"));

    // 2. doctor CLI with --github-annotations --json
    let proj = tmp.join("proj");
    fs::create_dir_all(proj.join("ios")).unwrap();
    fs::write(proj.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
    fs::write(
        proj.join("ios/Info.plist"),
        "<plist><dict><key>CFBundleIdentifier</key><string>$(PRODUCT_BUNDLE_IDENTIFIER)</string></dict></plist>\n",
    )
    .unwrap();
    let d_out = Command::new(bin_path())
        .args([
            "doctor",
            "--project-dir",
            proj.to_str().unwrap(),
            "--github-annotations",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(d_out.status.success());
    let stdout_txt = String::from_utf8(d_out.stdout).unwrap();
    assert!(stdout_txt.contains("::warning file=ios/Info.plist,line=1::"));
    let last_line = stdout_txt.lines().last().unwrap();
    let dv: Value = serde_json::from_str(last_line).unwrap();
    assert_eq!(dv["ok"], true);
    assert!(dv["warning_count"].as_u64().unwrap() >= 1);

    // 3. macho-verify --require-authentic-ui CLI (rejects tiny UIKit binary when rn stack requested)
    let bin = tmp.join("TinyApp");
    fs::write(
        &bin,
        build_cli_test_macho64(2, 0, &["/System/Library/Frameworks/UIKit.framework/UIKit"]),
    )
    .unwrap();
    let ui_ok = Command::new(bin_path())
        .args([
            "macho-verify",
            bin.to_str().unwrap(),
            "--platform",
            "ios",
            "--require-authentic-ui",
            "--ui-stack",
            "uikit",
        ])
        .output()
        .unwrap();
    assert!(
        ui_ok.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&ui_ok.stderr)
    );
    let uok: Value = serde_json::from_slice(&ui_ok.stdout).unwrap();
    assert_eq!(uok["ok"], true);
    assert_eq!(uok["authentic_ui"]["passed"], true);

    let ui_fail = Command::new(bin_path())
        .args([
            "macho-verify",
            bin.to_str().unwrap(),
            "--platform",
            "ios",
            "--require-authentic-ui",
            "--ui-stack",
            "rn",
            "--min-bytes",
            "6291456",
        ])
        .output()
        .unwrap();
    assert!(!ui_fail.status.success());
    let ufail: Value = serde_json::from_slice(&ui_fail.stdout).unwrap();
    assert_eq!(ufail["ok"], false);
    assert_eq!(ufail["authentic_ui"]["passed"], false);

    // 4. framework-symlinks & zip-pack CLI
    let app_dir = tmp.join("PackDemo.app");
    let fw_ver_a = app_dir.join("Contents/Frameworks/Demo.framework/Versions/A");
    fs::create_dir_all(app_dir.join("Contents/MacOS")).unwrap();
    fs::create_dir_all(fw_ver_a.join("Resources")).unwrap();
    let macho_stub = build_cli_test_macho64(1, 0, &[]);
    fs::write(app_dir.join("Contents/MacOS/PackDemo"), &macho_stub).unwrap();
    fs::write(fw_ver_a.join("Demo"), &macho_stub).unwrap();
    fs::write(fw_ver_a.join("Resources/Info.plist"), "<plist><dict/></plist>\n").unwrap();
    // Flattened duplicate to suppress
    fs::write(app_dir.join("Contents/Frameworks/Demo.framework/Demo"), &macho_stub).unwrap();

    let fs_out = Command::new(bin_path())
        .args(["framework-symlinks", "--root", app_dir.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(fs_out.status.success());
    let fsv: Value = serde_json::from_slice(&fs_out.stdout).unwrap();
    assert_eq!(fsv["ok"], true);
    assert_eq!(fsv["symlinks"].as_array().unwrap().len(), 3);
    assert_eq!(fsv["suppressed_paths"].as_array().unwrap().len(), 1);

    let zip_p = tmp.join("PackDemo.zip");
    let zp_out = Command::new(bin_path())
        .args([
            "zip-pack",
            "--input",
            app_dir.to_str().unwrap(),
            "--output",
            zip_p.to_str().unwrap(),
            "--restore-framework-symlinks",
            "--deterministic",
            "--level",
            "6",
        ])
        .output()
        .unwrap();
    assert!(
        zp_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&zp_out.stderr)
    );
    let zpv: Value = serde_json::from_slice(&zp_out.stdout).unwrap();
    assert_eq!(zpv["ok"], true);
    assert_eq!(zpv["symlinks"], 3);
    assert_eq!(zpv["suppressed"], 1);
    assert!(zip_p.is_file());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_codesign_adhoc_signs_bundle_and_passes_strict_macho_verify() {
    let tmp = make_tmp_dir("codesign-adhoc");

    fn build_unsigned_exec(cputype: u32, filetype: u32) -> Vec<u8> {
        let mut cmds: Vec<u8> = Vec::new();
        let text_sz = 0x4000u64;
        let mut c_text = vec![0u8; 72 + 80];
        c_text[0..4].copy_from_slice(&0x19u32.to_le_bytes());
        c_text[4..8].copy_from_slice(&152u32.to_le_bytes());
        c_text[8..14].copy_from_slice(b"__TEXT");
        c_text[24..32].copy_from_slice(&0x1_0000_0000u64.to_le_bytes());
        c_text[32..40].copy_from_slice(&text_sz.to_le_bytes());
        c_text[48..56].copy_from_slice(&text_sz.to_le_bytes());
        c_text[64..68].copy_from_slice(&1u32.to_le_bytes());
        c_text[72..78].copy_from_slice(b"__text");
        c_text[88..94].copy_from_slice(b"__TEXT");
        c_text[72 + 40..72 + 48].copy_from_slice(&0x100u64.to_le_bytes());
        c_text[72 + 48..72 + 52].copy_from_slice(&0x1000u32.to_le_bytes());
        cmds.extend_from_slice(&c_text);

        let mut c_bv = vec![0u8; 24];
        c_bv[0..4].copy_from_slice(&0x32u32.to_le_bytes());
        c_bv[4..8].copy_from_slice(&24u32.to_le_bytes());
        c_bv[8..12].copy_from_slice(&2u32.to_le_bytes()); // iOS
        c_bv[12..16].copy_from_slice(&0x0010_0000u32.to_le_bytes());
        c_bv[16..20].copy_from_slice(&0x0010_0000u32.to_le_bytes());
        cmds.extend_from_slice(&c_bv);

        let symoff = text_sz as usize;
        let stroff = symoff + 19; // intentionally misaligned for F24 auto-align
        let strtab = b"\x00_main\x00";
        let le_fs = (stroff - symoff) + strtab.len();
        let mut c_le = vec![0u8; 72];
        c_le[0..4].copy_from_slice(&0x19u32.to_le_bytes());
        c_le[4..8].copy_from_slice(&72u32.to_le_bytes());
        c_le[8..18].copy_from_slice(b"__LINKEDIT");
        c_le[24..32].copy_from_slice(&(0x1_0000_0000u64 + text_sz).to_le_bytes());
        c_le[32..40].copy_from_slice(&0x4000u64.to_le_bytes());
        c_le[40..48].copy_from_slice(&text_sz.to_le_bytes());
        c_le[48..56].copy_from_slice(&(le_fs as u64).to_le_bytes());
        cmds.extend_from_slice(&c_le);

        let mut c_sym = vec![0u8; 24];
        c_sym[0..4].copy_from_slice(&0x02u32.to_le_bytes());
        c_sym[4..8].copy_from_slice(&24u32.to_le_bytes());
        c_sym[8..12].copy_from_slice(&(symoff as u32).to_le_bytes());
        c_sym[12..16].copy_from_slice(&1u32.to_le_bytes());
        c_sym[16..20].copy_from_slice(&(stroff as u32).to_le_bytes());
        c_sym[20..24].copy_from_slice(&(strtab.len() as u32).to_le_bytes());
        cmds.extend_from_slice(&c_sym);

        let mut buf = vec![0u8; text_sz as usize + le_fs];
        buf[0..4].copy_from_slice(&0xFEED_FACFu32.to_le_bytes());
        buf[4..8].copy_from_slice(&cputype.to_le_bytes());
        buf[12..16].copy_from_slice(&filetype.to_le_bytes());
        buf[16..20].copy_from_slice(&4u32.to_le_bytes());
        buf[20..24].copy_from_slice(&(cmds.len() as u32).to_le_bytes());
        buf[32..32 + cmds.len()].copy_from_slice(&cmds);
        buf[stroff..stroff + strtab.len()].copy_from_slice(strtab);
        buf
    }

    let app_dir = tmp.join("CliSignApp.app");
    let fw_dir = app_dir.join("Frameworks/Sub.framework");
    fs::create_dir_all(&fw_dir).unwrap();
    fs::write(
        app_dir.join("Info.plist"),
        "<plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>com.example.clisign</string><key>CFBundleExecutable</key><string>CliSignApp</string></dict></plist>\n",
    )
    .unwrap();
    fs::write(
        app_dir.join("CliSignApp"),
        build_unsigned_exec(0x0100_000C, 2),
    )
    .unwrap();
    fs::write(
        fw_dir.join("Info.plist"),
        "<plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>com.example.sub</string><key>CFBundleExecutable</key><string>Sub</string></dict></plist>\n",
    )
    .unwrap();
    fs::write(fw_dir.join("Sub"), build_unsigned_exec(0x0100_000C, 6)).unwrap();

    let ent_path = tmp.join("ent.plist");
    fs::write(
        &ent_path,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict><key>com.apple.security.application-groups</key><array><string>group.com.example.clisign</string></array></dict></plist>\n",
    )
    .unwrap();

    let cs_out = Command::new(bin_path())
        .args([
            "codesign-adhoc",
            app_dir.to_str().unwrap(),
            "--entitlements-xml-file",
            ent_path.to_str().unwrap(),
            "--hardened-runtime",
            "--deep",
        ])
        .output()
        .unwrap();
    assert!(
        cs_out.status.success(),
        "codesign-adhoc failed: {}",
        String::from_utf8_lossy(&cs_out.stderr)
    );
    let csv: Value = serde_json::from_slice(&cs_out.stdout).unwrap();
    assert_eq!(csv["ok"], true);
    assert_eq!(csv["signed_targets"].as_array().unwrap().len(), 2);
    assert!(!csv["code_resources"].as_str().unwrap().is_empty());

    let mv_out = Command::new(bin_path())
        .args([
            "macho-verify",
            app_dir.to_str().unwrap(),
            "--arch",
            "arm64",
            "--platform",
            "ios",
            "--require-codesign",
            "--strict-codesign",
            "--check-linkage",
            "--check-nested",
            "--entitlements",
            ent_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        mv_out.status.success(),
        "macho-verify failed: stdout={} stderr={}",
        String::from_utf8_lossy(&mv_out.stdout),
        String::from_utf8_lossy(&mv_out.stderr)
    );
    let mvv: Value = serde_json::from_slice(&mv_out.stdout).unwrap();
    assert_eq!(mvv["ok"], true);

    // Also test `codesign` primary subcommand alias & `--p12-file` fallback JSON
    let cs_alias = Command::new(bin_path())
        .args(["codesign", app_dir.to_str().unwrap(), "--deep"])
        .output()
        .unwrap();
    assert!(cs_alias.status.success());
    let csav: Value = serde_json::from_slice(&cs_alias.stdout).unwrap();
    assert_eq!(csav["ok"], true);

    let dummy_p12 = tmp.join("dummy.p12");
    fs::write(&dummy_p12, b"DUMMYP12").unwrap();
    let cs_p12 = Command::new(bin_path())
        .args([
            "codesign",
            app_dir.to_str().unwrap(),
            "--p12-file",
            dummy_p12.to_str().unwrap(),
            "--p12-password",
            "secret",
            "--cert-sha1",
            "0123456789ABCDEF0123456789ABCDEF01234567",
        ])
        .output()
        .unwrap();
    assert!(!cs_p12.status.success());
    let p12v: Value = serde_json::from_slice(&cs_p12.stdout).unwrap();
    assert_eq!(p12v["ok"], false);
    assert_eq!(p12v["fallback"], "rcodesign");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_asc_jwt_generates_and_verifies_es256_signature() {
    use apple_cross_core::asc_jwt::base64_decode_any;
    use p256::ecdsa::signature::Verifier;
    use p256::ecdsa::{Signature, SigningKey, VerifyingKey};
    use p256::pkcs8::{EncodePrivateKey, LineEnding};
    use p256::SecretKey;

    let tmp = make_tmp_dir("asc-jwt-cli");
    let secret = SecretKey::from_slice(&[0x5Au8; 32]).unwrap();
    let signing = SigningKey::from(&secret);
    let verifying = VerifyingKey::from(&signing);
    let pem = secret.to_pkcs8_pem(LineEnding::LF).unwrap();
    let p8_path = tmp.join("AuthKey_CLIKEY9999.p8");
    fs::write(&p8_path, pem.as_bytes()).unwrap();

    let out = Command::new(bin_path())
        .args([
            "asc-jwt",
            "--key-id",
            "CLIKEY9999",
            "--issuer-id",
            "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
            "--private-key-file",
            p8_path.to_str().unwrap(),
            "--audience",
            "appstoreconnect-v1",
            "--ttl",
            "1140",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "asc-jwt failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(v["algorithm"], "ES256");
    let token = v["token"].as_str().unwrap();
    let parts: Vec<&str> = token.split('.').collect();
    assert_eq!(parts.len(), 3);
    let sig_raw = base64_decode_any(parts[2]).unwrap();
    assert_eq!(sig_raw.len(), 64);
    let sig = Signature::from_slice(&sig_raw).unwrap();
    verifying
        .verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &sig)
        .expect("CLI ES256 JWT signature must verify");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cli_v210_plan_pch_dmg_pack_bundle_pipeline_and_swiftinterface_retarget() {
    use apple_cross_core::swiftinterface::{
        retarget_swiftinterface_flags_only, rewrite_swiftinterface_for_ios,
    };

    // 1. Verify retarget_swiftinterface_flags_only is byte-exact vs full rewrite_swiftinterface_for_ios
    let sample_si = "// swift-interface-format-version: 1.0\n\
// swift-module-flags: -target arm64-apple-macos15.0 -enable-objc-interop -module-name DemoKit\n\
// swift-module-flags-ignorable: -target arm64e-apple-macos15.0 -interface-compiler-version 6.0\n\
import Swift\n\
@available(macOS 14.0, *)\n\
public struct Widget {\n\
  @inlinable public func value() -> Int {\n\
    let x = { () -> Int in return 42 }()\n\
    return x\n\
  }\n\
}\n";
    let base_ios = rewrite_swiftinterface_for_ios(
        sample_si, "arm64", "18.2", false, "16.0", "ios", "iOS", "DemoKit",
    );
    let full_arm64e = rewrite_swiftinterface_for_ios(
        sample_si, "arm64e", "18.2", false, "16.0", "ios", "iOS", "DemoKit",
    );
    let fast_arm64e = retarget_swiftinterface_flags_only(&base_ios, "arm64e", "18.2", false, "16.0", "ios");
    assert_eq!(fast_arm64e, full_arm64e, "arm64e fast retarget mismatch");

    let full_sim = rewrite_swiftinterface_for_ios(
        sample_si, "x86_64", "18.2", true, "16.0", "ios", "iOS", "DemoKit",
    );
    let fast_sim = retarget_swiftinterface_flags_only(&base_ios, "x86_64", "18.2", true, "16.0", "ios");
    assert_eq!(fast_sim, full_sim, "simulator fast retarget mismatch");

    let tmp = make_tmp_dir("v210-pipeline");

    // 2. Test plan-pch CLI isolating per-TU -I<dir> while clustering shared preambles
    let pch_out = tmp.join("pch-cache");
    let mut tus = Vec::new();
    for idx in 0..5 {
        let sub = tmp.join(format!("mod_{idx}"));
        fs::create_dir_all(&sub).unwrap();
        let c_file = sub.join(format!("unit_{idx}.c"));
        fs::write(
            &c_file,
            format!(
                "/* module {idx} */\n#include <stdio.h>\n#include <stdlib.h>\n#include \"local_{idx}.h\"\nint fn_{idx}(void) {{ return {idx}; }}\n"
            ),
        )
        .unwrap();
        tus.push(json!({
            "id": format!("tu_{idx}"),
            "source": c_file.to_str().unwrap(),
            "compiler": "/usr/bin/clang",
            "args": ["-target", "arm64-apple-ios16.0", "-O2", format!("-I{}", sub.display())]
        }));
    }
    let pch_spec = tmp.join("plan-pch.json");
    fs::write(
        &pch_spec,
        serde_json::to_string_pretty(&json!({
            "output_dir": pch_out.to_str().unwrap(),
            "min_tu_count": 4,
            "max_clusters": 4,
            "units": tus
        }))
        .unwrap(),
    )
    .unwrap();
    let p_res = Command::new(bin_path())
        .args(["plan-pch", "--spec", pch_spec.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        p_res.status.success(),
        "plan-pch failed: {}",
        String::from_utf8_lossy(&p_res.stderr)
    );
    let pv: Value = serde_json::from_slice(&p_res.stdout).unwrap();
    assert_eq!(pv["ok"], true);
    assert_eq!(pv["covered_units"], 5);
    assert_eq!(pv["clusters"].as_array().unwrap().len(), 1);
    let job0 = &pv["clusters"][0];
    let header_body = fs::read_to_string(job0["header_path"].as_str().unwrap()).unwrap();
    assert!(header_body.contains("#include <stdio.h>"));
    assert!(header_body.contains("#include <stdlib.h>"));
    assert!(!header_body.contains("local_0.h"));

    // 3. Test bundle-pipeline CLI (single-call ad-hoc sign + .appex entitlements + verify + .ipa + .tipa + zero-.iso .dmg)
    fn build_ios_macho(cputype: u32, filetype: u32) -> Vec<u8> {
        let mut cmds: Vec<u8> = Vec::new();
        let text_sz = 0x4000u64;
        let mut c_text = vec![0u8; 72 + 80];
        c_text[0..4].copy_from_slice(&0x19u32.to_le_bytes());
        c_text[4..8].copy_from_slice(&152u32.to_le_bytes());
        c_text[8..14].copy_from_slice(b"__TEXT");
        c_text[24..32].copy_from_slice(&0x1_0000_0000u64.to_le_bytes());
        c_text[32..40].copy_from_slice(&text_sz.to_le_bytes());
        c_text[48..56].copy_from_slice(&text_sz.to_le_bytes());
        c_text[64..68].copy_from_slice(&1u32.to_le_bytes());
        c_text[72..78].copy_from_slice(b"__text");
        c_text[88..94].copy_from_slice(b"__TEXT");
        c_text[72 + 40..72 + 48].copy_from_slice(&0x100u64.to_le_bytes());
        c_text[72 + 48..72 + 52].copy_from_slice(&0x1000u32.to_le_bytes());
        cmds.extend_from_slice(&c_text);

        let mut c_bv = vec![0u8; 24];
        c_bv[0..4].copy_from_slice(&0x32u32.to_le_bytes());
        c_bv[4..8].copy_from_slice(&24u32.to_le_bytes());
        c_bv[8..12].copy_from_slice(&2u32.to_le_bytes()); // PLATFORM_IOS
        c_bv[12..16].copy_from_slice(&0x0010_0000u32.to_le_bytes());
        c_bv[16..20].copy_from_slice(&0x0010_0000u32.to_le_bytes());
        cmds.extend_from_slice(&c_bv);

        let symoff = text_sz as usize;
        let stroff = symoff + 19;
        let strtab = b"\x00_main\x00";
        let le_fs = (stroff - symoff) + strtab.len();
        let mut c_le = vec![0u8; 72];
        c_le[0..4].copy_from_slice(&0x19u32.to_le_bytes());
        c_le[4..8].copy_from_slice(&72u32.to_le_bytes());
        c_le[8..18].copy_from_slice(b"__LINKEDIT");
        c_le[24..32].copy_from_slice(&(0x1_0000_0000u64 + text_sz).to_le_bytes());
        c_le[32..40].copy_from_slice(&0x4000u64.to_le_bytes());
        c_le[40..48].copy_from_slice(&text_sz.to_le_bytes());
        c_le[48..56].copy_from_slice(&(le_fs as u64).to_le_bytes());
        cmds.extend_from_slice(&c_le);

        let mut c_sym = vec![0u8; 24];
        c_sym[0..4].copy_from_slice(&0x02u32.to_le_bytes());
        c_sym[4..8].copy_from_slice(&24u32.to_le_bytes());
        c_sym[8..12].copy_from_slice(&(symoff as u32).to_le_bytes());
        c_sym[12..16].copy_from_slice(&1u32.to_le_bytes());
        c_sym[16..20].copy_from_slice(&(stroff as u32).to_le_bytes());
        c_sym[20..24].copy_from_slice(&(strtab.len() as u32).to_le_bytes());
        cmds.extend_from_slice(&c_sym);

        let mut buf = vec![0u8; text_sz as usize + le_fs];
        buf[0..4].copy_from_slice(&0xFEED_FACFu32.to_le_bytes());
        buf[4..8].copy_from_slice(&cputype.to_le_bytes());
        buf[12..16].copy_from_slice(&filetype.to_le_bytes());
        buf[16..20].copy_from_slice(&4u32.to_le_bytes());
        buf[20..24].copy_from_slice(&(cmds.len() as u32).to_le_bytes());
        buf[32..32 + cmds.len()].copy_from_slice(&cmds);
        buf[stroff..stroff + strtab.len()].copy_from_slice(strtab);
        buf
    }

    let app_dir = tmp.join("PipeApp.app");
    let appex_dir = app_dir.join("PlugIns/ShareExt.appex");
    fs::create_dir_all(&appex_dir).unwrap();
    fs::write(
        app_dir.join("Info.plist"),
        "<plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>com.example.pipe</string><key>CFBundleExecutable</key><string>PipeApp</string></dict></plist>\n",
    )
    .unwrap();
    fs::write(app_dir.join("PipeApp"), build_ios_macho(0x0100_000C, 2)).unwrap();
    fs::write(
        appex_dir.join("Info.plist"),
        "<plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>com.example.pipe.share</string><key>CFBundleExecutable</key><string>ShareExt</string></dict></plist>\n",
    )
    .unwrap();
    fs::write(appex_dir.join("ShareExt"), build_ios_macho(0x0100_000C, 2)).unwrap();

    let host_ent = tmp.join("host_ent.plist");
    let ext_ent = tmp.join("ext_ent.plist");
    fs::write(
        &host_ent,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict><key>application-identifier</key><string>TEAMID.com.example.pipe</string></dict></plist>\n",
    )
    .unwrap();
    fs::write(
        &ext_ent,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict><key>application-identifier</key><string>TEAMID.com.example.pipe.share</string></dict></plist>\n",
    )
    .unwrap();

    let ipa_p = tmp.join("out/PipeApp.ipa");
    let tipa_p = tmp.join("out/PipeApp.tipa");
    let dmg_p = tmp.join("out/PipeApp.dmg");
    let bp_spec = tmp.join("bp.json");
    fs::write(
        &bp_spec,
        serde_json::to_string_pretty(&json!({
            "app_bundle": app_dir.to_str().unwrap(),
            "platform": "ios",
            "entitlements_xml_file": host_ent.to_str().unwrap(),
            "extension_entitlements": {
                "ShareExt.appex": ext_ent.to_str().unwrap()
            },
            "expected_arches": ["arm64"],
            "ipa_output": ipa_p.to_str().unwrap(),
            "tipa_output": tipa_p.to_str().unwrap(),
            "dmg_output": dmg_p.to_str().unwrap(),
            "dmg_volume_name": "PipeAppVol"
        }))
        .unwrap(),
    )
    .unwrap();

    let bp_res = Command::new(bin_path())
        .args(["bundle-pipeline", "--spec", bp_spec.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        bp_res.status.success(),
        "bundle-pipeline failed: stdout={} stderr={}",
        String::from_utf8_lossy(&bp_res.stdout),
        String::from_utf8_lossy(&bp_res.stderr)
    );
    let bpv: Value = serde_json::from_slice(&bp_res.stdout).unwrap();
    assert_eq!(bpv["ok"], true);
    assert_eq!(bpv["verify"]["ok"], true);
    assert!(ipa_p.is_file());
    assert!(tipa_p.is_file());
    assert!(dmg_p.is_file());
    assert_eq!(fs::read(&ipa_p).unwrap(), fs::read(&tipa_p).unwrap());
    let dmg_bytes = fs::read(&dmg_p).unwrap();
    assert_eq!(&dmg_bytes[dmg_bytes.len() - 512..dmg_bytes.len() - 508], b"koly");
    // Verify isolated extension entitlements were embedded into ShareExt Mach-O, not host entitlements
    let ext_bin = fs::read(appex_dir.join("ShareExt")).unwrap();
    let ext_str = String::from_utf8_lossy(&ext_bin);
    assert!(ext_str.contains("TEAMID.com.example.pipe.share"));
    assert!(!ext_str.contains("<string>TEAMID.com.example.pipe</string>"));

    let _ = fs::remove_dir_all(&tmp);
}


#[test]
fn cli_v210_gpu_probe_compile_swift_scan_and_bench() {
    let tmp = make_tmp_dir("v210_gpu_suite");

    // 1. gpu-probe
    let probe_out = Command::new(bin_path())
        .args(["gpu-probe", "--gpu-backend", "auto"])
        .output()
        .unwrap();
    assert!(probe_out.status.success());
    let pv: Value = serde_json::from_slice(&probe_out.stdout).unwrap();
    assert_eq!(pv["ok"], true);
    let vk_avail = pv["vulkan_available"].as_bool().unwrap_or(false);
    let test_backend = if vk_avail { "vulkan" } else { "cpu" };

    // 2. gpu-compile (C99 + Objective-C -> 64-bit arm64 Mach-O .o)
    let src_m = tmp.join("hello_gpu.m");
    let out_o = tmp.join("hello_gpu.o");
    fs::write(
        &src_m,
        r#"
        #define BONUS 7
        static int dead_fn(int a) { return a - 1; }
        static int live_triple(int a) { return a * 3; }
        long gpu_entry(const char *s, int x) {
            id ns = [NSString stringWithUTF8String:s];
            long len = (long)[ns length];
            return len + (long)live_triple(x) + BONUS;
        }
        "#,
    )
    .unwrap();
    let comp_out = Command::new(bin_path())
        .args([
            "gpu-compile",
            "--input",
            src_m.to_str().unwrap(),
            "--output",
            out_o.to_str().unwrap(),
            "--platform",
            "ios",
            "--deployment-target",
            "16.0",
            "--gpu-backend",
            test_backend,
        ])
        .output()
        .unwrap();
    assert!(
        comp_out.status.success(),
        "gpu-compile failed: {}",
        String::from_utf8_lossy(&comp_out.stdout)
    );
    let cv: Value = serde_json::from_slice(&comp_out.stdout).unwrap();
    assert_eq!(cv["ok"], true);
    assert_eq!(cv["functions_compiled"], 2);
    assert_eq!(cv["dead_static_functions_pruned"], 1);
    assert!(out_o.is_file());

    // 3. gpu-swift-scan
    let sw_dir = tmp.join("Sources");
    fs::create_dir_all(sw_dir.join("CoreKit")).unwrap();
    fs::create_dir_all(sw_dir.join("AppUI")).unwrap();
    fs::write(
        sw_dir.join("CoreKit/Model.swift"),
        "import Foundation\nimport Observation\n@Observable public final class StateModel {}\n",
    )
    .unwrap();
    fs::write(
        sw_dir.join("AppUI/App.swift"),
        "import SwiftUI\nimport CoreKit\n@main struct DemoApp {}\n",
    )
    .unwrap();
    let scan_out = Command::new(bin_path())
        .args([
            "gpu-swift-scan",
            "--input",
            sw_dir.to_str().unwrap(),
            "--gpu-backend",
            test_backend,
        ])
        .output()
        .unwrap();
    assert!(scan_out.status.success());
    let sv: Value = serde_json::from_slice(&scan_out.stdout).unwrap();
    assert_eq!(sv["ok"], true);
    assert_eq!(sv["requires_macro_plugins"], true);
    assert_eq!(sv["build_waves"].as_array().unwrap().len(), 2);

    // 4. gpu-bench (compact fast parameters for CI unit test)
    let bench_out = Command::new(bin_path())
        .args([
            "gpu-bench",
            "--gpu-backend",
            test_backend,
            "--tu-count",
            "8",
            "--macho-mb",
            "1",
        ])
        .output()
        .unwrap();
    assert!(bench_out.status.success());
    let bv: Value = serde_json::from_slice(&bench_out.stdout).unwrap();
    assert_eq!(bv["ok"], true);
    assert_eq!(bv["l1_dfa_monoid_4mb"]["bit_exact_parity"], true);
    assert_eq!(bv["l1_sha256_macho_pages"]["bit_exact_parity"], true);

    let _ = fs::remove_dir_all(&tmp);
}


#[test]
fn cli_shader_matrix_and_mega_compile_end_to_end() {
    let out = Command::new(bin_path())
        .args(["shader-matrix", "--run-self-test"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "shader-matrix failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(v["all_chains_verified"], true);
    assert_eq!(v["self_tests"].as_array().unwrap().len(), 6);

    let dir = make_tmp_dir("mega-compile");
    let c1 = dir.join("a.c");
    let c2 = dir.join("b.m");
    let o1 = dir.join("a.o");
    let o2 = dir.join("b.o");
    fs::write(&c1, "double scale_val(double x, int k) { return x * (double)k + 1.5; }\n").unwrap();
    fs::write(
        &c2,
        "@interface Box : NSObject @property (nonatomic, assign) double v; - (double)read; @end\n\
         @implementation Box - (double)read { return self.v + 2.0; } @end\n",
    )
    .unwrap();
    let spec_p = dir.join("mega.json");
    let spec = json!({
        "platform": "ios",
        "deployment_target": "16.0",
        "gpu_backend": "auto",
        "tus": [
            { "input": c1, "output": o1 },
            { "input": c2, "output": o2 }
        ]
    });
    fs::write(&spec_p, serde_json::to_vec(&spec).unwrap()).unwrap();
    let mout = Command::new(bin_path())
        .args(["gpu-mega-compile", "--spec"])
        .arg(&spec_p)
        .output()
        .unwrap();
    assert!(mout.status.success());
    let mv: Value = serde_json::from_slice(&mout.stdout).unwrap();
    assert_eq!(mv["ok"], true);
    assert_eq!(mv["succeeded_tus"], 2);
    assert_eq!(mv["gpu_dispatches"], 2);
    assert!(o1.is_file() && o2.is_file());
    let _ = fs::remove_dir_all(&dir);
}
