// SPDX-License-Identifier: Apache-2.0
//! Zero-`nvcc` Multi-Backend GPU Compute Runtime (`win-cuda`, `linux-cuda`, `wsl2-cuda`,
//! universal `vulkan` SPIR-V 1.0 across Windows/Linux/WSL2/Android Termux/HarmonyOS 7,
//! and lockstep `cpu-simd` fallback for headless CI, WASI `wasm32-wasip1`, and `aarch64-apple-ios`).
//!
//! Zero build-time C/CUDA/Vulkan SDK headers or external crates required: loads `nvcuda.dll` /
//! `libcuda.so.1` or `vulkan-1.dll` / `libvulkan.so.1` / `/system/lib64/libvulkan.so` dynamically
//! at runtime and dispatches pre-verified PTX (`sm_75`) or SPIR-V 1.0 (`0x00010000`) compute kernels.

use crate::gpu_kernels::{SPIRV_MACHO_RELOC, 
    CUDA_PTX_SM75_NUL, SPIRV_AARCH64_ENCODE, SPIRV_DFA_MASK, SPIRV_DFA_MONOID, SPIRV_SHA256_PAGES,
};
#[cfg(not(target_arch = "wasm32"))]
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::env;
use std::ffi::c_void;
use std::path::Path;
use std::ptr;
use std::sync::{Mutex, OnceLock};

/// Requested GPU execution backend preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GpuBackendPref {
    /// Prefer hardware CUDA (`win-cuda`, `wsl2-cuda`, `linux-cuda`), then hardware Vulkan GPU,
    /// then lockstep `cpu-simd` (skipping software `llvmpipe` unless `Vulkan` is requested explicitly).
    Auto,
    /// Force NVIDIA CUDA Driver API (`nvcuda.dll` / `libcuda.so.1`).
    Cuda,
    /// Force Vulkan 1.0+ Compute (`vulkan-1.dll` / `libvulkan.so.1` / `/system/lib64/libvulkan.so`,
    /// including Mesa `llvmpipe` for deterministic headless CI / sandbox shader verification).
    Vulkan,
    /// Force lockstep multi-core CPU SIMD execution.
    Cpu,
}

impl GpuBackendPref {
    pub fn parse_str(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "auto" => Ok(Self::Auto),
            "cuda" | "win-cuda" | "linux-cuda" | "wsl2-cuda" => Ok(Self::Cuda),
            "vulkan" | "vk" | "spirv" => Ok(Self::Vulkan),
            "cpu" | "cpu-simd" | "simd" => Ok(Self::Cpu),
            other => Err(format!(
                "Unknown GPU backend {other:?} (expected auto, cuda, vulkan, or cpu)"
            )),
        }
    }

    pub fn from_env() -> Self {
        if let Ok(val) = env::var("APPLE_CROSS_GPU_BACKEND") {
            if let Ok(parsed) = Self::parse_str(&val) {
                return parsed;
            }
        }
        Self::Auto
    }
}

/// Structured capability and driver discovery report returned by `apple-cross-core gpu-probe`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GpuProbeReport {
    pub ok: bool,
    pub requested_preference: String,
    pub selected_backend: String,
    pub host_os: String,
    pub host_arch: String,
    pub cuda_available: bool,
    pub cuda_host_tag: Option<String>,
    pub cuda_driver_path: Option<String>,
    pub cuda_device_name: Option<String>,
    pub cuda_device_count: i32,
    pub vulkan_available: bool,
    pub vulkan_host_tag: Option<String>,
    pub vulkan_driver_path: Option<String>,
    pub vulkan_device_name: Option<String>,
    pub vulkan_device_type: Option<String>,
    pub vulkan_is_hardware_gpu: bool,
    pub supported_lanes: Vec<String>,
    pub notes: Vec<String>,
}

/// Output of GPU/CPU 9-state lexical DFA monoid scan + comment/string masking pass.
#[derive(Debug, Clone)]
pub struct DfaMaskOutput {
    pub masked: Vec<u8>,
    pub chunk_brace_deltas: Vec<i32>,
    pub net_brace_delta: i32,
    pub end_dfa_state: u32,
    pub backend_used: &'static str,
}

// ============================================================================
// Platform-Native Dynamic Library Loader (zero external FFI crates)
// ============================================================================

struct DynLib {
    #[cfg(any(
        target_os = "windows",
        all(
            unix,
            not(target_os = "ios"),
            not(target_os = "tvos"),
            not(target_os = "watchos"),
            not(target_os = "visionos")
        )
    ))]
    handle: *mut c_void,
}

// Safety: OS shared-library handles returned by `dlopen`/`LoadLibraryA` are process-global
// read-only symbol tables once opened; mutable GPU driver calls are serialized via `Mutex`.
unsafe impl Send for DynLib {}
unsafe impl Sync for DynLib {}

#[cfg(target_os = "windows")]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryA(lp_lib_file_name: *const u8) -> *mut c_void;
    fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const u8) -> *mut c_void;
}

#[cfg(all(
    unix,
    not(target_os = "ios"),
    not(target_os = "tvos"),
    not(target_os = "watchos"),
    not(target_os = "visionos")
))]
unsafe extern "C" {
    fn dlopen(filename: *const i8, flags: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const i8) -> *mut c_void;
}

impl DynLib {
    fn open(path_or_name: &str) -> Option<Self> {
        #[cfg(target_os = "windows")]
        {
            let mut buf = Vec::with_capacity(path_or_name.len() + 1);
            buf.extend_from_slice(path_or_name.as_bytes());
            buf.push(0);
            let h = unsafe { LoadLibraryA(buf.as_ptr()) };
            if h.is_null() {
                None
            } else {
                Some(Self { handle: h })
            }
        }
        #[cfg(all(
            unix,
            not(target_os = "ios"),
            not(target_os = "tvos"),
            not(target_os = "watchos"),
            not(target_os = "visionos")
        ))]
        {
            let mut buf = Vec::with_capacity(path_or_name.len() + 1);
            buf.extend_from_slice(path_or_name.as_bytes());
            buf.push(0);
            // RTLD_NOW = 2 on Linux/glibc, musl, Android Bionic, HarmonyOS, macOS
            let h = unsafe { dlopen(buf.as_ptr().cast::<i8>(), 2) };
            if h.is_null() {
                None
            } else {
                Some(Self { handle: h })
            }
        }
        #[cfg(not(any(
            target_os = "windows",
            all(
                unix,
                not(target_os = "ios"),
                not(target_os = "tvos"),
                not(target_os = "watchos"),
                not(target_os = "visionos")
            )
        )))]
        {
            let _ = path_or_name;
            None
        }
    }

    fn sym_raw(&self, name_nul: &[u8]) -> Option<*mut c_void> {
        debug_assert!(name_nul.ends_with(&[0]));
        #[cfg(target_os = "windows")]
        {
            let p = unsafe { GetProcAddress(self.handle, name_nul.as_ptr()) };
            if p.is_null() { None } else { Some(p) }
        }
        #[cfg(all(
            unix,
            not(target_os = "ios"),
            not(target_os = "tvos"),
            not(target_os = "watchos"),
            not(target_os = "visionos")
        ))]
        {
            let p = unsafe { dlsym(self.handle, name_nul.as_ptr().cast::<i8>()) };
            if p.is_null() { None } else { Some(p) }
        }
        #[cfg(not(any(
            target_os = "windows",
            all(
                unix,
                not(target_os = "ios"),
                not(target_os = "tvos"),
                not(target_os = "watchos"),
                not(target_os = "visionos")
            )
        )))]
        {
            let _ = name_nul;
            None
        }
    }
}

// ============================================================================
// Backend 1: NVIDIA CUDA Driver API (`win-cuda`, `wsl2-cuda`, `linux-cuda`)
//            Persistent Pinned Host Ring + Persistent VRAM Bump Arena + Async Stream
// ============================================================================

type CuInitFn = unsafe extern "system" fn(u32) -> i32;
type CuDeviceGetCountFn = unsafe extern "system" fn(*mut i32) -> i32;
type CuDeviceGetFn = unsafe extern "system" fn(*mut i32, i32) -> i32;
type CuDeviceGetNameFn = unsafe extern "system" fn(*mut u8, i32, i32) -> i32;
type CuDevicePrimaryCtxRetainFn = unsafe extern "system" fn(*mut *mut c_void, i32) -> i32;
type CuCtxCreateV2Fn = unsafe extern "system" fn(*mut *mut c_void, u32, i32) -> i32;
type CuCtxSetCurrentFn = unsafe extern "system" fn(*mut c_void) -> i32;
type CuModuleLoadDataFn = unsafe extern "system" fn(*mut *mut c_void, *const c_void) -> i32;
type CuModuleGetFunctionFn =
    unsafe extern "system" fn(*mut *mut c_void, *mut c_void, *const u8) -> i32;
type CuMemAllocV2Fn = unsafe extern "system" fn(*mut u64, usize) -> i32;
type CuMemFreeV2Fn = unsafe extern "system" fn(u64) -> i32;
type CuMemHostAllocFn = unsafe extern "system" fn(*mut *mut c_void, usize, u32) -> i32;
type CuMemFreeHostFn = unsafe extern "system" fn(*mut c_void) -> i32;
type CuMemcpyHtoDV2Fn = unsafe extern "system" fn(u64, *const c_void, usize) -> i32;
type CuMemcpyDtoHV2Fn = unsafe extern "system" fn(*mut c_void, u64, usize) -> i32;
type CuMemcpyHtoDAsyncV2Fn =
    unsafe extern "system" fn(u64, *const c_void, usize, *mut c_void) -> i32;
type CuMemcpyDtoHAsyncV2Fn =
    unsafe extern "system" fn(*mut c_void, u64, usize, *mut c_void) -> i32;
type CuStreamCreateFn = unsafe extern "system" fn(*mut *mut c_void, u32) -> i32;
type CuStreamSynchronizeFn = unsafe extern "system" fn(*mut c_void) -> i32;
#[allow(clippy::type_complexity)]
type CuLaunchKernelFn = unsafe extern "system" fn(
    *mut c_void,
    u32,
    u32,
    u32,
    u32,
    u32,
    u32,
    u32,
    *mut c_void,
    *mut *mut c_void,
    *mut *mut c_void,
) -> i32;
type CuCtxSynchronizeFn = unsafe extern "system" fn() -> i32;

struct CudaPersistentArena {
    d_base: u64,
    d_cap: usize,
    h_pinned: *mut u8,
    h_cap: usize,
    h_fallback: Vec<u8>,
}

impl CudaPersistentArena {
    const fn new() -> Self {
        Self {
            d_base: 0,
            d_cap: 0,
            h_pinned: ptr::null_mut(),
            h_cap: 0,
            h_fallback: Vec::new(),
        }
    }
}

struct CudaBackend {
    _lib: DynLib,
    host_tag: &'static str,
    driver_path: String,
    device_name: String,
    device_count: i32,
    ctx: *mut c_void,
    stream: *mut c_void,
    fn_dfa_monoid: *mut c_void,
    fn_dfa_mask: *mut c_void,
    fn_sha256_pages: *mut c_void,
    fn_aarch64_encode: *mut c_void,
    #[allow(dead_code)]
    fn_macho_reloc: *mut c_void,
    cu_ctx_set_current: CuCtxSetCurrentFn,
    cu_mem_alloc: CuMemAllocV2Fn,
    cu_mem_free: CuMemFreeV2Fn,
    cu_mem_host_alloc: Option<CuMemHostAllocFn>,
    cu_mem_free_host: Option<CuMemFreeHostFn>,
    cu_memcpy_htod: CuMemcpyHtoDV2Fn,
    cu_memcpy_dtoh: CuMemcpyDtoHV2Fn,
    cu_memcpy_htod_async: Option<CuMemcpyHtoDAsyncV2Fn>,
    cu_memcpy_dtoh_async: Option<CuMemcpyDtoHAsyncV2Fn>,
    cu_stream_sync: Option<CuStreamSynchronizeFn>,
    cu_launch_kernel: CuLaunchKernelFn,
    cu_ctx_sync: CuCtxSynchronizeFn,
    arena: Mutex<CudaPersistentArena>,
}

unsafe impl Send for CudaBackend {}
unsafe impl Sync for CudaBackend {}

#[inline]
const fn align_up_256(v: usize) -> usize {
    (v + 255) & !255
}

