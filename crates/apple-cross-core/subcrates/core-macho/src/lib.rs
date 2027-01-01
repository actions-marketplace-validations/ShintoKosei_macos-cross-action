// SPDX-License-Identifier: Apache-2.0
//! Foundational Mach-O alignment/verification, Apple platform specifications,
//! XCFramework slice resolution, zero-`nvcc` GPU compute runtime, and framework symlink / ZIP packing.

pub mod constants;
pub mod framework_symlinks;
pub mod gpu_kernels;
pub mod gpu_linker;
pub mod gpu_runtime;
pub mod macho;
pub mod xcfw;
