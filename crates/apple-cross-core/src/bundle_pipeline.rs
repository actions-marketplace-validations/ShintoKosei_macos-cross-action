// SPDX-License-Identifier: Apache-2.0
//! Zero-`fork` Single-Process Bundle Packaging Pipeline (`apple-cross-core bundle-pipeline`).
//!
//! Combines bottom-up Mach-O 8B alignment + ad-hoc signing (including isolated per-`.appex`
//! entitlements), in-process strict `macho-verify` (eliminating redundant `.ipa` extraction
//! to disk), single-pass parallel `zlib-rs` SIMD `.ipa` + `.tipa` emission, and zero-`.iso`
//! RockRidge → SIMD `UDZO .dmg` creation into one atomic Rust invocation.

use crate::codesign::{run_codesign_adhoc, CodesignAdhocConfig, CodesignAdhocReport};
use crate::dmg_pack::{run_dmg_pack, DmgPackConfig, VirtualSymlinkSpec};
use crate::framework_symlinks::{run_zip_pack, ZipPackConfig, ZipPackReport};
use crate::macho::{
    run_macho_verify, MachoVerifyOptions, MachoVerifyReport, EMBEDDED_APPLE_PLATFORMS,
    PLATFORM_IOS, PLATFORM_MACOS, PLATFORM_TVOS, PLATFORM_WATCHOS, PLATFORM_XROS,
};
use crate::udzo::UdzoCompressReport;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

fn default_true() -> bool {
    true
}

fn default_level_six() -> u32 {
    6
}

#[derive(Debug, Clone, Deserialize)]
pub struct BundlePipelineSpec {
    pub app_bundle: PathBuf,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub identifier: Option<String>,
    #[serde(default)]
    pub entitlements_xml_file: Option<PathBuf>,
    #[serde(default)]
    pub extension_entitlements: BTreeMap<String, PathBuf>,
    #[serde(default)]
    pub hardened_runtime: bool,
    #[serde(default = "default_true")]
    pub sign_adhoc: bool,
    #[serde(default = "default_true")]
    pub verify: bool,
    #[serde(default)]
    pub expected_arches: Vec<String>,
    #[serde(default = "default_true")]
    pub check_linkage: bool,
    #[serde(default = "default_true")]
    pub check_nested: bool,
    #[serde(default)]
    pub ipa_output: Option<PathBuf>,
    #[serde(default)]
    pub tipa_output: Option<PathBuf>,
    #[serde(default)]
    pub zip_output: Option<PathBuf>,
    #[serde(default)]
    pub dmg_output: Option<PathBuf>,
    #[serde(default)]
    pub dmg_volume_name: String,
    #[serde(default = "default_true")]
    pub include_applications_symlink: bool,
    #[serde(default)]
    pub extra_symlinks: Vec<VirtualSymlinkSpec>,
    #[serde(default = "default_true")]
    pub restore_framework_symlinks: bool,
    #[serde(default = "default_level_six")]
    pub compression_level: u32,
    #[serde(default = "default_true")]
    pub deterministic: bool,
}

#[derive(Debug, Serialize)]
pub struct BundlePipelineReport {
    pub ok: bool,
    pub app_bundle: String,
    pub codesign: Option<CodesignAdhocReport>,
    pub verify: Option<MachoVerifyReport>,
    pub ipa: Option<ZipPackReport>,
    pub tipa_path: String,
    pub zip: Option<ZipPackReport>,
    pub dmg: Option<UdzoCompressReport>,
    pub elapsed_ms: f64,
}

fn platform_ids_for_name(raw: &str) -> Option<Vec<u32>> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "any" => None,
        "macos" | "macosx" => Some(vec![PLATFORM_MACOS]),
        "ios" | "iphoneos" => Some(vec![PLATFORM_IOS]),
        "watchos" => Some(vec![PLATFORM_WATCHOS]),
        "tvos" | "appletvos" => Some(vec![PLATFORM_TVOS]),
        "visionos" | "xros" => Some(vec![PLATFORM_XROS]),
        "embedded" | "mobile" => Some(EMBEDDED_APPLE_PLATFORMS.to_vec()),
        _ => None,
    }
}