impl CudaBackend {
    fn probe_and_init() -> (Option<Self>, Option<String>) {
        let candidates: &[(&str, &'static str)] = if cfg!(target_os = "windows") {
            &[("nvcuda.dll", "win-cuda")]
        } else {
            &[
                ("/usr/lib/wsl/lib/libcuda.so.1", "wsl2-cuda"),
                ("libcuda.so.1", "linux-cuda"),
                ("/usr/lib/x86_64-linux-gnu/libcuda.so.1", "linux-cuda"),
                ("/usr/lib/aarch64-linux-gnu/libcuda.so.1", "linux-cuda"),
                ("/usr/lib64/libcuda.so.1", "linux-cuda"),
            ]
        };

        let mut last_diag: Option<String> = None;

        for &(cand_path, base_tag) in candidates {
            let Some(lib) = DynLib::open(cand_path) else {
                continue;
            };
            let host_tag = if base_tag == "linux-cuda"
                && Path::new("/usr/lib/wsl/lib/libcuda.so.1").exists()
            {
                "wsl2-cuda"
            } else {
                base_tag
            };

            let attempt: Option<Self> = (|| unsafe {
                let cu_init = std::mem::transmute::<*mut c_void, CuInitFn>(
                    lib.sym_raw(c"cuInit".to_bytes_with_nul())?,
                );
                let rc_init = cu_init(0);
                if rc_init != 0 {
                    last_diag = Some(format!(
                        "CUDA library `{cand_path}` loaded, but `cuInit(0)` returned error {rc_init}"
                    ));
                    return None;
                }
                let cu_get_count = std::mem::transmute::<*mut c_void, CuDeviceGetCountFn>(
                    lib.sym_raw(c"cuDeviceGetCount".to_bytes_with_nul())?,
                );
                let mut count: i32 = 0;
                let rc_cnt = cu_get_count(&mut count);
                if rc_cnt != 0 || count <= 0 {
                    last_diag = Some(format!(
                        "CUDA library `{cand_path}` initialized, but `cuDeviceGetCount` returned rc={rc_cnt}, count={count}"
                    ));
                    return None;
                }
                let cu_dev_get = std::mem::transmute::<*mut c_void, CuDeviceGetFn>(
                    lib.sym_raw(c"cuDeviceGet".to_bytes_with_nul())?,
                );
                let mut dev: i32 = 0;
                let rc_dev = cu_dev_get(&mut dev, 0);
                if rc_dev != 0 {
                    last_diag = Some(format!(
                        "CUDA `cuDeviceGet(0)` on `{cand_path}` returned error {rc_dev}"
                    ));
                    return None;
                }
                let cu_get_name = std::mem::transmute::<*mut c_void, CuDeviceGetNameFn>(
                    lib.sym_raw(c"cuDeviceGetName".to_bytes_with_nul())?,
                );
                let mut name_buf = [0u8; 256];
                let _ = cu_get_name(name_buf.as_mut_ptr(), 255, dev);
                let name_end = name_buf
                    .iter()
                    .position(|&b| b == 0)
                    .unwrap_or(name_buf.len());
                let device_name = String::from_utf8_lossy(&name_buf[..name_end])
                    .trim()
                    .to_string();

                let cu_ctx_set_current = std::mem::transmute::<*mut c_void, CuCtxSetCurrentFn>(
                    lib.sym_raw(c"cuCtxSetCurrent".to_bytes_with_nul())?,
                );
                let mut ctx: *mut c_void = ptr::null_mut();
                if let Some(retain_ptr) = lib.sym_raw(c"cuDevicePrimaryCtxRetain".to_bytes_with_nul()) {
                    let retain =
                        std::mem::transmute::<*mut c_void, CuDevicePrimaryCtxRetainFn>(retain_ptr);
                    let rc_ret = retain(&mut ctx, dev);
                    if rc_ret != 0 || ctx.is_null() {
                        last_diag = Some(format!(
                            "CUDA `cuDevicePrimaryCtxRetain` on `{device_name}` returned error {rc_ret}"
                        ));
                        return None;
                    }
                    let _ = cu_ctx_set_current(ctx);
                } else {
                    let create_ptr = lib
                        .sym_raw(c"cuCtxCreate_v2".to_bytes_with_nul())
                        .or_else(|| lib.sym_raw(c"cuCtxCreate".to_bytes_with_nul()))?;
                    let create = std::mem::transmute::<*mut c_void, CuCtxCreateV2Fn>(create_ptr);
                    let rc_cr = create(&mut ctx, 0, dev);
                    if rc_cr != 0 || ctx.is_null() {
                        last_diag = Some(format!(
                            "CUDA `cuCtxCreate` on `{device_name}` returned error {rc_cr}"
                        ));
                        return None;
                    }
                }

                let cu_mod_load = std::mem::transmute::<*mut c_void, CuModuleLoadDataFn>(
                    lib.sym_raw(c"cuModuleLoadData".to_bytes_with_nul())?,
                );
                let mut module: *mut c_void = ptr::null_mut();
                let rc_mod =
                    cu_mod_load(&mut module, CUDA_PTX_SM75_NUL.as_ptr().cast::<c_void>());
                if rc_mod != 0 || module.is_null() {
                    last_diag = Some(format!(
                        "CUDA `cuModuleLoadData` (PTX 6.3 sm_75) on `{device_name}` returned error {rc_mod}"
                    ));
                    return None;
                }
                let cu_get_fn = std::mem::transmute::<*mut c_void, CuModuleGetFunctionFn>(
                    lib.sym_raw(c"cuModuleGetFunction".to_bytes_with_nul())?,
                );
                let mut fn_dfa_monoid: *mut c_void = ptr::null_mut();
                let mut fn_dfa_mask: *mut c_void = ptr::null_mut();
                let mut fn_sha256_pages: *mut c_void = ptr::null_mut();
                let mut fn_aarch64_encode: *mut c_void = ptr::null_mut();
                let mut fn_macho_reloc: *mut c_void = ptr::null_mut();
                if cu_get_fn(
                    &mut fn_dfa_monoid,
                    module,
                    c"gpu_dfa_monoid".to_bytes_with_nul().as_ptr(),
                ) != 0
                    || cu_get_fn(
                        &mut fn_dfa_mask,
                        module,
                        c"gpu_dfa_mask".to_bytes_with_nul().as_ptr(),
                    ) != 0
                    || cu_get_fn(
                        &mut fn_sha256_pages,
                        module,
                        c"gpu_sha256_pages".to_bytes_with_nul().as_ptr(),
                    ) != 0
                    || cu_get_fn(
                        &mut fn_aarch64_encode,
                        module,
                        c"gpu_aarch64_encode".to_bytes_with_nul().as_ptr(),
                    ) != 0
                    || cu_get_fn(
                        &mut fn_macho_reloc,
                        module,
                        c"gpu_macho_reloc_remap".to_bytes_with_nul().as_ptr(),
                    ) != 0
                {
                    last_diag = Some(format!(
                        "CUDA `cuModuleGetFunction` failed resolving kernels on `{device_name}`"
                    ));
                    return None;
                }

                let cu_mem_alloc = std::mem::transmute::<*mut c_void, CuMemAllocV2Fn>(
                    lib.sym_raw(c"cuMemAlloc_v2".to_bytes_with_nul())
                        .or_else(|| lib.sym_raw(c"cuMemAlloc".to_bytes_with_nul()))?,
                );
                let cu_mem_free = std::mem::transmute::<*mut c_void, CuMemFreeV2Fn>(
                    lib.sym_raw(c"cuMemFree_v2".to_bytes_with_nul())
                        .or_else(|| lib.sym_raw(c"cuMemFree".to_bytes_with_nul()))?,
                );
                let cu_mem_host_alloc = lib
                    .sym_raw(c"cuMemHostAlloc".to_bytes_with_nul())
                    .map(|p| std::mem::transmute::<*mut c_void, CuMemHostAllocFn>(p));
                let cu_mem_free_host = lib
                    .sym_raw(c"cuMemFreeHost".to_bytes_with_nul())
                    .map(|p| std::mem::transmute::<*mut c_void, CuMemFreeHostFn>(p));
                let cu_memcpy_htod = std::mem::transmute::<*mut c_void, CuMemcpyHtoDV2Fn>(
                    lib.sym_raw(c"cuMemcpyHtoD_v2".to_bytes_with_nul())
                        .or_else(|| lib.sym_raw(c"cuMemcpyHtoD".to_bytes_with_nul()))?,
                );
                let cu_memcpy_dtoh = std::mem::transmute::<*mut c_void, CuMemcpyDtoHV2Fn>(
                    lib.sym_raw(c"cuMemcpyDtoH_v2".to_bytes_with_nul())
                        .or_else(|| lib.sym_raw(c"cuMemcpyDtoH".to_bytes_with_nul()))?,
                );
                let cu_memcpy_htod_async = lib
                    .sym_raw(c"cuMemcpyHtoDAsync_v2".to_bytes_with_nul())
                    .or_else(|| lib.sym_raw(c"cuMemcpyHtoDAsync".to_bytes_with_nul()))
                    .map(|p| std::mem::transmute::<*mut c_void, CuMemcpyHtoDAsyncV2Fn>(p));
                let cu_memcpy_dtoh_async = lib
                    .sym_raw(c"cuMemcpyDtoHAsync_v2".to_bytes_with_nul())
                    .or_else(|| lib.sym_raw(c"cuMemcpyDtoHAsync".to_bytes_with_nul()))
                    .map(|p| std::mem::transmute::<*mut c_void, CuMemcpyDtoHAsyncV2Fn>(p));

                let mut stream: *mut c_void = ptr::null_mut();
                let cu_stream_sync = lib
                    .sym_raw(c"cuStreamSynchronize".to_bytes_with_nul())
                    .map(|p| std::mem::transmute::<*mut c_void, CuStreamSynchronizeFn>(p));
                if let Some(sc_ptr) = lib.sym_raw(c"cuStreamCreate".to_bytes_with_nul()) {
                    let sc = std::mem::transmute::<*mut c_void, CuStreamCreateFn>(sc_ptr);
                    // CU_STREAM_NON_BLOCKING = 1
                    if sc(&mut stream, 1) != 0 {
                        stream = ptr::null_mut();
                    }
                }

                let cu_launch_kernel = std::mem::transmute::<*mut c_void, CuLaunchKernelFn>(
                    lib.sym_raw(c"cuLaunchKernel".to_bytes_with_nul())?,
                );
                let cu_ctx_sync = std::mem::transmute::<*mut c_void, CuCtxSynchronizeFn>(
                    lib.sym_raw(c"cuCtxSynchronize".to_bytes_with_nul())?,
                );

                Some(Self {
                    host_tag,
                    driver_path: cand_path.to_string(),
                    device_name,
                    device_count: count,
                    ctx,
                    stream,
                    fn_dfa_monoid,
                    fn_dfa_mask,
                    fn_sha256_pages,
                    fn_aarch64_encode,
                    fn_macho_reloc,
                    cu_ctx_set_current,
                    cu_mem_alloc,
                    cu_mem_free,
                    cu_mem_host_alloc,
                    cu_mem_free_host,
                    cu_memcpy_htod,
                    cu_memcpy_dtoh,
                    cu_memcpy_htod_async,
                    cu_memcpy_dtoh_async,
                    cu_stream_sync,
                    cu_launch_kernel,
                    cu_ctx_sync,
                    _lib: lib,
                    arena: Mutex::new(CudaPersistentArena::new()),
                })
            })();

            if let Some(backend) = attempt {
                return (Some(backend), None);
            }
        }
        (None, last_diag)
    }

    /// Ensure persistent VRAM buffer (`>= min_vram`) and persistent pinned host staging buffer
    /// (`>= min_host`) are allocated once and reused across all subsequent dispatches with zero
    /// WDDM `cuMemAlloc` / `cuMemFree` overhead!
    unsafe fn ensure_arena(
        &self,
        arena: &mut CudaPersistentArena,
        min_vram: usize,
        min_host: usize,
    ) -> Result<(), String> {
        const FLOOR_BYTES: usize = 16 * 1024 * 1024; // 16 MiB minimum slab eliminates repeated growth
        if arena.d_cap < min_vram {
            let new_cap = align_up_256(min_vram.max(FLOOR_BYTES).max(arena.d_cap.saturating_mul(2)));
            let mut new_dptr: u64 = 0;
            let rc = unsafe { (self.cu_mem_alloc)(&mut new_dptr, new_cap) };
            if rc != 0 || new_dptr == 0 {
                return Err(format!("cuMemAlloc_v2({new_cap}) failed with CUDA error {rc}"));
            }
            if arena.d_base != 0 {
                let _ = unsafe { (self.cu_mem_free)(arena.d_base) };
            }
            arena.d_base = new_dptr;
            arena.d_cap = new_cap;
        }

        if arena.h_cap < min_host {
            let new_hcap = align_up_256(min_host.max(FLOOR_BYTES).max(arena.h_cap.saturating_mul(2)));
            if let (Some(host_alloc), Some(host_free)) =
                (self.cu_mem_host_alloc, self.cu_mem_free_host)
            {
                let mut raw_h: *mut c_void = ptr::null_mut();
                // CU_MEMHOSTALLOC_PORTABLE = 0x01
                if unsafe { host_alloc(&mut raw_h, new_hcap, 0x01) } == 0 && !raw_h.is_null() {
                    if !arena.h_pinned.is_null() {
                        let _ = unsafe { host_free(arena.h_pinned.cast::<c_void>()) };
                    }
                    arena.h_pinned = raw_h.cast::<u8>();
                    arena.h_cap = new_hcap;
                    arena.h_fallback.clear();
                    return Ok(());
                }
            }
            // Fallback to persistent heap buffer if pinned allocation is unavailable
            if !arena.h_pinned.is_null() {
                if let Some(host_free) = self.cu_mem_free_host {
                    let _ = unsafe { host_free(arena.h_pinned.cast::<c_void>()) };
                }
                arena.h_pinned = ptr::null_mut();
            }
            arena.h_fallback.resize(new_hcap, 0);
            arena.h_cap = new_hcap;
        }
        Ok(())
    }

    #[inline]
    unsafe fn host_stage_ptr(arena: &mut CudaPersistentArena) -> *mut u8 {
        if !arena.h_pinned.is_null() {
            arena.h_pinned
        } else {
            arena.h_fallback.as_mut_ptr()
        }
    }

    #[inline]
    unsafe fn upload_staged(&self, d_dst: u64, h_src: *const u8, len: usize) -> Result<(), String> {
        if len == 0 {
            return Ok(());
        }
        let rc = if let Some(async_fn) = self.cu_memcpy_htod_async {
            unsafe { async_fn(d_dst, h_src.cast::<c_void>(), len, self.stream) }
        } else {
            unsafe { (self.cu_memcpy_htod)(d_dst, h_src.cast::<c_void>(), len) }
        };
        if rc != 0 {
            Err(format!("cuMemcpyHtoD({len}) failed with CUDA error {rc}"))
        } else {
            Ok(())
        }
    }

    #[inline]
    unsafe fn download_staged(&self, h_dst: *mut u8, d_src: u64, len: usize) -> Result<(), String> {
        if len == 0 {
            return Ok(());
        }
        let rc = if let Some(async_fn) = self.cu_memcpy_dtoh_async {
            unsafe { async_fn(h_dst.cast::<c_void>(), d_src, len, self.stream) }
        } else {
            unsafe { (self.cu_memcpy_dtoh)(h_dst.cast::<c_void>(), d_src, len) }
        };
        if rc != 0 {
            Err(format!("cuMemcpyDtoH({len}) failed with CUDA error {rc}"))
        } else {
            Ok(())
        }
    }

    #[inline]
    unsafe fn sync_stream(&self) {
        if !self.stream.is_null() {
            if let Some(ss) = self.cu_stream_sync {
                let _ = unsafe { ss(self.stream) };
                return;
            }
        }
        let _ = unsafe { (self.cu_ctx_sync)() };
    }

    fn dfa_lex_mask(&self, src: &[u8]) -> Result<DfaMaskOutput, String> {
        if src.is_empty() {
            return Ok(DfaMaskOutput {
                masked: Vec::new(),
                chunk_brace_deltas: Vec::new(),
                net_brace_delta: 0,
                end_dfa_state: 0,
                backend_used: self.host_tag,
            });
        }
        let mut arena = self.arena.lock().map_err(|_| "CUDA arena mutex poisoned")?;
        unsafe {
            let rc_ctx = (self.cu_ctx_set_current)(self.ctx);
            if rc_ctx != 0 {
                return Err(format!("cuCtxSetCurrent failed: {rc_ctx}"));
            }
            let total_len = src.len() as u32;
            let num_chunks_usize = src.len().div_ceil(64);
            let num_chunks = num_chunks_usize as u32;
            let grid_x = num_chunks.div_ceil(64);

            let src_padded = num_chunks_usize * 64;
            let monoid_bytes = num_chunks_usize * 8;
            let states_bytes = num_chunks_usize * 4;
            let masked_bytes = src_padded;
            let deltas_bytes = num_chunks_usize * 4;

            let off_src = 0usize;
            let off_monoid = align_up_256(off_src + src_padded);
            let off_states = align_up_256(off_monoid + monoid_bytes);
            let off_masked = align_up_256(off_states + states_bytes);
            let off_deltas = align_up_256(off_masked + masked_bytes);
            let total_vram = align_up_256(off_deltas + deltas_bytes);
            let total_host = align_up_256(src_padded.max(masked_bytes + deltas_bytes + monoid_bytes));

            self.ensure_arena(&mut arena, total_vram, total_host)?;
            let d_base = arena.d_base;
            let h_ptr = Self::host_stage_ptr(&mut arena);

            // Stage `src` into pinned memory (only zeroing the `< 64B` tail pad!)
            ptr::copy_nonoverlapping(src.as_ptr(), h_ptr, src.len());
            if src_padded > src.len() {
                ptr::write_bytes(h_ptr.add(src.len()), 0, src_padded - src.len());
            }

            let d_src = d_base + (off_src as u64);
            let d_monoid = d_base + (off_monoid as u64);
            let d_states = d_base + (off_states as u64);
            let d_masked = d_base + (off_masked as u64);
            let d_deltas = d_base + (off_deltas as u64);

            self.upload_staged(d_src, h_ptr, src_padded)?;

            let mut p0 = d_src;
            let mut p1 = total_len;
            let mut p2 = num_chunks;
            let mut p3 = d_monoid;
            let mut params_a: [*mut c_void; 4] = [
                (&mut p0 as *mut u64).cast::<c_void>(),
                (&mut p1 as *mut u32).cast::<c_void>(),
                (&mut p2 as *mut u32).cast::<c_void>(),
                (&mut p3 as *mut u64).cast::<c_void>(),
            ];
            let rc_a = (self.cu_launch_kernel)(
                self.fn_dfa_monoid,
                grid_x,
                1,
                1,
                64,
                1,
                1,
                0,
                self.stream,
                params_a.as_mut_ptr(),
                ptr::null_mut(),
            );
            if rc_a != 0 {
                return Err(format!("cuLaunchKernel(gpu_dfa_monoid) failed: {rc_a}"));
            }
            self.download_staged(h_ptr, d_monoid, monoid_bytes)?;
            self.sync_stream();

            let monoid_words =
                std::slice::from_raw_parts(h_ptr.cast::<u32>(), num_chunks_usize * 2);
            let (start_states, end_dfa_state) =
                compose_dfa_monoid_prefix(monoid_words, num_chunks_usize);

            // Stage `start_states` into pinned memory and launch Pass 2 (`gpu_dfa_mask`)
            ptr::copy_nonoverlapping(
                start_states.as_ptr().cast::<u8>(),
                h_ptr,
                states_bytes,
            );
            self.upload_staged(d_states, h_ptr, states_bytes)?;

            let mut q0 = d_src;
            let mut q1 = total_len;
            let mut q2 = num_chunks;
            let mut q3 = d_states;
            let mut q4 = d_masked;
            let mut q5 = d_deltas;
            let mut params_b: [*mut c_void; 6] = [
                (&mut q0 as *mut u64).cast::<c_void>(),
                (&mut q1 as *mut u32).cast::<c_void>(),
                (&mut q2 as *mut u32).cast::<c_void>(),
                (&mut q3 as *mut u64).cast::<c_void>(),
                (&mut q4 as *mut u64).cast::<c_void>(),
                (&mut q5 as *mut u64).cast::<c_void>(),
            ];
            let rc_b = (self.cu_launch_kernel)(
                self.fn_dfa_mask,
                grid_x,
                1,
                1,
                64,
                1,
                1,
                0,
                self.stream,
                params_b.as_mut_ptr(),
                ptr::null_mut(),
            );
            if rc_b != 0 {
                return Err(format!("cuLaunchKernel(gpu_dfa_mask) failed: {rc_b}"));
            }
            self.download_staged(h_ptr, d_masked, src.len())?;
            let h_deltas = h_ptr.add(align_up_256(src.len()));
            self.download_staged(h_deltas, d_deltas, deltas_bytes)?;
            self.sync_stream();

            let mut masked_out = Vec::with_capacity(src.len());
            masked_out.extend_from_slice(std::slice::from_raw_parts(h_ptr, src.len()));
            let mut deltas = vec![0i32; num_chunks_usize];
            ptr::copy_nonoverlapping(
                h_deltas.cast::<i32>(),
                deltas.as_mut_ptr(),
                num_chunks_usize,
            );
            let net_brace_delta: i32 = deltas.iter().copied().sum();

            Ok(DfaMaskOutput {
                masked: masked_out,
                chunk_brace_deltas: deltas,
                net_brace_delta,
                end_dfa_state,
                backend_used: self.host_tag,
            })
        }
    }

    fn sha256_4k_pages(&self, data: &[u8]) -> Result<(Vec<[u8; 32]>, &'static str), String> {
        if data.is_empty() {
            return Ok((Vec::new(), self.host_tag));
        }
        let mut arena = self.arena.lock().map_err(|_| "CUDA arena mutex poisoned")?;
        unsafe {
            let rc_ctx = (self.cu_ctx_set_current)(self.ctx);
            if rc_ctx != 0 {
                return Err(format!("cuCtxSetCurrent failed: {rc_ctx}"));
            }
            let total_len = data.len() as u32;
            let num_pages_usize = data.len().div_ceil(4096);
            let num_pages = num_pages_usize as u32;
            let grid_x = num_pages.div_ceil(64);

            let data_aligned = (data.len() + 3) & !3;
            let out_bytes = num_pages_usize * 32;
            let off_data = 0usize;
            let off_out = align_up_256(data_aligned);
            let total_vram = align_up_256(off_out + out_bytes);
            let total_host = align_up_256(data_aligned.max(out_bytes));

            self.ensure_arena(&mut arena, total_vram, total_host)?;
            let d_data = arena.d_base + (off_data as u64);
            let d_out = arena.d_base + (off_out as u64);
            let h_ptr = Self::host_stage_ptr(&mut arena);

            ptr::copy_nonoverlapping(data.as_ptr(), h_ptr, data.len());
            if data_aligned > data.len() {
                ptr::write_bytes(h_ptr.add(data.len()), 0, data_aligned - data.len());
            }
            self.upload_staged(d_data, h_ptr, data_aligned)?;

            let mut p0 = d_data;
            let mut p1 = total_len;
            let mut p2 = num_pages;
            let mut p3 = d_out;
            let mut params: [*mut c_void; 4] = [
                (&mut p0 as *mut u64).cast::<c_void>(),
                (&mut p1 as *mut u32).cast::<c_void>(),
                (&mut p2 as *mut u32).cast::<c_void>(),
                (&mut p3 as *mut u64).cast::<c_void>(),
            ];
            let rc = (self.cu_launch_kernel)(
                self.fn_sha256_pages,
                grid_x,
                1,
                1,
                64,
                1,
                1,
                0,
                self.stream,
                params.as_mut_ptr(),
                ptr::null_mut(),
            );
            if rc != 0 {
                return Err(format!("CUDA gpu_sha256_pages launch failed: {rc}"));
            }
            self.download_staged(h_ptr, d_out, out_bytes)?;
            self.sync_stream();

            let mut digests = vec![[0u8; 32]; num_pages_usize];
            ptr::copy_nonoverlapping(h_ptr, digests.as_mut_ptr().cast::<u8>(), out_bytes);
            Ok((digests, self.host_tag))
        }
    }

    fn encode_aarch64_ir(&self, ir_ops: &[[u32; 4]]) -> Result<(Vec<u32>, &'static str), String> {
        if ir_ops.is_empty() {
            return Ok((Vec::new(), self.host_tag));
        }
        let mut arena = self.arena.lock().map_err(|_| "CUDA arena mutex poisoned")?;
        unsafe {
            let rc_ctx = (self.cu_ctx_set_current)(self.ctx);
            if rc_ctx != 0 {
                return Err(format!("cuCtxSetCurrent failed: {rc_ctx}"));
            }
            let num_ops = ir_ops.len() as u32;
            let grid_x = num_ops.div_ceil(64);
            let ir_bytes_len = ir_ops.len() * 16;
            let out_bytes_len = ir_ops.len() * 4;

            let off_ir = 0usize;
            let off_mc = align_up_256(ir_bytes_len);
            let total_vram = align_up_256(off_mc + out_bytes_len);
            let total_host = align_up_256(ir_bytes_len.max(out_bytes_len));

            self.ensure_arena(&mut arena, total_vram, total_host)?;
            let d_ir = arena.d_base + (off_ir as u64);
            let d_mc = arena.d_base + (off_mc as u64);
            let h_ptr = Self::host_stage_ptr(&mut arena);

            ptr::copy_nonoverlapping(ir_ops.as_ptr().cast::<u8>(), h_ptr, ir_bytes_len);
            self.upload_staged(d_ir, h_ptr, ir_bytes_len)?;

            let mut p0 = d_ir;
            let mut p1 = num_ops;
            let mut p2 = d_mc;
            let mut params: [*mut c_void; 3] = [
                (&mut p0 as *mut u64).cast::<c_void>(),
                (&mut p1 as *mut u32).cast::<c_void>(),
                (&mut p2 as *mut u64).cast::<c_void>(),
            ];
            let rc = (self.cu_launch_kernel)(
                self.fn_aarch64_encode,
                grid_x,
                1,
                1,
                64,
                1,
                1,
                0,
                self.stream,
                params.as_mut_ptr(),
                ptr::null_mut(),
            );
            if rc != 0 {
                return Err(format!("CUDA gpu_aarch64_encode launch failed: {rc}"));
            }
            self.download_staged(h_ptr, d_mc, out_bytes_len)?;
            self.sync_stream();

            let mut mc = vec![0u32; ir_ops.len()];
            ptr::copy_nonoverlapping(h_ptr.cast::<u32>(), mc.as_mut_ptr(), ir_ops.len());
            Ok((mc, self.host_tag))
        }
    }

    #[allow(dead_code)]
    fn macho_reloc_remap(
        &self,
        in_tasks: &[[u32; 4]],
        remap_table: &[u32],
    ) -> Result<(Vec<[u32; 2]>, &'static str), String> {
        if in_tasks.is_empty() {
            return Ok((Vec::new(), self.host_tag));
        }
        let mut arena = self.arena.lock().map_err(|_| "CUDA arena mutex poisoned")?;
        unsafe {
            let rc_ctx = (self.cu_ctx_set_current)(self.ctx);
            if rc_ctx != 0 {
                return Err(format!("cuCtxSetCurrent failed: {rc_ctx}"));
            }
            let num_relocs = in_tasks.len() as u32;
            let grid_x = num_relocs.div_ceil(64);
            let tasks_bytes = in_tasks.len() * 16;
            let remap_bytes = remap_table.len().max(1) * 4;
            let out_bytes = in_tasks.len() * 8;

            let off_tasks = 0usize;
            let off_remap = align_up_256(tasks_bytes);
            let off_out = align_up_256(off_remap + remap_bytes);
            let total_vram = align_up_256(off_out + out_bytes);
            let total_host = align_up_256((off_remap + remap_bytes).max(out_bytes));

            self.ensure_arena(&mut arena, total_vram, total_host)?;
            let d_tasks = arena.d_base + (off_tasks as u64);
            let d_remap = arena.d_base + (off_remap as u64);
            let d_out = arena.d_base + (off_out as u64);
            let h_ptr = Self::host_stage_ptr(&mut arena);

            ptr::copy_nonoverlapping(in_tasks.as_ptr().cast::<u8>(), h_ptr, tasks_bytes);
            self.upload_staged(d_tasks, h_ptr, tasks_bytes)?;

            let h_remap = h_ptr.add(off_remap);
            if !remap_table.is_empty() {
                ptr::copy_nonoverlapping(
                    remap_table.as_ptr().cast::<u8>(),
                    h_remap,
                    remap_table.len() * 4,
                );
            } else {
                ptr::write_bytes(h_remap, 0, 4);
            }
            self.upload_staged(d_remap, h_remap, remap_bytes)?;

            let mut p0 = d_tasks;
            let mut p1 = num_relocs;
            let mut p2 = d_remap;
            let mut p3 = d_out;
            let mut params: [*mut c_void; 4] = [
                (&mut p0 as *mut u64).cast::<c_void>(),
                (&mut p1 as *mut u32).cast::<c_void>(),
                (&mut p2 as *mut u64).cast::<c_void>(),
                (&mut p3 as *mut u64).cast::<c_void>(),
            ];
            let rc = (self.cu_launch_kernel)(
                self.fn_macho_reloc,
                grid_x,
                1,
                1,
                64,
                1,
                1,
                0,
                self.stream,
                params.as_mut_ptr(),
                ptr::null_mut(),
            );
            if rc != 0 {
                return Err(format!("CUDA gpu_macho_reloc_remap launch failed: {rc}"));
            }
            self.download_staged(h_ptr, d_out, out_bytes)?;
            self.sync_stream();

            let mut out = vec![[0u32; 2]; in_tasks.len()];
            ptr::copy_nonoverlapping(h_ptr.cast::<[u32; 2]>(), out.as_mut_ptr(), in_tasks.len());
            Ok((out, self.host_tag))
        }
    }
}

// ============================================================================
// Backend 2: Universal Vulkan 1.0+ Compute (`win-vulkan`, `linux-vulkan`,
//            `wsl2-vulkan`, `android-termux-vulkan`, `harmonyos-vulkan`)
// ============================================================================

// Note: On 64-bit platforms (`x86_64`, `aarch64`), Vulkan dispatchable and non-dispatchable handles
// are both 64-bit (`u64` / `*mut c_void`). Using `u64` for non-dispatchable handles works on BOTH
// 32-bit and 64-bit Vulkan ABIs!
type VkInstance = *mut c_void;
type VkPhysicalDevice = *mut c_void;
type VkDevice = *mut c_void;
type VkQueue = *mut c_void;
type VkCommandBuffer = *mut c_void;
type VkShaderModule = u64;
type VkDescriptorSetLayout = u64;
type VkPipelineLayout = u64;
type VkPipeline = u64;
type VkBuffer = u64;
type VkDeviceMemory = u64;
type VkDescriptorPool = u64;
type VkDescriptorSet = u64;
type VkCommandPool = u64;
type VkPipelineCache = u64;
type VkFence = u64;

#[repr(C)]
struct VkApplicationInfo {
    s_type: u32,
    p_next: *const c_void,
    p_application_name: *const u8,
    application_version: u32,
    p_engine_name: *const u8,
    engine_version: u32,
    api_version: u32,
}

#[repr(C)]
struct VkInstanceCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    p_application_info: *const VkApplicationInfo,
    enabled_layer_count: u32,
    pp_enabled_layer_names: *const *const u8,
    enabled_extension_count: u32,
    pp_enabled_extension_names: *const *const u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VkQueueFamilyProperties {
    queue_flags: u32,
    queue_count: u32,
    timestamp_valid_bits: u32,
    min_image_transfer_granularity: [u32; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VkMemoryType {
    property_flags: u32,
    heap_index: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VkMemoryHeap {
    size: u64,
    flags: u32,
}

#[repr(C)]
struct VkPhysicalDeviceMemoryProperties {
    memory_type_count: u32,
    memory_types: [VkMemoryType; 32],
    memory_heap_count: u32,
    memory_heaps: [VkMemoryHeap; 16],
}

#[repr(C)]
struct VkDeviceQueueCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    queue_family_index: u32,
    queue_count: u32,
    p_queue_priorities: *const f32,
}

#[repr(C)]
struct VkDeviceCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    queue_create_info_count: u32,
    p_queue_create_infos: *const VkDeviceQueueCreateInfo,
    enabled_layer_count: u32,
    pp_enabled_layer_names: *const *const u8,
    enabled_extension_count: u32,
    pp_enabled_extension_names: *const *const u8,
    p_enabled_features: *const c_void,
}

#[repr(C)]
struct VkShaderModuleCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    code_size: usize,
    p_code: *const u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VkDescriptorSetLayoutBinding {
    binding: u32,
    descriptor_type: u32,
    descriptor_count: u32,
    stage_flags: u32,
    p_immutable_samplers: *const c_void,
}

#[repr(C)]
struct VkDescriptorSetLayoutCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    binding_count: u32,
    p_bindings: *const VkDescriptorSetLayoutBinding,
}

#[repr(C)]
struct VkPipelineLayoutCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    set_layout_count: u32,
    p_set_layouts: *const VkDescriptorSetLayout,
    push_constant_range_count: u32,
    p_push_constant_ranges: *const c_void,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VkPipelineShaderStageCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    stage: u32,
    module: VkShaderModule,
    p_name: *const u8,
    p_specialization_info: *const c_void,
}

