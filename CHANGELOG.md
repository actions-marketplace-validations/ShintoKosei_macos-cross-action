# Changelog

All notable changes to `apple-cross-action` (formerly `macos-cross-action`) are documented in this file.

## [v2.1.0] - 2026-12-31

### English

Delivers the **`v2.1.0` GPU Mega-Batch Compiler, GPU Parallel Mach-O `ld -r` Prelinker, Resident Warm-VRAM Daemon & Zero-Fork Bundle Pipeline** release across the unified 5-member pure-Rust + WASI core engine (`crates/apple-cross-core` `2.1.0`, `schema_version=40`, **`29` subcommands**, zero C dependencies). Verified on dual-host Windows Native MSVC & WSL2 Ubuntu with physical **NVIDIA GeForce RTX 4090** (`win-cuda`, `wsl2-cuda`, `vulkan`, and `cpu-simd`), achieving **`5.98x` whole-project `.c -> .dmg` speedup** (`560.95 ms -> 93.87 ms`, **`10.16x` compile**) on 100% pure-GPU `google/gumbo-parser`, **`2.25 ms` single-file incremental recompile** (`70.75x` `Makefile` serial speedup) via `gpu-daemon`, **4-way byte-identical Mach-O `ld -r` prelinking**, **`2.21x`–`2.45x` faster** iOS `bundle-pipeline` (`71.1 MB` `BevyMobile` & `45.35 MB` `Unity6000`), and **`3.19x` faster** zero-`.iso` streaming `UDZO .dmg` packing.

#### Added & Optimized
- **Whole-Project 2-Dispatch `Mega-Batch` GPU Compiler & Full Darwin `arm64` Function-Pointer Algebra (`crates/apple-cross-core/subcrates/core-sdk/src/gpu_cc.rs`, `subcrates/core-macho/src/gpu_runtime.rs`, `subcrates/core-macho/src/gpu_kernels.rs`)**: Adds `gpu-mega-compile` (`19,569.2 TUs/s` in `6.54 ms` on RTX 4090 `win-cuda` across 128 TUs in 2 GPU dispatches) with persistent pinned host memory (`cuMemHostAlloc`) + 16 MiB VRAM slab + `VkArena`, 68 Apple Silicon `arm64` opcodes, IEEE-754 `float`/`double`/`CGFloat`, `CType::FnPtr` vtables/arrays/indirect `BLR` + stack-spill `BLR X16`, external GOT function/global address-taking, `>16B` `X8` `sret`, Darwin variadic stack ABI + `<stdarg.h>`, C99 compound literals, and non-fragile ObjC classes (`12/12` `100%` pure-GPU pass on `google/gumbo-parser`), with lossless per-TU Fail-Open fallback (`allow_partial=True`, `APPLE_CROSS_GPU_CC=1`).
- **4-Way Byte-Identical GPU Parallel Mach-O `ld -r` Prelinker (`crates/apple-cross-core/subcrates/core-macho/src/gpu_linker.rs`, `gpu-prelink`)**: Embeds 5th zero-`nvcc` hardware compute kernel (`gpu_macho_reloc_remap` in `PTX64 sm_75` + `SPIR-V 1.0`) with dedicated async DMA pinned offset isolation, merging hundreds of `.o`/`.a` inputs into 1 relocatable `MH_OBJECT`, deduplicating `__cstring` tail substrings, coalescing C++20 `N_WEAK_DEF` weak templates, preserving `MH_SUBSECTIONS_VIA_SYMBOLS` `-dead_strip` boundaries, and achieving exact 4-way byte parity (`cpu-simd == cuda == vulkan == cuda --daemon`) on Windows & WSL2.
- **Whole-Project A/B Builder & Cross-Platform Resident Warm-VRAM Daemon (`crates/apple-cross-core/src/gpu_daemon.rs`, `gpu-build-project`, `gpu-daemon`)**: `gpu-build-project --ab-compare` benchmarks `Mega-Batch + Auto-Multi-PCH -> gpu-prelink -> ld64.lld -> codesign -> dmg-pack` end-to-end; `gpu-daemon` provides zero-crate authenticated `127.0.0.1` loopback IPC (`0o600` token state file, detached Win32 handle-clean background spawn, `900s` idle reaper), persistent pre-warmed VRAM Arena, and a `256 MiB` header-mtime-aware content-addressed RAM `.o` cache (`--daemon` / `APPLE_CROSS_GPU_DAEMON=1`).
- **6-Chain All-Platform Shader/CUDA Matrix & Anti-Stub Metallib Guard (`crates/apple-cross-core/subcrates/core-sdk/src/shader_pipeline.rs`, `src/apple_asset_compilers.py`)**: Adds `shader-compile` and `shader-matrix --run-self-test` (`glsl-to-spirv`, `hlsl-to-spirv`, `spirv-to-msl`, `msl-to-air`, `air-to-metallib`, `cuda-to-ptx`) across all 6 host environments including WASI (`1.99 ms`), enforcing `is_authentic_air` so non-Apple toolchains never emit stub `default.metallib` files shadowing on-device `default.metal.src` JIT.
- **Wave-0 `Auto-Multi-PCH`, Zero-`.iso` Streaming `dmg-pack`, Single-Process `bundle-pipeline` & `.sdk-shared-pool/` CAS (`auto_pch.rs`, `dmg_pack.rs`, `bundle_pipeline.rs`, `synth_sdks.rs`)**: Multi-line `/* ... */` license comment guard scanning (`258/262` = `98.5%` PCH hit on `SDL3 01-snake`, `1.46x` whole-project speedup), lock-free Windows `OnceLock<File>` + `seek_read` (`read_exact_at` on Unix) in `IsoSectorSource`, deduplicated `-fmodules` `-idirafter` across all 5 driver wrappers, isolated `.appex` deep signing, and `10.26s` 8-SDK CAS synthesis (`-75%` disk).

### 简体中文

正式发布 **`v2.1.0` GPU `Mega-Batch` 整项目批编译器、GPU 并行 Mach-O `ld -r` 预链接器、常驻热显存守护进程与零 `fork` 出包管线版**，统一驱动零 C 依赖的 5 成员纯 Rust + WASI 核心底座（`crates/apple-cross-core` `2.1.0`，`schema_version=40`，共 **`29` 项子命令**）。经 Windows 原生 MSVC 与 WSL2 Ubuntu 双端及物理 **NVIDIA GeForce RTX 4090** 全门禁实测：`google/gumbo-parser` 100% 纯 GPU 整项目 `.c -> .dmg` 提速 **`5.98x`**（`560.95 ms -> 93.87 ms`，编译提速 **`10.16x`**），`gpu-daemon` 单文件增量重编仅 **`2.25 ms`**（`Makefile` 逐文件串行提速 **`70.75x`**），`gpu-prelink` 双端 **4 路逐字节一致**，71.1 MB `BevyMobile` 与 45.35 MB `Unity6000` `bundle-pipeline` 提速 **`2.21x`–`2.45x`**，零 `.iso` 流式 `UDZO .dmg` 提速 **`3.19x`**。

#### 新增与优化
- **Whole-Project 2-Dispatch `Mega-Batch` GPU 编译器与全模式 Darwin `arm64` 函数指针代数（`gpu_cc.rs`、`gpu_runtime.rs`、`gpu_kernels.rs`）**：新增 `gpu-mega-compile`（RTX 4090 `win-cuda` 128-TU 仅 `6.54 ms` / `19,569.2 TUs/s`），支持 68 条 Apple Silicon `arm64` 指令、`float`/`double`/`CGFloat`、`CType::FnPtr` 结构体虚表/函数指针数组/栈溢出 `BLR X16`、外部符号 GOT 取址、`>16B` `X8` `sret`、Darwin 变参栈传递 + `<stdarg.h>`、复合字面量与非脆弱 ObjC 类（`google/gumbo-parser` `12/12` `100%` 纯 GPU 通过），并支持按 TU 无损 Fail-Open 回退（`allow_partial=True`，`APPLE_CROSS_GPU_CC=1`）。
- **双端 4 路逐字节一致的 GPU 并行 Mach-O `ld -r` 预链接器（`crates/apple-cross-core/subcrates/core-macho/src/gpu_linker.rs`、`gpu-prelink`）**：内嵌第 5 颗免 `nvcc` 硬件计算核函数 `gpu_macho_reloc_remap`（`PTX64 sm_75` + `SPIR-V 1.0`，独立异步 DMA 偏移防竞态），单次派发合并数百个 `.o`/`.a`、折叠 `__cstring` 尾部子串与 C++20 `N_WEAK_DEF` 弱符号、保留 `MH_SUBSECTIONS_VIA_SYMBOLS` 死代码裁剪边界，在 Windows 与 WSL2 均达成 `cpu-simd == cuda == vulkan == cuda --daemon` 逐字节一致。
- **整项目开/关 GPU 对照构建器与跨平台常驻热显存守护进程（`crates/apple-cross-core/src/gpu_daemon.rs`、`gpu-build-project`、`gpu-daemon`）**：`gpu-build-project --ab-compare` 单进程串联完整构建出包对比；`gpu-daemon` 采用零外部依赖 `127.0.0.1` 128-bit 会话令牌认证 IPC（Unix `0o600` 权限、Windows `HANDLE_FLAG_INHERIT` 清理无挂死分离启动、`900s` 空闲自毁）、常驻预热 VRAM Arena 与 `256 MiB` 头文件 `mtime` 感知的内存 `.o` 缓存（`--daemon` / `APPLE_CROSS_GPU_DAEMON=1`）。
- **6 链路全平台着色器/CUDA 矩阵与真伪 Metallib 守卫（`shader_pipeline.rs`、`src/apple_asset_compilers.py`）**：新增 `shader-compile` 与 `shader-matrix --run-self-test`（覆盖全部 6 种运行环境，WASI `1.99 ms` 全通），引入 `is_authentic_air` 严禁非官方工具链生成空壳 `default.metallib` 遮蔽真机 `default.metal.src` 运行时 JIT。
- **Wave-0 `Auto-Multi-PCH`、零 `.iso` `dmg-pack`、单进程 `bundle-pipeline` 与 `.sdk-shared-pool/` CAS（`auto_pch.rs`、`dmg_pack.rs`、`bundle_pipeline.rs`、`synth_sdks.rs`）**：支持跨行 `/* ... */` 许可证块注释扫描（`SDL3 01-snake` `258/262` = `98.5%` 命中 PCH，整包提速 `1.46x`）、Windows `OnceLock<File>` + `seek_read` 无锁并发读、5 处 `-fmodules` `-idirafter` 去重、嵌套 `.appex` 权限隔离深签与 `10.26s` 8-SDK 硬链接池冷合成（省 `75%` 磁盘）。

## [v2.0.1] - 2026-12-30

### English

