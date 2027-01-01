// SPDX-License-Identifier: Apache-2.0
//! Apple SDK synthesis (TBD v4/v5, `.swiftinterface`, 8-platform parallel synthesizer),
//! Automatic Multi-PCH (`plan-pch`), Multi-Backend GPU Acceleration (`gpu_cc`),
//! and native `argv[0]` multicall compiler/linker driver.

pub mod auto_pch;
#[cfg(not(target_arch = "wasm32"))]
pub mod driver;
#[cfg(target_arch = "wasm32")]
pub mod driver {
    use std::path::Path;

    /// Stub for `wasm32-wasip1`, where native `argv[0]` subprocess dispatch is replaced
    /// by the host WASI two-step compiler/linker scheduler.
    pub fn run_driver_invocation(
        stem: &str,
        _exe_dir: &Path,
        _explicit_config: Option<&Path>,
        _user_args: &[String],
    ) -> Result<i32, String> {
        Err(format!(
            "Native argv[0] driver subprocess dispatch ({stem:?}) is unsupported on wasm32-wasip1"
        ))
    }
}
pub mod gpu_cc;
pub mod shader_pipeline;
pub mod swiftinterface;
pub mod synth_sdks;
pub mod tbd;