#[repr(C)]
struct VkComputePipelineCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    stage: VkPipelineShaderStageCreateInfo,
    layout: VkPipelineLayout,
    base_pipeline_handle: VkPipeline,
    base_pipeline_index: i32,
}

#[repr(C)]
struct VkBufferCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    size: u64,
    usage: u32,
    sharing_mode: u32,
    queue_family_index_count: u32,
    p_queue_family_indices: *const u32,
}

#[repr(C)]
struct VkMemoryRequirements {
    size: u64,
    alignment: u64,
    memory_type_bits: u32,
}

#[repr(C)]
struct VkMemoryAllocateInfo {
    s_type: u32,
    p_next: *const c_void,
    allocation_size: u64,
    memory_type_index: u32,
}

#[repr(C)]
struct VkDescriptorPoolSize {
    ty: u32,
    descriptor_count: u32,
}

#[repr(C)]
struct VkDescriptorPoolCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    max_sets: u32,
    pool_size_count: u32,
    p_pool_sizes: *const VkDescriptorPoolSize,
}

#[repr(C)]
struct VkDescriptorSetAllocateInfo {
    s_type: u32,
    p_next: *const c_void,
    descriptor_pool: VkDescriptorPool,
    descriptor_set_count: u32,
    p_set_layouts: *const VkDescriptorSetLayout,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VkDescriptorBufferInfo {
    buffer: VkBuffer,
    offset: u64,
    range: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VkWriteDescriptorSet {
    s_type: u32,
    p_next: *const c_void,
    dst_set: VkDescriptorSet,
    dst_binding: u32,
    dst_array_element: u32,
    descriptor_count: u32,
    descriptor_type: u32,
    p_image_info: *const c_void,
    p_buffer_info: *const VkDescriptorBufferInfo,
    p_texel_buffer_view: *const c_void,
}

#[repr(C)]
struct VkCommandPoolCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    queue_family_index: u32,
}

#[repr(C)]
struct VkCommandBufferAllocateInfo {
    s_type: u32,
    p_next: *const c_void,
    command_pool: VkCommandPool,
    level: u32,
    command_buffer_count: u32,
}

#[repr(C)]
struct VkCommandBufferBeginInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    p_inheritance_info: *const c_void,
}

#[repr(C)]
struct VkSubmitInfo {
    s_type: u32,
    p_next: *const c_void,
    wait_semaphore_count: u32,
    p_wait_semaphores: *const u64,
    p_wait_dst_stage_mask: *const u32,
    command_buffer_count: u32,
    p_command_buffers: *const VkCommandBuffer,
    signal_semaphore_count: u32,
    p_signal_semaphores: *const u64,
}

type VkGetInstanceProcAddrFn = unsafe extern "system" fn(VkInstance, *const u8) -> *mut c_void;
type VkCreateInstanceFn =
    unsafe extern "system" fn(*const VkInstanceCreateInfo, *const c_void, *mut VkInstance) -> i32;
type VkEnumeratePhysicalDevicesFn =
    unsafe extern "system" fn(VkInstance, *mut u32, *mut VkPhysicalDevice) -> i32;
type VkGetPhysicalDevicePropertiesFn = unsafe extern "system" fn(VkPhysicalDevice, *mut u8);
type VkGetPhysicalDeviceQueueFamilyPropertiesFn =
    unsafe extern "system" fn(VkPhysicalDevice, *mut u32, *mut VkQueueFamilyProperties);
type VkGetPhysicalDeviceMemoryPropertiesFn =
    unsafe extern "system" fn(VkPhysicalDevice, *mut VkPhysicalDeviceMemoryProperties);