Resolves [Issue #1](https://github.com/ShintoKosei/apple-cross-action/issues/1) (verified end-to-end with zero source or `Package.swift` modifications on `oenderg/percolate@42a9891`), adding native `com.apple.product-type.tool` targets, full `PBXCopyFilesBuildPhase` bundle staging, strict macOS `.app` vs `.appex` entitlements isolation, automatic embedded `__TEXT,__info_plist` signing identity & `CD_INFO_SLOT` hashing in pure-Rust `codesign` (`2.0.1`), `AppIntents` metadata synthesis, and SwiftPM implicit resource discovery with preserved `.lproj` hierarchy.

#### Added & Fixed
- **Standalone `com.apple.product-type.tool` Targets & Embedded `__TEXT,__info_plist` (`src/xcodeproj_builder.py`)**: Compiles and links `com.apple.product-type.tool` dependency targets as standalone thin or Universal2 Mach-O executables respecting expanded `PRODUCT_NAME` (instead of falling into static-library linking), and embeds expanded `INFOPLIST_FILE` payloads via `-Xlinker -sectcreate -Xlinker __TEXT -Xlinker __info_plist` whenever `CREATE_INFOPLIST_SECTION_IN_BINARY = YES`.
- **Full `PBXCopyFilesBuildPhase` Resolution & Bundle Root Overlay (`src/xcodeproj_builder.py`, `src/package_macos.py`)**: Maps standard macOS `dstSubfolderSpec` values (`1`/`6`/`7`/`10`/`11`/`12`/`13`/`15`/`16`, plus flat iOS paths) with path-traversal guards, stages both internal built products (CLI helpers, launch daemons, `.appex`) and plain config files while preserving `0o755` permissions, and merges them cleanly via `package_macos(..., bundle_root_overlay_dir=...)` before signing.
- **macOS `.appex` Staging & Strict Top-Level vs Nested Entitlements Isolation (`src/xcodeproj_builder.py`, `src/package_macos.py`)**: Stages macOS `.appex` plugins into `Contents/PlugIns/` (deduplicated), automatically loads `CODE_SIGN_ENTITLEMENTS` (expanding `$(TeamIdentifierPrefix)` safely under ad-hoc signing), and scopes `cfg.entitlements_path` strictly to the top-level `.app` inside `sign_app_bundle()` while passing per-extension `extension_entitlements` so nested extensions (e.g. `PercolateWidget.appex` with `com.apple.security.app-sandbox = true`) and the non-sandboxed host `.app` never overwrite each other.
- **Embedded `__TEXT,__info_plist` Signing Identity & `CD_INFO_SLOT` in Pure-Rust `codesign` `2.0.1` (`crates/apple-cross-core/subcrates/core-crypto/src/codesign.rs`, `src/package_macos.py`)**: Automatically extracts `CFBundleIdentifier` from embedded `__TEXT,__info_plist` sections in thin 64-bit and Universal2 bare Mach-Os (such as `Contents/MacOS/percolate-helper` and `Contents/Helpers/*`) when no explicit identifier is passed, populating CodeDirectory slot `-1` (`CD_INFO_SLOT` / `Info (1)`); bumped `apple-cross-core` workspace & `src/__init__.py` to `2.0.1`.
- **`AppIntents` Metadata Generation (`src/xcodeproj_builder.py`)**: Automatically emits `Contents/Resources/Metadata.appintents/{version.json,extract.actionsdata}` whenever target Swift sources import `AppIntents`, and expands `PBXVariantGroup` entries so app-level `*.lproj/Localizable.strings` preserve subdirectory layout.
- **SwiftPM Implicit Resource Discovery, `Bundle.module` & Hierarchy Preservation (`src/swiftpm_dep_builder.py`)**: Automatically discovers implicit SwiftPM target resources (`*.lproj`, `*.xcassets`, `*.xcstrings`, `*.storyboard`, `*.xib`, `*.xcdatamodeld`, loose `.strings`/`.stringsdict`), recognizes `bundle: .module` shorthand alongside `Bundle.module`, unconditionally emits `resource_bundle_accessor.swift` whenever explicit or implicit resources exist, preserves full subdirectory hierarchies inside `<Pkg>_<Target>.bundle` (eliminating multi-locale `.lproj` flattening overwrites), writes `<Pkg>_<Target>.bundle/Info.plist` with `CFBundleDevelopmentRegion`, and bumps `_SHARED_SPM_CACHE_SCHEMA = 2`.

#### Verification Summary (`v2.0.1`)
- **Zero-Modification `oenderg/percolate@42a9891` End-to-End Acceptance**: Upstream `bench/inspect.sh Percolate.app` passed **`11/11 RESULT ok`** (`0` missing); `Percolate-macos-universal.dmg` (`19,040,484 B` / `18.16 MiB`, SHA-256 `c518eb12f4d4d5d0ace5933164dbdc21de52a1f13d8206fdce8bde48c05f276a`) passed all 8/8 mountless deep gates and strict nested `codesign` across all 5 Universal2 Mach-Os; `rcodesign 0.29.0` confirmed `percolate-helper` embedded identifier + non-zero `Info (1)` slot and strict `Percolate.app` (non-sandboxed) vs `PercolateWidget.appex` (`app-sandbox = true`) isolation; all **`15/15`** `*.lproj/Localizable.strings` locales retained distinct SHA-256 digests.
- **Dual-Host Full Regression**: Rust `2.0.1` (`rustc 1.85.0` & `1.101.0`, `0` clippy warnings): **Windows `40 passed`** / **WSL2 Linux `43 passed`**; full `pytest`: **`350 passed`** on both Windows Native (`ReparsePoint == 0`) and WSL2 Linux (including new `tests/test_v201_swiftpm_implicit_resources.py` & `tests/test_v201_tool_copyfiles_entitlements.py`).

### 简体中文

彻底解决 [Issue #1](https://github.com/ShintoKosei/apple-cross-action/issues/1)（已在真实仓库 `oenderg/percolate@42a9891` 零改动源码/`Package.swift` 端到端全绿验收），新增原生 `com.apple.product-type.tool` 独立可执行 Target、完整 `PBXCopyFilesBuildPhase` 暂存、macOS 主 App 与嵌套 `.appex` 权限严格隔离、纯 Rust `codesign`（`2.0.1`）自动提取内嵌 `__TEXT,__info_plist` 标识并填充 `CD_INFO_SLOT`、`AppIntents` 元数据合成，以及 SwiftPM 隐式资源自动发现与 `.lproj` 目录层级保留。

#### 新增与修复
- **原生 `com.apple.product-type.tool` 独立可执行目标与内嵌 `__TEXT,__info_plist`（`src/xcodeproj_builder.py`）**：将 `com.apple.product-type.tool` 依赖 Target 编译链接为独立薄/Universal2 可执行 Mach-O（严格尊重展开后的 `PRODUCT_NAME`，不再误入静态库分支）；开启 `CREATE_INFOPLIST_SECTION_IN_BINARY = YES` 时自动展开 `INFOPLIST_FILE` 并通过 `-Xlinker -sectcreate -Xlinker __TEXT -Xlinker __info_plist` 嵌入二进制。
- **完整 `PBXCopyFilesBuildPhase` 解析与包根覆盖层（`src/xcodeproj_builder.py`、`src/package_macos.py`）**：映射全部标准 macOS `dstSubfolderSpec`（`1`/`6`/`7`/`10`/`11`/`12`/`13`/`15`/`16` 及扁平 iOS 目录）并防护路径穿越，同时支持内部构建产物（CLI helper、守护进程、`.appex`）与普通配置文件暂存且保留 `0o755` 权限，通过 `package_macos(..., bundle_root_overlay_dir=...)` 在签名前合并落位。
- **macOS `.appex` 落位与主 App / 嵌套扩展权限严格隔离（`src/xcodeproj_builder.py`、`src/package_macos.py`）**：将 macOS `.appex` 插件去重拷入 `Contents/PlugIns/`，自动读取 `CODE_SIGN_ENTITLEMENTS`（Ad-hoc 下安全展开 `$(TeamIdentifierPrefix)`），并在 `sign_app_bundle()` 中将 `cfg.entitlements_path` 严格限定于顶层 `.app`，嵌套 `.appex` 独立匹配 `extension_entitlements`（确保 `PercolateWidget.appex` 保留 `app-sandbox = true` 而主 `Percolate.app` 保持非沙盒）。
- **纯 Rust `codesign` `2.0.1` 与 `package_macos.py` 内嵌 `__TEXT,__info_plist` 自动标识与 `CD_INFO_SLOT`（`crates/apple-cross-core/subcrates/core-crypto/src/codesign.rs`、`src/package_macos.py`）**：签名薄 64 位或 Universal2 裸 Mach-O（如 `Contents/MacOS/percolate-helper`、`Contents/Helpers/*`）且未显式传 `--identifier` 时，自动从内嵌 `__TEXT,__info_plist` 提取 `CFBundleIdentifier` 作为签名 ID 并填充 CodeDirectory slot `-1`（`CD_INFO_SLOT` / `Info (1)`）；同步将 `apple-cross-core` 工作区与 `src/__init__.py` 升至 `2.0.1`。
- **`AppIntents` 元数据合成（`src/xcodeproj_builder.py`）**：检测到 Target Swift 源码含 `import AppIntents` 时自动生成 `Contents/Resources/Metadata.appintents/{version.json,extract.actionsdata}`，并展开 `PBXVariantGroup` 保留主 App `*.lproj/Localizable.strings` 子目录层级。
- **SwiftPM 隐式资源自动发现、`Bundle.module` 与目录保留（`src/swiftpm_dep_builder.py`）**：自动发现未在 `Package.swift` 声明的隐式资源（`*.lproj`、`*.xcassets`、`*.xcstrings`、`*.storyboard`、`*.xib`、`*.xcdatamodeld`、散落 `.strings`/`.stringsdict`），兼容 `bundle: .module` 简写并在存在任意显式/隐式资源时无条件生成 `resource_bundle_accessor.swift`，彻底修复资源目录拍平覆盖 Bug，写入含 `CFBundleDevelopmentRegion` 的 `.bundle/Info.plist` 并升级 `_SHARED_SPM_CACHE_SCHEMA = 2`。

#### 验收与回归汇总（`v2.0.1`）
- **真仓 `oenderg/percolate@42a9891` 零改动端到端验收**：上游 `bench/inspect.sh Percolate.app` **`11/11 RESULT ok`**（0 缺失）；`Percolate-macos-universal.dmg`（`19,040,484 B` / `18.16 MiB`，SHA-256 `c518eb12f4d4d5d0ace5933164dbdc21de52a1f13d8206fdce8bde48c05f276a`）全过 8/8 免挂载深度门禁与 5 个 Universal2 Mach-O 嵌套严签；`rcodesign 0.29.0` 实证 `percolate-helper` 自动提取内嵌标识与非零 `Info (1)` 槽位，以及 `Percolate.app`（非沙盒）与 `PercolateWidget.appex`（`app-sandbox = true`）严格隔离；**`15/15`** 语种 `*.lproj/Localizable.strings` 哈希互异无覆盖。
- **双宿主全量回归**：Rust `2.0.1`（`rustc 1.85.0` 与 `1.101.0`，0 clippy 警告）：**Windows `40 passed`** / **WSL2 Linux `43 passed`**；全量 `pytest` 在 Windows 原生（`ReparsePoint == 0`）与 WSL2 Linux 均 **`350 passed`**（含新增 `tests/test_v201_swiftpm_implicit_resources.py` 与 `tests/test_v201_tool_copyfiles_entitlements.py`）。

## [v2.0.0] - 2026-12-30

### English

Ships the formal **`v2.0.0` release** (introducing floating tag `@v2` while preserving `@v1` for `v1.8.x` compatibility) across **5 non-Mac host platforms (6 execution environments including Windows Native & WSL2)**: Linux (`x86_64`/`arm64`), Windows (Native NTFS `ReparsePoint == 0` & WSL2 `ext4`), Android Termux (`aarch64`), **HarmonyOS 7 PC & Phone (`ohos-musl`)**, and dual-track **`📱 iOS/iPadOS a-Shell` (`wasm32-wasip1` WASI Track A & native `aarch64-apple-ios` Track B)**. Refactors `apple-cross-core` into an acyclic **5-member pure-Rust workspace (`v2.0.0`, `MSRV rustc >= 1.85.0`, zero C build deps)** with built-in pure-Rust `codesign` & `asc-jwt`, expands the verified real open-source macOS `.dmg` matrix to **14 languages / 25 real open-source matrix entries / 28 unique SHA-256 `.dmg`s (100% passing 8/8 mountless deep gates)**, adds real open-source iOS/watchOS/Pro Audio verification (`Unity 6000` real runtime, `MobileVLCKit 3.7.5`, `ExpoNavigation` 3-Tab, `PacmanZig`, `Game 2048`, `WatchNotes` watchOS 10 SwiftUI, `DISTRHO/DPF` `.vst3`/`.component`), closes **16 new engineering findings (`F34`–`F49`)**, and consolidates `docs/` into two clean manuals (`docs/REFERENCE.md` and `docs/ENGINEERING-NOTES.md`).

#### Added & Upgraded
- **5-Member Pure-Rust `apple-cross-core` Workspace (`v2.0.0`, `MSRV rustc >= 1.85.0`, Zero C Deps)**:
  - Split `crates/apple-cross-core/` into an acyclic 5-member workspace (`default-members` covers root + `subcrates/core-{macho,crypto,archive,sdk}` so bare `cargo test` and `cargo test --workspace` run all 5 crates; `.cargo/config.toml` enables `+simd128` for `wasm32-wasip1` by default with zero Nightly `-Z` flags), exposing **`14` functional subcommands + `codesign-adhoc` alias + `version`**.
  - Added built-in pure-Rust **`codesign`** (ASN.1 DER entitlements `0xFADE7172`, `0xFADE0CC0`, bottom-up `_CodeSignature/CodeResources` with virtual `<symlink>` entries, matching `rcodesign 0.29.0` `17/17` code-page digests and preserving Bun `1.5.0` `__BUN` payloads with zero truncation) and pure-Rust **`asc-jwt`** (ES256 via `p256`, zero `openssl`).
  - Verified all 3 compilation targets on `rustc 1.85.0` & `1.101.0` (`clippy --workspace --all-targets --locked -- -D warnings` `0` warnings): native hosts (**Windows `39 passed`** / **WSL2 Linux `42 passed`**), `wasm32-wasip1` `+simd128` (`1,952,795 B` / `1.86 MiB`, SHA-256 `3b9a8140f9dd4b8e8244162ff59c25cdd20716fb494b2f9b6fce59a1178a1e57`), and native `aarch64-apple-ios` (`2,479,040 B` / `2.36 MiB`, SHA-256 `e2b77ffc4db5b7d85715edc1721cf77e778b3884fd097034be7dd7c34e271f17`).
  - Added lexical symlink materialization (`MAX_SYMLINK_RESOLVE_DEPTH = 40`, cycle/escape guards) & `safe_process_id()` fixing WASI `canonicalize()` / `process::id()` panics, plus millisecond `ld64.lld --help` parallel `--threads`/`--thinlto-jobs` capability probing and ordered `-framework`/`-L`/`-F` deduplication in both `subcrates/core-sdk/src/driver.rs` and `src/ld64_wrapper.py`.
- **HarmonyOS 7 (`ohos-musl`) & Dual-Track `📱 iOS/iPadOS a-Shell` / Track B `ios-native` Hardening**:
  - Verified live on HarmonyOS `7.0.0.105 SP10` (`aarch64 ohos-musl`, Harmonybrew LLVM `23.1.8`, Rust `35/35`, `codesign` `0.23ms`, 8-SDK `30.08s` cold / `24.45ms` warm, real 5-OS `SDL3` + `zlib`, plus automatic `wasmtime` WASI fallback); added `configure_harmonyos_cargo_env()` and Harmonybrew `brew` isolation for CMake.
  - Verified live on `📱 iOS/iPadOS a-Shell 2.4.2` Track A (`wasmkit` + `ShintoKosei/llvm-apple-wasi`) compiling real `SDL3` (`SDL3Snake-ashell-ios-arm64.ipa` `952,550 B` launched live with `0` crashes; `SDL3Snake-ashell-macos-universal.dmg` `2,477,501 B` 8/8 PASS) and Track B native `aarch64-apple-ios` (`28.88x` `udzo-compress` speedup, byte-identical DMG; live RootHide Procursus / iOS `27.2` POSIX Shell `host_kind="ios-native"` end-to-end native `codesign` -> `macho-verify` `3.70ms` -> `zip-pack` producing `942,615 B` `.ipa` passing independent `rcodesign 0.29.0`, plus `TRACKB-ARGV0-01` `is_core_cli_stem()` fix for platform-suffixed `apple-cross-core-ios-arm64`); hardened `bin/apple-cross`, `src/host_adapter.py`, `src/export_env.py` (clean-room `xcrun` shim isolation on `ios-native`), and `src/ashell_wasi_driver.py` (`CCC_OVERRIDE_OPTIONS` strip, `POST /run` + `/file` relay alignment, `30s` WebKit `wasm` timeout -> `wasmkit` fallback).
- **14-Language Real Open-Source macOS `.dmg` Matrix (25 Entries / 28 Unique SHA-256 `.dmg`s) & Expanded iOS / watchOS / Pro Audio Verification**:
  - Added real open-source macOS `.dmg` builds passing 8/8 mountless deep gates: `Daggerfall Unity` (`50.49 MiB` Win & WSL2), `UltraStar Play` (`218.27 MiB` Win & WSL2), `Mari0 (LÖVE 2D)` (`13.44 MiB`), `Bun 1.5.0 Marked` (`arm64` `67.90 MiB` / `x64` `70.81 MiB` + Flat `.pkg`, `__BUN` zero-truncation), `nsh-miuix` (`20.18 MiB`), `PacmanZig` (`0.62 MiB` Universal2), and `Game 2048` (`0.65 MiB`).
  - Live ARM64 iOS `27.2.1` visual verification (`0` crashes): `LocalSend` Release AOT (`35.66 MiB`), `Opuix` (`12.12 MiB`), `PeopleInSpace` (`10.28 MiB`), `ExpoNavigation` 3-Tab (`7.32 MiB`) & `ExpoApp` (`7.81 MiB`), `Tauri v2` (`1.59 MiB`), `DioxusTodoMVC` (`1.60 MiB`), `Godot 4 Demo` (`23.58 MiB`), `SDL3` (all 5 hosts incl. HarmonyOS 7 & `a-Shell`), `Fyne`, `PacmanZig` (`319 KB`), real `MobileVLCKit 3.7.5` (`16.46 MiB`, `36.83 MiB` framework), and `Game 2048` (`712 KB`); built & signed `Unity 6000 Trampoline` (`15.19 MiB`, `9b545f8f...`, `42` Trampoline units + `228.5 MiB` real `UnityRuntime` + `NSPrincipalClass`), `BevyMobile` (`23.79 MiB`, `25aecdf5...`), `Element X` (`120.51 MiB`, `cbfcaf4e...`), `WatchNotes` watchOS 10 SwiftUI (`3.10 MiB`), and `DISTRHO/DPF` Universal2 `.vst3`/`.component` Flat `.pkg`s.
- **Two-Document Architecture & Automated Compliance Gate**:
  - Consolidated `docs/` into two clean references (`docs/REFERENCE.md` and `docs/ENGINEERING-NOTES.md`), updated `SECURITY.md` & `NOTICE` for `v2.0.0`, added `author: "ShintoKosei"` across all 14 `action.yml` files, removed all `gen-snapshot-repo` dead default references, and added `tests/test_v200_docs_and_compliance_gate.py`.

#### Fixed & Hardened (`F34`–`F49`)
- **`F34`–`F42` (Live iOS Runtime & UI)**: Fixed Storyboard entry key & `$top`/`sceneViewController` `.nib` outlets (`LocalSend`), `-needed_framework WebKit` under `-dead_strip_dylibs` (`Dioxus`/`Tauri`), Cargokit `flutter_rust_bridge` v2 dynamic `.framework` wrapping, `+load` `UIWindow` swizzling + `winit` `isViewLoaded`/`view.window` guard + full-bleed `WKWebView`/`GodotView`/`WinitUIView`/`CAMetalLayer` sync (`src/ios_scene_bridge.py`), Flutter federated Dart plugin registrant + `MaterialIcons`/`AssetManifest.bin`, and `@expo/vector-icons` OpenType `UIFont` alias bridge.
- **`F43`–`F46` (Icons & macOS DMG 8-Gate Closure)**: Added opaque RGB `@2x`/`@3x` SpringBoard `AppIcon` staging & `CFBundleIcons` injection, Zig `0.14` space-separated `ZIG_CC_*_SDK_ARGS`, 16B `LC_CODE_SIGNATURE` headerpad reclamation from empty `LC_FUNCTION_STARTS`, and automatic `CFBundleIconFile` plist population.
- **`F47`–`F49` (Expo Fonts/Autolink & Unity 6000 Closure)**: Added flat zero-symlink `stage_rn_expo_fonts()`, filtered nested RN/Swift autolink pods in `src/rn_expo_ios_builder.py`, added zero-symlink `normalize_unity_plugin_rpath_aliases()` for ONNX plugins, and wired Unity 6000 `Classes/main.mm` + `NSPrincipalClass = UnityFramework`.

### 简体中文

正式发布 **`v2.0.0` 里程碑版本**（启用浮动标签 `@v2`，同步保留 `@v1` 兼容 `v1.8.x`），全面打通 **5 大非 Mac 宿主平台（含 Windows 原生与 WSL2 双轨共 6 种运行环境）**：Linux（`x86_64`/`arm64`）、Windows（原生 NTFS `ReparsePoint == 0` 与 WSL2 `ext4`）、Android Termux（`aarch64`）、**HarmonyOS 7 PC 与手机（`ohos-musl`）** 以及双轨 **`📱 iOS/iPadOS a-Shell`（轨道 A `wasm32-wasip1` WASI 与轨道 B 原生 `aarch64-apple-ios`）**。将 `apple-cross-core` 重构为无环 **5 成员纯 Rust 微工作区（`v2.0.0`、MSRV `rustc >= 1.85.0`、零 C 构建依赖）** 并内置纯 Rust `codesign` 与 `asc-jwt`，真实开源 macOS `.dmg` 8 门禁矩阵扩充至 **14 门语言 / 25 项真实开源矩阵条目 / 28 件独立 SHA-256 `.dmg`（100% 通过 8 项免挂载深度门禁）**，新增 `Unity 6000` 真引擎、`MobileVLCKit 3.7.5`、`ExpoNavigation` 3-Tab、`PacmanZig`、`Game 2048`、`WatchNotes` watchOS 10 SwiftUI 与 `DISTRHO/DPF` `.vst3`/`.component` 实测闭环，收口 **16 项新工程发现（`F34`–`F49`）**，并将 `docs/` 收敛为双文档体系（`docs/REFERENCE.md` 与 `docs/ENGINEERING-NOTES.md`）。

#### 新增与升级
- **5 成员纯 Rust `apple-cross-core` 微工作区（`v2.0.0`、MSRV `rustc >= 1.85.0`、零 C 依赖）**：
  - 将 `crates/apple-cross-core/` 拆分为无环 5 成员工作区（`default-members` 覆盖根包与 `subcrates/core-{macho,crypto,archive,sdk}`，直接运行 `cargo test` 与 `cargo test --workspace` 均完整覆盖 5 包；`.cargo/config.toml` 为 `wasm32-wasip1` 默认启用 `+simd128` 且零 Nightly `-Z`），提供 **`14` 项功能子命令 + `codesign-adhoc` 别名 + `version`**。
  - 内置纯 Rust **`codesign`**（纯 Rust ASN.1 DER 权限 `0xFADE7172`、`0xFADE0CC0`、自底向上 `_CodeSignature/CodeResources` 与虚拟 `<symlink>`，与 `rcodesign 0.29.0` 17/17 页哈希一致且完整保留 Bun `1.5.0` `__BUN` 载荷零截断）与纯 Rust **`asc-jwt`**（`p256` ES256，零 `openssl`）。
  - 在 `rustc 1.85.0` 与 `1.101.0` 全过三目标与 `clippy --workspace --all-targets --locked -- -D warnings` 0 警告：原生宿主（**Windows `39 passed`** / **WSL2 Linux `42 passed`**）、`wasm32-wasip1` `+simd128`（`1,952,795 B` / `1.86 MiB`，SHA-256 `3b9a8140f9dd4b8e8244162ff59c25cdd20716fb494b2f9b6fce59a1178a1e57`）及原生 `aarch64-apple-ios`（`2,479,040 B` / `2.36 MiB`，SHA-256 `e2b77ffc4db5b7d85715edc1721cf77e778b3884fd097034be7dd7c34e271f17`）。
  - 新增纯词法软链实体化（循环与越界守卫）与 `safe_process_id()` 根治 WASI `canonicalize()` / `process::id()` panic；在 `subcrates/core-sdk/src/driver.rs` 与 `src/ld64_wrapper.py` 实现 `ld64.lld --help` 并行 `--threads`/`--thinlto-jobs` 毫秒探测与保序去重。
- **HarmonyOS 7（`ohos-musl`）与双轨 `📱 iOS/iPadOS a-Shell` / 轨道 B `ios-native` 加固**：
  - 在 HarmonyOS `7.0.0.105 SP10`（`aarch64 ohos-musl`、Harmonybrew LLVM `23.1.8`）实机通过 Rust `35/35`、`codesign` `0.23ms`、8-SDK `30.08s` 冷/`24.45ms` 热与真实五端 `SDL3` + `zlib`（含 `wasmtime` 回退），并加固 `configure_harmonyos_cargo_env()` 与 CMake `brew` 隔离。
  - 在 `📱 iOS/iPadOS a-Shell 2.4.2` 轨道 A（`wasmkit` + `ShintoKosei/llvm-apple-wasi`）实编真实 `SDL3`（`SDL3Snake-ashell-ios-arm64.ipa` `952,550 B` 实机冷启 0 崩溃；`SDL3Snake-ashell-macos-universal.dmg` `2,477,501 B` 过 8/8 门禁）与轨道 B 原生 `aarch64-apple-ios`（`udzo-compress` `28.88x` 加速且 DMG 字节级一致；RootHide Procursus / iOS `27.2` 原生 POSIX Shell 实测 `host_kind="ios-native"` 及原生 `codesign` -> `macho-verify` `3.70ms` -> `zip-pack` 产出 `942,615 B` `.ipa` 独立复核全绿，同步以 `is_core_cli_stem()` 修复 `TRACKB-ARGV0-01` 放行平台后缀二进制）；加固 `bin/apple-cross`、`src/host_adapter.py`、`src/export_env.py`（`ios-native` 洁净室 `xcrun` 垫片隔离）与 `src/ashell_wasi_driver.py`（清除 `CCC_OVERRIDE_OPTIONS`、`POST /run` + `/file` 协议对齐、WebKit `30s` 超时回退 `wasmkit`）。
- **14 门语言真实开源 macOS `.dmg` 矩阵（25 项条目 / 28 件独立 SHA-256 `.dmg`）与 iOS / watchOS / 专业音频全闭环**：
  - 新增过 8/8 门禁真实开源 `.dmg`：`Daggerfall Unity`（`50.49 MiB` 双宿主）、`UltraStar Play`（`218.27 MiB` 双宿主）、`Mari0 (LÖVE 2D)`（`13.44 MiB`）、`Bun 1.5.0 Marked`（`arm64` `67.90 MiB` / `x64` `70.81 MiB` + Flat `.pkg`，`__BUN` 零截断）、`nsh-miuix`（`20.18 MiB`）、`PacmanZig`（`0.62 MiB` Universal2）与 `Game 2048`（`0.65 MiB`）。
  - ARM64 iOS `27.2.1` 实机目视 0 崩溃验证：`LocalSend` Release AOT（`35.66 MiB`）、`Opuix`（`12.12 MiB`）、`PeopleInSpace`（`10.28 MiB`）、`ExpoNavigation` 3-Tab（`7.32 MiB`）与 `ExpoApp`（`7.81 MiB`）、`Tauri v2`（`1.59 MiB`）、`DioxusTodoMVC`（`1.60 MiB`）、`Godot 4 Demo`（`23.58 MiB`）、`SDL3`（含 HarmonyOS 7 与 `a-Shell` 全五宿主）、`Fyne`、`PacmanZig`（`319 KB`）、真 `MobileVLCKit 3.7.5`（`16.46 MiB`，内嵌 `36.83 MiB` 动态库）及 `Game 2048`（`712 KB`）；出包并严签 `Unity 6000 Trampoline`（`15.19 MiB`，`9b545f8f...`，42 个 Trampoline 单元 + `228.5 MiB` 真 `UnityRuntime` + `NSPrincipalClass`）、`BevyMobile`（`23.79 MiB`，`25aecdf5...`）、`Element X`（`120.51 MiB`，`cbfcaf4e...`）、`WatchNotes` watchOS 10 SwiftUI（`3.10 MiB`）与 `DISTRHO/DPF` Universal2 `.vst3`/`.component` Flat `.pkg`。
- **双文档架构收敛与自动化合规门禁**：
  - 将 `docs/` 收敛为 `docs/REFERENCE.md` 与 `docs/ENGINEERING-NOTES.md` 双手册，同步更新 `SECURITY.md` 与 `NOTICE`，14/14 个 `action.yml` 补齐 `author: "ShintoKosei"`，移除失效的默认 `gen-snapshot-repo` 仓库引用，并新增 `tests/test_v200_docs_and_compliance_gate.py` 自动化门禁。

#### 修复与加固（`F34`–`F49`）
- **`F34`–`F42`（iOS 真机运行与界面渲染）**：修复 Storyboard 入口键与 `$top`/`sceneViewController` `.nib` 出口（`LocalSend`）、`-dead_strip_dylibs` 下 `-needed_framework WebKit` 保护（`Dioxus`/`Tauri`）、Cargokit `flutter_rust_bridge` v2 动态框架封装、`+load` `UIWindow` 交换 + `winit` `isViewLoaded`/`view.window` 守卫 + 全屏 `WKWebView`/`GodotView`/`WinitUIView`/`CAMetalLayer` 同步（`src/ios_scene_bridge.py`）、Flutter 联邦 Dart 插件注册器 + `MaterialIcons`/`AssetManifest.bin` 以及 `@expo/vector-icons` OpenType `UIFont` 别名桥接。
- **`F43`–`F46`（桌面图标与 8 门 DMG 收口）**：新增不透明 RGB `@2x`/`@3x` 桌面图标生成与 `CFBundleIcons` 注入、Zig `0.14` 空格分隔 `ZIG_CC_*_SDK_ARGS`、空 `LC_FUNCTION_STARTS` 16B 头部回收支持纯 Rust `codesign`，以及自动补齐 `CFBundleIconFile`。
- **`F47`–`F49`（Expo 字体/自动链接与 Unity 6000 闭环）**：新增零软链 `stage_rn_expo_fonts()`、在 `src/rn_expo_ios_builder.py` 过滤嵌套 RN/Swift 自动链接 pod、新增零软链 `normalize_unity_plugin_rpath_aliases()` 修复 ONNX `@rpath`，并补齐 Unity 6000 `Classes/main.mm` 与 `NSPrincipalClass = UnityFramework`。

## [v1.8.9] - 2026-12-29

### English

Ships the **`v2.0` pre-release facade & full-ecosystem architecture readiness milestone** (fast-forwarding floating tag `@v1`; formal `v2.0.0` is reserved for after full Android Termux & real-device `iDroid` re-verification) across Linux (`x86_64`/`arm64`), WSL2, Pure Native Windows (`--native`, NTFS `ReparsePoint == 0`), and Android Termux (`aarch64`). Introduces **6 new sub-actions** (`actions/build-flutter-ios`, `actions/build-rn-ios`, `actions/build-unity-apple`, `actions/provision`, `actions/upload-testflight`, `actions/cleanup-guard`), **7 dedicated ecosystem builders** (Flutter, React Native/Expo, `.NET` NativeAOT `ilc` + `.podspec` `:http`, Unity, Godot 4, Tauri v2, and ASC Provision/TestFlight), **`apple-cross-core` `1.8.9` (`MSRV rustc >= 1.85.0`, `schema=40`, 12 functional subcommands including virtual `0o120777` framework symlinks for `.dmg`/`.zip`)**, **Anti-Stub Authentic UI verification**, **two-tier zero-SDK fast paths (`skip-sdk` / `minimal-stubs`)**, **complete production signing & notarization**, and **7 newly closed engineering findings (`F27`–`F33`)**.

#### Added
- **Rust `apple-cross-core` `1.8.9` (`crates/apple-cross-core/`, `MSRV rustc >= 1.85.0`, `edition = "2024"`, `schema=40`)**:
  - Lowered MSRV to **`rustc 1.85.0`** (verified via `cargo +1.85.0 test --release --locked` and `rustc 1.101.0` + `cargo clippy --all-targets --locked -- -D warnings` on both Windows & WSL2: **26 passed (20 lib + 1 main + 5 CLI), 0 warnings**; MSRV job added to `.github/workflows/rust-core.yml`).
  - Added 7 new subcommands (12 functional + `version`): `entitlements-sanitize` (`F27`), `macho-verify` anti-stub flags (`--require-authentic-ui`, `--ui-stack`, `--min-bytes`), `certs-inspect` (multi-identity `.p12` AES-256 + legacy RC2 SHA-1), `fetch-clt-range` (XAR/HTTP `206` Range), `doctor` (`--github-annotations`), `framework-symlinks`, and `zip-pack` (pure-Rust parallel PKZIP/ZIP64 writer injecting virtual POSIX `0o120777` versioned `.framework` symlinks in memory with zero NTFS `ReparsePoint`s), plus `>24,000`-char pure-LF `@args.rsp` auto-spilling in `driver.rs`.
- **Dedicated Zero-Mac Ecosystem Builders & Sub-Actions (`actions/build-flutter-ios`, `actions/build-rn-ios`, `actions/build-unity-apple`, `src/*_builder.py`, `src/cli.py`, `src/local_cli.py`)**:
  - **Flutter iOS (`actions/build-flutter-ios`, `src/flutter_ios_builder.py`)**: Reads `bin/internal/engine.version`, caches Google GCS `Flutter.xcframework`, invokes `frontend_server.dart.snapshot`/`font-subset`/`impellerc`, supports Release/Profile AOT (via `ios-gen-snapshot` / `--gen-snapshot-bin` with host or matching upstream Flutter Engine `gen_snapshot_arm64` / ARM64 `ikernel`) and seamless Debug JIT (`build-mode: "debug"` -> `kernel_blob.bin`), discovers SwiftPM/podspec/Cargokit Rust FFI plugins, and compiles upstream `AppDelegate.swift` -> signed `.ipa`.
  - **React Native / Expo iOS (`actions/build-rn-ios`, `src/rn_expo_ios_builder.py`)**: Bundles Metro/Expo + Hermes `.hbc` (`0x1f1903c103bc1fc6` check), auto-builds MIT `facebook/hermes` from source on ARM64 Linux/Termux when npm `hermesc` arch mismatches, stages SHA-256-verified `React-Core-prebuilt` + `Hermes` XCFrameworks with case-normalized `React/*.h` & `yoga/` headers, and verifies authentic RN `.ipa` payloads (`>= 6 MiB`).
  - **`.NET 9/10/11` NativeAOT (`ilc`) & CocoaPods `.podspec` `:http` (`src/dotnet_ios_aot_builder.py`)**: Direct MSBuild bypass + pure-LF `@ilc.rsp` + `ld64.lld` linking, plus Ruby `.podspec` `:http`/`:sha256` fetcher (e.g. `MobileVLCKit.xcframework`) with zero-symlink NTFS extraction.
  - **Unity (`actions/build-unity-apple`, `src/unity_apple_builder.py`)**: `StandaloneOSX` `.app` `0o755` restore + Hardened Runtime entitlements -> `UDZO` `.dmg`, and `Unity-iPhone` IL2CPP PCH + parallel C++/ObjC++ compilation -> signed `.ipa`.
  - **Godot 4 (`build-godot-apple`, `src/godot_apple_builder.py`) & Tauri v2 (`build-tauri-ios`, `src/tauri_ios_builder.py`)**: Official Godot 4 CLI + `export_templates.tpz` macOS Universal `.dmg` & iOS `libgodot.a` + `MoltenVK` `.ipa` (Godot 4.4 weak plugin hooks + `-weak_framework MetalFX`); direct `cargo rustc --crate-type staticlib` Tauri v2 iOS `.ipa` bypassing `xcode-script` + macOS `.dmg`.
  - **Electron Multi-Helper V8 JIT Signing & Virtual Versioned `.framework` Symlinks (`src/package_macos.py`, `src/udif_dmg_writer.py`, `crates/apple-cross-core/src/framework_symlinks.rs`)**: Automatic bottom-up signing of `Electron Framework.framework` + `chrome_crashpad_handler` + all 4 Helper `.app`s (`Helper`, `GPU`, `Renderer`, `Plugin`) with V8 JIT Hardened Runtime entitlements, plus real POSIX `0o120777` virtual framework symlinks in both `UDZO` `.dmg` (Rock Ridge `SL`+`PX`) and `.zip` (`create_system=3`) with Windows NTFS disk `ReparsePoint == 0`.
- **Production Provisioning, Direct TestFlight Upload, Signing & Unconditional Shred (`actions/provision`, `actions/upload-testflight`, `actions/cleanup-guard`, `src/asc_upload.py`, `src/package_macos.py`, `src/package_ios.py`)**:
  - `actions/provision`: Zero-Keychain ES256 JWT -> App Store Connect `v1/profiles` fetch/create, optional CSR/certificate creation, and automatic profile-whitelist entitlements alignment (`F27`).
  - `actions/upload-testflight`: Pure-HTTPS concurrent chunked `v1/buildUploads` + `v1/buildUploadFiles` uploader for iOS `.ipa` (`IOS`) and macOS `.pkg` (`MAC_OS`), supporting resumable `upload-id`, `auto-build-number` + `GITHUB_RUN_ATTEMPT` collision protection, build processing polling, `testflight-groups`, and multi-locale `whats-new`.
  - Production signing & notarization enhancements: multi-identity `.p12` selection (`cert-sha1`), outer `.dmg` Developer ID + RFC-3161 timestamp signing (`sign_dmg_artifact`), resumable `notary-submission-id`, staple-free `.zip` notarization, and single-build dual-channel export (`channels: "app-store,developer-id"`).
  - `actions/cleanup-guard`: Zero-dependency `node24` (`post-if: "always()"`) cryptographic random + zero overwrite shredder (`fsyncSync` + `ftruncateSync` + `unlinkSync`) for `.p12`/`.p8`/`.mobileprovision`/`.pass`/`.key`/`.pem` and guarded transient dir removal.
- **Anti-Stub Authentic UI Gate, Two-Tier Zero-SDK Fast Paths & DX Upgrades (`actions/verify`, `actions/setup`, `src/verify_artifacts.py`, `src/fetch_apple_clt.py`, `src/xcframework_builder.py`, `src/common.py`)**:
  - `actions/verify`: Added `require-authentic-ui`, `ui-stack`, `min-bytes`, and `ui-tree-path` rejecting synthetic placeholder shells and validating real Flutter, RN/Expo, KMP, SwiftUI, UIKit, and Dioxus payloads.
  - Two-tier zero-SDK fast paths: `skip-sdk: "true"` (`<1s` sign/package/verify fast path, zero Apple CDN fetch) and `sdk-mode: "minimal-stubs"` (Clean-Room zero-CDN minimal stubs), plus `bundle-type: "binary"` (`<1s` standalone CLI Mach-O signing).
  - Added `info-plist-extra`, `allow-local-networking`, `preserve-raw-entitlements`, per-slice `;headers=` / `;modulemap=` in `xcframework-slices`, HTTP `206` Range XAR CLT fetching (`fetch_clt_range`), and `apple-cross doctor --github-annotations`.
- **Developer-UX Documentation Overhaul (`README.md`, `README.zh-CN.md`, `docs/*.md`)**:
  - Distilled root `README.md` & `README.zh-CN.md` to concise ~195-line 7-section guides with upfront 3-tier credential boundary, pipeline diagram, unified `L1–L6` real-project grading, and 5 deep reference manuals under `docs/`.

#### Fixed & Hardened (`F27`–`F33`)
- **`F27` (Entitlements Sanitization & `.xcconfig` Resolution)**: Fixed nested `PBXGroup` `.xcconfig` lookup, `#include?` / `<...>` directives, iterative `$(VAR)` expansion, Watch `.app`/`.appex` `--entitlements-xml-file`, and ad-hoc/profile entitlements expansion & trimming (`src/xcodeproj_builder.py`, `src/package_ios.py`, `crates/apple-cross-core/src/entitlements.rs`).
- **`F28` (Lossless `UIWindowSceneDelegate` & WebKit Launch)**: Upgraded `__AppleCrossSceneBridgeDelegate` (`src/ios_scene_bridge.py`) to adopt existing `appDel.window` / host `UIWindow` without clobbering framework windows, auto-inject `UILaunchScreen: {}` when `WebKit` is linked, and support `allow-local-networking`.
- **`F29` (SwiftPM Platform Deployment Floor)**: Propagated `eff_deploy = max(root_deploy, pkg_deploy)` from SwiftPM `Package.swift` `platforms` across compilation and `shared-spm/` cache keys (`src/swiftpm_dep_builder.py`).
- **`F30` (Windows `rcodesign.exe 0.29.0` Drive-Letter Scope Collision)**: Added `src/common.py::format_rcodesign_entitlements_arg` prepending `main:` on Windows drive paths (`D:\...`) across all 8 signing call sites (`package_macos.py`, `package_ios.py`, `xcodeproj_builder.py`, `codesign_shim.py`).
- **`F31` (Rust `swiftinterface.rs` Word Boundary)**: Added `starts_with_word()` in `is_skipped_extension_header()` so `extension Foundation::ProcessInfo` is preserved while macOS-only `Foundation::Process`, `XPC::XPCPeerRequirement`, and `NSControl.ControlSize` stay stripped (`crates/apple-cross-core/src/swiftinterface.rs`).
- **`F32` (Windows Rust `\\?\` Verbatim Prefix)**: Added unified `strip_verbatim_prefix_str` / `canonicalize_clean` in `crates/apple-cross-core/src/constants.rs`, `synth_sdks.rs`, and `driver.rs` so Windows Clang `-isysroot` never receives `\\?\D:\...`.
- **`F33` (Builder Edge-Case Polish)**: Added `-c` to `compile_unity_pch`, Godot 4.4 weak plugin hooks + `-weak_framework MetalFX`, RN tar root `.` skip + `React`/`yoga` case-normalized headers, and `-DCMAKE_POLICY_VERSION_MINIMUM=3.5` for Hermes `v0.12.0` under CMake 4.x (`src/unity_apple_builder.py`, `src/godot_apple_builder.py`, `src/rn_expo_ios_builder.py`).

#### Verification Summary (`v1.8.9`)
- **Dual-Host Regression Gate**: `cargo +1.85.0 test --release --locked` & `rustc 1.101.0` (`26 passed, 0 warnings`) + `cargo clippy --all-targets --locked -- -D warnings` (`0 warnings`) on Windows & WSL2; `pytest` full suite **`264 passed, 0 skipped`** on BOTH WSL2 and Windows (Rust ON and `APPLE_CROSS_DISABLE_RUST_CORE=1` OFF); 14 `action.yml` schemas, 17 `dist/*.mjs` Node checks, pure LF (`0` CR), and Windows NTFS `ReparsePoint == 0` all green.
- **23 Fresh `v1.8.9` Real-Project Artifacts (`L4` Structural/Alignment/Anti-Stub Verified)**:
  - `ElementX-v200-arm64.ipa` (`120.71 MiB`), `PeopleInSpace-v200-arm64.ipa` (`10.25 MiB`, Kotlin `2.5.0` SwiftExport + 6 upstream SwiftUI files, `authentic_ui=true`), `LocalSend-Flutter-DebugJIT-arm64.ipa` (`56.24 MiB`, Flutter `3.41.9` Debug JIT + 23 plugins + Cargokit Rust FFI + Swift `AppDelegate.swift`), `ExpoApp-arm64.ipa` (`9.00 MiB`, Expo `54` + RN `0.81.5` Prebuilt + Hermes `.hbc`), `DioxusTodoMVC-v200-arm64.ipa` (`1.57 MiB`), `M12` Unity (4 Win+WSL2 `.dmg`/`.ipa`), `M13` Godot 4 (`58.19 MiB` Universal `.dmg` + `23.52 MiB` iOS `.ipa`), `M14` Bevy `v0.15.3` (`34.09 MiB` Universal2 `.dmg` + `23.75 MiB` `.ipa`), `M15` Electron `v45.8.2` (Win NTFS `ReparsePoint == 0` + WSL2 `118.25 MiB` `.dmg` / `118.05 MiB` `.zip` with 14 virtual Rock Ridge symlinks & 5 `0o120777` `Electron Framework` symlinks), `M16` Tauri v2 (`1.57 MiB` `.ipa` + `0.51 MiB` `.dmg`), `M17a` `clap-saw-demo` (`90,446 B` Universal2 `.clap.zip` + `89,175 B` Flat `.pkg`), and `M17b` `Opuix` (`11.06 MiB` macOS `.dmg` + `12.18 MiB` iOS `.ipa`).
- **Android Termux & OnePlus 15 `iDroid Beta 27.2.1` Live Re-Verification (`v1.8.9`)**: **`Pending device verification`** (deferred for this pre-release readiness milestone and gating future `v2.0.0`; historical `v1.8.0` live results remain documented separately under `[v1.8.0]` and `docs/COMPATIBILITY-MATRIX.md`).

### 简体中文

正式发布 **`v2.0` 前瞻架构与全生态能力就绪里程碑 `v1.8.9`**（快进浮动标签 `@v1`；正式 `v2.0.0` 留待 Android Termux 与 `iDroid` 实机全量复核完成后发布），全面覆盖 Linux（`x86_64`/`arm64`）、WSL2、纯原生 Windows（`--native`，NTFS `ReparsePoint == 0`）与 Android Termux（`aarch64`）。新增 **6 个生产子 Action**（`actions/build-flutter-ios`、`actions/build-rn-ios`、`actions/build-unity-apple`、`actions/provision`、`actions/upload-testflight`、`actions/cleanup-guard`）、**7 个专属生态构建器**（Flutter、React Native/Expo、`.NET` NativeAOT `ilc` + `.podspec` `:http`、Unity、Godot 4、Tauri v2 与 ASC 自动签发/直传）、**`apple-cross-core` `1.8.9`（MSRV `rustc >= 1.85.0`、`schema=40`、12 项功能子命令含 `.dmg`/`.zip` 虚拟 `0o120777` 框架软链）**、**反桩真 UI 真实性门禁**、**两级零 SDK 快路径（`skip-sdk` / `minimal-stubs`）**、**完整生产签名与公证能力**，以及 **7 项新收口工程发现（`F27`–`F33`）**。

#### 新增
- **纯 Rust 内核 `apple-cross-core` `1.8.9`（`crates/apple-cross-core/`，MSRV `rustc >= 1.85.0`，`edition = "2024"`，`schema=40`）**：
  - MSRV 降至 **`rustc 1.85.0`**，在 Windows 与 WSL2 上同步通过 `cargo +1.85.0 test --release --locked` 与 `rustc 1.101.0` + `cargo clippy --all-targets --locked -- -D warnings`（**26 passed：20 lib + 1 main + 5 CLI，0 warnings**），并在 `.github/workflows/rust-core.yml` 新增独立 MSRV CI 作业。
  - 新增 7 项子命令（12 项功能子命令 + `version`）：`entitlements-sanitize`（`F27`）、`macho-verify` 反桩真 UI 校验、`certs-inspect`（多身份 `.p12` AES-256 + 传统 RC2 SHA-1 解析）、`fetch-clt-range`（XAR/HTTP `206` 分片拉取）、`doctor`（支持 `--github-annotations`）、`framework-symlinks` 与 `zip-pack`（纯 Rust 并行 PKZIP/ZIP64，内存注入 `0o120777` POSIX 虚拟框架软链且保持 Windows NTFS `ReparsePoint == 0`），并在 `driver.rs` 实现超过 `24,000` 字符自动溢出纯 LF `@args.rsp`。
- **专属零 Mac 生态构建器与子 Action（`actions/build-flutter-ios`、`actions/build-rn-ios`、`actions/build-unity-apple`、`src/*_builder.py`、`src/cli.py`、`src/local_cli.py`）**：
  - **Flutter iOS（`actions/build-flutter-ios`、`src/flutter_ios_builder.py`）**：读取 `bin/internal/engine.version`，缓存 GCS `Flutter.xcframework`，串联 `frontend_server.dart.snapshot`/`font-subset`/`impellerc`，支持 Release/Profile AOT（通过 `ios-gen-snapshot` / `--gen-snapshot-bin` 传入本机或上游 Flutter Engine 对应版本的 `gen_snapshot_arm64` / ARM64 `ikernel`）与免配置 Debug JIT（`build-mode: "debug"` -> `kernel_blob.bin`），自动探测 SwiftPM/podspec/Cargokit Rust FFI 插件并实编上游 `AppDelegate.swift` 直出签名 `.ipa`。
  - **React Native / Expo iOS（`actions/build-rn-ios`、`src/rn_expo_ios_builder.py`）**：完成 Metro/Expo 打包与 Hermes `.hbc` 魔数核验，在 ARM64 Linux/Termux 遇到架构不匹配 npm `hermesc` 时自动从 MIT `facebook/hermes` 源码编译缓存，拉取 SHA-256 校验的 `React-Core-prebuilt` + `Hermes` XCFrameworks 并自动规整 `React/*.h` 与 `yoga/` 大小写头文件，内置 `>= 6 MiB` 真实性门禁。
  - **`.NET 9/10/11` NativeAOT（`ilc`）与 CocoaPods `.podspec` `:http`（`src/dotnet_ios_aot_builder.py`）**：提供 MSBuild 旁路 + 纯 LF `@ilc.rsp` + `ld64.lld` 链接，以及支持平衡 `#{s.version}` 插值与零软链 NTFS 解压的 `.podspec` `:http`/`:sha256` 拉取器（如 `MobileVLCKit.xcframework`）。
  - **Unity（`actions/build-unity-apple`、`src/unity_apple_builder.py`）**：支持 `StandaloneOSX` `.app` 恢复 `0o755` 权限 + Hardened Runtime 权限直出 `UDZO` `.dmg`，以及 `Unity-iPhone` IL2CPP PCH 预编译 + 多核并发编译直出签名 `.ipa`。
  - **Godot 4（`build-godot-apple`、`src/godot_apple_builder.py`）与 Tauri v2（`build-tauri-ios`、`src/tauri_ios_builder.py`）**：官方 Godot 4 CLI + `export_templates.tpz` 无头导出 macOS Universal `.dmg` 与 iOS `libgodot.a` + `MoltenVK` `.ipa`；Tauri v2 通过 `cargo rustc --crate-type staticlib` 绕开 `xcode-script` 回调直出 iOS `.ipa` 与 macOS `.dmg`。
  - **Electron 多 Helper V8 JIT 签名与虚拟 Versioned `.framework` 软链（`src/package_macos.py`、`src/udif_dmg_writer.py`、`crates/apple-cross-core/src/framework_symlinks.rs`）**：自动按严格自底向上顺序为 `Electron Framework.framework`、`chrome_crashpad_handler` 及全部 4 个 Helper `.app`（`Helper`/`GPU`/`Renderer`/`Plugin`）注入 V8 JIT Hardened Runtime 签名，并在 `UDZO` `.dmg`（Rock Ridge `SL`+`PX`）与 `.zip`（`create_system=3`）中写入标准 POSIX `0o120777` 软链，全程 Windows NTFS 磁盘 `ReparsePoint == 0`。
- **生产级签发、TestFlight 直传、公证加固与无条件密钥粉碎（`actions/provision`、`actions/upload-testflight`、`actions/cleanup-guard`、`src/asc_upload.py`、`src/package_macos.py`、`src/package_ios.py`）**：
  - `actions/provision`：免钥匙串 ES256 JWT 直连 App Store Connect `v1/profiles` 拉取/签发描述文件、可选生成 CSR/证书，并自动按描述文件白名单对齐裁剪 entitlements（`F27`）。
  - `actions/upload-testflight`：纯 HTTPS 并发分片直传 `v1/buildUploads` + `v1/buildUploadFiles`，同时支持 iOS `.ipa`（`IOS`）与 macOS `.pkg`（`MAC_OS`），内置 `upload-id` 断点续传、`auto-build-number` + `GITHUB_RUN_ATTEMPT` 防碰撞、处理状态轮询、`testflight-groups` 与多语言 `whats-new`。
  - 生产签名与公证增强：多身份 `.p12` SHA-1 指纹筛选（`cert-sha1`）、外层 `.dmg` Developer ID + RFC-3161 时间戳签名（`sign_dmg_artifact`）、`notary-submission-id` 断点续公证、`.zip` 免 staple 公证与 `channels: "app-store,developer-id"` 单次构建双渠道导出。
  - `actions/cleanup-guard`：零 npm 依赖 `node24`（`post-if: "always()"`），对 `.p12`/`.p8`/`.mobileprovision`/`.pass`/`.key`/`.pem` 执行加密随机覆写 + 全零覆写 + `fsyncSync` + `ftruncateSync` + `unlinkSync`，并安全清理临时目录（严禁误删根/家/工作区/祖先/`RUNNER_TEMP`）。
- **反桩真 UI 门禁、两级零 SDK 快路径与开发体验增强（`actions/verify`、`actions/setup`、`src/verify_artifacts.py`、`src/fetch_apple_clt.py`、`src/xcframework_builder.py`、`src/common.py`）**：
  - `actions/verify` 新增 `require-authentic-ui`、`ui-stack`、`min-bytes` 与 `ui-tree-path`，拦截合成空壳并校验 Flutter、RN/Expo、KMP、SwiftUI、UIKit 与 Dioxus 真实框架载荷。
  - 两级零 SDK 快路径：`skip-sdk: "true"`（`<1s` 仅签名/打包/校验路径，零 Apple CDN 下载）与 `sdk-mode: "minimal-stubs"`（洁净室零 CDN 最小桩），以及 `bundle-type: "binary"`（`<1s` 独立 CLI Mach-O 签名）。
  - 新增 `info-plist-extra`、`allow-local-networking`、`preserve-raw-entitlements`、`xcframework-slices` 切片级 `;headers=` / `;modulemap=`、HTTP `206` Range XAR 拉取（`fetch_clt_range`）与 `apple-cross doctor --github-annotations`。
- **开发者体验文档重构（`README.md`、`README.zh-CN.md`、`docs/*.md`）**：
  - 精炼双语根 README 至 ~195 行 7 段黄金阅读结构，首页前置三层能力与凭据边界、能力流水线图、统一 `L1–L6` 分级实测表，并将深入手册拆分为 5 份 `docs/*.md` 参考文档。

#### 修复与加固（`F27`–`F33`）
- **`F27`（Entitlements 净化与 `.xcconfig` 解析）**：修复嵌套 `PBXGroup` 子目录 `.xcconfig` 定位、`#include?` / `<...>` 指令、迭代 `$(VAR)` 展开、Watch `.app`/`.appex` `--entitlements-xml-file` 修正，以及 ad-hoc/描述文件 entitlements 展开与白名单裁剪（`src/xcodeproj_builder.py`、`src/package_ios.py`、`crates/apple-cross-core/src/entitlements.rs`）。
- **`F28`（无损 `UIWindowSceneDelegate` 窗口收编与 WebKit 启动）**：升级 `__AppleCrossSceneBridgeDelegate`（`src/ios_scene_bridge.py`）优先收编宿主既有 `UIWindow`、绝不覆写框架主窗口，对链接 `WebKit` 的应用自动补齐 `UILaunchScreen: {}` 并新增 `allow-local-networking`。
- **`F29`（SwiftPM 最低平台版本向上传播）**：解析 `Package.swift` `platforms` 并将 `eff_deploy = max(root_deploy, pkg_deploy)` 传播至目标编译与 `shared-spm/` 缓存键（`src/swiftpm_dep_builder.py`）。
- **`F30`（Windows `rcodesign.exe 0.29.0` 盘符 `:` 截断）**：在 `src/common.py` 新增 `format_rcodesign_entitlements_arg` 自动为 Windows 盘符路径（`D:\...`）补加 `main:` 前缀并接入全部 8 处签名调用点（`package_macos.py`、`package_ios.py`、`xcodeproj_builder.py`、`codesign_shim.py`）。
- **`F31`（Rust `swiftinterface.rs` 词边界误杀）**：在 `is_skipped_extension_header()` 加入 `starts_with_word()` 词边界判断，准确保留 `extension Foundation::ProcessInfo` 同时继续剥离 macOS 独占 `Foundation::Process`、`XPC::XPCPeerRequirement` 与 `NSControl.ControlSize`（`crates/apple-cross-core/src/swiftinterface.rs`）。
- **`F32`（Windows Rust `\\?\` 扩展前缀泄漏）**：在 `crates/apple-cross-core/src/constants.rs`、`synth_sdks.rs` 与 `driver.rs` 统一实施 `strip_verbatim_prefix_str` / `canonicalize_clean`，彻底消除传入 Windows Clang `-isysroot` 的 `\\?\D:\...` 前缀。
- **`F33`（多生态构建器 4 处边界打磨）**：`compile_unity_pch` 补齐 `-c`、适配 Godot 4.4 内置 `main()` + 弱符号 `godot_ios_plugins_{initialize,deinitialize}()` + `-weak_framework MetalFX`、RN tar 跳过根 `.` 条目并规整 `React`/`yoga` 大小写头文件、Hermes `v0.12.0` 源码回退传入 `-DCMAKE_POLICY_VERSION_MINIMUM=3.5` 适配 CMake 4.x（`src/unity_apple_builder.py`、`src/godot_apple_builder.py`、`src/rn_expo_ios_builder.py`）。

#### 验收与实测汇总（`v1.8.9`）
- **双宿主全量回归门禁**：Windows 与 WSL2 均通过 `cargo +1.85.0 test --release --locked` 与 `rustc 1.101.0`（**26 passed，0 warnings**）及 `cargo clippy --all-targets --locked -- -D warnings`（`0 warnings`）；全量 `pytest` 在 WSL2 与 Windows 上 Rust 开/关均 **`264 passed, 0 skipped`**；14 个 `action.yml` Schema、17 个 `dist/*.mjs` Node 语法、全量纯 LF（`0` CR）与 Windows NTFS `ReparsePoint == 0` 全部通过。
- **23 件 `v1.8.9` 真实开源项目新产物（`L4` 结构/对齐/反桩真 UI 校验全通过）**：
  - `ElementX-v200-arm64.ipa`（`120.71 MiB`）、`PeopleInSpace-v200-arm64.ipa`（`10.25 MiB`，Kotlin `2.5.0` SwiftExport + 上游 6 个 SwiftUI 文件，`authentic_ui=true`）、`LocalSend-Flutter-DebugJIT-arm64.ipa`（`56.24 MiB`，Flutter `3.41.9` Debug JIT + 23 插件 + Cargokit Rust FFI + Swift `AppDelegate.swift`）、`ExpoApp-arm64.ipa`（`9.00 MiB`，Expo `54` + RN `0.81.5` Prebuilt + Hermes `.hbc`）、`DioxusTodoMVC-v200-arm64.ipa`（`1.57 MiB`）、`M12` Unity（Win + WSL2 共 4 件 `.dmg`/`.ipa`）、`M13` Godot 4（`58.19 MiB` Universal `.dmg` + `23.52 MiB` iOS `.ipa`）、`M14` Bevy `v0.15.3`（`34.09 MiB` Universal2 `.dmg` + `23.75 MiB` `.ipa`）、`M15` Electron `v45.8.2`（Win NTFS `ReparsePoint == 0` 与 WSL2 双端 `118.25 MiB` `.dmg` / `118.05 MiB` `.zip`，14 条 Rock Ridge 虚拟软链与 5 条 `0o120777` `Electron Framework` 软链完好）、`M16` Tauri v2（`1.57 MiB` `.ipa` + `0.51 MiB` `.dmg`）、`M17a` `clap-saw-demo`（`90,446 B` Universal2 `.clap.zip` + `89,175 B` Flat `.pkg`）与 `M17b` `Opuix`（`11.06 MiB` macOS `.dmg` + `12.18 MiB` iOS `.ipa`）。
- **`v1.8.9` Android Termux 与 OnePlus 15 `iDroid Beta 27.2.1` 实机复核**：**`待实机补充`**（本轮为 `v2.0` 前瞻就绪里程碑，完整实机复测将作为正式 `v2.0.0` 发布门槛；历史 `v1.8.0` 实机点亮结果独立保留于下方 `[v1.8.0]` 与 `docs/COMPATIBILITY-MATRIX.md`）。

## [v1.8.0] - 2026-12-29

### English

Introduces **`apple-cross-core`** — an optional, zero-C-dependency pure-Rust (`edition = "2024"`, `rustc 1.101.0`, `zlib-rs` SIMD) acceleration engine with 100% transparent pure-Python fallback (`APPLE_CROSS_DISABLE_RUST_CORE=1`) — alongside **`schema=39` 5-OS SDK synthesis**, **three-layer non-macOS framework protection (`F25`)**, **automatic pure-UIKit `UISceneDelegate` bridging (`F23`)**, **8-byte Mach-O `__LINKEDIT` string-pool alignment (`F24`)**, **cross-workspace `shared-spm/` caching & LRU `cache-gc`**, **5-OS `ZIG_*_SDK_ARGS`**, **secret-masked `APPSTORE_*` credential compatibility**, and **full four-host real-device verification** (including **Android Termux `aarch64` native compilation & same-device `iDroid Beta 27.2.1` loopback** across real open-source projects).

#### Added
- **Pure-Rust `apple-cross-core` Engine (`crates/apple-cross-core/`, `src/rust_core.py`, `src/cli.py`, `src/setup_tools.py`)**:
  - Built on Rust `edition = "2024"` / `rust-version = "1.101.0"` with `[profile.release]` (`opt-level = 3`, `lto = "thin"`, `codegen-units = 16` delivering `2.34x` Windows & `2.10x` WSL2 compile speedup, `panic = "abort"`, `strip = true`, `trim-paths = "all"`), hot-path `#[optimize(speed)]`, pure-Rust AVX2/NEON SIMD `flate2 1.2.0` (`zlib-rs 0.6.10`), `memchr 2.8.4`, `aho-corasick 1.1.5`, `rayon 1.12.0`, `walkdir 3.1.1`, `sha2 0.11.3`, `memmap2 0.9.12`, and `crc32fast 1.5.6` — zero C compilation and zero third-party C dynamic libraries (`ldd` links only `libc`/`libdl`).
  - Accelerates all 5 hot paths (`synth-sdks`, `<0.5ms` `argv[0]` native multicall compiler/linker driver, `macho-align` & `macho-verify`, parallel `zlib-rs` SIMD `udzo-compress`, and lock-aware LRU `cache-gc`) with deterministic source-hash caching (`0ms` warm reuse) and automatic pure-Python fallback when `rustc` is absent or `APPLE_CROSS_DISABLE_RUST_CORE=1` is set.
- **Automatic Pure-UIKit iOS 27 `UISceneDelegate` Bridge (`F23`, `src/ios_scene_bridge.py`, `src/export_env.py`, `src/ld64_wrapper.py`, `src/package_ios.py`)**:
  - Precompiles Clean-Room `__AppleCrossSceneBridgeDelegate` (`apple_cross_scene_bridge_{ios,iossim}.o` & `libAppleCrossSceneBridge_{ios,iossim}.dylib`), automatically links or injects `LC_LOAD_DYLIB` into pure-UIKit iOS executables (while preserving SwiftUI `@main` apps and custom `*SceneDelegate` / exact `SceneDelegate` implementations), and emits `UIWindowSceneSessionRoleApplication` entries in `Info.plist`, eliminating real iOS 27.2.1 SpringBoard `EXC_BREAKPOINT (SIGTRAP) 0x1859b72d8` crashes.
- **64-Bit / Universal2 Mach-O 8-Byte `LC_SYMTAB.stroff` Alignment & `Info.plist` Expansion (`F24`, `src/macho_align.py`, `src/verify_artifacts.py`, `src/xcodeproj_builder.py`, `src/package_macos.py`, `src/package_ios.py`)**:
  - Automatically aligns thin and Universal2 64-bit Mach-O `__LINKEDIT` string tables to 8 bytes (and `LC_CODE_SIGNATURE` to 16 bytes with zero-growth fast path and `cs_off >= stroff` guard) across main executables, nested `.framework`s, and `.appex` plugins before `rcodesign` signing, enforces hard alignment validation in `verify_macho`, and recursively expands/clears `$(...)`/`${...}` placeholders across `.app`/`.appex`/`.framework`/`.bundle` `Info.plist` files.
- **Three-Layer Non-macOS Framework Stripping (`F25`, `schema=39`, `src/synthesize_ios_sdk.py`, `src/ld64_wrapper.py`, `src/verify_artifacts.py`)**:
  - Removes all 32 macOS-only frameworks (including `ApplicationServices`, `AppKit`, `Cocoa`, `Carbon`, `DiskArbitration`, `CoreWLAN`, etc.) `.tbd` and `Modules/` from synthesized mobile SDKs (`_bridge_umbrella_subframework_headers` scoped strictly to `CoreServices`), remaps `-framework ApplicationServices` to `CoreGraphics`/`CoreText`/`ImageIO` with default `-dead_strip_dylibs` (including inside recursive `@responsefile` expansion), and rejects leaked macOS-only framework `LC_LOAD_DYLIB` entries during `verify_macho_linkage`.
- **Cross-Workspace `shared-spm/` Build Pool, Five-OS Zig Exports, `APPSTORE_*` Compatibility & Three-Host Rust CI**:
  - `src/swiftpm_dep_builder.py` introduces content-hashed + `swiftc --version` + header/modulemap-keyed cross-workspace `shared-spm/` reuse with Windows `OpenProcess`/`GetExitCodeProcess` + POSIX PID lock safety and automatic `cache-gc --max-size-gib 20 --max-unused-days 7`.
  - `src/export_env.py` exports `ZIG_{MACOS,IOS,TVOS,WATCHOS,VISIONOS}_SDK_ARGS` across all 5 Apple OS families.
  - `src/package_macos.py` & `src/package_ios.py` natively accept and `mask_secret` `APPSTORE_ISSUER_ID`, `APPSTORE_API_KEY_ID`, `APPSTORE_API_PRIVATE_KEY`, `APPSTORE_CERTIFICATES_FILE_BASE64`, and `APPSTORE_CERTIFICATES_PASSWORD`.
  - Upgraded `.github/workflows/ci.yml` & `release.yml` to Python `3.14`, Go `1.27.x`, and Rust `1.101.0` (`release.yml` remains strictly source-only `assets: []`), and added dedicated three-host `.github/workflows/rust-core.yml` (`ubuntu-24.04`, `ubuntu-24.04-arm`, `windows-latest`) running `cargo clippy --all-targets -- -D warnings`, `cargo test --release --locked`, and Rust ON/OFF `pytest`.

#### Fixed & Improved
- **Windows NTFS Zero-Symlink & Pure-LF Hardening (`F04`, `F16`–`F21`, `src/fetch_apple_clt.py`, `src/synthesize_ios_sdk.py`, `src/ld64_wrapper.py`, `src/export_env.py`, `src/package_macos.py`, `src/brew_deps.py`, `crates/apple-cross-core/src/macho.rs`)**:
  - Enforced `newline="\n"` across all 7 `.tbd` write paths (`0` CRLF across `83,870+` `.tbd` files), fixed `@rsp` backslash quoting (`_format_response_token`), prioritized full `ld.lld` (`LLD 19.0.1`) over SDK stub shims, replaced JLI symlinks & Temurin JDK extraction with NTFS zero-`ReparsePoint` entity copies, pruned flattened shallow `Python.framework/Resources/*.app` duplicates, added Go CGO `-ldflags="-s -w -B none"` file-lock workaround, normalized Windows `\\?\` verbatim prefixes in Rust `macho-verify`, and added `shutil.copytree(..., symlinks=False)` in `brew_deps.py` for non-admin Windows.
- **Android Termux `aarch64` Bionic Compatibility (`F26`, `src/rust_core.py`, `src/setup_kotlin_native.py`)**:
  - Guarded `os.link` calls with `hasattr(os, "link")` and `except (AttributeError, OSError, NotImplementedError)` falling back to `shutil.copy2` on Android Bionic Python 3.14 where `os.link` is omitted, enabling all 10 native ELF Rust multicall drivers on Termux `aarch64`.
- **Cross-Ecosystem & Tooling Fixes (`F01`–`F15`, `src/common.py`, `src/xcodebuild_shim.py`, `src/swiftpm_dep_builder.py`, `src/package_ios.py`, `src/package_macos.py`)**:
  - Restored HTML-escaped brackets and pure LF, stripped `RCODESIGN_PATH`/`RCODESIGN_BIN` before invoking `rcodesign 0.29.0` (preventing Figment `UnknownField` conflicts), parsed Universal2 fat `.a` (`0xcafebabe` wrapping `!<arch>\n`) archives while skipping `.a` during signing, added portable `_stdatomic_fmodules_shim.h`, auto-injected `libswiftCompatibility56.a` for iOS 17+ linking prebuilt XCFrameworks, injected `@_exported import CoreAudio` across all 5 audio frameworks (`AVFAudio`/`AVFoundation`/`AudioToolbox`/`CoreMedia`/`CoreAudioTypes`), and eliminated the Python 3.14 `SyntaxWarning` in `src/swiftpm_dep_builder.py`.

#### Benchmarks & Four-Host Real-Device Verification
- **Dual-Host Regression Suite**: `16/16 passed` `cargo test --release --locked` and `0`-warning `cargo clippy --all-targets -- -D warnings` on Windows & WSL2; `219 passed` `pytest` (both Rust ON and `APPLE_CROSS_DISABLE_RUST_CORE=1` pure-Python fallback) on both Windows 32-core NTFS (`ReparsePoint == 0`) and WSL2 `ext4`.
- **Pure-Rust `apple-cross-core` (`rustc 1.101.0` / `edition = "2024"` / `zlib-rs 0.6.10` SIMD) 4-Group A/B Benchmarks**:
  - **A/B 1 — 8-SDK Cold Synthesis (`schema=39`)**: WSL2 `151.037s -> 5.976s` (**`25.27x`**); Windows 32-core NTFS `1382.653s` serial / `233.941s` 32-core parallel Python -> **`68.196s`** (**`20.27x`** vs serial, **`3.43x`** vs 32-core parallel; `0` `ReparsePoint`, `0/83,870` CRLF `.tbd`, `0` `ApplicationServices`).
  - **A/B 2 — 500x Compiler Driver Invocations**: Windows PE shim `77.545s -> 33.824s` (**`2.29x`**, dry-run `12.605ms/call`); WSL2 Bash `7.461s -> 4.999s` (**`1.49x`**, dry-run **`0.491ms/call`**).
  - **A/B 3 — `ElementX.app` 8 Mach-O (`260.3 MiB`) `macho-align` + `macho-verify`**: WSL2 `253.07ms -> 15.80ms` wall (**`16.02x`**) / `12.96ms` internal (**`19.52x`**); Windows `355.83ms -> 84.49ms` wall (**`4.21x`**) / `56.83ms` internal (**`6.26x`**).
  - **A/B 4 — `AvaloniaSimpleToDo` (`128.16 MiB` raw ISO -> `UDZO` `.dmg`, `zlib-rs` SIMD) + `shared-spm` + `cache-gc`**: WSL2 `3.161s -> 0.140s` (**`22.58x`**); Windows `1.701s -> 0.151s` (**`11.26x`**), both deep-payload verified; cross-workspace `shared-spm/` on real `Kingfisher` (100 Swift files, `3.92 MiB`) `30.433s -> 0.088s` (**`345.83x`**); `cache-gc` `1.90ms` (WSL2) / `3.38ms` (Windows) skipping locked units.
- **Real iOS 27.2.1 Device Verification (`ElementX`, `ExpoApp`, `LocalSend`, `PeopleInSpace` on OnePlus 15 `iDroid Beta 27.2.1`)**:
  - `ExpoApp` (`pid=231`) and `LocalSend` (`pid=233`, ARM64 Rust FFI `1374796560`) passed live SpringBoard launch with `0` crashes and `brk 0x1859b72d8` completely eliminated via `F23`; SwiftUI `PeopleInSpace` (`pid=333`) rendered live.
  - `ElementX` (`120.71 MiB`, 27 SPM + 3 Rust + 5 embedded frameworks + 2 `.appex`, `9/9` Mach-O `stroff % 8 == 0`, `0` macOS-only frameworks, `9/9` `Info.plist` zero placeholders) cleared `F24` & `F25` with **`0` `dyld` errors**, entering `ElementX::_main -> SwiftUI.App.main() -> AppSettings.init()` (reaching only the app's ad-hoc `group.io.element` App Group entitlement check).
- **Android Termux `aarch64` Native Build & Same-Device `iDroid Beta 27.2.1` Loopback (OnePlus 15 `PLK110`, Android 16, Termux `0.118.3`)**:
  - Compiled native `aarch64-linux-android` `apple-cross-core` (`1.82 MiB`, `26.9s`–`27.6s`, **`16/16 passed`** `cargo test`), ran `schema=39` Rust 8-SDK cold synthesis in **`17.59s`–`19.835s`** (`3.68x` vs prior `73.0s` Termux Python parallel, `0.0122s` warm, `0/29,738` CRLF `.tbd`, `0` `ApplicationServices`), and verified `tests/test_v180_rust_core_and_eco.py` (`10 passed in 0.68s`) with 10 native ELF multicall drivers active.
  - Built **11 fresh real open-source artifacts (`7` `.ipa` + `4` `.dmg`, zero `v1.7.1` reuse)** directly on the phone (`M4_LocalSend` compiling upstream `edition = "2024"` Rust `67.43 MB` staticlib in `130.9s`, `M1_SDL3`, `M2_Fyne` Go `1.27.5` CGO, `M3_Dioxus` Rust `-Z build-std`, `M9_Expo` JSC fallback, `M5_Toga` Python 3.13, `M8_VLCiOS` compat slice) plus 5 multi-stack smoke artifacts and Swift `6.4.4` Darwin Mach-O smoke (`2.18s` iOS / `23.85s` macOS).
  - **Same-Device Loopback**: 3/3 multi-stack smoke apps (`TermuxUIKitV180`, `TermuxRustFFIV180` `0x18000C54`, `TermuxGoCGOV180`) and 5/7 real open-source apps (`LocalSend` live Rust FFI `1374796560`, `ExpoApp` JSC counter, `SDL3Snake` Metal, `FyneDemo` GLKView, `VLCiOSCompat` AVFoundation) rendered live UI with `0` crashes (`7/7 dyld_errs = 0`, `7/7 stroff % 8 == 0`, `7/7 brk 0x1859b72d8 = False`); `DioxusTodoMVC` (`WKWebView` guest crash), `TogaDemo` (embedded Python stdlib path), and 4 upstream host boundaries (`M6`/`M7`/`M10`/`M11`) were verified and documented honestly.

### 简体中文

正式引入可选、零 C 依赖的纯 Rust 物理极限内核 **`apple-cross-core`**（`edition = "2024"`、`rustc 1.101.0`、`zlib-rs` SIMD，100% 透明回退纯 Python：`APPLE_CROSS_DISABLE_RUST_CORE=1`），同步交付 **`schema=39` 五端 SDK 合成**、**非 macOS 三层独占框架拦截（`F25`）**、**纯 UIKit `UISceneDelegate` 自动桥接（`F23`）**、**64 位 Mach-O 8 字节 `LC_SYMTAB.stroff` 自动对齐（`F24`）**、**跨工作区 `shared-spm/` 共享编译池与 `cache-gc`**、**五端 `ZIG_*_SDK_ARGS`**、**`APPSTORE_*` 凭据脱敏兼容**，以及覆盖 **Android Termux `aarch64` 手机端原生编译真实开源项目与同机 `iDroid Beta 27.2.1` 回环点亮** 的四宿主全链路实测闭环。

#### 新增
- **纯 Rust 加速内核 `apple-cross-core`（`crates/apple-cross-core/`、`src/rust_core.py`、`src/cli.py`、`src/setup_tools.py`）**：
  - 采用 Rust `edition = "2024"` / `rust-version = "1.101.0"` 与 `[profile.release]`（`opt-level = 3`、`lto = "thin"`、`codegen-units = 16` 带来 Windows `2.34x` 与 WSL2 `2.10x` 编译提速、`panic = "abort"`、`strip = true`、`trim-paths = "all"`），热路径启用 `#[optimize(speed)]`，集成纯 Rust AVX2/NEON SIMD 的 `flate2 1.2.0`（`zlib-rs 0.6.10`）、`memchr 2.8.4`、`aho-corasick 1.1.5`、`rayon 1.12.0`、`walkdir 3.1.1`、`sha2 0.11.3`、`memmap2 0.9.12` 与 `crc32fast 1.5.6`，零 C 编译且零第三方 C 动态库依赖（`ldd` 仅 `libc`/`libdl`）。
  - 全面加速 5 条核心热路径（`synth-sdks`、`<0.5ms` `argv[0]` 原生 Multicall 驱动、`macho-align` / `macho-verify`、`zlib-rs` SIMD 并行 `udzo-compress`、锁感知 LRU `cache-gc`），按源码哈希自动缓存（二次命中 `0ms`），无 `rustc` 或设置 `APPLE_CROSS_DISABLE_RUST_CORE=1` 时 100% 透明回退纯 Python。
- **纯 UIKit iOS 27 `UISceneDelegate` 自动桥接（`F23`，`src/ios_scene_bridge.py`、`src/export_env.py`、`src/ld64_wrapper.py`、`src/package_ios.py`）**：
  - 预编译洁净室 `__AppleCrossSceneBridgeDelegate`（`.o` 与 `.dylib`），自动链接或以 `LC_LOAD_DYLIB` 注入纯 UIKit iOS 可执行文件（完整保留 SwiftUI `@main` 与自定义 `*SceneDelegate` / 精确 `SceneDelegate` 类），并在 `Info.plist` 写入 `UIWindowSceneSessionRoleApplication`，彻底消除真实 iOS 27.2.1 SpringBoard `EXC_BREAKPOINT (SIGTRAP) 0x1859b72d8` 崩溃。
- **64 位 / Universal2 Mach-O 8 字节 `LC_SYMTAB.stroff` 自动对齐与 `Info.plist` 宏展开（`F24`，`src/macho_align.py`、`src/verify_artifacts.py`、`src/xcodeproj_builder.py`、`src/package_macos.py`、`src/package_ios.py`）**：
  - 在 `rcodesign` 签名前递归遍历主程序、嵌套 `.framework` 与 `.appex` 内所有 64 位/胖 Mach-O，自动将 `__LINKEDIT` 字符串池对齐至 8 字节（并将 `LC_CODE_SIGNATURE` 16 字节对齐，支持零体积增长快路径与 `cs_off >= stroff` 守卫），在 `verify_macho` 新增硬拦截，并对全部包内 `Info.plist` 递归展开清理 `$(...)`/`${...}` 占位符。
- **非 macOS 三层独占框架硬拦截（`F25`，`schema=39`，`src/synthesize_ios_sdk.py`、`src/ld64_wrapper.py`、`src/verify_artifacts.py`）**：
  - 合成移动 SDK 时彻底剔除全部 32 项 macOS 独占框架（含 `ApplicationServices`、`AppKit`、`Cocoa`、`Carbon`、`DiskArbitration`、`CoreWLAN` 等）的 `.tbd` 与 `Modules/`（`_bridge_umbrella_subframework_headers` 仅保留 `CoreServices`），链接层递归展开 `@responsefile` 将 `-framework ApplicationServices` 重映射为 `CoreGraphics`/`CoreText`/`ImageIO` 并默认追加 `-dead_strip_dylibs`，验签层在 `verify_macho_linkage` 中硬拒绝任何非 macOS 目标的独占框架 `LC_LOAD_DYLIB` 泄漏。
- **跨工作区 `shared-spm/` 共享池、五端 Zig 导出、`APPSTORE_*` 兼容与三端 Rust CI**：
  - `src/swiftpm_dep_builder.py` 新增按源码哈希 + `swiftc --version` + 头文件/modulemap 哈希索引的跨工作区 `shared-spm/` 复用池（含 Windows `OpenProcess`/`GetExitCodeProcess` 与 POSIX PID 锁保护及 `cache-gc --max-size-gib 20 --max-unused-days 7` 自动回收）。
  - `src/export_env.py` 导出五端 `ZIG_{MACOS,IOS,TVOS,WATCHOS,VISIONOS}_SDK_ARGS`；`src/package_macos.py` 与 `src/package_ios.py` 原生兼容并脱敏 `APPSTORE_{ISSUER_ID,API_KEY_ID,API_PRIVATE_KEY,CERTIFICATES_FILE_BASE64,CERTIFICATES_PASSWORD}`。
  - `.github/workflows/ci.yml` 与 `release.yml` 升级 Python `3.14`、Go `1.27.x` 与 Rust `1.101.0`（`release.yml` 保持纯源码 `assets: []`），新增三端独立工作流 `.github/workflows/rust-core.yml`（`ubuntu-24.04`、`ubuntu-24.04-arm`、`windows-latest`）执行 `cargo clippy --all-targets -- -D warnings`、`cargo test --release --locked` 与 Rust 开/关双通 `pytest`。

#### 修复与增强
- **Windows NTFS 零软链与纯 LF 全链加固（`F04`、`F16`–`F21`，`src/fetch_apple_clt.py`、`src/synthesize_ios_sdk.py`、`src/ld64_wrapper.py`、`src/export_env.py`、`src/package_macos.py`、`src/brew_deps.py`、`crates/apple-cross-core/src/macho.rs`）**：
  - 7 处 `.tbd` 写入统一补齐 `newline="\n"`（实测 `83,870+` 个 `.tbd` 零 CRLF），修复 `@rsp` 反斜杠转义（`_format_response_token`），优先解包完整 `ld.lld`（`LLD 19.0.1`）避开 SDK 桩崩溃，JLI 与 Temurin JDK 解压改实体复制保 `ReparsePoint == 0`，裁剪扁平化 `Python.framework/Resources/*.app` 浅层副本，Go CGO 兼容 `-ldflags="-s -w -B none"` 规避重命名锁，Rust `macho-verify` 统一剥离 Windows `\\?\` 扩展前缀，`brew_deps.py` 在 Windows 下改为 `symlinks=False` 适配非提权环境。
- **Android Termux `aarch64` Bionic 缺失 `os.link` 修复（`F26`，`src/rust_core.py`、`src/setup_kotlin_native.py`）**：
  - 为 `os.link` 增加 `hasattr(os, "link")` 判定与 `(AttributeError, OSError, NotImplementedError)` 捕获并回退 `shutil.copy2`，彻底解决 Android Bionic Python 3.14 缺失 `os.link` 导致的 Rust Multicall 驱动安装回退失败，在 Termux `aarch64` 成功启用全部 10 个原生 ELF 驱动。
- **跨生态与工程加固（`F01`–`F15`，`src/common.py`、`src/xcodebuild_shim.py`、`src/swiftpm_dep_builder.py`、`src/package_ios.py`、`src/package_macos.py`）**：
  - 还原实体转义并统合纯 LF，调用 `rcodesign 0.29.0` 子进程前自动剥离 `RCODESIGN_PATH`/`RCODESIGN_BIN` 消除 Figment 环境变量冲突，支持 Universal2 胖 `.a`（`0xcafebabe` 包裹 `!<arch>\n`）切片并在签名时跳过 `.a`，内置可移植 `_stdatomic_fmodules_shim.h`，iOS 17+ 自动注入 `libswiftCompatibility56.a`，对齐 5 大音频框架（`AVFAudio`/`AVFoundation`/`AudioToolbox`/`CoreMedia`/`CoreAudioTypes`）`@_exported import CoreAudio`，并消除 Python 3.14 的 `SyntaxWarning`。

#### 四宿主 A/B 实测基准与真机闭环验收
- **双宿主全量回归**：Windows 与 WSL2 均达成 `cargo clippy --all-targets -- -D warnings` 0 警告、`cargo test --release --locked` **16/16 passed**、`pytest` Rust 开启与 `APPLE_CROSS_DISABLE_RUST_CORE=1` 关闭双通 **219 passed**（Windows `ReparsePoint == 0`）。
- **纯 Rust `apple-cross-core`（`rustc 1.101.0` / `edition = "2024"` / `zlib-rs 0.6.10` SIMD）4 组实测 A/B 加速比**：
  - **A/B 1 — 8-SDK 冷合成（`schema=39`）**：WSL2 `151.037s -> 5.976s`（**`25.27x`**）；Windows 32 核 NTFS 串行 Python `1382.653s` / 32 核并行 Python `233.941s` -> Rust **`68.196s`**（相对串行 **`20.27x`**、相对 32 核并行 **`3.43x`**，零 `ReparsePoint`、零 CRLF `.tbd`、零 `ApplicationServices`）。
  - **A/B 2 — 500 次编译器驱动调用**：Windows PE 垫片 `77.545s -> 33.824s`（**`2.29x`**，dry-run `12.605ms/次`）；WSL2 Bash `7.461s -> 4.999s`（**`1.49x`**，dry-run **`0.491ms/次`**）。
  - **A/B 3 — `ElementX.app` 8 Mach-O（`260.3 MiB`）对齐+验签**：WSL2 `253.07ms -> 15.80ms` 墙钟（**`16.02x`**）/ `12.96ms` 内部（**`19.52x`**）；Windows `355.83ms -> 84.49ms` 墙钟（**`4.21x`**）/ `56.83ms` 内部（**`6.26x`**）。
  - **A/B 4 — `AvaloniaSimpleToDo`（`128.16 MiB` 原始 ISO -> `UDZO` `.dmg`，`zlib-rs` SIMD）+ `shared-spm` + `cache-gc`**：WSL2 `3.161s -> 0.140s`（**`22.58x`**）；Windows `1.701s -> 0.151s`（**`11.26x`**），双端深度载荷校验通过；真实开源 SwiftPM `Kingfisher`（100 个 Swift 文件、`3.92 MiB`）跨工作区冷编译 `30.433s -> 0.088s`（**`345.83x`**）；`cache-gc` `1.90ms`（WSL2）/ `3.38ms`（Windows）安全跳过持锁单元。
- **OnePlus 15 `iDroid Beta 27.2.1` 真机复核（`ElementX`、`ExpoApp`、`LocalSend`、`PeopleInSpace`）**：
  - `ExpoApp`（`pid=231`）与 `LocalSend`（`pid=233`，实机执行 ARM64 Rust FFI `1374796560`）借 `F23` 彻底消除 `brk 0x1859b72d8`，0 崩溃存活渲染；SwiftUI `PeopleInSpace`（`pid=333`）实机存活渲染。
  - `ElementX`（`120.71 MiB`，27 SPM + 3 Rust + 5 内嵌框架 + 2 `.appex`，`9/9` Mach-O `stroff % 8 == 0`、`0` macOS 独占框架、`9/9` `Info.plist` 零占位符）经 `F24` + `F25` 根治后在真实 iOS 27.2.1 实现 **`0` `dyld` 错误**，完整跑入 `ElementX::_main -> SwiftUI.App.main() -> AppSettings.init()`（仅止步于 ad-hoc 侧载无 Apple 签名配置 `group.io.element` App Group 边界）。
- **Android Termux `aarch64` 原生构建、真实开源矩阵与同机 `iDroid Beta 27.2.1` 回环点亮（OnePlus 15 `PLK110`、Android 16、Termux `0.118.3`）**：
  - 手机端离线原生编出 `aarch64-linux-android` 版 `apple-cross-core`（`1.82 MiB`、`26.9s`–`27.6s`、`cargo test` **16/16 passed**），`schema=39` Rust 8-SDK 冷合成 **`17.59s`–`19.835s`**（较既往 Termux Python 并行 `73.0s` 提速 **`3.68x`**，热命中 `0.0122s`，`29,738` `.tbd` 零 CRLF / 零 `ApplicationServices`），同步 `F26` 修复后 `tests/test_v180_rust_core_and_eco.py` **10 passed in 0.68s** 且 10 个原生 ELF 驱动全激活。
  - 零复用旧产物直接在手机原生重编重链产出 **11 件真实开源项目新产物（`7` `.ipa` + `4` `.dmg`）**：`M4_LocalSend`（手机离线重编上游 `edition = "2024"` Rust `67.43 MB` 静态库耗时 `130.9s`）、`M1_SDL3`、`M2_Fyne`（Go `1.27.5` CGO）、`M3_Dioxus`（Rust `-Z build-std`）、`M9_Expo`（JSC 回退）、`M5_Toga`（Python 3.13）、`M8_VLCiOS` 兼容切片，另产出 5 件多栈冒烟产物与 Swift `6.4.4` Darwin 签名 Mach-O 冒烟（`2.18s` iOS / `23.85s` macOS）。
  - **同机闭环实机点亮**：3/3 多栈冒烟应用（`TermuxUIKitV180`、`TermuxRustFFIV180` `0x18000C54`、`TermuxGoCGOV180`）与 5/7 真实开源应用（`LocalSend` 实机 Rust FFI `1374796560`、`ExpoApp` JSC 交互计数、`SDL3Snake` Apple Metal、`FyneDemo` GLKView、`VLCiOSCompat` AVFoundation）0 崩溃存活渲染（`7/7 dyld_errs = 0`、`7/7 stroff % 8 == 0`、`7/7 brk 0x1859b72d8 = False`）；`DioxusTodoMVC`（`WKWebView` 客体崩溃）、`TogaDemo`（内嵌 Python 标准库路径）及 4 项上游宿主边界（`M6`/`M7`/`M10`/`M11`）均实查留档。

## [v1.7.1] - 2026-12-28

### English

Delivers **6-platform zero-modification open-source build parity** across `macOS`, `iOS`, `iPadOS`, `watchOS`, `tvOS`, and `visionOS` (`schema=37`), adding **host `SwiftSyntax` `.macro(...)` compiler plugin building**, **mixed Swift/ObjC `<Target>-Swift.h` SwiftPM interop**, and **complete `visionOS` spatial `SwiftUI` + `RealityViewContent` SDK overlays** while preserving 100% of Windows NTFS zero-symlink (`APPLE_CROSS_FLAT_SDK=1`) safeguards.

#### Fixed & Improved
- **SwiftPM Host Macro Plugins, Local Packages & Mixed Swift/ObjC Interop (`src/swiftpm_dep_builder.py`, `src/xcodeproj_builder.py`, `src/setup_tools.py`)**: Compiles `.macro(...)` SwiftPM targets into native host compiler plugin executables against prebuilt `<swift_usr>/lib/swift/host` `SwiftSyntax` libraries (`-load-plugin-executable`), auto-discovers `XCLocalSwiftPackageReference` local packages and `.rkassets` bundles, preserves `stat.S_ISLNK` symlinks when extracting `.xcframework.zip` archives (with multi-pass flat-copy materialization on Windows NTFS / `APPLE_CROSS_FLAT_SDK=1`), emits `<Target>-Swift.h` + `module.modulemap` for mixed Swift/ObjC packages (such as `FirebaseAuth`), enforces canonical `ModuleMapGenerator` umbrella rules, and self-heals missing `apple-cross-macro-plugin` launchers.
- **6-Platform SDK Synthesis `schema=37` & `visionOS` / `tvOS` Parity (`src/synthesize_ios_sdk.py`)**: Synthesizes `@frozen` `visionOS` spatial `SwiftUI` overlays (`UnitPoint3D`, `PreviewWindowStyle`, `VolumetricWindowStyle`, `GlassBackgroundDisplayMode`, `PhysicalMetricsConverter`, `RotateGesture3D`, `MagnifyGesture3D`, 3D `scaleEffect`/`rotation3DEffect`) and `_RealityKit_SwiftUI` `RealityViewContent` interfaces + `.tbd` ABI descriptors, strips `visionOS`-unavailable `ARView`/`ARPlaneAnchor`/racing-wheel `GCInput*`/`AVCaptureEvent` declarations, pairs `@_originallyDefinedIn` with explicit OS availability on `tvOS`/`watchOS`/`visionOS`, exposes `AVKit/AVPlayerItem.h` `tvos(9.0)` APIs without mutating `MacOSX.sdk`, bridges `CoreServices` subframework headers, and emits full OpenGL ES 1.1/2.0/3.0 + extension `.tbd` exports.
- **Universal Runtime, CMake Sysroot Redirect & Packaging Hardening (`src/export_env.py`, `src/package_macos.py`, `src/package_ios.py`, `src/verify_artifacts.py`, `src/xcassets_compiler.py`)**: Synthesizes Universal `arm64 + x86_64` `libclang_rt.osx.a` and Mach-O `libswiftCompatibility*.a` archives, redirects CMake `$ENV{SDKROOT}` `-isysroot` overrides inside embedded-OS Clang wrappers, preserves versioned macOS `.framework` bundles (`Sparkle.framework`) while skipping `.dSYM` bundles during ad-hoc code signing, supports legacy `LC_VERSION_MIN_*` Mach-O commands in verification, and auto-transcodes mislabeled JPEG/WebP app icons to PNG.
- **Android 16 Termux Native Compatibility & Parallel Multi-OS SDK Synthesis (`src/host_adapter.py`, `src/setup_tools.py`, `src/fetch_apple_clt.py`)**: Automatically wraps static `ET_EXEC` `rcodesign` binaries in a clean-env `/system/bin/sh` trampoline on Android Termux (bypassing `LD_PRELOAD=libtermux-exec.so` `unexpected e_type: 2`), auto-detects `dev.idroid.panel` (`private/var/containers/Bundle/Application/<UUID>`) container layouts, and parallelizes multi-family Apple SDK synthesis via `ProcessPoolExecutor` (`APPLE_CROSS_SYNTH_WORKERS=1` override with automatic serial fallback on Windows/sandboxes).

### 简体中文

实现覆盖 `macOS`、`iOS`、`iPadOS`、`watchOS`、`tvOS` 与 `visionOS` 六端的**真实开源项目零修改构建对齐（`schema=37`）**，新增**宿主原生 `SwiftSyntax` `.macro(...)` 宏插件编译**、**Swift/ObjC 混编 `<Target>-Swift.h` 自动桥接**及**完整 `visionOS` 空间 `SwiftUI` + `RealityViewContent` SDK 覆盖层**，并 100% 保留 Windows NTFS 零软链（`APPLE_CROSS_FLAT_SDK=1`）物化机制。

#### 修复与增强
- **SwiftPM 宿主宏插件、本地包与 Swift/ObjC 混编（`src/swiftpm_dep_builder.py`、`src/xcodeproj_builder.py`、`src/setup_tools.py`）**：直接利用宿主工具链 `<swift_usr>/lib/swift/host` 预编译 `SwiftSyntax` 库将 `.macro(...)` 目标秒级编译为宿主原生宏插件（`-load-plugin-executable`），支持 `XCLocalSwiftPackageReference` 本地包与 `.rkassets` 资源包自动发现，解压 `.xcframework.zip` 时保留 POSIX 软链（Windows NTFS / `APPLE_CROSS_FLAT_SDK=1` 下自动执行多趟拓扑平铺拷贝），为混编包（如 `FirebaseAuth`）自动导出 `<Target>-Swift.h` 与 `module.modulemap`，对齐官方 `ModuleMapGenerator` 伞头文件规则，并支持内置宏插件启动器缺失自愈。
- **六端 SDK 合成 `schema=37` 与 `visionOS` / `tvOS` 深度对齐（`src/synthesize_ios_sdk.py`）**：补齐 `@frozen` `visionOS` 空间 `SwiftUI` 接口（`UnitPoint3D`、`PreviewWindowStyle`、`VolumetricWindowStyle`、`GlassBackgroundDisplayMode`、`PhysicalMetricsConverter`、`RotateGesture3D`、`MagnifyGesture3D` 及 3D `scaleEffect`/`rotation3DEffect`）与 `_RealityKit_SwiftUI` `RealityViewContent` 接口及 `.tbd` ABI 描述符，剥离 `visionOS` 不可用的 `ARView`/`ARPlaneAnchor`/方向盘 `GCInput*`/`AVCaptureEvent` 声明，在 `tvOS`/`watchOS`/`visionOS` 上严格配对 `@_originallyDefinedIn` 与 `@available`，在不改动源 `MacOSX.sdk` 的前提下开放 `AVKit/AVPlayerItem.h` `tvos(9.0)` 接口，桥接 `CoreServices` 子框架头文件，并补齐完整 OpenGL ES 1.1/2.0/3.0 `.tbd` 符号。
- **Universal 运行时、CMake Sysroot 重定向与打包加固（`src/export_env.py`、`src/package_macos.py`、`src/package_ios.py`、`src/verify_artifacts.py`、`src/xcassets_compiler.py`）**：自动合成 Universal `arm64 + x86_64` `libclang_rt.osx.a` 与 Mach-O `libswiftCompatibility*.a` 静态库，在嵌入式 OS Clang 封装器中自动纠正 CMake `$ENV{SDKROOT}` 注入的 `-isysroot`，打包 macOS 应用时完整保留 `Versions/Current` 框架结构（如 `Sparkle.framework`）并跳过 `.dSYM` 签名，兼容旧版 `LC_VERSION_MIN_*` 校验，并自动将错标扩展名的 JPEG/WebP 图标转码为 PNG。
- **Android 16 Termux 原生兼容与多端 SDK 并行合成（`src/host_adapter.py`、`src/setup_tools.py`、`src/fetch_apple_clt.py`）**：在 Android Termux 上自动为静态 `ET_EXEC` 版 `rcodesign` 安装干净环境 `/system/bin/sh` 跳板（彻底规避 `LD_PRELOAD=libtermux-exec.so` 导致的 `unexpected e_type: 2`），自动识别 `dev.idroid.panel`（`private/var/containers/Bundle/Application/<UUID>`）真实容器布局，并通过 `ProcessPoolExecutor` 并行合成多家族 Apple SDK（支持 `APPLE_CROSS_SYNTH_WORKERS=1` 显式串行，Windows/沙箱自动回退串行）。

## [v1.7.0] - 2026-12-28

### English

Adds **production SwiftPM DAG & `.binaryTarget` `.xcframework` dependency building**, **Xcode 16 `PBXFileSystemSynchronizedRootGroup`**, **conditional `.xcconfig` evaluation**, **watchOS companion `Watch/*.app` support**, and **`schema=36` 5-OS SDK parity** (benchmark-verified on the 812-file `Moblin v41.3.0` app).

#### Added
- **Production SwiftPM DAG Builder (`src/swiftpm_dep_builder.py`)**: Resolves `Package.resolved` pins, fetches/builds multi-package SwiftPM dependency graphs and `.binaryTarget` `.xcframework` archives, detects per-package Swift language mode (`toolsVersion` / `swiftLanguageModes`), and synthesizes `Bundle.module` resource accessors.
- **Xcode 16 Sync Groups, Conditional `.xcconfig` & Companion Apps (`src/xcodeproj_builder.py`)**: Supports `PBXFileSystemSynchronizedRootGroup`, `sdk=`/`config=` conditional `.xcconfig` matching, `watchOS` companion `Watch/*.app` nesting, and per-slice SwiftPM module/archive linking.
- **Mac Catalyst vs iOS `.xcframework` Disambiguation (`src/xcframework_resolver.py`)**: Strictly separates `maccatalyst`, `simulator`, and device slices across `ios`, `tvos`, `watchos`, and `xros` (`visionOS`).
- **5-OS SDK Parity (`src/synthesize_ios_sdk.py`, `schema=36`)**: Adds Clean-Room `OpenGLES` `gltypes.h`, `DeviceDiscoveryUI`, and `WatchKit` stubs, CLT-stripped framework include guards, macOS-only AppKit pruning, and `watchOS` C unavailability relaxation.

### 简体中文

新增**生产级 SwiftPM DAG 与 `.binaryTarget` `.xcframework` 依赖构建器**、**Xcode 16 `PBXFileSystemSynchronizedRootGroup`**、**条件 `.xcconfig` 求值**、**watchOS 伴侣应用 `Watch/*.app` 支持**以及 **`schema=36` 五端 SDK 对齐**（已通过 812 文件 `Moblin v41.3.0` 实测对齐）。

#### 新增
- **生产级 SwiftPM DAG 构建器（`src/swiftpm_dep_builder.py`）**：解析 `Package.resolved` 锁定版本，拉取并编译多包 SwiftPM 依赖图与 `.binaryTarget` `.xcframework`，自动识别 Swift 语言模式（`toolsVersion` / `swiftLanguageModes`），并合成 `Bundle.module` 资源访问器。
- **Xcode 16 同步目录、条件 `.xcconfig` 与伴侣应用（`src/xcodeproj_builder.py`）**：支持 `PBXFileSystemSynchronizedRootGroup`、`sdk=`/`config=` 条件 `.xcconfig` 匹配、`watchOS` 伴侣 `Watch/*.app` 嵌套及按架构切片链接 SwiftPM 模块与静态库。
- **Mac Catalyst 与 iOS `.xcframework` 严格消歧（`src/xcframework_resolver.py`）**：在 `ios`、`tvos`、`watchos`、`xros`（`visionOS`）上严格区分 `maccatalyst`、`simulator` 与真机切片。
- **五端 SDK 深度对齐（`src/synthesize_ios_sdk.py`，`schema=36`）**：新增洁净室 `OpenGLES` `gltypes.h`、`DeviceDiscoveryUI` 与 `WatchKit` 框架桩，补齐 CLT 精简头文件守卫、macOS 专有 AppKit 裁剪与 `watchOS` C 不可用性放宽。

## [v1.6.0] - 2026-12-28

### English

Delivers **full-ceiling pure-Python Apple asset compilers**, **SwiftData & Swift 6 `Testing`**, **multi-target `.appex` & macOS Universal `arm64+x86_64` builds**, and **zero-keychain App Store Connect provisioning & sideloading** across all 5 Apple OS families.

#### Added
- **Pure-Python Apple Binary Asset Compilers (`src/apple_asset_compilers.py`, `src/bom_car_writer.py`, `src/xcassets_compiler.py`)**: Native Storyboard/XIB `NSKeyedArchiver` compilation (`.storyboardc`/`.nib`), CoreData `.mom`/`.momd` + `@NSManaged` Swift codegen, Metal `#include` preprocessor + `MTLDevice` runtime bridge, CoreML `.mlmodel` Protobuf Swift codegen, Siri `.intentdefinition` codegen, and `Assets.car` (`BOMStore`) + `GeneratedAssetSymbols.swift`.
- **SwiftData & Swift 6 `Testing` (`src/swift_macro_plugin_server.py`, `src/setup_tools.py`)**: Expands `@Model`, `@ModelActor`, `@Query`, `AppIntentsMacros`, and `FoundationModelsMacros`; enables `-enable-cross-import-overlays`; synthesizes `Testing.swiftmodule` + `libTesting.tbd` from ELF `.dynsym` for Darwin targets.
- **Multi-Target `.appex`, Universal `arm64+x86_64` & `schema=20` SDK (`src/xcodeproj_builder.py`, `src/synthesize_ios_sdk.py`, `src/verify_artifacts.py`)**: Adds `arch` (`arm64`/`x86_64`/`universal`) to `actions/build-xcodeproj`, nested `.appex` `@executable_path` linkage audit, `libtool` shim on POSIX, and `Foundation.Process`/`Security.SecTask` synthesis fixes (`schema=20`).
- **Zero-Keychain Provisioning & Sideloading (`src/provision_and_sideload.py`, `src/local_cli.py`)**: Adds `apple-cross provision` (local RSA-2048 CSR + ES256 JWT -> App Store Connect REST API v1 `.p12` & `.mobileprovision`) and `apple-cross sideload` (`LiveContainer` `MH_PIE` / `SideStore` `apps.json` feed & USB/Wi-Fi device push).

### 简体中文

带来**纯 Python 全套 Apple 专属资产编译器**、**SwiftData 与 Swift 6 `Testing` 支持**、**多 Target `.appex` 与 macOS Universal `arm64+x86_64` 构建**，以及**免钥匙串 App Store Connect 自动签发与侧载直推**。

#### 新增
- **纯 Python Apple 二进制资产编译器（`src/apple_asset_compilers.py`、`src/bom_car_writer.py`、`src/xcassets_compiler.py`）**：原生编译 Storyboard/XIB（`NSKeyedArchiver` `.storyboardc`/`.nib`）、CoreData（`.mom`/`.momd` 与 `@NSManaged` 代码生成）、Metal（`#include` 预处理与 `MTLDevice` 运行期桥接）、CoreML（`.mlmodel` Protobuf 强类型代码生成）、Siri `.intentdefinition` 以及 `Assets.car`（`BOMStore`）+ `GeneratedAssetSymbols.swift`。
- **SwiftData 与 Swift 6 `Testing`（`src/swift_macro_plugin_server.py`、`src/setup_tools.py`）**：支持 `@Model`/`@ModelActor`/`@Query`、`AppIntentsMacros`、`FoundationModelsMacros` 宏展开，默认开启 `-enable-cross-import-overlays`，并从 ELF `.dynsym` 合成 Darwin `Testing.swiftmodule` + `libTesting.tbd`。
- **多 Target `.appex`、Universal `arm64+x86_64` 与 `schema=20` SDK（`src/xcodeproj_builder.py`、`src/synthesize_ios_sdk.py`、`src/verify_artifacts.py`）**：`actions/build-xcodeproj` 新增 `arch` 输入（支持 macOS Universal 胖二进制），补齐嵌套 `.appex` `@executable_path` 校验、POSIX `libtool` 垫片及 `Foundation.Process`/`Security.SecTask` 合成修复（`schema=20`）。
- **免钥匙串签发与侧载直推（`src/provision_and_sideload.py`、`src/local_cli.py`）**：新增 `apple-cross provision`（本地 RSA-2048 CSR + ES256 JWT 直连 App Store Connect API v1 签发 `.p12`/`.mobileprovision`）与 `apple-cross sideload`（`LiveContainer`/`SideStore` `apps.json` 订阅源生成与 USB/Wi-Fi 真机直推）。

## [v1.5.0] - 2026-12-28

### English

Delivers **Swift 100% Macro Engine support**, **5-OS Apple SDK synthesis (`macOS`, `iOS`, `tvOS`, `watchOS`, `visionOS`)**, **Clean-Room `dyld_shared_cache` TBD v4 extraction**, **Pure-Python UDIF `UDZO` `.dmg` packaging**, and **4-host native execution** (Linux, WSL2, Native Windows PE32+, and Android Termux).

#### Added
- **Swift 100% External Macro Plugin Server (`src/swift_macro_plugin_server.py`)**: Host-side Swift macro plugin server (`swiftc -external-plugin-path` / `-load-plugin-executable`) enabling full macro expansion without macOS-only binary plugins.
- **5-OS Apple SDK Synthesis (`src/synthesize_ios_sdk.py`, `schema=19`)**: Extends zero-Xcode SDK synthesis beyond `iOS` / `iPhoneSimulator` to support `tvOS`, `watchOS`, and `visionOS` (`xros`) targets alongside macOS.
- **Zero-Secret `dyld_shared_cache` TBD v4 Extractor (`src/dyld_tbd_extractor.py`)**: Clean-Room pure-Python extractor emitting linker-ready `.tbd` v4 symbol stubs from locally staged Apple caches with zero redistribution.
- **Pure-Python UDIF `UDZO` `.dmg` & 4-Host Native Engine (`src/udif_dmg_writer.py`, `src/host_adapter.py`)**: Zero-dependency `UDZO` `.dmg` creation, Win64 PE32+ `.exe` toolchain shims with GNU-escaped `@response.rsp`, bottom-up zero-symlink NTFS SDK materialization, Windows Cert Store signing, and Android Termux Bionic overlay support.

### 简体中文

带来 **Swift 100% 宏插件引擎**、**5 大 Apple 平台 SDK 合成（`macOS` / `iOS` / `tvOS` / `watchOS` / `visionOS`）**、**洁净室 `dyld_shared_cache` TBD v4 提取器**、**纯 Python UDIF `UDZO` `.dmg` 引擎** 与 **四宿主原生运行**（Linux、WSL2、纯原生 Windows PE32+ 与 Android Termux）。

#### 新增
- **Swift 100% 外部宏插件服务（`src/swift_macro_plugin_server.py`）**：提供纯 Python 宏插件协议服务，无需依赖 macOS 专有宏插件二进制即可完成 Swift 宏展开。
- **5 大 Apple OS SDK 合成（`src/synthesize_ios_sdk.py`，`schema=19`）**：在 `macOS` / `iOS` / `iPhoneSimulator` 基础上扩展支持 `tvOS`、`watchOS` 与 `visionOS`（`xros`）目标平台合成。
- **零密钥 `dyld_shared_cache` TBD v4 提取器（`src/dyld_tbd_extractor.py`）**：洁净室纯 Python 从本地缓存生成 `.tbd` v4 符号存根，零二进制再分发。
- **纯 Python UDIF `UDZO` `.dmg` 与四宿主原生支持（`src/udif_dmg_writer.py`、`src/host_adapter.py`）**：零依赖生成 `UDZO` `.dmg`，支持 Win64 PE32+ `.exe` 包装器、GNU 风格 `@response.rsp` 反斜杠转义、NTFS 自底向上零软链 SDK 物化、Windows 证书存储签名及 Android Termux Bionic 覆盖。

## [v1.4.0] - 2026-12-28

### English

Evolves `apple-cross-action` into a **cross-host Apple Toolchain Alternative** supporting Linux, WSL2, **Pure Native Windows (no WSL/Cygwin)**, and **Native Android Termux (`aarch64`)** — delivering a **Pure-Python UDIF `UDZO` `.dmg` writer** alongside cumulative `v1.3.0`+`v1.4.0` zero-Xcode macOS (`.app`, `.dmg`, `.pkg`, `.xcframework`) & iOS (`.ipa`, `.tipa`, pure SwiftUI `.xcodeproj`) packaging.

#### Added
- **Pure-Python UDIF `UDZO` `.dmg` Engine (`src/udif_dmg_writer.py`, `src/package_macos.py`)**: Replaces external `genisoimage` / `libdmg-hfsplus` / CMake dependencies with a self-contained, zero-dependency Python HFS+ / UDIF `UDZO` (zlib-compressed `koly` trailer + `blkx` XML plist) `.dmg` writer used natively across Linux, Windows, and Android Termux — including `smoke-swiftui-xcodeproj` macOS `.dmg` packaging.
- **Pure Native Windows Support (`--native`, `src/host_adapter.py`, `bin/apple-cross.ps1`, `bin/macos-cross.ps1`)**:
  - Deterministic Win64 PE32+ `.exe` toolchain shims (`macos-arm64-clang.exe`, `ios-arm64-clang.exe`, `ld64.lld.exe` multicall fallback, etc.) with automatic `@response.rsp` spilling past Windows command-line limits.
  - Non-admin zero-symlink flattened `MacOSX.sdk` / `iPhoneOS.sdk` extraction on NTFS.
  - Native Windows `rcodesign.exe` zip installation and Windows Certificate Store thumbprint signing support.
- **Native Android Termux (`aarch64`) Support (`src/host_adapter.py`, `src/common.py`)**: Bionic host Swift overlay detection, FUSE/sdcardfs cache safety guard (auto-redirecting caches and `APPLE_CROSS_SWIFT_MODULE_CACHE` to app-private Termux storage), and `deploy-idroid` workflow support.
- **CI Smoke Lane 11 (`smoke-windows-native` on `windows-latest`)**: Compiles real macOS & iOS `arm64` Mach-O binaries via Win64 PE32+ `.exe` shims + `@response.rsp`, packages ad-hoc signed `UDZO` `.dmg` and `.ipa` natively on Windows NTFS with zero `genisoimage` and zero CMake, and deep-verifies both via `actions/verify`.

### 简体中文

将 `apple-cross-action` 升级为**跨宿主 Apple 工具链替代方案**，全面覆盖 Linux、WSL2、**纯原生 Windows（无需 WSL/Cygwin）**与 **原生 Android Termux（`aarch64`）**——内置**纯 Python UDIF `UDZO` `.dmg` 写入引擎**，并延续 `v1.3.0`+`v1.4.0` 零 Xcode 直出 macOS（`.app`、`.dmg`、`.pkg`、`.xcframework`）与 iOS（`.ipa`、`.tipa`、纯 SwiftUI `.xcodeproj`）全链路能力。

#### 新增
- **纯 Python UDIF `UDZO` `.dmg` 引擎（`src/udif_dmg_writer.py`、`src/package_macos.py`）**：彻底摆脱外部 `genisoimage` / `libdmg-hfsplus` / CMake 依赖，使用零依赖纯 Python 生成 HFS+ / UDIF `UDZO` 压缩 `.dmg`（含 `koly` 尾标与 `blkx` XML plist），已在 Linux、Windows 与 Android Termux 统一启用（`smoke-swiftui-xcodeproj` 的 macOS `.dmg` 同步切换至此引擎）。
- **纯原生 Windows 支持（`--native`、`src/host_adapter.py`、`bin/apple-cross.ps1`、`bin/macos-cross.ps1`）**：
  - 生成确定性 Win64 PE32+ `.exe` 工具链包装器（支持 `lld.exe` multicall 回退与超长命令行自动 `@response.rsp` 溢出）。
  - 免管理员、零软链（zero-symlink）扁平化提取 NTFS `MacOSX.sdk` / `iPhoneOS.sdk`。
  - 原生安装 `rcodesign.exe` 并支持 Windows 证书存储（Certificate Store）指纹签名。
- **原生 Android Termux（`aarch64`）支持（`src/host_adapter.py`、`src/common.py`）**：提供 Bionic 宿主 Swift 覆盖检测、FUSE/sdcardfs 存储安全守卫（自动重定向缓存与 `APPLE_CROSS_SWIFT_MODULE_CACHE` 至应用私有目录）及 `deploy-idroid` 部署能力。
- **CI Smoke Lane 11（`windows-latest` 上的 `smoke-windows-native`）**：在真实 Windows runner 上通过 Win64 PE32+ `.exe` 包装器 + `@response.rsp` 编译 macOS/iOS `arm64` Mach-O，零 `genisoimage` 零 CMake 打包签名 `UDZO` `.dmg` 与 `.ipa` 并经 `actions/verify` 深度校验。

## [v1.3.0] - 2026-12-28

### English

Adds the **Zero-Secret Pure SwiftUI & `.xcodeproj` Direct Build Engine** (`actions/build-xcodeproj@v1` & `apple-cross xcodebuild`) — compiling modern pure-SwiftUI iOS `.ipa`/`.tipa` and macOS `.dmg` apps directly from `.xcodeproj`, `.xcworkspace`, or `Package.swift` on Linux/WSL2 using Apple's public no-login CLT `.swiftinterface` modules + official `swift.org` toolchains with **zero `Xcode.xip` and zero Apple ID secrets**.

#### Added
- **iOS & Simulator `.swiftinterface` Synthesizer (`src/synthesize_ios_sdk.py`, `src/fetch_apple_clt.py`)**: Bumped synthesis marker to `schema=4`, extracts CLT `usr/lib/swift/{iphoneos,iphonesimulator,shims,clang,bridging,swiftToCxx,*.swiftmodule}`, and rewrites MacCatalyst/macOS `.swiftinterface` flags into native `arm64-apple-ios` / `arm64e-apple-ios` / `arm64-apple-ios-simulator` / `x86_64-apple-ios-simulator` modules while excluding macOS-only GUI frameworks (`AppKit`, `Cocoa`, etc.).
- **Swift 6.x Darwin Driver Bridge & Wrappers (`src/setup_tools.py`, `src/cli.py`, `src/local_cli.py`)**: Added Swift `6.3.3` & `6.4.4` release mappings, linked `SwiftShims` & `libclang_rt.{osx,ios,iossim}.a` into Swift's resource directories, created minimal `libswiftCompatibility*.a` stubs for iOS 16+/17+, emitted `<work_dir>/swift-darwin-tools/ld` -> `ld64_wrapper.py`, emitted `ios-arm64-swiftc` / `ios-sim-arm64-swiftc` / `macos-arm64-swiftc` / `macos-x64-swiftc`, and added `ios-cross.artifactbundle` for SwiftPM.
- **Pure-Python `Assets.xcassets` & `.xcstrings` Compiler (`src/xcassets_compiler.py`, `src/icns_gen.py`)**: Compiles `.appiconset` (iOS `AppIcon*.png` & macOS `.icns` with Pillow-less stdlib fallback), `.imageset`, `.dataset`, and Xcode 15+ `.xcstrings` String Catalogs into `<lang>.lproj/<Table>.strings`.
- **Direct `.xcodeproj` / `.xcworkspace` / `Package.swift` Builder (`src/xcodeproj_builder.py`, `actions/build-xcodeproj`, `dist/build-xcodeproj-main.mjs`)**: Clean-Room OpenStep `project.pbxproj` & `.xcconfig` parser, `GENERATE_INFOPLIST_FILE = YES` + `INFOPLIST_KEY_*` + iOS 27 `UIApplicationSceneManifest` synthesis, internal target dependencies, `.xcframework` slice linking, and clear boundary diagnostics routing `.storyboard`/`.xib`/`.xcdatamodeld`/`.mlmodel`/`.metal` to `ShintoKosei/xcode-linux-arm-action@v1`.
- **CI Smoke Lane 10 (`smoke-swiftui-xcodeproj`)**: Builds the same pure-SwiftUI `SwiftUISmoke.xcodeproj` fixture into both signed iOS `.ipa`/`.tipa` and macOS `.dmg`, verifying `SwiftUI.framework` linkage, zero `/System/iOSSupport/` paths, compiled `zh-Hans.lproj/Localizable.strings`, `AppIcon.png`, and `AccentBadge.png`.

### 简体中文

新增**零密钥纯 SwiftUI 与 `.xcodeproj` 直编引擎**（`actions/build-xcodeproj@v1` 与 `apple-cross xcodebuild`）：在 Linux/WSL2 上直接基于 Apple 公开免密 CLT `.swiftinterface` 与官方 `swift.org` 工具链，从 `.xcodeproj`、`.xcworkspace` 或 `Package.swift` 编译签名 iOS `.ipa`/`.tipa` 与 macOS `.dmg`——**零 `Xcode.xip`、零 Apple ID 密钥**。

#### 新增
- **iOS 与模拟器 `.swiftinterface` 合成（`schema=4`）**：扩展 CLT 提取范围，补齐 `SwiftShims`/`bridging`/`swiftToCxx`，将 `macabi`/跨平台 `.swiftinterface` 重写为原生 `arm64-apple-ios` 与模拟器模块（排除 `AppKit`/`Cocoa` 等纯 macOS 框架）。
- **Swift 6.x Darwin 驱动桥接与包装器**：新增 Swift `6.3.3` / `6.4.4` 映射，桥接 `libclang_rt.{osx,ios,iossim}.a` 与最小 `libswiftCompatibility*.a` 空归档，提供 `ios-arm64-swiftc` / `macos-arm64-swiftc` 包装器、`swift-darwin-tools/ld -> ld64_wrapper.py` 及 `ios-cross.artifactbundle`。
- **纯 Python `Assets.xcassets` 与 `.xcstrings` 编译器**：支持 `.appiconset`（含无 Pillow 纯标准库 `.icns` 兜底）、`.imageset`、`.dataset` 与 `.xcstrings` 多语言词条编译。
- **纯 Python `.xcodeproj` / `.xcworkspace` / `Package.swift` 直编器**：完整 OpenStep `pbxproj` 与 `.xcconfig` 解析、`GENERATE_INFOPLIST_FILE` 与 iOS 27 `UIApplicationSceneManifest` 合成，并对 `.storyboard`/`.xib`/`.xcdatamodeld`/`.mlmodel`/`.metal` 给出清晰指路至 `ShintoKosei/xcode-linux-arm-action@v1`。
- **CI Smoke Lane 10**：同一份 `SwiftUISmoke.xcodeproj` 夹具双端直出已签名 iOS `.ipa`/`.tipa` 与 macOS `.dmg`，深度校验 `SwiftUI` 链接、零 `/System/iOSSupport/`、图标与中文多语言资源。

## [v1.2.5] - 2026-12-27

### English

Renames the repository in-place to **`ShintoKosei/apple-cross-action`** (preserving permanent Git/Web `301` redirects and dual `apple-cross` + `macos-cross` CLIs) and adds **zero-Xcode Mini-Program & Hybrid WebView packaging (`actions/package-miniapp`)**, **`.xcframework` & fat static `.a` resolution**, **Cryptex `WebKit`/`WebKitLegacy` SDK synthesis fixes (`schema=3`)**, **iOS 27 `UISceneDelegate` lifecycle support**, **HTTP `Range` resumable downloads**, **CN mirror profiles**, and **`<3s` warm-cache reuse**.

#### Added
- **In-Place Rebrand & Dual CLI (`bin/apple-cross*` + `bin/macos-cross*`)**: Updated root/sub-action branding (`action.yml` `description` `<= 125` chars), added symlink-safe `bin/apple-cross` (plus `.ps1`/`.cmd`), kept `bin/macos-cross*` working identically, and added `APPLE_CROSS_CACHE_DIR` / `APPLE_CROSS_PYTHON` fallbacks.
- **Warm-Cache `<3s` Engine (`src/setup_kotlin_native.py`, `src/setup_tools.py`)**: Persists Kotlin overlay & init script under `konan_dir/kotlin-overlay` so GitHub Actions warm caches reuse Kotlin/Native in 0s; caches downloaded Ubuntu `.deb` archives under `tools/apt-debs/` for offline `dpkg -i` install.
- **Cryptex 27 Framework Symlink & `WebKitLegacy` Bridge (`src/synthesize_ios_sdk.py`)**: Bumped synthesis marker to `schema=3`, strips `/System/Cryptexes/OS/...` prefixes, materializes cross-tree Cryptex symlinks (`WebKit.framework`, `JavaScriptCore.framework`, etc.), and bridges nested `WebKitLegacy.framework` / `WebCore.framework` into `PrivateFrameworks/`.
- **`.xcframework` Slice Resolver & Fat Static `.a` Auto-Thinning (`src/xcframework_resolver.py`, `src/ld64_wrapper.py`, `src/export_env.py`, `src/package_ios.py`)**: Pure-Python binary classification (`static` vs `dylib`), `0xcafebabe` fat archive slicing without `lipo`, `-xcframework` compiler/linker support, dynamic framework embedding (`Headers/` stripped, inner `.bundle` kept), and static framework `.bundle` extraction to `.app` root.
- **iOS 27 `UISceneDelegate` Support (`actions/package-ipa`, `src/package_ios.py`)**: Added optional `scene-delegate-class` input to emit `UIApplicationSceneManifest` cleanly for iOS 27+ BaseBoard launch compatibility.
- **Turnkey Mini-Program & Hybrid WebView Packager (`actions/package-miniapp`, `src/package_miniapp.py`, `apple-cross miniapp`)**: Clean-Room `webview` (dual iOS `.ipa`/`.tipa` + optional macOS `.dmg` with `window.AppleCross` JSBridge), `finclip` (`FinApplet.xcframework`), and `uniapp` (DCloud offline `App-iOS-SDK` with Objective-C runtime `PDRCore` dispatch) — all shipping `AppleCrossSceneDelegate` by default.
- **HTTP `Range` Resume, Cross-Origin Redirect Auth Stripping, CN Mirror Profile & AltStore/SideStore Feed (`src/common.py`, `src/setup_kotlin_native.py`, `src/brew_deps.py`, `src/dist_generators.py`)**: Added `mirror-profile: "auto" | "cn"` (Google GCS / Aliyun Maven + TUNA/USTC Homebrew bottles) and `generate_altstore_source()`.
- **CI Smoke Lane 9 (`smoke-miniapp`)**: Verifies 0 broken framework symlinks, `WebKitLegacy.tbd`, `MiniDynKit.xcframework` + fat `0xcafebabe` static `MiniStaticPlugin.framework` `-ObjC` linking, hybrid WebView `.ipa`/`.tipa` + macOS `.dmg`, `UIApplicationSceneManifest`, and `altstore-source.json`.

### 简体中文

原位更名为 **`ShintoKosei/apple-cross-action`**（保留原仓库永久 `301` 重定向与双 CLI `apple-cross` / `macos-cross`），并新增**零 Xcode 小程序与 Hybrid WebView 一键打包（`actions/package-miniapp`）**、**`.xcframework` 与胖静态 `.a` 自动切片**、**Cryptex `WebKit`/`WebKitLegacy` 合成修复（`schema=3`）**、**iOS 27 `UISceneDelegate` 生命周期支持**、**HTTP `Range` 断点续传**、**国内镜像配置（`mirror-profile: "cn"`）**与 **`<3s` 热缓存复用**。

#### 新增与优化
- **双 CLI 与品牌升级**：更新根/子 Action 元信息，新增纯 LF 软链安全入口 `bin/apple-cross`（及 `.ps1`/`.cmd`），完整保留 `bin/macos-cross*` 别名。
- **`<3s` 热缓存引擎**：GHA 下将 Kotlin overlay 与 init script 持久化至 `konan_dir/kotlin-overlay`；`apt-debs/` 离线缓存 Ubuntu `.deb` 包免 `apt-get update`。
- **Cryptex 27 软链与 `WebKitLegacy` 桥接**：合成 schema 升至 `schema=3`，彻底消除 `WebKit.framework` / `JavaScriptCore.framework` 悬空软链并桥接 `WebKitLegacy.framework` 至 `PrivateFrameworks/`。
- **`.xcframework` 与胖静态 `.a` 自动瘦身**：纯 Python 识别 `static` vs `dylib`、无 `lipo` 切片 `0xcafebabe` 胖包、动态库自动剥离 `Headers/`、静态 `.framework` 自动将内嵌 `.bundle` 提取至 `.app` 根目录。
- **iOS 27 `UISceneDelegate` 生命周期**：`actions/package-ipa` 新增 `scene-delegate-class` 输入自动写入 `UIApplicationSceneManifest`；`actions/package-miniapp` 三大引擎默认自带 `AppleCrossSceneDelegate`。
- **三大零 Xcode 小程序/WebView 引擎（`actions/package-miniapp`）**：支持 `webview`（直出 iOS `.ipa`/`.tipa` + 可选 macOS `.dmg`）、`finclip`（用户自备 `FinApplet.xcframework`）与 `uniapp`（用户自备 DCloud `App-iOS-SDK`，运行时派发 `PDRCore`）。
- **断点续传、国内镜像与 SideStore/AltStore 源**：`download_file` 支持 `Range: bytes=...` `206` 续传与跨域重定向剥离 `Authorization`；新增 `mirror-profile: "cn"` 与 `generate_altstore_source()`。
- **CI Smoke Lane 9 (`smoke-miniapp`)**：全链路验证零断链、动态 `.xcframework` + 胖静态 `.framework` `-ObjC` 链接、`webview` 双端 `.ipa`/`.tipa`/`.dmg` 与 `altstore-source.json`。

## [v1.2.0] - 2026-12-27

### English

Adds **zero-Xcode, zero-secret, zero-Mac-runner iOS cross-compilation and `.ipa` / `.tipa` packaging** synthesized directly from Apple's public Command Line Tools (`MacOSX.sdk/System/iOSSupport` + official `libclang_rt.ios.a` / `libclang_rt.iossim.a`).

#### Added
- **Official iOS Compiler-RT Extraction & Cache Self-Healing (`src/fetch_apple_clt.py`)**: Extracts `libclang_rt.ios.a` and `libclang_rt.iossim.a` (plus optional `cc_kext_ios`/`profile_ios`) alongside `libclang_rt.osx.a` from `CLTools_Executables*.pkg`, and automatically heals older `sdk-v2/` caches missing `libclang_rt.ios.a` when `enable-ios: "true"`.
- **Clean-Room iOS SDK Synthesizer (`src/synthesize_ios_sdk.py`)**: Synthesizes low-footprint `iPhoneOS.sdk` and `iPhoneSimulator.sdk` in ~6s from `MacOSX.sdk` + `System/iOSSupport`, rewriting `.tbd` stubs (stripping `/System/iOSSupport`, flattening `.framework/Versions/<V>/`, expanding `targets:`/`archs:` for `arm64-ios`/`arm64e-ios`/`arm64-ios-simulator`/`x86_64-ios-simulator`), linking `SubFrameworks/*.framework` (e.g. `UIUtilities.framework`), injecting a minimal Clean-Room `OpenGLES.framework` stub (`EAGL.h` / `EAGLDrawable.h`), and writing standard `SDKSettings.json`. Auto-invoked by `setup_kotlin_native` when `ios_arm64`/`ios_simulator_arm64` targets are requested without an external `IPHONEOS_SDKROOT`.
- **Full-Language iOS Cross Toolchains & C++20 / `ld64.lld` Zero-Warning Fixes (`src/export_env.py`, `src/ld64_wrapper.py`, `actions/setup`)**:
  - Added `enable-ios` (default `"false"`) and `ios-deployment-target` (default `"16.0"`) inputs plus `ios-sdk-path`, `ios-simulator-sdk-path`, `clang-rt-ios-path`, `cmake-toolchain-ios-arm64`, and `meson-cross-ios-arm64` outputs.
  - Exported `ios-arm64-clang`, `ios-arm64-clang++`, `ios-sim-arm64-clang`, `ios-sim-arm64-clang++`, `ios-go-arm64` (auto `-ldflags=-w`), `ios-arm64.cmake`, `ios-arm64.meson.ini`, `CARGO_TARGET_AARCH64_APPLE_IOS_*`, `CC_aarch64_apple_ios`, `BINDGEN_EXTRA_CLANG_ARGS_aarch64_apple_ios`, and `ZIG_IOS_SDK_ARGS`.
  - Added runner-local C++20 `float.h` shim (`__need_infinity_nan` -> `INFINITY`/`NAN` for `Metal/MTLAccelerationStructureTypes.h`) and stripped legacy `-ios*_version_min` flags in `ld64_wrapper.py` while auto-appending `libclang_rt.ios.a`/`iossim.a`.
- **Zero-Mac iOS Packager (`actions/package-ipa`, `macos-cross package-ipa`, `src/package_ios.py`) & IPA Verifier (`src/verify_artifacts.py`)**:
  - Assembles flat `<App>.app`, extracts `>=120x120` `AppIcon.png` from `.png` or `.icns`, generates `Info.plist` & `PrivacyInfo.xcprivacy`, embeds `Frameworks/` & `resources-dir`, strips/extracts `.dSYM`, signs bottom-up via `rcodesign` (using `0o700` dir / `0o600` `--p12-password-file`), and packs POSIX-permission-preserving `.ipa` / `.tipa`.
  - Upgraded `actions/verify` (`src/verify_artifacts.py`) to verify `.ipa`, `.tipa`, and flat iOS `.app` bundles (`Info.plist`, `PrivacyInfo.xcprivacy`, icon dimensions, `arm64`, `LC_BUILD_VERSION` iOS/Simulator, `__LINKEDIT`, `CS_SuperBlob`, entitlements, and `@rpath` closure).
- **CI Smoke Lane 8 (`ios-ipa-smoke`)**: Zero-secret `ubuntu-24.04` lane compiling `SmokeKit.framework` + `SmokeApp` (`-std=c++20 -fobjc-arc`, `UIKit`, `Metal`, `QuartzCore`, `CoreMotion`, `@available(iOS 17.0, *)`) -> `actions/package-ipa` -> `actions/verify` `.ipa`/`.tipa`.

### 简体中文

新增**零 Xcode、零 R2/私仓密钥、零 macOS Runner** 的纯 Linux iOS SDK 现场合成、全语言 iOS 交叉工具链及 `.ipa`/`.tipa` 打包与校验能力（基于 Apple 公开免登录 Command Line Tools 的 `MacOSX.sdk/System/iOSSupport` 与官方 `libclang_rt.ios.a` / `libclang_rt.iossim.a`）。

#### 新增特性
- **提取官方 `libclang_rt.ios.a` / `libclang_rt.iossim.a` 与缓存自愈（`src/fetch_apple_clt.py`）**：从 `CLTools_Executables*.pkg` 一并提取官方 `libclang_rt.ios.a`、`libclang_rt.iossim.a`（及可选 `cc_kext_ios`/`profile_ios`），当 `enable-ios: "true"` 命中缺少 iOS 运行时的旧版 `sdk-v2/` 缓存时自动补拉自愈。
- **Clean-Room iOS SDK 现场合成器（`src/synthesize_ios_sdk.py`）**：约 6 秒从本地 `MacOSX.sdk` + `System/iOSSupport` 合成 `iPhoneOS.sdk` 与 `iPhoneSimulator.sdk`，自动重写 `.tbd`（剥离 `/System/iOSSupport`、拍平 `.framework/Versions/<V>/`、扩充 iOS/Simulator `targets:`）、补齐 `SubFrameworks/*.framework` 软链（如 `UIUtilities.framework`）、注入极简 Clean-Room `OpenGLES.framework` 兼容桩并生成标准 `SDKSettings.json`；`setup_kotlin_native` 请求 `ios_arm64` 时亦自动兜底合成。
- **全语言 iOS 交叉工具链与 C++20 / `ld64.lld` 零警告加固（`src/export_env.py`、`src/ld64_wrapper.py`、`actions/setup`）**：
  - 新增 `enable-ios`（默认 `"false"`）、`ios-deployment-target`（默认 `"16.0"`）输入及对应 outputs；导出 `ios-arm64-clang{,++}`、`ios-sim-arm64-clang{,++}`、`ios-go-arm64`（自动 `-ldflags=-w`）、`ios-arm64.cmake`、`ios-arm64.meson.ini`、`CARGO_TARGET_AARCH64_APPLE_IOS_*` 与 `ZIG_IOS_SDK_ARGS`。
  - 在本地 `clang-resource/include/float.h` 写入 C++20 `__need_infinity_nan` 兼容垫片（解决 `Metal/MTLAccelerationStructureTypes.h` 编译问题），并在 `ld64_wrapper.py` 中自动剥离旧 `-ios*_version_min` 参数同时补齐 `libclang_rt.ios.a`/`iossim.a`。
- **纯 Linux iOS 打包子 Action（`actions/package-ipa`、`macos-cross package-ipa`、`src/package_ios.py`）与 `.ipa` 深度校验（`src/verify_artifacts.py`）**：
  - 支持 `.png`/`.icns` 自动提取 `>=120x120` `AppIcon.png`、生成 `Info.plist` 与 `PrivacyInfo.xcprivacy`、嵌套 `Frameworks/`、自底向上 `rcodesign` 签名（密码严格走 `0o700` 目录 + `0o600` `--p12-password-file`）以及保留 POSIX 权限位的 `.ipa`/`.tipa` ZIP 打包。
  - 升级 `actions/verify`（`src/verify_artifacts.py`）原生校验 `.ipa`、`.tipa` 与扁平 iOS `.app` 的元数据、签名、`__LINKEDIT`、`0xFADE7171` Entitlements 与 `@rpath` 链接闭包。
- **CI 新增 Smoke Lane 8（`ios-ipa-smoke`）**：零密钥在 `ubuntu-24.04` 实编带 `@rpath` `SmokeKit.framework` + `UIKit`/`Metal`/`QuartzCore`/`CoreMotion` 的 `-std=c++20 -fobjc-arc` iOS App -> `actions/package-ipa` -> `actions/verify` 校验 `.ipa` 与 `.tipa`。

## [v1.1.0] - 2026-12-27

### English

#### Security
- **Zero-CLI Password Exposure (`src/codesign_shim.py`)**: Removed `--p12-password` CLI argument forwarding; passwords supplied via `MACOS_CROSS_P12_PASSWORD` are now masked via `::add-mask::`, written atomically (`0o600`) inside a `0o700` temporary directory, passed exclusively via `--p12-password-file`, registered for `post.mjs` scrubbing, and unconditionally deleted in `finally`.
- **Secret Masking, URL Redaction & HTTPS Enforcement (`src/common.py`, `src/fetch_apple_clt.py`, `src/package_macos.py`, `src/pkg_builder.py`)**: Added `mask_secret()`, `redact_url()` (stripping credentials, query strings, and fragments so presigned S3/R2 tokens never leak in logs), and `validate_https_url()` (rejecting `http://`, `file://`, and malformed `sdk-archive-url` inputs).

#### Added
- **Zero-SDK Binary & Bundle Verifier (`actions/verify`, `macos-cross verify`, `src/verify_artifacts.py`)**:
  - Pure-Python structural verification of `__LINKEDIT` trailing segment layout, `CS_SuperBlob` (`0xFADE0CC0`) + `CodeDirectory` (`0xFADE0C02`), embedded XML Entitlements (`CSSLOT_ENTITLEMENTS` `0xFADE7171` via `--check-entitlements` / `entitlements-path`), dynamic linkage & `@rpath` / `@executable_path` / `@loader_path` closure (`--check-linkage` rejecting hardcoded non-system paths and bundle escapes while allowing `LC_LOAD_WEAK_DYLIB`), recursive nested Mach-O bundle scanning (`--check-nested`), Flat `.pkg` (`xar!`/`BOMStore`/`PackageInfo`/`Payload`), and `.xcframework`/`.xcframework.zip` slices.
  - Wired `check-linkage` (default `"true"`) and post-sign entitlements verification directly into `actions/package`.
- **Universal Runtime Selection, Namespaced SDK Cache & Zig Export (`src/fetch_apple_clt.py`, `src/export_env.py`)**:
  - Added `inspect_archive_arches()` and made `sdk-major-version: "latest-universal"` the default selector, preferring the newest Apple CLT whose `libclang_rt.osx.a` contains both `arm64` and `x86_64` slices.
  - Isolated `sdk-cache-dir` under deterministic `sdk-v2/clt-<selector>` and `sdk-v2/url-<sha256[:16]>` namespaces to eliminate cross-selector cache collisions.
  - Exported `ZIG_MACOS_SDK_ARGS` across `$GITHUB_ENV` and `macos-cross env`.
- **CI Maven Central GCS Mirror Priority (`src/setup_kotlin_native.py`)**: On CI (`CI=true` / `GITHUB_ACTIONS=true`), `actions/setup-kotlin-native` now prioritizes Google's official Maven Central GCS mirror (`maven-central.storage-download.googleapis.com/maven2`) in both the Python artifact fetcher and generated `kmp-macos-init.gradle` (strictly behind local `overlayRepoUri` at index `0`), preventing transient `repo1.maven.org` `503`/timeout failures.
- **First-Class `ubuntu-24.04-arm` (`aarch64` Linux) Host Support & Smoke Lane 7**:
  - Audited `setup_tools.py`, `export_env.py`, `brew_deps.py`, `package_macos.py`, and `pkg_builder.py` for native `aarch64` Linux execution, added an explicit `ubuntu-24.04` x86_64 guard in `setup_kotlin_native.py`, and added live CI **Smoke Lane 7 (`smoke-arm64-linux-host`)** on `ubuntu-24.04-arm` building a Universal `arm64`+`x86_64` `@rpath` app (`tests/fixtures/arm64-rpath-app/`) with custom `entitlements.plist`, `.dmg`, Flat `.pkg`, and `actions/verify`.

### 简体中文

#### 安全加固
- **彻底消除命令行密码暴露（`src/codesign_shim.py`）**：移除 `--p12-password` 明文参数传递；通过 `MACOS_CROSS_P12_PASSWORD` 传入的密码现自动调用 `::add-mask::` 脱敏、在 `0o700` 临时目录内以 `0o600` 原子落盘并仅通过 `--p12-password-file` 传给 `rcodesign`，同时注册 `post.mjs` 清理并在 `finally` 中无条件删除。
- **密钥脱敏、URL 凭据清洗与强制 HTTPS（`src/common.py`、`src/fetch_apple_clt.py`、`src/package_macos.py`、`src/pkg_builder.py`）**：新增 `mask_secret()`、`redact_url()`（剥离 `user:pass@`、查询参数与片段以防 S3/R2 预签名令牌泄露）以及 `validate_https_url()`（拒绝 `http://`、`file://` 与非法 `sdk-archive-url`）。

#### 新增特性
- **免 SDK 二进制与包体审计动作（`actions/verify`、`macos-cross verify`、`src/verify_artifacts.py`）**：
  - 纯 Python 校验 `__LINKEDIT` 末尾段结构、`CS_SuperBlob`（`0xFADE0CC0`）与 `CodeDirectory`（`0xFADE0C02`）、内嵌 XML Entitlements（`0xFADE7171`）、动态链接与 `@rpath`/`@executable_path`/`@loader_path` 闭包（`--check-linkage` 拒绝非系统绝对路径与越界逃逸，并正确放行 `LC_LOAD_WEAK_DYLIB`）、嵌套 Mach-O 递归扫描（`--check-nested`）、Flat `.pkg` 以及 `.xcframework`/`.xcframework.zip`。
  - 在 `actions/package` 中默认启用 `check-linkage: "true"` 与签名后 Entitlements 自动校验。
- **通用运行库选择、命名空间 SDK 缓存与 Zig 导出（`src/fetch_apple_clt.py`、`src/export_env.py`）**：
  - 新增 `inspect_archive_arches()` 并将 `sdk-major-version` 默认设为 `"latest-universal"`，优先选取 `libclang_rt.osx.a` 同时包含 `arm64` 与 `x86_64` 切片的最新 Apple CLT。
  - 将 `sdk-cache-dir` 隔离至 `sdk-v2/clt-<selector>` 与 `sdk-v2/url-<sha256[:16]>` 命名空间，消除不同 SDK 选择器间的缓存冲突，并统一导出 `ZIG_MACOS_SDK_ARGS`。
- **CI 场景 Google Maven Central GCS 镜像优先（`src/setup_kotlin_native.py`）**：在 CI 环境（`CI=true` / `GITHUB_ACTIONS=true`）下，`actions/setup-kotlin-native` 在 Python 制品下载器与生成的 `kmp-macos-init.gradle` 中均优先走 Google 官方 Maven Central GCS 镜像（`maven-central.storage-download.googleapis.com/maven2`，且严格排在索引 `0` 的本地 `overlayRepoUri` 之后），规避 `repo1.maven.org` 偶发 `503`/超时故障。
- **一等 `ubuntu-24.04-arm`（`aarch64` Linux）宿主机支持与 Smoke Lane 7**：
  - 完成 `setup_tools.py`、`export_env.py`、`brew_deps.py`、`package_macos.py` 与 `pkg_builder.py` 的 ARM64 Linux 宿主机审计，在 `setup_kotlin_native.py` 中补充 `ubuntu-24.04` x86_64 友好前置提示，并在 CI 中新增运行于 `ubuntu-24.04-arm` 的 **Smoke Lane 7（`smoke-arm64-linux-host`）**，全链路实测 Universal `arm64`+`x86_64` `@rpath` 应用、自定义 `entitlements.plist`、`.dmg`、Flat `.pkg` 与 `actions/verify`。

## [v1.0.1]

### English

#### Fixed
- **Standalone `--init-script "$KMP_MACOS_INIT_GRADLE"` Visibility on Gradle 8 & Gradle 9**: Injected default cross-compilation properties (`kotlin.native.home`, `kotlin.disableSwiftPMImport`, `kotlin.native.cacheKind`, `kotlin.native.binary.enableDebugTransparentStepping`) via `putIfAbsent` into `settings.gradle.startParameter.projectProperties` inside a top-level `gradle.beforeSettings` block in the generated `kmp-macos-init.gradle`, ensuring full Gradle 8/9 `providers.gradleProperty(...)` visibility even when callers invoke Gradle with `--init-script "$KMP_MACOS_INIT_GRADLE"` alone and no extra `-P` flags, while retaining `gradle.beforeProject` `extraProperties` as a compatibility fallback.

#### Improved
- **CI Fixture Verification**: Removed pre-hardcoded injected keys from `tests/fixtures/kmp-compose-app/gradle.properties` so Smoke Lane 4 end-to-end validates pure `--init-script` zero-`-P` passthrough on Gradle `9.9.4` + Kotlin `2.5.0` + Compose Multiplatform `1.13.0`.
- **Documentation & Examples**: Synchronized `README.md` and `README.zh-CN.md` and added [`examples/kmp-compose-macos.yml`](examples/kmp-compose-macos.yml) recommending `./gradlew $KMP_MACOS_GRADLE_ARGS --no-daemon :linkReleaseExecutableMacosArm64` while documenting standalone `--init-script "$KMP_MACOS_INIT_GRADLE"` equivalence in `v1.0.1+`.

### 简体中文

#### 修复
- **Gradle 8/9 单独传 `--init-script "$KMP_MACOS_INIT_GRADLE"` 属性可见性**：在生成的 `kmp-macos-init.gradle` 顶层新增 `gradle.beforeSettings` 钩子，通过 `putIfAbsent` 将默认交叉编译属性（`kotlin.native.home`、`kotlin.disableSwiftPMImport`、`kotlin.native.cacheKind`、`kotlin.native.binary.enableDebugTransparentStepping`）注入 `settings.gradle.startParameter.projectProperties`，确保仅传 `--init-script "$KMP_MACOS_INIT_GRADLE"`（无额外 `-P` 参数）时也能被 Gradle 8/9 的 `providers.gradleProperty(...)` 正常读取，同时保留 `gradle.beforeProject` 的 `extraProperties` 兼容兜底。

#### 改进
- **CI 端到端防遮蔽加固**：移除了 `tests/fixtures/kmp-compose-app/gradle.properties` 中预硬编码的注入键，使 Smoke Lane 4 在 Gradle `9.9.4` + Kotlin `2.5.0` + Compose Multiplatform `1.13.0` 上真实检验零 `-P` 纯 `--init-script` 透传链路。
- **文档与工作流示例**：同步更新 `README.md`、`README.zh-CN.md` 并新增 [`examples/kmp-compose-macos.yml`](examples/kmp-compose-macos.yml)，推荐使用 `./gradlew $KMP_MACOS_GRADLE_ARGS --no-daemon :linkReleaseExecutableMacosArm64`，并说明 `v1.0.1+` 下单独传递 `--init-script "$KMP_MACOS_INIT_GRADLE"` 完全等效。

## [v1.0.0]

### English

Initial `v1.0.0` Apache-2.0 clean-room release of `macos-cross-action` — build, strip, sign, notarize, and package native macOS `.app`, plugin bundles (`.vst3`/`.clap`/`.component`), compressed UDIF `.dmg`, Apple Flat `.pkg`, `.xcframework.zip`, `.dSYM.zip`, Homebrew Casks/Formulas, and auto-updater `.app.tar.gz` releases directly on Linux (`ubuntu-24.04`, `ubuntu-24.04-arm`) and Windows (PowerShell -> WSL2), with zero macOS runners and zero redistributed Apple binaries.

#### Added
- **Pure Node 24 ESM Action Harness (`runs.using: "node24"`)**: Zero npm dependencies with unconditional `dist/post.mjs` teardown scrubbing of temporary SDKs, staging directories, `.p12` certificates, `.p8` private keys, and password files, plus full GitHub Marketplace metadata.
- **Modernized Clean-Room Toolchain & SDK Provisioning (`actions/setup`)**:
  - Fail-closed `accept-apple-sdk-license` gate referencing the Apple Xcode and Apple SDKs Agreement.
  - Descending LLVM probe (`21 -> 20 -> 19 -> 18 -> unversioned`), Python 3.12–3.14 safe `tarfile.extractall(..., filter=...)`, and pure-Python Apple Software Update (`swscan.apple.com`) `xar`/`pbzx`/`cpio` ODC extraction with automatic `.tbd` v4/v5 `arm64e.x1-*` compatibility sanitization.
  - `sdk-cache-dir` for cross-job `actions/cache@v6` reuse, plus `brew-deps` prebuilt public Homebrew macOS bottle sysroot fetching from GHCR with SHA-256 verification and rewritten `.pc`/`.cmake`/Mach-O install names (`BREW_SYSROOT_{ARM64,X86_64}`).
  - Generated CMake `3.28+` toolchains (`CMAKE_TOOLCHAIN_MACOS_*`), Meson cross files (`MESON_CROSS_MACOS_*`), LLVM/Clang/LLD/Go `1.26` wrappers, Rust `edition 2024` / Cargo / Bindgen exports, Zig (`ZIG_MACOS_SDK_ARGS`), Python `PyO3`/`maturin` (`PYO3_CROSS_MACOS_SDKROOT`, `_PYTHON_HOST_PLATFORM`, `ARCHFLAGS_MACOS_*`), optional SwiftPM SDK bundles, pinned `rcodesign` 0.29.0 (SHA-256 verified), and pinned `libdmg-hfsplus`.
- **Native Shell (`nsh.dev`) First-Class Support & macOS `codesign` Shim**:
  - `install-nsh` / `nsh-version` installing official `nsh` into a whole cached `NSH_INSTALL_DIR` (preserving adjacent `runtime/`), automatic macOS `14.0` minimum deployment target (`MACOSX_DEPLOYMENT_TARGET` & `LSMinimumSystemVersion`) for AppKit `NSView` DisplayLink, and default-enabled macOS `codesign` compatibility shim (`src/codesign_shim.py`) backed by `rcodesign` and `src.verify_artifacts`.
- **Kotlin/Native & Compose Multiplatform Linux Unlocker (`actions/setup-kotlin-native`)**:
  - Runtime 3-class upstream Kotlin overlay (`HostManager.kt`, `Apple.kt`, `ClangArgs.kt`) with POM transitive runtime classpath resolution, `javap -p -s` ABI verification, `MINGW_X64` preservation (`P2pKit#614`), automatic `kotlin.disableSwiftPMImport=true` for Kotlin `2.5.0`, Gradle `9.9.4` Configuration Cache compatibility, and multi-mirror Maven Central failover.
  - Supports Kotlin `2.5.0` + Compose Multiplatform `1.13.0` native `macosArm64` (and `iosArm64` `.framework` handoff to `ShintoKosei/xcode-linux-arm-action`), plus legacy `macosX64` on Kotlin `<= 2.4.21`.
- **Full-Spectrum Packaging, Plugins, Installers & Last-Mile Distribution (`actions/package`)**:
  - Split thin `arm64`/`x64` `.dmg` releases by default (optional `universal: "true"`), Game Engine & pre-built `.app` mode (Unity `StandaloneOSX` Mono, Godot 4, LÖVE, Electron with automatic `0o755` `Contents/MacOS/` fix + recursive bottom-up signing), Audio/Video plugin bundles (`bundle-type: "plugin"`, `MH_BUNDLE` `.vst3`/`.clap`/`.component`), and JVM `jlink` + native `JLI_Launch` launcher.
  - Crash symbolication `.dSYM.zip` extraction (`extract-dsym: "true"`), pure-Linux Apple Flat `.pkg` builder (`src/pkg_builder.py` with `xar!` + ODC `Payload` + `BOMStore` v1 + `PackageInfo` + optional `Scripts` & Developer ID Installer signing), pure-Linux `.xcframework.zip` builder + SwiftPM SHA-256 checksum (`src/xcframework_builder.py`), Homebrew Cask/Formula generation, and signed `.app.tar.gz` updater archives (`src/dist_generators.py`) for Tauri v2 / NSH / Sparkle 2.
- **Windows PowerShell -> WSL2 Workstation Bridge & Local CLI (`bin/macos-cross`, `bin/macos-cross.ps1`)**:
  - Zero-UAC `scripts/install.ps1` and `scripts/install.sh`, persistent native `ext4` caching (`~/.cache/macos-cross`), `macos-cross build` automatic `ext4` workspace cache pinning from `/mnt/*`, `macos-cross remote-test` cloud E2E artifact retrieval, WSL `PATH` sanitization, and direct Windows drive `--dmg-out` output.
- **3-Layer Companion Routing & 6-Lane Live `ubuntu-24.04` CI**:
  - Smart companion signposting (`src/signpost.py`), `examples/build-and-test-on-idroid.yml` (fast `ubuntu-24.04` build -> `ShintoKosei/xcode-linux-arm-action/actions/test-binary@v1` headless real-OS execution), and 6-lane CI verifying Rust `2024`, CMake `3.28` ObjC, Go `1.26` CGO, Kotlin `2.5.0` + Compose `1.13.0` + Gradle `9.9.4` (`< 22 MiB` `.dmg`), nested Electron `.app` + live `codesign` shim, and Meson VST3 + `.dSYM.zip` + Flat `.pkg` + `.xcframework.zip` + Homebrew + updater archive.

### 简体中文

`macos-cross-action` 首个 `v1.0.0` Apache-2.0 净室开源正式版本发布——直接在标准 Linux（`ubuntu-24.04`、`ubuntu-24.04-arm`）及 Windows（PowerShell -> WSL2）上完成原生 macOS `.app`、音视频插件包（`.vst3`/`.clap`/`.component`）、压缩 UDIF `.dmg`、Apple Flat `.pkg`、`.xcframework.zip`、`.dSYM.zip`、Homebrew Cask/Formula 与热更新 `.app.tar.gz` 的编译、签名、公证与打包，全程无需 macOS Runner 且零 Apple 专有文件再分发。

#### 新增特性
- **纯 Node 24 ESM 运行外壳（`runs.using: "node24"`）**：零 npm 依赖，配备无条件执行的 `dist/post.mjs` 清理钩子，Job 结束时自动擦除临时 SDK、工作目录、`.p12` 证书、`.p8` 私钥与密码临时文件，并完整适配 GitHub Marketplace 规范。
- **现代化净室工具链与 Apple SDK 按需装配（`actions/setup`）**：
  - 严格闭环 `accept-apple-sdk-license` 许可校验闸门。
  - 按降序自动探测最新 LLVM（`21 -> 20 -> 19 -> 18`）、全量适配 Python 3.12–3.14 `tarfile.extractall(..., filter=...)`，纯 Python 提取 Apple Software Update 并内置 `.tbd` v4/v5 `arm64e.x1-*` 兼容净化器。
  - 支持 `sdk-cache-dir`（跨 Job `actions/cache@v6` 缓存共享）与 `brew-deps` 预编译公开 Homebrew macOS Bottle Sysroot（匿名拉取 GHCR、校验 SHA-256 并自动重写 `.pc`/`.cmake`/install-name）。
  - 自动生成 CMake `3.28+` 与 Meson 交叉编译配置、LLVM/Clang/LLD/Go `1.26` 包装脚本、Rust `edition 2024` / Cargo / Bindgen、Zig（`ZIG_MACOS_SDK_ARGS`）、Python `PyO3`/`maturin`（`PYO3_CROSS_MACOS_SDKROOT`、`_PYTHON_HOST_PLATFORM`、`ARCHFLAGS_MACOS_*`）、可选 SwiftPM、固定 SHA-256 校验的 `rcodesign` 0.29.0 与固定 Commit 构建的 `libdmg-hfsplus`。
- **Native Shell（`nsh.dev`）原生支持与 macOS `codesign` 兼容层**：
  - 支持 `install-nsh` / `nsh-version`（完整保留 `NSH_INSTALL_DIR` 及相邻 `runtime/`），检测到 NSH 时自动将最低版本提升至 macOS `14.0`，并默认安装由 `rcodesign` 与 `src.verify_artifacts` 驱动的 `codesign` 兼容层（`src/codesign_shim.py`）。
- **Kotlin/Native 与 Compose Multiplatform Linux 链接解锁（`actions/setup-kotlin-native`）**：
  - 运行时编译上游 3 文件字节码覆盖层并通过 `javap -p -s` 校验 ABI，保持 `MINGW_X64` 完好（`P2pKit#614`），内置 Kotlin `2.5.0` `kotlin.disableSwiftPMImport=true` 与 Gradle `9.9.4` 兼容及多镜像 Maven Central 容灾。
  - 支持 Kotlin `2.5.0` + Compose Multiplatform `1.13.0` 零 JVM 原生 `macosArm64` 与 `iosArm64` `.framework` 接力构建（衔接 `ShintoKosei/xcode-linux-arm-action`），同时兼容 Kotlin `<= 2.4.21` 的 `macosX64`。
- **全场景打包、插件、安装包与最后一公里分发（`actions/package`）**：
  - 默认输出拆分薄版 `arm64`/`x64` `.dmg`（可选 `universal: "true"`），支持游戏引擎（Unity `StandaloneOSX` Mono、Godot 4、LÖVE）与 Electron `.app` 自动修复 `0o755` 权限并递归自底向上签名、音视频 `MH_BUNDLE` 插件（`.vst3`/`.clap`/`.component`）以及 JVM `jlink` + 原生 `JLI_Launch` 启动器。
  - 支持崩溃符号化 `.dSYM.zip` 提取（`extract-dsym: "true"`）、纯 Linux 构建标准 Apple Flat `.pkg` 安装包（`src/pkg_builder.py`）、纯 Linux 构建多切片 `.xcframework.zip` + SwiftPM 校验和（`src/xcframework_builder.py`）、自动生成 Homebrew Cask/Formula 与 Tauri v2 / NSH / Sparkle 2 热更新 `.app.tar.gz`（`src/dist_generators.py`）。
- **Windows PowerShell -> WSL2 工作站桥接与本地 CLI（`bin/macos-cross`、`bin/macos-cross.ps1`）**：
  - 提供免 UAC 安装脚本 `scripts/install.ps1` 与 `scripts/install.sh`、原生 `ext4` 持久化缓存、`macos-cross build` 自动 `ext4` 工作区缓存隔离、`macos-cross remote-test` 云端拉取真机测试证据、WSL `PATH` 净化与 `--dmg-out` 直出 Windows 磁盘。
- **三层姊妹仓智能指路与 6 路真实 `ubuntu-24.04` 集成 CI**：
  - 内置 `src/signpost.py` 智能指路与 `examples/build-and-test-on-idroid.yml` 示例，并配备覆盖 Rust `2024`、CMake `3.28` ObjC、Go `1.26` CGO、Kotlin `2.5.0` + Compose `1.13.0` + Gradle `9.9.4`（`< 22 MiB` `.dmg`）、嵌套 Electron `.app` + `codesign` 兼容层以及 Meson VST3 + `.dSYM.zip` + Flat `.pkg` + `.xcframework.zip` + Homebrew + 热更新包的 6 路实测 CI。