pub fn run_bundle_pipeline(spec: &BundlePipelineSpec) -> Result<BundlePipelineReport, String> {
    let t0 = Instant::now();
    if !spec.app_bundle.is_dir() {
        return Err(format!(
            "bundle-pipeline app_bundle does not exist: {}",
            spec.app_bundle.display()
        ));
    }
    let app_name = spec
        .app_bundle
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| format!("Invalid app_bundle path: {}", spec.app_bundle.display()))?
        .to_string();

    // 1. Single-pass bottom-up 8B alignment + ad-hoc signing (with isolated `.appex` entitlements)
    let codesign_rep = if spec.sign_adhoc {
        Some(run_codesign_adhoc(&CodesignAdhocConfig {
            target_path: spec.app_bundle.clone(),
            identifier: spec.identifier.clone(),
            entitlements_xml_file: spec.entitlements_xml_file.clone(),
            extension_entitlements: spec.extension_entitlements.clone(),
            hardened_runtime: spec.hardened_runtime,
            deep: true,
            ..Default::default()
        })?)
    } else {
        None
    };

    // 2. In-process strict Mach-O verification directly on the bundle (zero temp `.ipa` extraction)
    let verify_rep = if spec.verify {
        let rep = run_macho_verify(&MachoVerifyOptions {
            paths: vec![spec.app_bundle.clone()],
            expected_archs: if spec.expected_arches.is_empty() {
                None
            } else {
                Some(spec.expected_arches.clone())
            },
            allowed_filetypes: None,
            expected_platforms: platform_ids_for_name(&spec.platform),
            require_codesign: spec.sign_adhoc,
            strict_codesign: spec.sign_adhoc,
            check_linkage: spec.check_linkage,
            check_nested: spec.check_nested,
            bundle_root: Some(spec.app_bundle.clone()),
            executable_dir: None,
            entitlements_path: spec.entitlements_xml_file.clone(),
            require_authentic_ui: false,
            ui_stack: String::new(),
            min_bytes: None,
        });
        if !rep.ok {
            return Err(format!(
                "bundle-pipeline Mach-O verification failed: {}",
                rep.errors.join("; ")
            ));
        }
        Some(rep)
    } else {
        None
    };

    // 3. Parallel SIMD `.ipa` + zero-recompression `.tipa` emission
    let mut ipa_rep: Option<ZipPackReport> = None;
    let mut tipa_path_str = String::new();
    let payload_prefix = format!("Payload/{app_name}");

    match (&spec.ipa_output, &spec.tipa_output) {
        (Some(ipa_out), Some(tipa_out)) => {
            if let Some(p) = ipa_out.parent() {
                if !p.as_os_str().is_empty() {
                    fs::create_dir_all(p).map_err(|e| format!("Failed creating {}: {e}", p.display()))?;
                }
            }
            if let Some(p) = tipa_out.parent() {
                if !p.as_os_str().is_empty() {
                    fs::create_dir_all(p).map_err(|e| format!("Failed creating {}: {e}", p.display()))?;
                }
            }
            let rep = run_zip_pack(&ZipPackConfig {
                input: spec.app_bundle.clone(),
                output: ipa_out.clone(),
                prefix: Some(payload_prefix),
                restore_framework_symlinks: spec.restore_framework_symlinks,
                deterministic: spec.deterministic,
                compression_level: spec.compression_level,
            })?;
            // Zero re-compression: clone identical compressed ZIP archive bytes to `.tipa`
            fs::copy(ipa_out, tipa_out).map_err(|e| {
                format!(
                    "Failed cloning .ipa to .tipa ({} -> {}): {e}",
                    ipa_out.display(),
                    tipa_out.display()
                )
            })?;
            ipa_rep = Some(rep);
            tipa_path_str = tipa_out.to_string_lossy().into_owned();
        }
        (Some(ipa_out), None) => {
            if let Some(p) = ipa_out.parent() {
                if !p.as_os_str().is_empty() {
                    fs::create_dir_all(p).map_err(|e| format!("Failed creating {}: {e}", p.display()))?;
                }
            }
            ipa_rep = Some(run_zip_pack(&ZipPackConfig {
                input: spec.app_bundle.clone(),
                output: ipa_out.clone(),
                prefix: Some(payload_prefix),
                restore_framework_symlinks: spec.restore_framework_symlinks,
                deterministic: spec.deterministic,
                compression_level: spec.compression_level,
            })?);
        }
        (None, Some(tipa_out)) => {
            if let Some(p) = tipa_out.parent() {
                if !p.as_os_str().is_empty() {
                    fs::create_dir_all(p).map_err(|e| format!("Failed creating {}: {e}", p.display()))?;
                }
            }
            let _ = run_zip_pack(&ZipPackConfig {
                input: spec.app_bundle.clone(),
                output: tipa_out.clone(),
                prefix: Some(payload_prefix),
                restore_framework_symlinks: spec.restore_framework_symlinks,
                deterministic: spec.deterministic,
                compression_level: spec.compression_level,
            })?;
            tipa_path_str = tipa_out.to_string_lossy().into_owned();
        }
        (None, None) => {}
    }

    // 4. Optional macOS `.zip` updater archive with virtual framework symlinks
    let zip_rep = if let Some(ref zip_out) = spec.zip_output {
        if let Some(p) = zip_out.parent() {
            if !p.as_os_str().is_empty() {
                fs::create_dir_all(p).map_err(|e| format!("Failed creating {}: {e}", p.display()))?;
            }
        }
        Some(run_zip_pack(&ZipPackConfig {
            input: spec.app_bundle.clone(),
            output: zip_out.clone(),
            prefix: None,
            restore_framework_symlinks: spec.restore_framework_symlinks,
            deterministic: spec.deterministic,
            compression_level: spec.compression_level,
        })?)
    } else {
        None
    };

    // 5. Optional macOS zero-`.iso` RockRidge → SIMD `UDZO .dmg`
    let dmg_rep = if let Some(ref dmg_out) = spec.dmg_output {
        Some(run_dmg_pack(&DmgPackConfig {
            app_bundle: spec.app_bundle.clone(),
            output: dmg_out.clone(),
            volume_name: spec.dmg_volume_name.clone(),
            compression_level: spec.compression_level,
            include_applications_symlink: spec.include_applications_symlink,
            restore_framework_symlinks: spec.restore_framework_symlinks,
            extra_symlinks: spec.extra_symlinks.clone(),
            deterministic: spec.deterministic,
        })?)
    } else {
        None
    };

    Ok(BundlePipelineReport {
        ok: true,
        app_bundle: spec.app_bundle.to_string_lossy().into_owned(),
        codesign: codesign_rep,
        verify: verify_rep,
        ipa: ipa_rep,
        tipa_path: tipa_path_str,
        zip: zip_rep,
        dmg: dmg_rep,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
    })
}