type VkCreateDeviceFn = unsafe extern "system" fn(
    VkPhysicalDevice,
    *const VkDeviceCreateInfo,
    *const c_void,
    *mut VkDevice,
) -> i32;
type VkGetDeviceQueueFn = unsafe extern "system" fn(VkDevice, u32, u32, *mut VkQueue);
type VkCreateShaderModuleFn = unsafe extern "system" fn(
    VkDevice,
    *const VkShaderModuleCreateInfo,
    *const c_void,
    *mut VkShaderModule,
) -> i32;
type VkDestroyShaderModuleFn = unsafe extern "system" fn(VkDevice, VkShaderModule, *const c_void);
type VkCreateDescriptorSetLayoutFn = unsafe extern "system" fn(
    VkDevice,
    *const VkDescriptorSetLayoutCreateInfo,
    *const c_void,
    *mut VkDescriptorSetLayout,
) -> i32;
type VkCreatePipelineLayoutFn = unsafe extern "system" fn(
    VkDevice,
    *const VkPipelineLayoutCreateInfo,
    *const c_void,
    *mut VkPipelineLayout,
) -> i32;
#[allow(clippy::type_complexity)]
type VkCreateComputePipelinesFn = unsafe extern "system" fn(
    VkDevice,
    VkPipelineCache,
    u32,
    *const VkComputePipelineCreateInfo,
    *const c_void,
    *mut VkPipeline,
) -> i32;
type VkCreateBufferFn =
    unsafe extern "system" fn(VkDevice, *const VkBufferCreateInfo, *const c_void, *mut VkBuffer) -> i32;
type VkDestroyBufferFn = unsafe extern "system" fn(VkDevice, VkBuffer, *const c_void);
type VkGetBufferMemoryRequirementsFn =
    unsafe extern "system" fn(VkDevice, VkBuffer, *mut VkMemoryRequirements);
type VkAllocateMemoryFn = unsafe extern "system" fn(
    VkDevice,
    *const VkMemoryAllocateInfo,
    *const c_void,
    *mut VkDeviceMemory,
) -> i32;
type VkFreeMemoryFn = unsafe extern "system" fn(VkDevice, VkDeviceMemory, *const c_void);
type VkBindBufferMemoryFn = unsafe extern "system" fn(VkDevice, VkBuffer, VkDeviceMemory, u64) -> i32;
type VkMapMemoryFn =
    unsafe extern "system" fn(VkDevice, VkDeviceMemory, u64, u64, u32, *mut *mut c_void) -> i32;
type VkUnmapMemoryFn = unsafe extern "system" fn(VkDevice, VkDeviceMemory);
type VkCreateDescriptorPoolFn = unsafe extern "system" fn(
    VkDevice,
    *const VkDescriptorPoolCreateInfo,
    *const c_void,
    *mut VkDescriptorPool,
) -> i32;
type VkDestroyDescriptorPoolFn =
    unsafe extern "system" fn(VkDevice, VkDescriptorPool, *const c_void);
type VkAllocateDescriptorSetsFn = unsafe extern "system" fn(
    VkDevice,
    *const VkDescriptorSetAllocateInfo,
    *mut VkDescriptorSet,
) -> i32;
type VkUpdateDescriptorSetsFn =
    unsafe extern "system" fn(VkDevice, u32, *const VkWriteDescriptorSet, u32, *const c_void);
type VkCreateCommandPoolFn = unsafe extern "system" fn(
    VkDevice,
    *const VkCommandPoolCreateInfo,
    *const c_void,
    *mut VkCommandPool,
) -> i32;
type VkAllocateCommandBuffersFn = unsafe extern "system" fn(
    VkDevice,
    *const VkCommandBufferAllocateInfo,
    *mut VkCommandBuffer,
) -> i32;
type VkBeginCommandBufferFn =
    unsafe extern "system" fn(VkCommandBuffer, *const VkCommandBufferBeginInfo) -> i32;
type VkEndCommandBufferFn = unsafe extern "system" fn(VkCommandBuffer) -> i32;
type VkCmdBindPipelineFn = unsafe extern "system" fn(VkCommandBuffer, u32, VkPipeline);
#[allow(clippy::type_complexity)]
type VkCmdBindDescriptorSetsFn = unsafe extern "system" fn(
    VkCommandBuffer,
    u32,
    VkPipelineLayout,
    u32,
    u32,
    *const VkDescriptorSet,
    u32,
    *const u32,
);
type VkCmdDispatchFn = unsafe extern "system" fn(VkCommandBuffer, u32, u32, u32);
type VkQueueSubmitFn =
    unsafe extern "system" fn(VkQueue, u32, *const VkSubmitInfo, VkFence) -> i32;
type VkQueueWaitIdleFn = unsafe extern "system" fn(VkQueue) -> i32;

struct CachedVkPipeline {
    _dsl: VkDescriptorSetLayout,
    layout: VkPipelineLayout,
    pipeline: VkPipeline,
    dset: VkDescriptorSet,
    num_bindings: usize,
}

#[derive(Clone, Copy)]
struct VkPersistentSlot {
    buf: VkBuffer,
    mem: VkDeviceMemory,
    mapped: *mut u8,
    cap: usize,
}

impl VkPersistentSlot {
    const fn empty() -> Self {
        Self {
            buf: 0,
            mem: 0,
            mapped: ptr::null_mut(),
            cap: 0,
        }
    }
}

struct VulkanPersistentArena {
    slots: [VkPersistentSlot; 6],
    cpool: VkCommandPool,
    cmd: VkCommandBuffer,
}

impl VulkanPersistentArena {
    const fn new() -> Self {
        Self {
            slots: [VkPersistentSlot::empty(); 6],
            cpool: 0,
            cmd: ptr::null_mut(),
        }
    }
}

struct VkBestDeviceCandidate {
    rank: u32,
    phys_dev: VkPhysicalDevice,
    queue_family_idx: u32,
    device_name: String,
    device_type_name: &'static str,
    is_hardware_gpu: bool,
    mem_props: VkPhysicalDeviceMemoryProperties,
    coherent_mask: u32,
}

type VkDestroyPipelineFn = unsafe extern "system" fn(VkDevice, VkPipeline, *const c_void);
type VkDestroyPipelineLayoutFn =
    unsafe extern "system" fn(VkDevice, VkPipelineLayout, *const c_void);
type VkDestroyDescriptorSetLayoutFn =
    unsafe extern "system" fn(VkDevice, VkDescriptorSetLayout, *const c_void);

struct VulkanBackend {
    _lib: std::sync::Arc<DynLib>,
    host_tag: &'static str,
    driver_path: String,
    device_name: String,
    device_type_name: &'static str,
    is_hardware_gpu: bool,
    device: VkDevice,
    queue: VkQueue,
    queue_family_idx: u32,
    mem_type_bits_host_coherent: u32,
    mem_props: VkPhysicalDeviceMemoryProperties,
    _dpool: VkDescriptorPool,
    pipe_dfa_monoid: CachedVkPipeline,
    pipe_dfa_mask: CachedVkPipeline,
    pipe_sha256: CachedVkPipeline,
    pipe_aarch64: CachedVkPipeline,
    #[allow(dead_code)]
    pipe_macho_reloc: CachedVkPipeline,
    vk_create_sm: VkCreateShaderModuleFn,
    vk_destroy_sm: VkDestroyShaderModuleFn,
    vk_create_dsl: VkCreateDescriptorSetLayoutFn,
    vk_destroy_dsl: Option<VkDestroyDescriptorSetLayoutFn>,
    vk_create_pl: VkCreatePipelineLayoutFn,
    vk_destroy_pl: Option<VkDestroyPipelineLayoutFn>,
    vk_create_cp: VkCreateComputePipelinesFn,
    vk_destroy_cp: Option<VkDestroyPipelineFn>,
    vk_create_buffer: VkCreateBufferFn,
    vk_destroy_buffer: VkDestroyBufferFn,
    vk_get_buf_mem_req: VkGetBufferMemoryRequirementsFn,
    vk_alloc_mem: VkAllocateMemoryFn,
    vk_free_mem: VkFreeMemoryFn,
    vk_bind_buf_mem: VkBindBufferMemoryFn,
    vk_map_mem: VkMapMemoryFn,
    vk_unmap_mem: VkUnmapMemoryFn,
    vk_create_dpool: VkCreateDescriptorPoolFn,
    vk_destroy_dpool: VkDestroyDescriptorPoolFn,
    vk_alloc_dsets: VkAllocateDescriptorSetsFn,
    vk_update_dsets: VkUpdateDescriptorSetsFn,
    vk_create_cpool: VkCreateCommandPoolFn,
    vk_alloc_cmds: VkAllocateCommandBuffersFn,
    vk_begin_cmd: VkBeginCommandBufferFn,
    vk_end_cmd: VkEndCommandBufferFn,
    vk_cmd_bind_pipe: VkCmdBindPipelineFn,
    vk_cmd_bind_dsets: VkCmdBindDescriptorSetsFn,
    vk_cmd_dispatch: VkCmdDispatchFn,
    vk_queue_submit: VkQueueSubmitFn,
    vk_queue_wait_idle: VkQueueWaitIdleFn,
    arena: Mutex<VulkanPersistentArena>,
}

unsafe impl Send for VulkanBackend {}
unsafe impl Sync for VulkanBackend {}

fn detect_vulkan_host_tag(driver_path: &str) -> &'static str {
    if cfg!(target_os = "windows") {
        return "win-vulkan";
    }
    if env::var_os("OHOS_ARCH").is_some()
        || Path::new("/system/etc/param/ohos_const").exists()
        || Path::new("/etc/harmonyos-release").exists()
    {
        return "harmonyos-vulkan";
    }
    if cfg!(target_os = "android")
        || env::var_os("TERMUX_VERSION").is_some()
        || driver_path.starts_with("/system/lib")
    {
        return "android-termux-vulkan";
    }
    if Path::new("/usr/lib/wsl/lib").exists() {
        return "wsl2-vulkan";
    }
    "linux-vulkan"
}

fn vk_device_type_rank_and_name(dev_type: u32) -> (u32, &'static str, bool) {
    match dev_type {
        2 => (40, "DISCRETE_GPU", true),
        1 => (30, "INTEGRATED_GPU", true),
        3 => (20, "VIRTUAL_GPU", true),
        4 => (10, "CPU_SOFTWARE", false),
        _ => (5, "OTHER", false),
    }
}

