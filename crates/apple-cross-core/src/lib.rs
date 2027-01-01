// SPDX-License-Identifier: Apache-2.0
//! Pure-Rust core engine for Apple SDK synthesis, Automatic Multi-PCH planning,
//! Multi-Backend GPU Acceleration (`CUDA` / `Vulkan` / `SIMD`), zero-fork in-memory bundle
//! packaging, native multicall compiler/linker dispatch, Mach-O alignment & verification,
//! parallel UDZO DMG compression, and LRU cache GC.

pub use core_archive::{cache_gc, dmg_pack, fetch_range, udzo};
pub use core_crypto::{asc_jwt, certs, codesign, entitlements};
pub use core_macho::{constants, framework_symlinks, gpu_kernels, gpu_runtime, macho, xcfw};
pub use core_sdk::{auto_pch, driver, gpu_cc, shader_pipeline, swiftinterface, synth_sdks, tbd};

pub mod bundle_pipeline;
pub mod doctor;