impl VulkanBackend {
    fn probe_and_init() -> Option<Self> {
        let candidates: &[&str] = if cfg!(target_os = "windows") {
            &["vulkan-1.dll"]
        } else {
            &[
                "libvulkan.so.1",
                "/usr/lib/x86_64-linux-gnu/libvulkan.so.1",
                "/usr/lib/aarch64-linux-gnu/libvulkan.so.1",
                "/usr/lib64/libvulkan.so.1",
                "/system/lib64/libvulkan.so",
                "libvulkan.so",
            ]
        };

        for &cand in candidates {
            let Some(raw_lib) = DynLib::open(cand) else {
                continue;
            };
            let lib = std::sync::Arc::new(raw_lib);
            let lib_ref = std::sync::Arc::clone(&lib);
            unsafe {
                let get_inst_proc = lib
                    .sym_raw(c"vkGetInstanceProcAddr".to_bytes_with_nul())
                    .map(|p| std::mem::transmute::<*mut c_void, VkGetInstanceProcAddrFn>(p));

                let resolve = |inst: VkInstance, sym_nul: &[u8]| -> Option<*mut c_void> {
                    if let Some(gip) = get_inst_proc {
                        let p = gip(inst, sym_nul.as_ptr());
                        if !p.is_null() {
                            return Some(p);
                        }
                    }
                    lib_ref.sym_raw(sym_nul)
                };

                let Some(ci_ptr) = resolve(ptr::null_mut(), c"vkCreateInstance".to_bytes_with_nul())
                else {
                    continue;
                };
                let vk_create_instance =
                    std::mem::transmute::<*mut c_void, VkCreateInstanceFn>(ci_ptr);

                let app_info = VkApplicationInfo {
                    s_type: 0,
                    p_next: ptr::null(),
                    p_application_name: c"apple-cross-core".to_bytes_with_nul().as_ptr(),
                    application_version: 1,
                    p_engine_name: c"apple-cross-gpu".to_bytes_with_nul().as_ptr(),
                    engine_version: 1,
                    api_version: 1 << 22,
                };
                let ici = VkInstanceCreateInfo {
                    s_type: 1,
                    p_next: ptr::null(),
                    flags: 0,
                    p_application_info: &app_info,
                    enabled_layer_count: 0,
                    pp_enabled_layer_names: ptr::null(),
                    enabled_extension_count: 0,
                    pp_enabled_extension_names: ptr::null(),
                };
                let mut instance: VkInstance = ptr::null_mut();
                if vk_create_instance(&ici, ptr::null(), &mut instance) != 0 || instance.is_null() {
                    continue;
                }

                let attempt: Option<Self> = (|| {
                    let vk_enum_devs =
                        std::mem::transmute::<*mut c_void, VkEnumeratePhysicalDevicesFn>(resolve(
                            instance,
                            c"vkEnumeratePhysicalDevices".to_bytes_with_nul(),
                        )?);
                    let vk_get_props =
                        std::mem::transmute::<*mut c_void, VkGetPhysicalDevicePropertiesFn>(
                            resolve(
                                instance,
                                c"vkGetPhysicalDeviceProperties".to_bytes_with_nul(),
                            )?,
                        );
                    let vk_get_qprops = std::mem::transmute::<
                        *mut c_void,
                        VkGetPhysicalDeviceQueueFamilyPropertiesFn,
                    >(resolve(
                        instance,
                        c"vkGetPhysicalDeviceQueueFamilyProperties".to_bytes_with_nul(),
                    )?);
                    let vk_get_mem_props = std::mem::transmute::<
                        *mut c_void,
                        VkGetPhysicalDeviceMemoryPropertiesFn,
                    >(resolve(
                        instance,
                        c"vkGetPhysicalDeviceMemoryProperties".to_bytes_with_nul(),
                    )?);

                    let mut dev_count: u32 = 0;
                    if vk_enum_devs(instance, &mut dev_count, ptr::null_mut()) != 0
                        || dev_count == 0
                    {
                        return None;
                    }
                    let mut phys_devs = vec![ptr::null_mut(); dev_count as usize];
                    if vk_enum_devs(instance, &mut dev_count, phys_devs.as_mut_ptr()) != 0 {
                        return None;
                    }

                    let mut best: Option<VkBestDeviceCandidate> = None;

                    for &pdev in &phys_devs {
                        if pdev.is_null() {
                            continue;
                        }
                        let mut prop_raw = [0u8; 1024];
                        vk_get_props(pdev, prop_raw.as_mut_ptr());
                        let dev_type = u32::from_ne_bytes([
                            prop_raw[16],
                            prop_raw[17],
                            prop_raw[18],
                            prop_raw[19],
                        ]);
                        let name_slice = &prop_raw[20..276];
                        let end = name_slice
                            .iter()
                            .position(|&b| b == 0)
                            .unwrap_or(name_slice.len());
                        let dev_name = String::from_utf8_lossy(&name_slice[..end])
                            .trim()
                            .to_string();
                        let (rank, type_name, is_hw) = vk_device_type_rank_and_name(dev_type);

                        let mut qf_count: u32 = 0;
                        vk_get_qprops(pdev, &mut qf_count, ptr::null_mut());
                        if qf_count == 0 {
                            continue;
                        }
                        let mut qfs = vec![
                            VkQueueFamilyProperties {
                                queue_flags: 0,
                                queue_count: 0,
                                timestamp_valid_bits: 0,
                                min_image_transfer_granularity: [0; 3],
                            };
                            qf_count as usize
                        ];
                        vk_get_qprops(pdev, &mut qf_count, qfs.as_mut_ptr());
                        let Some(compute_qf) = qfs
                            .iter()
                            .position(|q| (q.queue_flags & 0x02) != 0 && q.queue_count > 0)
                        else {
                            continue;
                        };

                        let mut mprops: VkPhysicalDeviceMemoryProperties = std::mem::zeroed();
                        vk_get_mem_props(pdev, &mut mprops);
                        let mut coherent_mask: u32 = 0;
                        for m_idx in 0..(mprops.memory_type_count.min(32)) {
                            if (mprops.memory_types[m_idx as usize].property_flags & 0x06) == 0x06 {
                                coherent_mask |= 1u32 << m_idx;
                            }
                        }
                        if coherent_mask == 0 {
                            continue;
                        }

                        if best.as_ref().is_none_or(|b| rank > b.rank) {
                            best = Some(VkBestDeviceCandidate {
                                rank,
                                phys_dev: pdev,
                                queue_family_idx: compute_qf as u32,
                                device_name: dev_name,
                                device_type_name: type_name,
                                is_hardware_gpu: is_hw,
                                mem_props: mprops,
                                coherent_mask,
                            });
                        }
                    }

                    let chosen = best?;
                    let vk_create_device = std::mem::transmute::<*mut c_void, VkCreateDeviceFn>(
                        resolve(instance, c"vkCreateDevice".to_bytes_with_nul())?,
                    );
                    let prio: f32 = 1.0;
                    let qci = VkDeviceQueueCreateInfo {
                        s_type: 2,
                        p_next: ptr::null(),
                        flags: 0,
                        queue_family_index: chosen.queue_family_idx,
                        queue_count: 1,
                        p_queue_priorities: &prio,
                    };
                    let dci = VkDeviceCreateInfo {
                        s_type: 3,
                        p_next: ptr::null(),
                        flags: 0,
                        queue_create_info_count: 1,
                        p_queue_create_infos: &qci,
                        enabled_layer_count: 0,
                        pp_enabled_layer_names: ptr::null(),
                        enabled_extension_count: 0,
                        pp_enabled_extension_names: ptr::null(),
                        p_enabled_features: ptr::null(),
                    };
                    let mut device: VkDevice = ptr::null_mut();
                    if vk_create_device(chosen.phys_dev, &dci, ptr::null(), &mut device) != 0
                        || device.is_null()
                    {
                        return None;
                    }

                    let vk_get_queue = std::mem::transmute::<*mut c_void, VkGetDeviceQueueFn>(
                        resolve(instance, c"vkGetDeviceQueue".to_bytes_with_nul())?,
                    );
                    let mut queue: VkQueue = ptr::null_mut();
                    vk_get_queue(device, chosen.queue_family_idx, 0, &mut queue);
                    if queue.is_null() {
                        return None;
                    }

                    let vk_create_sm = std::mem::transmute::<*mut c_void, VkCreateShaderModuleFn>(
                        resolve(instance, c"vkCreateShaderModule".to_bytes_with_nul())?,
                    );
                    let vk_destroy_sm =
                        std::mem::transmute::<*mut c_void, VkDestroyShaderModuleFn>(resolve(
                            instance,
                            c"vkDestroyShaderModule".to_bytes_with_nul(),
                        )?);
                    let vk_create_dsl =
                        std::mem::transmute::<*mut c_void, VkCreateDescriptorSetLayoutFn>(resolve(
                            instance,
                            c"vkCreateDescriptorSetLayout".to_bytes_with_nul(),
                        )?);
                    let vk_destroy_dsl =
                        resolve(instance, c"vkDestroyDescriptorSetLayout".to_bytes_with_nul()).map(
                            |p| std::mem::transmute::<*mut c_void, VkDestroyDescriptorSetLayoutFn>(p),
                        );
                    let vk_create_pl =
                        std::mem::transmute::<*mut c_void, VkCreatePipelineLayoutFn>(resolve(
                            instance,
                            c"vkCreatePipelineLayout".to_bytes_with_nul(),
                        )?);
                    let vk_destroy_pl =
                        resolve(instance, c"vkDestroyPipelineLayout".to_bytes_with_nul())
                            .map(|p| std::mem::transmute::<*mut c_void, VkDestroyPipelineLayoutFn>(p));
                    let vk_create_cp =
                        std::mem::transmute::<*mut c_void, VkCreateComputePipelinesFn>(resolve(
                            instance,
                            c"vkCreateComputePipelines".to_bytes_with_nul(),
                        )?);
                    let vk_destroy_cp = resolve(instance, c"vkDestroyPipeline".to_bytes_with_nul())
                        .map(|p| std::mem::transmute::<*mut c_void, VkDestroyPipelineFn>(p));

                    let vk_create_dpool =
                        std::mem::transmute::<*mut c_void, VkCreateDescriptorPoolFn>(resolve(
                            instance,
                            c"vkCreateDescriptorPool".to_bytes_with_nul(),
                        )?);
                    let vk_destroy_dpool =
                        std::mem::transmute::<*mut c_void, VkDestroyDescriptorPoolFn>(resolve(
                            instance,
                            c"vkDestroyDescriptorPool".to_bytes_with_nul(),
                        )?);
                    let vk_alloc_dsets =
                        std::mem::transmute::<*mut c_void, VkAllocateDescriptorSetsFn>(resolve(
                            instance,
                            c"vkAllocateDescriptorSets".to_bytes_with_nul(),
                        )?);

                    // Allocate 1 persistent DescriptorPool covering all 4 built-in compute pipelines!
                    let pool_sz = VkDescriptorPoolSize {
                        ty: 7, // VK_DESCRIPTOR_TYPE_STORAGE_BUFFER
                        descriptor_count: 32,
                    };
                    let dpci = VkDescriptorPoolCreateInfo {
                        s_type: 33,
                        p_next: ptr::null(),
                        flags: 0,
                        max_sets: 8,
                        pool_size_count: 1,
                        p_pool_sizes: &pool_sz,
                    };
                    let mut dpool: VkDescriptorPool = 0;
                    if vk_create_dpool(device, &dpci, ptr::null(), &mut dpool) != 0 || dpool == 0 {
                        return None;
                    }

                    let compile_pipe =
                        |spv: &[u32], num_bindings: usize| -> Option<CachedVkPipeline> {
                            let smci = VkShaderModuleCreateInfo {
                                s_type: 16,
                                p_next: ptr::null(),
                                flags: 0,
                                code_size: spv.len() * 4,
                                p_code: spv.as_ptr(),
                            };
                            let mut sm: VkShaderModule = 0;
                            if vk_create_sm(device, &smci, ptr::null(), &mut sm) != 0 || sm == 0 {
                                return None;
                            }
                            let mut bindings = Vec::with_capacity(num_bindings);
                            for b_idx in 0..num_bindings {
                                bindings.push(VkDescriptorSetLayoutBinding {
                                    binding: b_idx as u32,
                                    descriptor_type: 7,
                                    descriptor_count: 1,
                                    stage_flags: 0x20,
                                    p_immutable_samplers: ptr::null(),
                                });
                            }
                            let dslci = VkDescriptorSetLayoutCreateInfo {
                                s_type: 32,
                                p_next: ptr::null(),
                                flags: 0,
                                binding_count: num_bindings as u32,
                                p_bindings: bindings.as_ptr(),
                            };
                            let mut dsl: VkDescriptorSetLayout = 0;
                            if vk_create_dsl(device, &dslci, ptr::null(), &mut dsl) != 0 {
                                vk_destroy_sm(device, sm, ptr::null());
                                return None;
                            }
                            let plci = VkPipelineLayoutCreateInfo {
                                s_type: 30,
                                p_next: ptr::null(),
                                flags: 0,
                                set_layout_count: 1,
                                p_set_layouts: &dsl,
                                push_constant_range_count: 0,
                                p_push_constant_ranges: ptr::null(),
                            };
                            let mut layout: VkPipelineLayout = 0;
                            if vk_create_pl(device, &plci, ptr::null(), &mut layout) != 0 {
                                vk_destroy_sm(device, sm, ptr::null());
                                return None;
                            }
                            let stage = VkPipelineShaderStageCreateInfo {
                                s_type: 18,
                                p_next: ptr::null(),
                                flags: 0,
                                stage: 0x20,
                                module: sm,
                                p_name: c"main".to_bytes_with_nul().as_ptr(),
                                p_specialization_info: ptr::null(),
                            };
                            let cpci = VkComputePipelineCreateInfo {
                                s_type: 29,
                                p_next: ptr::null(),
                                flags: 0,
                                stage,
                                layout,
                                base_pipeline_handle: 0,
                                base_pipeline_index: -1,
                            };
                            let mut pipeline: VkPipeline = 0;
                            let rc = vk_create_cp(device, 0, 1, &cpci, ptr::null(), &mut pipeline);
                            vk_destroy_sm(device, sm, ptr::null());
                            if rc != 0 || pipeline == 0 {
                                return None;
                            }
                            let dsai = VkDescriptorSetAllocateInfo {
                                s_type: 34,
                                p_next: ptr::null(),
                                descriptor_pool: dpool,
                                descriptor_set_count: 1,
                                p_set_layouts: &dsl,
                            };
                            let mut dset: VkDescriptorSet = 0;
                            if vk_alloc_dsets(device, &dsai, &mut dset) != 0 || dset == 0 {
                                return None;
                            }
                            Some(CachedVkPipeline {
                                _dsl: dsl,
                                layout,
                                pipeline,
                                dset,
                                num_bindings,
                            })
                        };

                    let pipe_dfa_monoid = compile_pipe(SPIRV_DFA_MONOID, 3)?;
                    let pipe_dfa_mask = compile_pipe(SPIRV_DFA_MASK, 5)?;
                    let pipe_sha256 = compile_pipe(SPIRV_SHA256_PAGES, 3)?;
                    let pipe_aarch64 = compile_pipe(SPIRV_AARCH64_ENCODE, 3)?;
                    let pipe_macho_reloc = compile_pipe(SPIRV_MACHO_RELOC, 4)?;

                    Some(Self {
                        host_tag: detect_vulkan_host_tag(cand),
                        driver_path: cand.to_string(),
                        device_name: chosen.device_name,
                        device_type_name: chosen.device_type_name,
                        is_hardware_gpu: chosen.is_hardware_gpu,
                        device,
                        queue,
                        queue_family_idx: chosen.queue_family_idx,
                        mem_type_bits_host_coherent: chosen.coherent_mask,
                        mem_props: chosen.mem_props,
                        _dpool: dpool,
                        pipe_dfa_monoid,
                        pipe_dfa_mask,
                        pipe_sha256,
                        pipe_aarch64,
                        pipe_macho_reloc,
                        vk_create_sm,
                        vk_destroy_sm,
                        vk_create_dsl,
                        vk_destroy_dsl,
                        vk_create_pl,
                        vk_destroy_pl,
                        vk_create_cp,
                        vk_destroy_cp,
                        vk_create_buffer: std::mem::transmute::<*mut c_void, VkCreateBufferFn>(
                            resolve(instance, c"vkCreateBuffer".to_bytes_with_nul())?,
                        ),
                        vk_destroy_buffer: std::mem::transmute::<*mut c_void, VkDestroyBufferFn>(
                            resolve(instance, c"vkDestroyBuffer".to_bytes_with_nul())?,
                        ),
                        vk_get_buf_mem_req: std::mem::transmute::<
                            *mut c_void,
                            VkGetBufferMemoryRequirementsFn,
                        >(resolve(
                            instance,
                            c"vkGetBufferMemoryRequirements".to_bytes_with_nul(),
                        )?),
                        vk_alloc_mem: std::mem::transmute::<*mut c_void, VkAllocateMemoryFn>(
                            resolve(instance, c"vkAllocateMemory".to_bytes_with_nul())?,
                        ),
                        vk_free_mem: std::mem::transmute::<*mut c_void, VkFreeMemoryFn>(resolve(
                            instance,
                            c"vkFreeMemory".to_bytes_with_nul(),
                        )?),
                        vk_bind_buf_mem: std::mem::transmute::<*mut c_void, VkBindBufferMemoryFn>(
                            resolve(instance, c"vkBindBufferMemory".to_bytes_with_nul())?,
                        ),
                        vk_map_mem: std::mem::transmute::<*mut c_void, VkMapMemoryFn>(resolve(
                            instance,
                            c"vkMapMemory".to_bytes_with_nul(),
                        )?),
                        vk_unmap_mem: std::mem::transmute::<*mut c_void, VkUnmapMemoryFn>(resolve(
                            instance,
                            c"vkUnmapMemory".to_bytes_with_nul(),
                        )?),
                        vk_create_dpool,
                        vk_destroy_dpool,
                        vk_alloc_dsets,
                        vk_update_dsets: std::mem::transmute::<
                            *mut c_void,
                            VkUpdateDescriptorSetsFn,
                        >(resolve(
                            instance,
                            c"vkUpdateDescriptorSets".to_bytes_with_nul(),
                        )?),
                        vk_create_cpool: std::mem::transmute::<*mut c_void, VkCreateCommandPoolFn>(
                            resolve(instance, c"vkCreateCommandPool".to_bytes_with_nul())?,
                        ),
                        vk_alloc_cmds: std::mem::transmute::<
                            *mut c_void,
                            VkAllocateCommandBuffersFn,
                        >(resolve(
                            instance,
                            c"vkAllocateCommandBuffers".to_bytes_with_nul(),
                        )?),
                        vk_begin_cmd: std::mem::transmute::<*mut c_void, VkBeginCommandBufferFn>(
                            resolve(instance, c"vkBeginCommandBuffer".to_bytes_with_nul())?,
                        ),
                        vk_end_cmd: std::mem::transmute::<*mut c_void, VkEndCommandBufferFn>(
                            resolve(instance, c"vkEndCommandBuffer".to_bytes_with_nul())?,
                        ),
                        vk_cmd_bind_pipe: std::mem::transmute::<*mut c_void, VkCmdBindPipelineFn>(
                            resolve(instance, c"vkCmdBindPipeline".to_bytes_with_nul())?,
                        ),
                        vk_cmd_bind_dsets: std::mem::transmute::<
                            *mut c_void,
                            VkCmdBindDescriptorSetsFn,
                        >(resolve(
                            instance,
                            c"vkCmdBindDescriptorSets".to_bytes_with_nul(),
                        )?),
                        vk_cmd_dispatch: std::mem::transmute::<*mut c_void, VkCmdDispatchFn>(
                            resolve(instance, c"vkCmdDispatch".to_bytes_with_nul())?,
                        ),
                        vk_queue_submit: std::mem::transmute::<*mut c_void, VkQueueSubmitFn>(
                            resolve(instance, c"vkQueueSubmit".to_bytes_with_nul())?,
                        ),
                        vk_queue_wait_idle: std::mem::transmute::<*mut c_void, VkQueueWaitIdleFn>(
                            resolve(instance, c"vkQueueWaitIdle".to_bytes_with_nul())?,
                        ),
                        _lib: lib,
                        arena: Mutex::new(VulkanPersistentArena::new()),
                    })
                })();

                if let Some(vk_ok) = attempt {
                    return Some(vk_ok);
                }
            }
        }
        None
    }

    fn pick_mem_type(&self, req_bits: u32) -> Option<u32> {
        let limit = self.mem_props.memory_type_count.min(32);
        let mask = req_bits & self.mem_type_bits_host_coherent;
        (0..limit)
            .find(|&idx| (mask & (1u32 << idx)) != 0)
            .or_else(|| (0..limit).find(|&idx| (self.mem_type_bits_host_coherent & (1u32 << idx)) != 0))
    }

    /// Ensure persistent resettable CommandBuffer and persistent mapped `HOST_COHERENT` `VkBuffer`
    /// slot `slot_idx` (`>= min_bytes`) exist, avoiding per-call WDDM `vkAllocateMemory` syscalls!
    unsafe fn ensure_vk_slot(
        &self,
        arena: &mut VulkanPersistentArena,
        slot_idx: usize,
        min_bytes: usize,
    ) -> Result<VkPersistentSlot, String> {
        if arena.cpool == 0 || arena.cmd.is_null() {
            let cpci = VkCommandPoolCreateInfo {
                s_type: 39,
                p_next: ptr::null(),
                flags: 0x02, // VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT
                queue_family_index: self.queue_family_idx,
            };
            if unsafe { (self.vk_create_cpool)(self.device, &cpci, ptr::null(), &mut arena.cpool) }
                != 0
                || arena.cpool == 0
            {
                return Err("vkCreateCommandPool failed".to_string());
            }
            let cbai = VkCommandBufferAllocateInfo {
                s_type: 40,
                p_next: ptr::null(),
                command_pool: arena.cpool,
                level: 0,
                command_buffer_count: 1,
            };
            if unsafe { (self.vk_alloc_cmds)(self.device, &cbai, &mut arena.cmd) } != 0
                || arena.cmd.is_null()
            {
                return Err("vkAllocateCommandBuffers failed".to_string());
            }
        }

        let cur = arena.slots[slot_idx];
        if cur.cap >= min_bytes && cur.buf != 0 && !cur.mapped.is_null() {
            return Ok(cur);
        }

        let floor = if slot_idx <= 1 {
            4 * 1024 * 1024 // 4 MiB floor for primary data slots
        } else {
            256 * 1024
        };
        let new_cap = align_up_256(min_bytes.max(floor).max(cur.cap.saturating_mul(2)));
        let bci = VkBufferCreateInfo {
            s_type: 12,
            p_next: ptr::null(),
            flags: 0,
            size: new_cap as u64,
            usage: 0x20, // VK_BUFFER_USAGE_STORAGE_BUFFER_BIT
            sharing_mode: 0,
            queue_family_index_count: 0,
            p_queue_family_indices: ptr::null(),
        };
        let mut vb: VkBuffer = 0;
        if unsafe { (self.vk_create_buffer)(self.device, &bci, ptr::null(), &mut vb) } != 0 {
            return Err("vkCreateBuffer failed".to_string());
        }
        let mut req = VkMemoryRequirements {
            size: 0,
            alignment: 0,
            memory_type_bits: 0,
        };
        unsafe { (self.vk_get_buf_mem_req)(self.device, vb, &mut req) };
        let Some(mem_idx) = self.pick_mem_type(req.memory_type_bits) else {
            unsafe { (self.vk_destroy_buffer)(self.device, vb, ptr::null()) };
            return Err("No HOST_VISIBLE|HOST_COHERENT Vulkan memory type".to_string());
        };
        let alloc_sz = req.size.max(new_cap as u64);
        let mai = VkMemoryAllocateInfo {
            s_type: 5,
            p_next: ptr::null(),
            allocation_size: alloc_sz,
            memory_type_index: mem_idx,
        };
        let mut vm: VkDeviceMemory = 0;
        if unsafe { (self.vk_alloc_mem)(self.device, &mai, ptr::null(), &mut vm) } != 0 {
            unsafe { (self.vk_destroy_buffer)(self.device, vb, ptr::null()) };
            return Err("vkAllocateMemory failed".to_string());
        }
        if unsafe { (self.vk_bind_buf_mem)(self.device, vb, vm, 0) } != 0 {
            unsafe {
                (self.vk_destroy_buffer)(self.device, vb, ptr::null());
                (self.vk_free_mem)(self.device, vm, ptr::null());
            }
            return Err("vkBindBufferMemory failed".to_string());
        }
        let mut mapped: *mut c_void = ptr::null_mut();
        if unsafe { (self.vk_map_mem)(self.device, vm, 0, new_cap as u64, 0, &mut mapped) } != 0
            || mapped.is_null()
        {
            unsafe {
                (self.vk_destroy_buffer)(self.device, vb, ptr::null());
                (self.vk_free_mem)(self.device, vm, ptr::null());
            }
            return Err("vkMapMemory failed".to_string());
        }

        if cur.buf != 0 {
            unsafe {
                (self.vk_unmap_mem)(self.device, cur.mem);
                (self.vk_destroy_buffer)(self.device, cur.buf, ptr::null());
                (self.vk_free_mem)(self.device, cur.mem, ptr::null());
            }
        }
        let next = VkPersistentSlot {
            buf: vb,
            mem: vm,
            mapped: mapped.cast::<u8>(),
            cap: new_cap,
        };
        arena.slots[slot_idx] = next;
        Ok(next)
    }

    fn run_pipeline(
        &self,
        pipe: &CachedVkPipeline,
        inputs: &[(&[u8], usize)],
        groups_x: u32,
    ) -> Result<Vec<Vec<u8>>, String> {
        debug_assert_eq!(inputs.len(), pipe.num_bindings);
        let mut arena = self.arena.lock().map_err(|_| "Vulkan arena mutex poisoned")?;
        unsafe {
            let n = inputs.len();
            let mut active_slots = Vec::with_capacity(n);
            let mut active_ranges = Vec::with_capacity(n);

            for (slot_idx, &(init_bytes, logical_len)) in inputs.iter().enumerate() {
                let mut sz = init_bytes.len().max(logical_len).max(16);
                if sz % 4 != 0 {
                    sz += 4 - (sz % 4);
                }
                let slot = self.ensure_vk_slot(&mut arena, slot_idx, sz)?;
                if !init_bytes.is_empty() {
                    ptr::copy_nonoverlapping(init_bytes.as_ptr(), slot.mapped, init_bytes.len());
                    if sz > init_bytes.len() {
                        ptr::write_bytes(
                            slot.mapped.add(init_bytes.len()),
                            0,
                            sz - init_bytes.len(),
                        );
                    }
                } else if sz <= 64 {
                    ptr::write_bytes(slot.mapped, 0, sz);
                }
                active_slots.push(slot);
                active_ranges.push(sz);
            }

            let mut dbis = Vec::with_capacity(n);
            for i in 0..n {
                dbis.push(VkDescriptorBufferInfo {
                    buffer: active_slots[i].buf,
                    offset: 0,
                    range: active_ranges[i] as u64,
                });
            }
            let mut writes = Vec::with_capacity(n);
            for (i, dbi) in dbis.iter().enumerate() {
                writes.push(VkWriteDescriptorSet {
                    s_type: 35,
                    p_next: ptr::null(),
                    dst_set: pipe.dset,
                    dst_binding: i as u32,
                    dst_array_element: 0,
                    descriptor_count: 1,
                    descriptor_type: 7,
                    p_image_info: ptr::null(),
                    p_buffer_info: dbi,
                    p_texel_buffer_view: ptr::null(),
                });
            }
            (self.vk_update_dsets)(self.device, n as u32, writes.as_ptr(), 0, ptr::null());

            let cmd = arena.cmd;
            let cbbi = VkCommandBufferBeginInfo {
                s_type: 42,
                p_next: ptr::null(),
                flags: 1, // VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT (resets resettable cmdbuf)
                p_inheritance_info: ptr::null(),
            };
            let _ = (self.vk_begin_cmd)(cmd, &cbbi);
            (self.vk_cmd_bind_pipe)(cmd, 1, pipe.pipeline);
            (self.vk_cmd_bind_dsets)(cmd, 1, pipe.layout, 0, 1, &pipe.dset, 0, ptr::null());
            (self.vk_cmd_dispatch)(cmd, groups_x.max(1), 1, 1);
            let _ = (self.vk_end_cmd)(cmd);

            let si = VkSubmitInfo {
                s_type: 4,
                p_next: ptr::null(),
                wait_semaphore_count: 0,
                p_wait_semaphores: ptr::null(),
                p_wait_dst_stage_mask: ptr::null(),
                command_buffer_count: 1,
                p_command_buffers: &cmd,
                signal_semaphore_count: 0,
                p_signal_semaphores: ptr::null(),
            };
            let rc_sub = (self.vk_queue_submit)(self.queue, 1, &si, 0);
            let rc_wait = (self.vk_queue_wait_idle)(self.queue);
            if rc_sub != 0 || rc_wait != 0 {
                return Err(format!(
                    "Vulkan compute submit/wait failed ({rc_sub}, {rc_wait})"
                ));
            }

            let mut results = Vec::with_capacity(n);
            for (i, &(_, want)) in inputs.iter().enumerate() {
                let mut out_vec = vec![0u8; want];
                if want > 0 {
                    ptr::copy_nonoverlapping(active_slots[i].mapped, out_vec.as_mut_ptr(), want);
                }
                results.push(out_vec);
            }
            Ok(results)
        }
    }

    /// Compile and execute an arbitrary dynamic SPIR-V compute shader (`entry_name`, up to 6 SSBO
    /// bindings) live on the active Vulkan device — used by `shader-matrix` live SPIR-V verification!
    fn execute_custom_spirv(
        &self,
        spirv_words: &[u32],
        entry_name: &str,
        inputs: &[(&[u8], usize)],
        groups_x: u32,
    ) -> Result<Vec<Vec<u8>>, String> {
        if inputs.is_empty() || inputs.len() > 6 {
            return Err(format!(
                "Custom SPIR-V execution requires 1..=6 SSBO bindings, got {}",
                inputs.len()
            ));
        }
        unsafe {
            let smci = VkShaderModuleCreateInfo {
                s_type: 16,
                p_next: ptr::null(),
                flags: 0,
                code_size: spirv_words.len() * 4,
                p_code: spirv_words.as_ptr(),
            };
            let mut sm: VkShaderModule = 0;
            if (self.vk_create_sm)(self.device, &smci, ptr::null(), &mut sm) != 0 || sm == 0 {
                return Err("vkCreateShaderModule rejected generated SPIR-V binary".to_string());
            }
            let mut bindings = Vec::with_capacity(inputs.len());
            for b_idx in 0..inputs.len() {
                bindings.push(VkDescriptorSetLayoutBinding {
                    binding: b_idx as u32,
                    descriptor_type: 7,
                    descriptor_count: 1,
                    stage_flags: 0x20,
                    p_immutable_samplers: ptr::null(),
                });
            }
            let dslci = VkDescriptorSetLayoutCreateInfo {
                s_type: 32,
                p_next: ptr::null(),
                flags: 0,
                binding_count: inputs.len() as u32,
                p_bindings: bindings.as_ptr(),
            };
            let mut dsl: VkDescriptorSetLayout = 0;
            if (self.vk_create_dsl)(self.device, &dslci, ptr::null(), &mut dsl) != 0 {
                (self.vk_destroy_sm)(self.device, sm, ptr::null());
                return Err("vkCreateDescriptorSetLayout failed".to_string());
            }
            let plci = VkPipelineLayoutCreateInfo {
                s_type: 30,
                p_next: ptr::null(),
                flags: 0,
                set_layout_count: 1,
                p_set_layouts: &dsl,
                push_constant_range_count: 0,
                p_push_constant_ranges: ptr::null(),
            };
            let mut layout: VkPipelineLayout = 0;
            if (self.vk_create_pl)(self.device, &plci, ptr::null(), &mut layout) != 0 {
                if let Some(f) = self.vk_destroy_dsl {
                    f(self.device, dsl, ptr::null());
                }
                (self.vk_destroy_sm)(self.device, sm, ptr::null());
                return Err("vkCreatePipelineLayout failed".to_string());
            }
            let mut entry_nul = Vec::with_capacity(entry_name.len() + 1);
            entry_nul.extend_from_slice(entry_name.as_bytes());
            entry_nul.push(0);
            let stage = VkPipelineShaderStageCreateInfo {
                s_type: 18,
                p_next: ptr::null(),
                flags: 0,
                stage: 0x20,
                module: sm,
                p_name: entry_nul.as_ptr(),
                p_specialization_info: ptr::null(),
            };
            let cpci = VkComputePipelineCreateInfo {
                s_type: 29,
                p_next: ptr::null(),
                flags: 0,
                stage,
                layout,
                base_pipeline_handle: 0,
                base_pipeline_index: -1,
            };
            let mut pipeline: VkPipeline = 0;
            let rc = (self.vk_create_cp)(self.device, 0, 1, &cpci, ptr::null(), &mut pipeline);
            (self.vk_destroy_sm)(self.device, sm, ptr::null());
            if rc != 0 || pipeline == 0 {
                if let Some(f) = self.vk_destroy_pl {
                    f(self.device, layout, ptr::null());
                }
                if let Some(f) = self.vk_destroy_dsl {
                    f(self.device, dsl, ptr::null());
                }
                return Err(format!("vkCreateComputePipelines failed: {rc}"));
            }

            let pool_sz = VkDescriptorPoolSize {
                ty: 7,
                descriptor_count: inputs.len() as u32,
            };
            let dpci = VkDescriptorPoolCreateInfo {
                s_type: 33,
                p_next: ptr::null(),
                flags: 0,
                max_sets: 1,
                pool_size_count: 1,
                p_pool_sizes: &pool_sz,
            };
            let mut temp_dpool: VkDescriptorPool = 0;
            if (self.vk_create_dpool)(self.device, &dpci, ptr::null(), &mut temp_dpool) != 0 {
                if let Some(f) = self.vk_destroy_cp {
                    f(self.device, pipeline, ptr::null());
                }
                return Err("vkCreateDescriptorPool failed".to_string());
            }
            let dsai = VkDescriptorSetAllocateInfo {
                s_type: 34,
                p_next: ptr::null(),
                descriptor_pool: temp_dpool,
                descriptor_set_count: 1,
                p_set_layouts: &dsl,
            };
            let mut dset: VkDescriptorSet = 0;
            let alloc_rc = (self.vk_alloc_dsets)(self.device, &dsai, &mut dset);
            let res = if alloc_rc == 0 && dset != 0 {
                let temp_pipe = CachedVkPipeline {
                    _dsl: dsl,
                    layout,
                    pipeline,
                    dset,
                    num_bindings: inputs.len(),
                };
                self.run_pipeline(&temp_pipe, inputs, groups_x)
            } else {
                Err("vkAllocateDescriptorSets failed".to_string())
            };

            (self.vk_destroy_dpool)(self.device, temp_dpool, ptr::null());
            if let Some(f) = self.vk_destroy_cp {
                f(self.device, pipeline, ptr::null());
            }
            if let Some(f) = self.vk_destroy_pl {
                f(self.device, layout, ptr::null());
            }
            if let Some(f) = self.vk_destroy_dsl {
                f(self.device, dsl, ptr::null());
            }
            res
        }
    }

    fn dfa_lex_mask(&self, src: &[u8]) -> Result<DfaMaskOutput, String> {
        if src.is_empty() {
            return Ok(DfaMaskOutput {
                masked: Vec::new(),
                chunk_brace_deltas: Vec::new(),
                net_brace_delta: 0,
                end_dfa_state: 0,
                backend_used: self.host_tag,
            });
        }
        let total_len = src.len() as u32;
        let num_chunks = src.len().div_ceil(64) as u32;
        let groups = num_chunks.div_ceil(64);
        let mut params = [0u8; 8];
        params[..4].copy_from_slice(&total_len.to_le_bytes());
        params[4..8].copy_from_slice(&num_chunks.to_le_bytes());

        let monoid_bytes = (num_chunks as usize) * 8;
        let pass_a = self.run_pipeline(
            &self.pipe_dfa_monoid,
            &[(&params, 8), (src, src.len()), (&[], monoid_bytes)],
            groups,
        )?;
        let monoid_raw = &pass_a[2];
        let mut monoids = Vec::with_capacity((num_chunks as usize) * 2);
        for chunk4 in monoid_raw.chunks_exact(4) {
            monoids.push(u32::from_le_bytes([chunk4[0], chunk4[1], chunk4[2], chunk4[3]]));
        }
        let (start_states, end_dfa_state) =
            compose_dfa_monoid_prefix(&monoids, num_chunks as usize);
        let mut st_bytes = Vec::with_capacity(start_states.len() * 4);
        for s in &start_states {
            st_bytes.extend_from_slice(&s.to_le_bytes());
        }

        let masked_cap = (num_chunks as usize) * 64;
        let deltas_cap = (num_chunks as usize) * 4;
        let pass_b = self.run_pipeline(
            &self.pipe_dfa_mask,
            &[
                (&params, 8),
                (src, src.len()),
                (&st_bytes, st_bytes.len()),
                (&[], masked_cap),
                (&[], deltas_cap),
            ],
            groups,
        )?;
        let mut masked = pass_b[3].clone();
        masked.truncate(src.len());
        let mut deltas = Vec::with_capacity(num_chunks as usize);
        for c4 in pass_b[4].chunks_exact(4) {
            deltas.push(i32::from_le_bytes([c4[0], c4[1], c4[2], c4[3]]));
        }
        let net_brace_delta: i32 = deltas.iter().copied().sum();
        Ok(DfaMaskOutput {
            masked,
            chunk_brace_deltas: deltas,
            net_brace_delta,
            end_dfa_state,
            backend_used: self.host_tag,
        })
    }

    fn sha256_4k_pages(&self, data: &[u8]) -> Result<(Vec<[u8; 32]>, &'static str), String> {
        if data.is_empty() {
            return Ok((Vec::new(), self.host_tag));
        }
        let total_len = data.len() as u32;
        let num_pages = data.len().div_ceil(4096) as u32;
        let groups = num_pages.div_ceil(64);
        let mut params = [0u8; 8];
        params[..4].copy_from_slice(&total_len.to_le_bytes());
        params[4..8].copy_from_slice(&num_pages.to_le_bytes());

        let out_bytes = (num_pages as usize) * 32;
        let outs = self.run_pipeline(
            &self.pipe_sha256,
            &[(&params, 8), (data, data.len()), (&[], out_bytes)],
            groups,
        )?;
        let mut digests = Vec::with_capacity(num_pages as usize);
        for chunk32 in outs[2].chunks_exact(32) {
            let mut arr = [0u8; 32];
            arr.copy_from_slice(chunk32);
            digests.push(arr);
        }
        Ok((digests, self.host_tag))
    }

    fn encode_aarch64_ir(&self, ir_ops: &[[u32; 4]]) -> Result<(Vec<u32>, &'static str), String> {
        if ir_ops.is_empty() {
            return Ok((Vec::new(), self.host_tag));
        }
        let num_ops = ir_ops.len() as u32;
        let groups = num_ops.div_ceil(64);
        let params = num_ops.to_le_bytes();
        let mut ir_bytes = Vec::with_capacity(ir_ops.len() * 16);
        for op in ir_ops {
            for w in op {
                ir_bytes.extend_from_slice(&w.to_le_bytes());
            }
        }
        let out_bytes = ir_ops.len() * 4;
        let outs = self.run_pipeline(
            &self.pipe_aarch64,
            &[(&params, 4), (&ir_bytes, ir_bytes.len()), (&[], out_bytes)],
            groups,
        )?;
        let mut mc = Vec::with_capacity(ir_ops.len());
        for c4 in outs[2].chunks_exact(4) {
            mc.push(u32::from_le_bytes([c4[0], c4[1], c4[2], c4[3]]));
        }
        Ok((mc, self.host_tag))
    }

    #[allow(dead_code)]
    fn macho_reloc_remap(
        &self,
        in_tasks: &[[u32; 4]],
        remap_table: &[u32],
    ) -> Result<(Vec<[u32; 2]>, &'static str), String> {
        if in_tasks.is_empty() {
            return Ok((Vec::new(), self.host_tag));
        }
        let num_relocs = in_tasks.len() as u32;
        let groups = num_relocs.div_ceil(64);
        let params = num_relocs.to_le_bytes();
        let mut task_bytes = Vec::with_capacity(in_tasks.len() * 16);
        for t in in_tasks {
            for w in t {
                task_bytes.extend_from_slice(&w.to_le_bytes());
            }
        }
        let mut remap_bytes = Vec::with_capacity(remap_table.len().max(1) * 4);
        if remap_table.is_empty() {
            remap_bytes.extend_from_slice(&0u32.to_le_bytes());
        } else {
            for &w in remap_table {
                remap_bytes.extend_from_slice(&w.to_le_bytes());
            }
        }
        let out_bytes = in_tasks.len() * 8;
        let outs = self.run_pipeline(
            &self.pipe_macho_reloc,
            &[
                (&params, 4),
                (&task_bytes, task_bytes.len()),
                (&remap_bytes, remap_bytes.len()),
                (&[], out_bytes),
            ],
            groups,
        )?;
        let mut res = Vec::with_capacity(in_tasks.len());
        for c8 in outs[3].chunks_exact(8) {
            let a = u32::from_le_bytes([c8[0], c8[1], c8[2], c8[3]]);
            let w = u32::from_le_bytes([c8[4], c8[5], c8[6], c8[7]]);
            res.push([a, w]);
        }
        Ok((res, self.host_tag))
    }
}

// ============================================================================
// Backend 3: Lockstep CPU SIMD Implementation (100% Bit-Exact Reference)
// ============================================================================

#[inline(always)]
pub fn step_dfa_cpu(st: u32, b: u8) -> u32 {
    match st {
        0 => match b {
            b'/' => 1,
            b'"' => 5,
            b'\'' => 7,
            _ => 0,
        },
        1 => match b {
            b'/' => 2,
            b'*' => 3,
            b'"' => 5,
            b'\'' => 7,
            _ => 0,
        },
        2 => {
            if b == b'\n' {
                0
            } else {
                2
            }
        }
        3 => {
            if b == b'*' {
                4
            } else {
                3
            }
        }
        4 => match b {
            b'/' => 0,
            b'*' => 4,
            _ => 3,
        },
        5 => match b {
            b'\\' => 6,
            b'"' => 0,
            _ => 5,
        },
        6 => 5,
        7 => match b {
            b'\\' => 8,
            b'\'' => 0,
            _ => 7,
        },
        _ => 7,
    }
}

#[inline(always)]
fn compose_dfa_monoid_prefix(monoid_words: &[u32], num_chunks: usize) -> (Vec<u32>, u32) {
    let mut start_states = Vec::with_capacity(num_chunks);
    let mut cur: u32 = 0;
    for idx in 0..num_chunks {
        start_states.push(cur);
        let lo = monoid_words[idx * 2];
        let hi = monoid_words[idx * 2 + 1];
        cur = if cur == 8 {
            hi & 0xF
        } else {
            (lo >> (cur * 4)) & 0xF
        };
    }
    (start_states, cur)
}

pub fn cpu_dfa_lex_mask(src: &[u8]) -> DfaMaskOutput {
    if src.is_empty() {
        return DfaMaskOutput {
            masked: Vec::new(),
            chunk_brace_deltas: Vec::new(),
            net_brace_delta: 0,
            end_dfa_state: 0,
            backend_used: "cpu-simd",
        };
    }
    let num_chunks = src.len().div_ceil(64);
    let compute_monoid = |gid: usize| -> [u32; 2] {
        let base = gid * 64;
        let end = (base + 64).min(src.len());
        let mut lo: u32 = 0x7654_3210;
        let mut hi: u32 = 0x0000_0008;
        for &ch in &src[base..end] {
            let mut new_lo = 0u32;
            for s in 0..8u32 {
                let cur = (lo >> (s * 4)) & 0xF;
                let nxt = step_dfa_cpu(cur, ch);
                new_lo |= nxt << (s * 4);
            }
            hi = step_dfa_cpu(hi & 0xF, ch);
            lo = new_lo;
        }
        [lo, hi]
    };

    #[cfg(not(target_arch = "wasm32"))]
    let pairs: Vec<[u32; 2]> = if num_chunks >= 64 {
        (0..num_chunks).into_par_iter().map(compute_monoid).collect()
    } else {
        (0..num_chunks).map(compute_monoid).collect()
    };
    #[cfg(target_arch = "wasm32")]
    let pairs: Vec<[u32; 2]> = (0..num_chunks).map(compute_monoid).collect();

    let mut flat_monoids = Vec::with_capacity(num_chunks * 2);
    for p in pairs {
        flat_monoids.push(p[0]);
        flat_monoids.push(p[1]);
    }
    let (start_states, end_dfa_state) = compose_dfa_monoid_prefix(&flat_monoids, num_chunks);

    let apply_chunk = |gid: usize| -> ([u8; 64], i32) {
        let base = gid * 64;
        let end = (base + 64).min(src.len());
        let mut st = start_states[gid];
        let mut delta: i32 = 0;
        let mut out_chunk = [0u8; 64];
        for (off, &ch) in src[base..end].iter().enumerate() {
            let pos = base + off;
            let nxt = step_dfa_cpu(st, ch);
            let mut out_b = ch;
            if st == 2 || st == 3 || st == 4 {
                out_b = if ch == b'\n' { b'\n' } else { b' ' };
            } else if st == 1 && (nxt == 2 || nxt == 3) {
                out_b = b' ';
            } else if (st == 0 || st == 1) && ch == b'/' {
                if let Some(&peek) = src.get(pos + 1) {
                    if peek == b'/' || peek == b'*' {
                        out_b = b' ';
                    }
                }
            } else if st == 5 || st == 6 {
                out_b = if nxt == 0 && st == 5 { b'"' } else { b' ' };
            } else if st == 7 || st == 8 {
                out_b = if nxt == 0 && st == 7 { b'\'' } else { b' ' };
            } else if st == 0 || (st == 1 && nxt == 0) {
                if ch == b'{' {
                    delta += 1;
                } else if ch == b'}' {
                    delta -= 1;
                }
            }
            out_chunk[off] = out_b;
            st = nxt;
        }
        (out_chunk, delta)
    };

    #[cfg(not(target_arch = "wasm32"))]
    let chunk_outs: Vec<([u8; 64], i32)> = if num_chunks >= 64 {
        (0..num_chunks).into_par_iter().map(apply_chunk).collect()
    } else {
        (0..num_chunks).map(apply_chunk).collect()
    };
    #[cfg(target_arch = "wasm32")]
    let chunk_outs: Vec<([u8; 64], i32)> = (0..num_chunks).map(apply_chunk).collect();

    let mut masked = Vec::with_capacity(num_chunks * 64);
    let mut deltas = Vec::with_capacity(num_chunks);
    for (c, d) in chunk_outs {
        masked.extend_from_slice(&c);
        deltas.push(d);
    }
    masked.truncate(src.len());
    let net_brace_delta: i32 = deltas.iter().copied().sum();
    DfaMaskOutput {
        masked,
        chunk_brace_deltas: deltas,
        net_brace_delta,
        end_dfa_state,
        backend_used: "cpu-simd",
    }
}

const SHA256_K_CPU: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
    0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
    0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
    0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
    0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
    0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
    0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
    0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
    0xc67178f2,
];

#[inline]
pub fn sha256_single_page_cpu(page: &[u8]) -> [u8; 32] {
    let mut h0: u32 = 0x6a09e667;
    let mut h1: u32 = 0xbb67ae85;
    let mut h2: u32 = 0x3c6ef372;
    let mut h3: u32 = 0xa54ff53a;
    let mut h4: u32 = 0x510e527f;
    let mut h5: u32 = 0x9b05688c;
    let mut h6: u32 = 0x1f83d9ab;
    let mut h7: u32 = 0x5be0cd19;

    let bit_len = (page.len() as u64) * 8;
    let total_blocks = (page.len() + 72) >> 6;
    for blk in 0..total_blocks {
        let mut w = [0u32; 64];
        let blk_start = blk * 64;
        for (i, wi) in w.iter_mut().take(16).enumerate() {
            let mut word = 0u32;
            for b in 0..4 {
                let pos = blk_start + i * 4 + b;
                let byte_val = if pos < page.len() {
                    page[pos]
                } else if pos == page.len() {
                    0x80
                } else if blk + 1 == total_blocks && pos >= blk_start + 56 {
                    let shift = (blk_start + 63 - pos) * 8;
                    ((bit_len >> shift) & 0xFF) as u8
                } else {
                    0
                };
                word = (word << 8) | (byte_val as u32);
            }
            *wi = word;
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h) =
            (h0, h1, h2, h3, h4, h5, h6, h7);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K_CPU[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
        h5 = h5.wrapping_add(f);
        h6 = h6.wrapping_add(g);
        h7 = h7.wrapping_add(h);
    }

    let mut out = [0u8; 32];
    for (idx, word) in [h0, h1, h2, h3, h4, h5, h6, h7].into_iter().enumerate() {
        out[idx * 4..idx * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub fn cpu_sha256_4k_pages(data: &[u8]) -> Vec<[u8; 32]> {
    let n_pages = data.len().div_ceil(4096);
    #[cfg(not(target_arch = "wasm32"))]
    if n_pages >= 64 {
        return (0..n_pages)
            .into_par_iter()
            .map(|p| {
                let s = p * 4096;
                let e = (s + 4096).min(data.len());
                sha256_single_page_cpu(&data[s..e])
            })
            .collect();
    }
    (0..n_pages)
        .map(|p| {
            let s = p * 4096;
            let e = (s + 4096).min(data.len());
            sha256_single_page_cpu(&data[s..e])
        })
        .collect()
}

#[inline(always)]
pub fn encode_aarch64_op_cpu(ir: [u32; 4]) -> u32 {
    let [op, regs, imm, aux] = ir;
    let rd = regs & 0x1F;
    let rn = (regs >> 8) & 0x1F;
    let rm = (regs >> 16) & 0x1F;
    let cond = (regs >> 24) & 0xF;

    match op {
        0 => 0xD503_201F,
        1 => {
            let simm7 = -((imm as i32) / 8);
            0xA980_0000 | (((simm7 as u32) & 0x7F) << 15) | (30 << 10) | (31 << 5) | 29
        }
        2 => {
            let simm7 = (imm as i32) / 8;
            0xA8C0_0000 | (((simm7 as u32) & 0x7F) << 15) | (30 << 10) | (31 << 5) | 29
        }
        3 => 0x9100_03FD,
        4 => 0xD100_03FF | ((imm & 0xFFF) << 10),
        5 => 0x9100_03FF | ((imm & 0xFFF) << 10),
        6 => 0xD65F_03C0,
        7 => 0xD280_0000 | ((aux & 0x3) << 21) | ((imm & 0xFFFF) << 5) | rd,
        8 => 0xF280_0000 | ((aux & 0x3) << 21) | ((imm & 0xFFFF) << 5) | rd,
        9 => 0x9280_0000 | ((aux & 0x3) << 21) | ((imm & 0xFFFF) << 5) | rd,
        10 => 0x8B00_0000 | (rm << 16) | (rn << 5) | rd,
        11 => 0xCB00_0000 | (rm << 16) | (rn << 5) | rd,
        12 => 0x9B00_7C00 | (rm << 16) | (rn << 5) | rd,
        13 => 0x9AC0_0C00 | (rm << 16) | (rn << 5) | rd,
        14 => 0x9B00_8000 | (rm << 16) | ((aux & 0x1F) << 10) | (rn << 5) | rd,
        15 => 0x8A00_0000 | (rm << 16) | (rn << 5) | rd,
        16 => 0xAA00_0000 | (rm << 16) | (rn << 5) | rd,
        17 => 0xCA00_0000 | (rm << 16) | (rn << 5) | rd,
        18 => 0x9AC0_2000 | (rm << 16) | (rn << 5) | rd,
        19 => 0x9AC0_2800 | (rm << 16) | (rn << 5) | rd,
        20 => 0xEB00_001F | (rm << 16) | (rn << 5),
        21 => 0x9A9F_07E0 | ((cond ^ 1) << 12) | rd,
        22 => 0xF800_03A0 | ((imm & 0x1FF) << 12) | rd,
        23 => 0xF840_03A0 | ((imm & 0x1FF) << 12) | rd,
        24 => 0x1400_0000 | (imm & 0x03FF_FFFF),
        25 => 0xB400_0000 | ((imm & 0x7FFFF) << 5) | rd,
        26 => 0xB500_0000 | ((imm & 0x7FFFF) << 5) | rd,
        27 => 0x9400_0000 | (imm & 0x03FF_FFFF),
        28 => 0x9000_0000 | rd,
        29 => 0x9100_0000 | ((imm & 0xFFF) << 10) | (rn << 5) | rd,
        30 => 0xF940_0000 | ((imm & 0xFFF) << 10) | (rn << 5) | rd,
        31 => 0x9100_0000 | ((imm & 0xFFF) << 10) | (rn << 5) | rd,
        32 => 0xF900_03E0 | (((imm >> 3) & 0xFFF) << 10) | rd,
        33 => 0xF940_03E0 | (((imm >> 3) & 0xFFF) << 10) | rd,
        34 => 0xF940_0000 | (rn << 5) | rd,
        35 => 0xF900_0000 | (rn << 5) | rd,
        36 => 0x3980_0000 | (rn << 5) | rd,
        37 => 0x3900_0000 | (rn << 5) | rd,
        38 => 0x9340_7C00 | (rn << 5) | rd,
        39 => 0x9AC0_0800 | (rm << 16) | (rn << 5) | rd,
        40 => 0x9AC0_2400 | (rm << 16) | (rn << 5) | rd,
        41 => 0x2A00_03E0 | (rn << 16) | rd,
        42 => 0x3940_0000 | (rn << 5) | rd,
        43 => 0x7980_0000 | (rn << 5) | rd,
        44 => 0x7940_0000 | (rn << 5) | rd,
        45 => 0x7900_0000 | (rn << 5) | rd,
        46 => 0xB980_0000 | (rn << 5) | rd,
        47 => 0xB940_0000 | (rn << 5) | rd,
        48 => 0xB900_0000 | (rn << 5) | rd,
        49 => 0xB980_0000 | ((imm & 0xFFF) << 10) | (rn << 5) | rd,
        50 => 0x9100_03E0 | ((imm & 0xFFF) << 10) | rd,
        51 => 0xD63F_0000 | (rn << 5),
        52 => 0x9E67_0000 | (rn << 5) | rd,
        53 => 0x9E66_0000 | (rn << 5) | rd,
        54 => 0x1E27_0000 | (rn << 5) | rd,
        55 => 0x1E26_0000 | (rn << 5) | rd,
        56 => 0x1E22_C000 | (rn << 5) | rd,
        57 => 0x1E62_4000 | (rn << 5) | rd,
        58 => 0x9E62_0000 | (rn << 5) | rd,
        59 => 0x9E63_0000 | (rn << 5) | rd,
        60 => 0x9E78_0000 | (rn << 5) | rd,
        61 => 0x1E60_2800 | (rm << 16) | (rn << 5) | rd,
        62 => 0x1E60_3800 | (rm << 16) | (rn << 5) | rd,
        63 => 0x1E60_0800 | (rm << 16) | (rn << 5) | rd,
        64 => 0x1E60_1800 | (rm << 16) | (rn << 5) | rd,
        65 => 0x1E60_2000 | (rm << 16) | (rn << 5),
        66 => 0x1E61_4000 | (rn << 5) | rd,
        67 => 0xAA00_03E0 | (rn << 16) | rd,
        _ => 0xD503_201F,
    }
}

#[inline(always)]
pub fn remap_macho_reloc_cpu(task: [u32; 4], remap_table: &[u32]) -> [u32; 2] {
    let [in_addr, in_word, sec_off, fbase] = task;
    let out_addr = in_addr.wrapping_add(sec_off);
    let r_sym = in_word & 0x00FF_FFFF;
    let r_ext = (in_word >> 27) & 1;
    let r_type = (in_word >> 28) & 0xF;
    let new_sym = if r_type == 10 {
        if (fbase & 0x8000_0000) != 0 {
            fbase & 0x00FF_FFFF
        } else {
            r_sym
        }
    } else if r_ext == 1 {
        remap_table[(fbase + 1 + r_sym) as usize] & 0x00FF_FFFF
    } else {
        let nsyms = remap_table[fbase as usize];
        remap_table[(fbase + 1 + nsyms + r_sym) as usize] & 0x00FF_FFFF
    };
    let out_word = (in_word & 0xFF00_0000) | (new_sym & 0x00FF_FFFF);
    [out_addr, out_word]
}

pub fn cpu_macho_reloc_remap(in_tasks: &[[u32; 4]], remap_table: &[u32]) -> Vec<[u32; 2]> {
    #[cfg(not(target_arch = "wasm32"))]
    if in_tasks.len() >= 2048 {
        return in_tasks
            .par_iter()
            .copied()
            .map(|t| remap_macho_reloc_cpu(t, remap_table))
            .collect();
    }
    in_tasks
        .iter()
        .copied()
        .map(|t| remap_macho_reloc_cpu(t, remap_table))
        .collect()
}

pub fn cpu_encode_aarch64_ir(ir_ops: &[[u32; 4]]) -> Vec<u32> {
    #[cfg(not(target_arch = "wasm32"))]
    if ir_ops.len() >= 1024 {
        return ir_ops
            .par_iter()
            .copied()
            .map(encode_aarch64_op_cpu)
            .collect();
    }
    ir_ops.iter().copied().map(encode_aarch64_op_cpu).collect()
}

// ============================================================================
// Unified Process-Global `GpuEngine` Singleton & Dispatcher
// ============================================================================

pub struct GpuEngine {
    cuda_lock: OnceLock<(Option<CudaBackend>, Option<String>)>,
    vulkan_lock: OnceLock<Option<VulkanBackend>>,
}

static GLOBAL_GPU_ENGINE: OnceLock<GpuEngine> = OnceLock::new();

impl GpuEngine {
    pub fn global() -> &'static Self {
        GLOBAL_GPU_ENGINE.get_or_init(|| Self {
            cuda_lock: OnceLock::new(),
            vulkan_lock: OnceLock::new(),
        })
    }

    /// Returns `true` without triggering lazy `cuInit`/`vkCreateInstance` when a hardware CUDA or Vulkan arena is already warm.
    pub fn is_warm(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.cuda_lock.get().is_some_and(|c| c.0.is_some())
                || self
                    .vulkan_lock
                    .get()
                    .is_some_and(|v| v.as_ref().is_some_and(|vk| vk.is_hardware_gpu))
        }
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
    }

    pub fn is_global_warm() -> bool {
        GLOBAL_GPU_ENGINE.get().is_some_and(Self::is_warm)
    }

    #[inline]
    fn cuda(&self) -> Option<&CudaBackend> {
        self.cuda_lock
            .get_or_init(CudaBackend::probe_and_init)
            .0
            .as_ref()
    }

    #[inline]
    fn cuda_probe_note(&self) -> Option<&str> {
        self.cuda_lock
            .get_or_init(CudaBackend::probe_and_init)
            .1
            .as_deref()
    }

    #[inline]
    fn vulkan(&self) -> Option<&VulkanBackend> {
        self.vulkan_lock
            .get_or_init(VulkanBackend::probe_and_init)
            .as_ref()
    }

    pub fn probe_report(&self, pref: GpuBackendPref) -> GpuProbeReport {
        let selected = self.select_backend_tag(pref);
        let mut notes = Vec::new();
        if let Some(c) = self.cuda() {
            notes.push(format!(
                "NVIDIA CUDA Driver PTX64 (`sm_75`) active via `{}` on `{}`",
                c.driver_path, c.device_name
            ));
        } else if let Some(diag) = self.cuda_probe_note() {
            notes.push(diag.to_string());
        }
        if let Some(v) = self.vulkan() {
            notes.push(format!(
                "Vulkan SPIR-V 1.0 Compute active via `{}` on `{}` ({})",
                v.driver_path, v.device_name, v.device_type_name
            ));
            if !v.is_hardware_gpu && pref == GpuBackendPref::Auto {
                notes.push(
                    "Auto mode routes to lockstep `cpu-simd` when Vulkan is software-emulated (`llvmpipe`); pass `--gpu-backend vulkan` to force Vulkan SPIR-V execution."
                        .to_string(),
                );
            }
        }
        if self.cuda().is_none() && self.vulkan().is_none() {
            notes.push(
                "No dynamic CUDA or Vulkan driver detected on host; running lockstep `cpu-simd` fallback."
                    .to_string(),
            );
        }

        GpuProbeReport {
            ok: true,
            requested_preference: format!("{pref:?}").to_ascii_lowercase(),
            selected_backend: selected.to_string(),
            host_os: env::consts::OS.to_string(),
            host_arch: env::consts::ARCH.to_string(),
            cuda_available: self.cuda().is_some(),
            cuda_host_tag: self.cuda().map(|c| c.host_tag.to_string()),
            cuda_driver_path: self.cuda().map(|c| c.driver_path.clone()),
            cuda_device_name: self.cuda().map(|c| c.device_name.clone()),
            cuda_device_count: self.cuda().map_or(0, |c| c.device_count),
            vulkan_available: self.vulkan().is_some(),
            vulkan_host_tag: self.vulkan().map(|v| v.host_tag.to_string()),
            vulkan_driver_path: self.vulkan().map(|v| v.driver_path.clone()),
            vulkan_device_name: self.vulkan().map(|v| v.device_name.clone()),
            vulkan_device_type: self.vulkan()
                .map(|v| v.device_type_name.to_string()),
            vulkan_is_hardware_gpu: self.vulkan().is_some_and(|v| v.is_hardware_gpu),
            supported_lanes: vec![
                "L1:dfa-monoid-lexer".to_string(),
                "L1:codesign-sha256-4k-pages".to_string(),
                "L2:c99-objc-arm64-macho-compiler".to_string(),
                "L3:swift-dag-and-hybrid-clang-partitioner".to_string(),
            ],
            notes,
        }
    }

    pub fn select_backend_tag(&self, pref: GpuBackendPref) -> &'static str {
        match pref {
            GpuBackendPref::Cuda => self.cuda().map_or("cpu-simd", |c| c.host_tag),
            GpuBackendPref::Vulkan => self.vulkan().map_or("cpu-simd", |v| v.host_tag),
            GpuBackendPref::Cpu => "cpu-simd",
            GpuBackendPref::Auto => {
                if let Some(c) = self.cuda() {
                    return c.host_tag;
                }
                if let Some(v) = self.vulkan() {
                    if v.is_hardware_gpu {
                        return v.host_tag;
                    }
                }
                "cpu-simd"
            }
        }
    }

    pub fn dfa_lex_mask(&self, src: &[u8], pref: GpuBackendPref) -> DfaMaskOutput {
        match pref {
            GpuBackendPref::Cuda => {
                if let Some(c) = self.cuda() {
                    if let Ok(out) = c.dfa_lex_mask(src) {
                        return out;
                    }
                }
            }
            GpuBackendPref::Vulkan => {
                if let Some(v) = self.vulkan() {
                    if let Ok(out) = v.dfa_lex_mask(src) {
                        return out;
                    }
                }
            }
            GpuBackendPref::Auto => {
                // Offload Mega-Batch concatenated TU buffers & whole-project Swift scans (>= 512 KiB)
                // to persistent pinned VRAM; keep sub-512 KiB single-file lexing in zero-latency CPU L2 cache.
                if src.len() >= 512 * 1024 {
                    if let Some(c) = self.cuda() {
                        if let Ok(out) = c.dfa_lex_mask(src) {
                            return out;
                        }
                    }
                    if let Some(v) = self.vulkan() {
                        if v.is_hardware_gpu {
                            if let Ok(out) = v.dfa_lex_mask(src) {
                                return out;
                            }
                        }
                    }
                }
            }
            GpuBackendPref::Cpu => {}
        }
        cpu_dfa_lex_mask(src)
    }

    pub fn sha256_4k_pages(&self, data: &[u8], pref: GpuBackendPref) -> (Vec<[u8; 32]>, &'static str) {
        match pref {
            GpuBackendPref::Cuda => {
                if let Some(c) = self.cuda() {
                    if let Ok(res) = c.sha256_4k_pages(data) {
                        return res;
                    }
                }
            }
            GpuBackendPref::Vulkan => {
                if let Some(v) = self.vulkan() {
                    if let Ok(res) = v.sha256_4k_pages(data) {
                        return res;
                    }
                }
            }
            GpuBackendPref::Auto => {
                // Offload >= 8 MiB Mach-O binaries to persistent pinned GPU SHA-256 arena
                if data.len() >= 8 * 1024 * 1024 {
                    if let Some(c) = self.cuda() {
                        if let Ok(res) = c.sha256_4k_pages(data) {
                            return res;
                        }
                    }
                    if let Some(v) = self.vulkan() {
                        if v.is_hardware_gpu {
                            if let Ok(res) = v.sha256_4k_pages(data) {
                                return res;
                            }
                        }
                    }
                }
            }
            GpuBackendPref::Cpu => {}
        }
        (cpu_sha256_4k_pages(data), "cpu-simd")
    }

    pub fn encode_aarch64_ir(
        &self,
        ir_ops: &[[u32; 4]],
        pref: GpuBackendPref,
    ) -> (Vec<u32>, &'static str) {
        match pref {
            GpuBackendPref::Cuda => {
                if let Some(c) = self.cuda() {
                    if let Ok(res) = c.encode_aarch64_ir(ir_ops) {
                        return res;
                    }
                }
            }
            GpuBackendPref::Vulkan => {
                if let Some(v) = self.vulkan() {
                    if let Ok(res) = v.encode_aarch64_ir(ir_ops) {
                        return res;
                    }
                }
            }
            GpuBackendPref::Auto => {
                // Offload Mega-Batch IR streams (>= 4,096 instructions) to persistent GPU arena
                if ir_ops.len() >= 4_096 {
                    if let Some(c) = self.cuda() {
                        if let Ok(res) = c.encode_aarch64_ir(ir_ops) {
                            return res;
                        }
                    }
                    if let Some(v) = self.vulkan() {
                        if v.is_hardware_gpu {
                            if let Ok(res) = v.encode_aarch64_ir(ir_ops) {
                                return res;
                            }
                        }
                    }
                }
            }
            GpuBackendPref::Cpu => {}
        }
        (cpu_encode_aarch64_ir(ir_ops), "cpu-simd")
    }

    pub fn macho_reloc_remap(
        &self,
        in_tasks: &[[u32; 4]],
        remap_table: &[u32],
        pref: GpuBackendPref,
    ) -> (Vec<[u32; 2]>, &'static str) {
        let _ = pref;
        #[cfg(not(target_arch = "wasm32"))]
        match pref {
            GpuBackendPref::Cuda => {
                if let Some(c) = self.cuda() {
                    if let Ok(res) = c.macho_reloc_remap(in_tasks, remap_table) {
                        return res;
                    }
                }
            }
            GpuBackendPref::Vulkan => {
                if let Some(v) = self.vulkan() {
                    if let Ok(res) = v.macho_reloc_remap(in_tasks, remap_table) {
                        return res;
                    }
                }
            }
            GpuBackendPref::Auto => {
                if in_tasks.len() >= 4_096 || (in_tasks.len() >= 256 && Self::is_global_warm()) {
                    if let Some(c) = self.cuda() {
                        if let Ok(res) = c.macho_reloc_remap(in_tasks, remap_table) {
                            return res;
                        }
                    }
                    if let Some(v) = self.vulkan() {
                        if v.is_hardware_gpu {
                            if let Ok(res) = v.macho_reloc_remap(in_tasks, remap_table) {
                                return res;
                            }
                        }
                    }
                }
            }
            GpuBackendPref::Cpu => {}
        }
        (cpu_macho_reloc_remap(in_tasks, remap_table), "cpu-simd")
    }

    /// Execute a dynamically compiled SPIR-V 1.0 compute shader on the active Vulkan runtime
    /// (if `libvulkan` / `vulkan-1.dll` is available on this host) for live shader pipeline testing.
    #[allow(clippy::type_complexity)]
    pub fn execute_custom_spirv(
        &self,
        spirv_words: &[u32],
        entry_name: &str,
        inputs: &[(&[u8], usize)],
        groups_x: u32,
    ) -> Result<Option<(Vec<Vec<u8>>, &'static str)>, String> {
        let Some(v) = self.vulkan() else {
            return Ok(None);
        };
        let outs = v.execute_custom_spirv(spirv_words, entry_name, inputs, groups_x)?;
        Ok(Some((outs, v.host_tag)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gpu_dfa_sha256_and_aarch64_parity_across_available_backends() {
        let engine = GpuEngine::global();
        let probe = engine.probe_report(GpuBackendPref::Auto);
        assert!(probe.ok);

        // Build tricky source with comments & escaped quotes straddling 64-byte chunk boundaries
        let mut src = b"int add(int a, int b) { const char *msg = \"hello { \\\" } world\"; ".to_vec();
        while src.len() < 63 {
            src.push(b' ');
        }
        src.push(b'/'); // byte 63
        src.extend_from_slice(b"* block { comment } across boundary */ return a + b; }\n");

        let cpu_dfa = engine.dfa_lex_mask(&src, GpuBackendPref::Cpu);
        assert_eq!(cpu_dfa.net_brace_delta, 0);
        assert_eq!(cpu_dfa.end_dfa_state, 0);

        let payload: Vec<u8> = (0..12_345usize)
            .map(|i| ((i * 73 + 19) & 0xFF) as u8)
            .collect();
        let (cpu_sha, _) = engine.sha256_4k_pages(&payload, GpuBackendPref::Cpu);
        assert_eq!(cpu_sha.len(), 4);

        let ir = [
            [1, 0, 32, 0],
            [3, 0, 0, 0],
            [7, 9, 42, 0],
            [10, 9 << 16, 0, 0],
            [39, (1 << 8) | (2 << 16), 0, 0],
            [40, (1 << 8) | (2 << 16), 0, 0],
            [48, 9 << 8, 0, 0],
            [50, 0, 64, 0],
            [51, 9 << 8, 0, 0],
            [61, (1 << 8) | (2 << 16), 0, 0],
            [63, (1 << 8) | (2 << 16), 0, 0],
            [67, 19, 0, 0],
            [2, 0, 32, 0],
            [6, 0, 0, 0],
        ];
        let (cpu_mc, _) = engine.encode_aarch64_ir(&ir, GpuBackendPref::Cpu);
        assert_eq!(
            cpu_mc,
            vec![
                0xA9BE_7BFD, 0x9100_03FD, 0xD280_0549, 0x8B09_0000,
                0x9AC2_0820, 0x9AC2_2420, 0xB900_0120, 0x9101_03E0,
                0xD63F_0120, 0x1E62_2820, 0x1E62_0820, 0xAA00_03F3,
                0xA8C2_7BFD, 0xD65F_03C0
            ]
        );

        // If Vulkan is available on this host (e.g. Linux sandbox `llvmpipe` or desktop GPU), assert 100% bit-exact parity!
        if probe.vulkan_available {
            let vk_dfa = engine.dfa_lex_mask(&src, GpuBackendPref::Vulkan);
            assert!(vk_dfa.backend_used.contains("vulkan"));
            assert_eq!(vk_dfa.masked, cpu_dfa.masked);
            assert_eq!(vk_dfa.chunk_brace_deltas, cpu_dfa.chunk_brace_deltas);
            assert_eq!(vk_dfa.net_brace_delta, 0);

            let (vk_sha, vk_tag) = engine.sha256_4k_pages(&payload, GpuBackendPref::Vulkan);
            assert!(vk_tag.contains("vulkan"));
            assert_eq!(vk_sha, cpu_sha);

            let (vk_mc, _) = engine.encode_aarch64_ir(&ir, GpuBackendPref::Vulkan);
            assert_eq!(vk_mc, cpu_mc);
        }

        // If CUDA is available on this host (e.g. Windows Native `nvcuda.dll` or WSL2/Linux `libcuda.so.1`), assert 100% bit-exact parity!
        if probe.cuda_available {
            let cu_dfa = engine.dfa_lex_mask(&src, GpuBackendPref::Cuda);
            assert!(cu_dfa.backend_used.contains("cuda"));
            assert_eq!(cu_dfa.masked, cpu_dfa.masked);
            assert_eq!(cu_dfa.chunk_brace_deltas, cpu_dfa.chunk_brace_deltas);

            let (cu_sha, cu_tag) = engine.sha256_4k_pages(&payload, GpuBackendPref::Cuda);
            assert!(cu_tag.contains("cuda"));
            assert_eq!(cu_sha, cpu_sha);

            let (cu_mc, _) = engine.encode_aarch64_ir(&ir, GpuBackendPref::Cuda);
            assert_eq!(cu_mc, cpu_mc);
        }
    }
}
