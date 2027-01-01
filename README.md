# apple-cross-action

**Zero Mac, Zero Xcode, Zero Secrets — Build, Sign, Package, Verify & Ship Apps for All 5 Apple OSes Across 5 Non-Mac Host Platforms.**

**English** · [简体中文](README.zh-CN.md)

[![CI](https://img.shields.io/github/actions/workflow/status/ShintoKosei/apple-cross-action/ci.yml?branch=main&logo=githubactions&logoColor=white&label=CI)](https://github.com/ShintoKosei/apple-cross-action/actions/workflows/ci.yml) [![Rust Core](https://img.shields.io/github/actions/workflow/status/ShintoKosei/apple-cross-action/rust-core.yml?branch=main&logo=rust&logoColor=white&label=Rust%20Core)](https://github.com/ShintoKosei/apple-cross-action/actions/workflows/rust-core.yml)
[![GPU: NVIDIA CUDA](https://img.shields.io/badge/GPU-NVIDIA%20CUDA%20PTX64-76B900?logo=nvidia&logoColor=white)](docs/REFERENCE.md) [![GPU: Vulkan SPIR-V](https://img.shields.io/badge/GPU-Vulkan%20SPIR--V-AC162C?logo=vulkan&logoColor=white)](docs/REFERENCE.md)
[![Shaders: Apple Metal 3.1](https://img.shields.io/badge/Shaders-Apple%20Metal%203.1-1D1D1F?logo=apple&logoColor=white)](docs/REFERENCE.md) [![WASI: simd128](https://img.shields.io/badge/WASI-simd128-654FF0?logo=webassembly&logoColor=white)](https://github.com/ShintoKosei/llvm-apple-wasi)
[![Marketplace](https://img.shields.io/badge/Marketplace-apple--cross--action-2563EB?logo=githubactions&logoColor=white)](https://github.com/marketplace/actions/macos-cross-compile-dmg-packager-linux)
[![Release](https://img.shields.io/github/v/release/ShintoKosei/apple-cross-action?display_name=tag&logo=github&logoColor=white&label=Release)](https://github.com/ShintoKosei/apple-cross-action/releases) [![License: Apache-2.0](https://img.shields.io/badge/License-Apache--2.0-2563EB?logo=apache&logoColor=white)](LICENSE)

Compile, sign, and package **14 languages** into installable **macOS (`.dmg`/`.pkg`)**, **iOS/iPadOS (`.ipa`/`.tipa`)**, and **watchOS / tvOS / visionOS** artifacts directly on **Linux, Windows, Android, HarmonyOS, iPhone/iPad systems or devices, and GitHub Actions** — works out of the box with no Apple account or certificates, with optional `.p12`/`.p8` support for formal signing, notarization, and TestFlight release.

> **5 Non-Mac Host Platforms** (6 execution environments: `Linux` · `Windows (Native & WSL2)` · `Android Termux` · `HarmonyOS 7` · `📱 iOS/iPadOS a-Shell`) × **5 Apple Targets** (`macOS` · `iOS/iPadOS` · `watchOS` · `tvOS` · `visionOS`) × **14 Languages** — powered by pure-Rust **`apple-cross-core`** (`v2.1.0` / `@v2`, **`29` subcommands**, **NVIDIA CUDA & Vulkan GPU Acceleration**).

## 1. Core Pipeline & Five-Host × Five-OS Matrix

```mermaid
flowchart LR
    S["1. Setup<br/>5-OS SDK (schema=40)<br/>skip-sdk / Rust Core"] --> B["2. 14-Lang + GPU Build<br/>CUDA/Vulkan Mega-Batch & Daemon<br/>Swift / ObjC / C / C++ / Rust / Zig..."]
    B --> P["3. GPU Prelink, Sign & Pack<br/>4-Way GPU ld -r + 8B LINKEDIT<br/>Pure-Rust codesign · .dmg / .ipa"]
    P --> V["4. Verify & Ship<br/>8-Gate DMG & Anti-Stub UI<br/>Notary & TestFlight<br/>cleanup-guard Shred"]
```

| Non-Mac Host Platform (6 Environments) | Target Apple OSes (`schema=40`) | Key Toolchain & Runtime Highlights | Privilege |
| :--- | :--- | :--- | :---: |
| **🐧 Linux (`x86_64` & `arm64`)** | All 5 OS + Simulators | Full 14-language parity: Swift 6.4+, LLVM `21->18`, Flutter, RN/Expo (ARM64 `hermesc`), KMP (`x86_64`), `.NET / Avalonia`, Godot, Unity, Electron | Zero |
| **🪟 Windows (Native NTFS & WSL2)** | All 5 OS + Simulators (`ReparsePoint == 0`) | **Native (`--native`)**: Win64 LLVM + Rust/PE `.exe` shims, Cert Store, virtual `.framework` symlinks; **WSL2 (`ext4`)**: full Linux parity (Swift 6.4+, KMP, Flutter) | **Zero UAC / Zero Dev Mode** |
| **🤖 Android Termux (`aarch64`)** | All 5 OS + Simulators (`17.6s` cold) | Termux LLVM 21 + Rust drivers, Go `1.27+` CGO, Swift 6.4 overlay, C/Rust/Python/Expo *(no `aarch64` KMP)* | Unrooted build |
| **🏵️ HarmonyOS 7 PC & Phone (`ohos-musl`)** | All 5 OS + Simulators (`30.1s` cold / `0.02s` warm) | Dynamic `musl` Rust (`35/35`), Harmonybrew LLVM 23 + `ld64.lld`, 5-OS `SDL3`+`zlib` verified; auto `wasmtime` WASI fallback on phones | Zero Root |
| **📱 iOS/iPadOS a-Shell (Dual-Track)** | All 5 OS + Simulators | **Track A (App Store WASI)**: zero-fork `clang-apple.wasm` + `ld64-lld.wasm` (`wasm` -> `wasmkit`); **Track B (Jailbroken/Native)**: direct `aarch64-apple-ios` Mach-O | App Sandbox / SSH |

- **All 5 Apple Targets + HomeView**: Produces `macOS` (`arm64`/`x86_64`/Universal2 `.app`/`.dmg`/Flat `.pkg`/`.clap`/`.vst3`/`.component`/CLI `binary`), `iOS`/`iPadOS`, `watchOS`, `tvOS`, `visionOS`, and multi-slice `.xcframework`. Generated iOS `27.2+` WidgetKit `.appex` extensions and audio/video bundles natively support **Apple HomeView** with zero additional SDK required.
- **Production Proof**: [`ShintoKosei/Opuix`](https://github.com/ShintoKosei/Opuix) migrated to free `ubuntu-24.04` runners, cutting its signed native macOS `.dmg` from **`67.41 MiB`** to **`10.89 MiB`** (`11.06 MiB` macOS `.dmg` + `12.12 MiB` iOS `.ipa`) with zero macOS CI minutes.

## 2. Real Open-Source Compatibility Matrices (`🍎 macOS .dmg` & `📱 iOS / Multi-OS`)

### 🍎 macOS `.dmg` Full-Language Matrix (**14 Languages / 25 Real Open-Source Matrix Entries / 28 Unique SHA-256 `.dmg`s — 100% Pass All 8 Mountless Deep Gates**)

Every `.dmg` below is built from **100% real upstream open-source repositories** and passes all 8 automated mountless deep gates (`UDIF koly+mish+CRC-32`, `Info.plist` + valid `.icns`, `/Applications` symlink, 8B Mach-O alignment + zero host-path leakage, pure-Rust deep `codesign` + `macho-verify --strict-codesign --check-nested`, zero broken symlinks & NTFS `ReparsePoint == 0`, `0o755` executable mode):

<details><summary><b>Expand: Full 14-Language / 25-Project / 28-DMG macOS Compatibility Table</b></summary>

| Language & Framework | Real Open-Source Project | Arch & Size | Key Engineering Highlight | Status |
| :--- | :--- | :---: | :--- | :---: |
| **🧡 Swift (SwiftPM)** | `SwiftFormat` (`nicklockwood/SwiftFormat`) | `Universal2` · `3.33 MiB` | `194+1` pure Swift files via `Swift 6.4.4`, official `.icns`, 8/8 gates | ✅ Built & Signed |
| **💙 Objective-C (AppKit/Cocoa)** | `KnockKnock` (`objective-see/KnockKnock`) | `Universal2` · `3.05 MiB` | `54` `.m` / `0` `.swift`, `-fobjc-arc -fmodules`, upstream `libDumpBTM.a`, 8/8 gates | ✅ Built & Signed |
| **⚙️ C / CMake** | `SDL3 Snake` (`libsdl-org/SDL` 3.4.22) | `Universal2` · `2.29 MiB` | Official `01-snake` (WSL2, HarmonyOS 7 & `📱 iOS/iPadOS a-Shell`) + pure-Rust `codesign` | ✅ Built & Signed |
| **🎮 C++ / ObjC++ Metal** | `Dear ImGui Metal` (`ocornut/imgui`) | `Universal2` · `1.20 MiB` | Official `example_apple_metal` linking `AppKit`/`Metal`/`MetalKit`/`QuartzCore` | ✅ Built & Signed |
| **🦀 Rust (Dioxus / Bevy / Tauri v2)** | `Dioxus TodoMVC` · `Bevy 2D` · `Tauri v2` | `Universal2` `3.79` / `34.09 MiB` · `arm64` `0.52 MiB` | Direct Cargo cross-compile + `.icns` + zero `xcode-script`, 3/3 pass 8/8 gates | ✅ Built & Signed |
| **⚡ Zig (`0.14` / `sokol-zig`)** | `ZLS` (`zigtools/zls`) · `PacmanZig` (`floooh`) | `Universal2` · `2.66 MiB` · `0.62 MiB` | Windows Native (`ReparsePoint == 0`) + Mach-O headerpad reclaim & Metal `.dmg` | ✅ Built & Signed |
| **🐹 Go CGO (AppKit/Metal)** | `Fyne Demo` (`fyne-io/fyne`) | `Universal2` · `22.86–23.21 MiB` | Dual-host WSL2 & Windows Native (`-B none`, `ReparsePoint == 0`), 2/2 pass 8/8 gates | ✅ Built & Signed |
| **💜 Kotlin/Native 2.5 & CMP** | `Opuix Gallery` (`ShintoKosei/Opuix`) | `arm64` · `11.06 MiB` | Zero-JVM Compose `1.13.0` + Skiko `0.150.2` Metal (production-shipped), 8/8 gates | ✅ Built & Signed |
| **☕ Java 21 `jlink`** | `LibGDX SuperJumper` (`libgdx`) | `arm64` · `34.80 MiB` | `24` upstream `.java` + Temurin JDK 21 `jlink`, **30 Mach-O** deep-signed on Win NTFS | ✅ Built & Signed |
| **🟣 C# / .NET 11** | `Avalonia SimpleToDo` (`AvaloniaUI`) | `Universal2` · `52.17 MiB` | **18 Universal2 Mach-O** pure-Rust deep-signed + SIMD `UDZO`, 8/8 gates | ✅ Built & Signed |
| **🌐 TypeScript (Electron / Bun / nsh / H5)** | `Electron Quick Start` · `Bun Marked` · `nsh-miuix` · `2048` | `arm64` `118.25` / `67.90` / `20.18` / `0.65 MiB` | **14 Mach-O + 14 virtual `.framework` symlinks** (`ReparsePoint == 0`), `__BUN` zero-truncation | ✅ Built & Signed |
| **🐍 Python 3.13** | `BeeWare Toga` (`beeware/toga`) | `Universal2` · `28.94 MiB` | Embedded `Python.framework 3.13`, **88 Mach-O** deep-signed & `0` broken symlinks | ✅ Built & Signed |
| **🐦 Dart / Flutter & 🤖 Godot 4** | `LocalSend` · `Dodge the Creeps` | `Universal2` · `22.12 MiB` · `58.19 MiB` | Universal2 Rust FFI + `flutter_assets`/`AssetManifest.bin` & Godot 4.4 Universal2 | ✅ Built & Signed |
| **🕹️ Unity & LÖVE 2D** | `Daggerfall Unity` · `UltraStar Play` · `Mari0 (LÖVE)` | `50.49` / `218.27` / `13.44 MiB` | Dual-host Win & WSL2 8/8 gates, zero-symlink ONNX `@rpath` fix (`7` / `10` / `11` Mach-Os) | ✅ Built & Signed |

</details>

### 📱 iOS / watchOS / Audio Five-Host Real Open-Source Matrix

**Status Legend**: **`🟢 Verified`** (pixel-verified live UI & interactive rendering, `0` crashes) · **`✅ Built & Signed`** (compiled, aligned, signed & structurally verified) · **`⏳ Planned`** (host integration queued) · **`⚪ Upstream N/A`** (upstream toolchain unavailable on host)

<details><summary><b>Expand: Full 17-Project iOS / watchOS / Pro-Audio Five-Host Matrix</b></summary>

| Project *(Stack)* | Verified Artifacts | 🐧 Linux | 🪟 Windows (Native & WSL2) | 🤖 Android Termux | 🏵️ HarmonyOS 7 | 📱 iOS/iPadOS a-Shell |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: |
| **LocalSend** *(Flutter AOT + Rust FFI)* | `35.66 MiB` AOT `.ipa` · `56.24 MiB` JIT `.ipa` | 🟢 Verified | 🟢 Verified<br/>*(WSL2; no Win Swift)* | ✅ Built & Signed | ⏳ Planned | ⚪ Upstream N/A<br/>No WASI |
| **Opuix** *(Compose Multiplatform)* | `11.06 MiB` `.dmg` · `12.12 MiB` `.ipa` | 🟢 Verified | 🟢 Verified<br/>*(WSL2; no Win KMP)* | ⚪ Upstream N/A<br/>No ARM KMP | ⚪ Upstream N/A<br/>No ARM KMP | ⚪ Upstream N/A<br/>No WASI |
| **PeopleInSpace** *(KMP + SwiftUI)* | `10.28 MiB` `.ipa` | 🟢 Verified | 🟢 Verified<br/>*(WSL2; no Win KMP)* | ⚪ Upstream N/A<br/>No ARM KMP | ⚪ Upstream N/A<br/>No ARM KMP | ⚪ Upstream N/A<br/>No WASI |
| **ExpoNavigation / Expo** *(RN 0.81.5 + 3-Tab + Hermes)* | `7.32 MiB` 3-Tab `.ipa` · `7.81 MiB` `.ipa` | 🟢 Verified | 🟢 Verified<br/>*(Native + WSL2)* | ✅ Built & Signed | ⏳ Planned | ⏳ Planned |
| **Tauri v2 App** *(Rust + WebKit)* | `1.59 MiB` `.ipa` · `0.52 MiB` `.dmg` | 🟢 Verified | 🟢 Verified<br/>*(WSL2)* | ⏳ Planned | ⏳ Planned | ⚪ Upstream N/A<br/>No WASI |
| **Dioxus TodoMVC** *(Rust + WKWebView)* | `1.60 MiB` `.ipa` · `3.79 MiB` `.dmg` | 🟢 Verified | 🟢 Verified<br/>*(Native + WSL2)* | ✅ Built & Signed | ⏳ Planned | ⚪ Upstream N/A<br/>No WASI |
| **Godot 4 Demo** *(Portrait Metal + Touch)* | `58.19 MiB` `.dmg` · `23.58 MiB` `.ipa` | 🟢 Verified | 🟢 Verified<br/>*(WSL2)* | ⏳ Planned | ⏳ Planned | ⏳ Planned |
| **SDL3** *(C / CMake + Metal)* | `iOS / tvOS / visionOS .ipa` · `6-Slice .xcframework` · `2.29 MiB .dmg` | 🟢 Verified | 🟢 Verified<br/>*(Native + WSL2)* | 🟢 Verified | 🟢 Verified | 🟢 Verified |
| **Fyne** *(Go CGO)* | `.ipa` · `22.86–23.21 MiB` `.dmg` | 🟢 Verified | 🟢 Verified<br/>*(Native + WSL2)* | 🟢 Verified | ⏳ Planned | ⚪ Upstream N/A<br/>No WASI |
| **PacmanZig** *(Zig + Sokol Metal)* | `319 KB` `.ipa` · `649 KB` Universal2 `.dmg` | 🟢 Verified | 🟢 Verified<br/>*(Native + WSL2)* | ⏳ Planned | ⏳ Planned | ⏳ Planned |
| **VLCPlayer** *(Real `MobileVLCKit 3.7.5` `36.83 MiB`)* | `16.46 MiB` `.ipa` (`libvlc 3.0.24`) | 🟢 Verified | 🟢 Verified<br/>*(Native + WSL2)* | ⏳ Planned | ⏳ Planned | ⏳ Planned |
| **Game 2048** *(`package-miniapp` `WKWebView`)* | `712 KB` `.ipa` · `687 KB` `.dmg` · AltStore JSON | 🟢 Verified | 🟢 Verified<br/>*(Native + WSL2)* | ⏳ Planned | ⏳ Planned | ⏳ Planned |
| **Unity 6000 Trampoline** *(Real `228.5 MiB` Runtime + IL2CPP)* | `15.19 MiB` `.ipa` (`42.90 MiB` `UnityFramework`) | ✅ Built & Signed | ✅ Built & Signed<br/>*(WSL2)* | ⏳ Planned | ⏳ Planned | ⏳ Planned |
| **Bevy Mobile / 2D** *(Rust + wgpu Metal)* | `34.09 MiB` `.dmg` · `23.79 MiB` `.ipa` | ✅ Built & Signed | ✅ Built & Signed<br/>*(WSL2)* | ⏳ Planned | ⏳ Planned | ⚪ Upstream N/A<br/>No WASI |
| **Element X** *(Swift 6 / 27 SPM)* | `120.51 MiB` `.ipa` (5 FW + 2 `.appex`) | ✅ Built & Signed | ✅ Built & Signed<br/>*(WSL2; no Win Swift)* | ⏳ Planned | ⏳ Planned | ⚪ Upstream N/A<br/>No WASI |
| **WatchNotes** *(watchOS 10 SwiftUI)* | `3.10 MiB` watchOS `.ipa` (`Assets.car`) | ✅ Built & Signed | ✅ Built & Signed<br/>*(WSL2)* | ⏳ Planned | ⏳ Planned | ⚪ Upstream N/A<br/>No WASI |
| **ClapSawDemo & DISTRHO/DPF** *(Universal2 Pro Audio)* | `90 KB` `.clap` · `62 KB` `.vst3` · `49 KB` `.component` `.pkg` | ✅ Built & Signed | ✅ Built & Signed<br/>*(WSL2)* | ⏳ Planned | ⏳ Planned | ⏳ Planned |

</details>

> **Verification Scope**: `🟢 Verified` marks live cold-launch, authentic UI rendering, and interactive verification (`0` crashes) on ARM64 iOS `27.2.1` (container runtime notes & full SHA-256 ledger archived in [docs/ENGINEERING-NOTES.md](docs/ENGINEERING-NOTES.md)); always smoke-test App Store releases on a physical iPhone with certificate signing.

## 3. Quickstart

```yaml
jobs:
  build-apple:
    runs-on: ubuntu-24.04
    steps:
      - uses: actions/checkout@v7
      - uses: ShintoKosei/apple-cross-action/actions/setup@v2
        with:
          accept-apple-sdk-license: "true"
          enable-ios: "true"
          install-swift: "true"
      - uses: ShintoKosei/apple-cross-action/actions/build-xcodeproj@v2
        with:
          project-path: MyApp.xcodeproj
          platform: ios          # or "macos" for parallel zlib-rs SIMD UDZO .dmg
          create-tipa: "true"
```

```bash
# Local CLI (Linux, Windows/WSL2, Android Termux, HarmonyOS 7):
./bin/apple-cross doctor
./bin/apple-cross setup --accept-apple-sdk-license --enable-ios --install-swift
eval "$(./bin/apple-cross env)"
./bin/apple-cross package-ipa --app-name MyApp --bundle-id com.example.myapp --arm64-binary build/MyApp
# Pure Native Windows PowerShell (zero WSL2, zero UAC, NTFS ReparsePoint == 0):
#   .\bin\apple-cross.ps1 --native setup --accept-apple-sdk-license --enable-ios
```

<details><summary><b>Optional Tier 2 Workflow: Provision -> Flutter iOS Build -> Anti-Stub Verify -> TestFlight + Cleanup Guard</b></summary>

```yaml
jobs:
  release-testflight:
    runs-on: ubuntu-24.04
    steps:
      - uses: actions/checkout@v7
      - uses: ShintoKosei/apple-cross-action/actions/cleanup-guard@v2
        with:
          secret-paths: "${{ runner.temp }}/signing.p12,${{ runner.temp }}/AuthKey.p8"
          transient-dirs: "${{ runner.temp }}/apple-sdk-work"
      - uses: ShintoKosei/apple-cross-action/actions/setup@v2
        with: { accept-apple-sdk-license: "true", enable-ios: "true", install-swift: "true" }
      - uses: ShintoKosei/apple-cross-action/actions/provision@v2
        id: prov
        with:
          bundle-id: com.example.myapp
          profile-type: IOS_APP_STORE
          entitlements-in: ios/Runner/Runner.entitlements
          app-store-connect-key-id: ${{ secrets.ASC_KEY_ID }}
          app-store-connect-issuer-id: ${{ secrets.ASC_ISSUER_ID }}
          app-store-connect-private-key: ${{ secrets.ASC_PRIVATE_KEY_P8 }}
      - uses: ShintoKosei/apple-cross-action/actions/build-flutter-ios@v2
        id: build
        with:
          project-dir: .
          codesign-identity: "Apple Distribution"
          p12-base64: ${{ secrets.IOS_DIST_P12_BASE64 }}
          p12-password: ${{ secrets.IOS_DIST_P12_PASSWORD }}
          mobileprovision-file: ${{ steps.prov.outputs.mobileprovision-path }}
          entitlements-path: ${{ steps.prov.outputs.entitlements-path }}
      - uses: ShintoKosei/apple-cross-action/actions/verify@v2
        with: { path: "${{ steps.build.outputs.ipa-path }}", require-authentic-ui: "true", ui-stack: flutter }
      - uses: ShintoKosei/apple-cross-action/actions/upload-testflight@v2
        with:
          artifact-path: ${{ steps.build.outputs.ipa-path }}
          auto-build-number: "true"
          testflight-groups: "Internal QA"
          app-store-connect-key-id: ${{ secrets.ASC_KEY_ID }}
          app-store-connect-issuer-id: ${{ secrets.ASC_ISSUER_ID }}
          app-store-connect-private-key: ${{ secrets.ASC_PRIVATE_KEY_P8 }}
```

</details>

## 4. Action Inputs & Parameters (`@v2`)

All 14 actions expose consistent inputs (`runs.using: "node24"`, zero npm dependencies; `@v1` remains available for `v1.8.x`). Full input, output, and environment variable specs live in [Complete Reference](docs/REFERENCE.md):

<details><summary><b>Expand: All 14 @v2 Actions Key Inputs & Defaults Table</b></summary>

| Action Group | Key Inputs & Defaults | Purpose |
| :--- | :--- | :--- |
| **`actions/setup@v2`** (and root `@v2`) | `accept-apple-sdk-license` (`"false"`), `skip-sdk` (`"false"`), `sdk-mode` (`"full"` \| `"minimal-stubs"`), `sdk-cache-dir`, `sdk-major-version` (auto-latest), `deployment-target` (`"13.0"`), `enable-ios` (`"false"`), `enable-watchos` / `enable-tvos` / `enable-visionos` / `enable-all-apple-sdks`, `install-swift` / `swift-version`, `brew-deps`, `mirror-profile` (`"auto"` \| `"cn"`) | Stage & cache 5-OS SDKs (`schema=40`) or `<1s` zero-CDN mode, Rust core, LLVM/Swift/Go/Zig wrappers, Homebrew bottles |
| **`actions/package@v2`** (macOS) | `app-name`, `bundle-id`, `version` (`"1.0.0"`), `bundle-type` (`"app"` \| `"plugin"` \| `"framework"` \| `"binary"`), `arm64-binary` / `x64-binary` / `universal` (`"false"`), `app-bundle`, `icon-path`, `info-plist-extra`, `codesign-identity` (`"adhoc"`), `p12-base64` / `p12-password` / `cert-sha1` / `windows-cert-thumbprint`, `entitlements-path`, `build-dmg` (`"true"`), `build-pkg`, `build-xcframework`, `channels` (e.g. `"app-store,developer-id"`), `notarize` / `notary-submission-id` | Strip, align, sign, notarize & pack macOS `.app`, `.dmg`, Flat `.pkg`, `.clap`/`.vst3`/`.component`, `.xcframework.zip`, `.dSYM.zip`, CLI `binary`, Homebrew Cask |
| **`actions/package-ipa@v2`** (iOS) | `app-name`, `bundle-id`, `min-ios-version` (`"16.0"`), `arm64-binary` / `app-bundle`, `icon-path` (auto opaque RGB `@2x`/`@3x` + `CFBundleIcons`), `info-plist-extra`, `allow-local-networking` (`"false"`), `scene-delegate-class`, `resources-dir` / `frameworks-dir`, `codesign-identity` (`"adhoc"`), `p12-*` / `cert-sha1` / `mobileprovision-*` / `entitlements-path` / `preserve-raw-entitlements`, `package-format` (`"ipa"` \| `"tipa"` \| `"both"`) | Assemble, align (`stroff % 8 == 0`), inject opaque RGB SpringBoard icons & Scene bridge, bottom-up sign & pack `.ipa` / `.tipa` |
| **Builders** (`build-xcodeproj`, `build-flutter-ios`, `build-rn-ios`, `build-unity-apple`, `setup-kotlin-native`, `package-miniapp`) | `project-path` / `project-dir`, `platform` (`"ios"` \| `"macos"` \| `"watchos"` \| `"tvos"` \| `"visionos"`), `build-mode` (`"release"` \| `"profile"` \| `"debug"`), `ios-gen-snapshot`, `allow-hermesc-source-build` (`"true"`), `create-tipa`, `use-pch` (`"true"`), `kotlin-version` (`"2.5.0"`), `engine` (`"webview"` \| `"finclip"` *(bring-your-own commercial SDK)* \| `"uniapp"`) | End-to-end zero-Mac compilation for SwiftUI/SwiftPM, Flutter (AOT & Debug JIT), RN/Expo (Hermes `.hbc`), Unity, KMP, and Mini-Programs |
| **Verify, Ship & Shred** (`verify`, `provision`, `upload-testflight`, `cleanup-guard`) | `path`, `arches`, `require-signed` (`"true"`), `require-authentic-ui` (`"false"`), `ui-stack`; `bundle-id`, `profile-type` (`"IOS_APP_STORE"`), `app-store-connect-key-id` / `issuer-id` / `private-key`; `artifact-path`, `auto-build-number`, `testflight-groups`, `whats-new`; `secret-paths`, `transient-dirs`, `shred-passes` (`"1"`) | Zero-SDK structural/anti-stub verification, zero-Keychain ASC provisioning, concurrent chunked TestFlight upload & unconditional `node24` secret shredding |

</details>

## 5. 🦀 Rust Core, GPU Mega-Batch Compiler, Mach-O Prelinker & Shader Matrix

`crates/apple-cross-core` is a **zero-C-dependency, zero-FFI-crate** 5-member pure-Rust workspace (`edition = "2024"`, **`rustc >= 1.85.0`** MSRV), combining a zero-`nvcc` **2-Dispatch `Mega-Batch` GPU Compiler** (`CType::FnPtr` function-pointer algebra, `float`/`double`/`CGFloat`, non-fragile ObjC classes, **100% pure-GPU on 33K-LOC `google/gumbo-parser`**), a **4-Way Byte-Identical GPU Parallel Mach-O `ld -r` Prelinker (`gpu-prelink`)**, a **Resident Warm-VRAM `gpu-daemon`** (`256 MiB` RAM `.o` cache), and a **6-Chain All-Platform Shader/CUDA Pipeline** (`is_authentic_air` guard):

```bash
# 1. Three-target build: Native host (Linux / Win Native & WSL2 / Termux / HarmonyOS 7) · WASI (+simd128, a-Shell) · iOS Native Mach-O
cargo build --release --manifest-path crates/apple-cross-core/Cargo.toml
RUSTFLAGS="-C target-feature=+simd128" cargo build --release --target wasm32-wasip1 --manifest-path crates/apple-cross-core/Cargo.toml
cargo build --release --target aarch64-apple-ios --manifest-path crates/apple-cross-core/Cargo.toml

# 2. Run 56 workspace tests, whole-project GPU OFF/ON A/B build, warm-VRAM daemon & 6-chain shader self-test
cargo test --workspace --release --locked --manifest-path crates/apple-cross-core/Cargo.toml
./crates/apple-cross-core/target/release/apple-cross-core gpu-build-project --spec project.json --ab-compare
./crates/apple-cross-core/target/release/apple-cross-core gpu-daemon start --gpu-backend auto
./crates/apple-cross-core/target/release/apple-cross-core shader-matrix --run-self-test
```

- **Release Gate Snapshot (`v2.1.0`)**: 5-member workspace exposing **`29` subcommands** (adding `gpu-mega-compile`, `gpu-prelink`, `gpu-build-project`, `gpu-daemon`, `shader-compile`, `shader-matrix` + `compile_commands.json` ingestion; **Rust `56 passed, 0 failed, 0 clippy warnings`**, `wasm32-wasip1` `+simd128` **`3.13 MiB` (`3,278,358 B`)**, dual-host `pytest` **`359 passed, 0 failed`**, Windows NTFS `ReparsePoint == 0`).

### ⚡ Whole-Project GPU OFF vs GPU ON Speed Comparison (Dual-Host Physical NVIDIA RTX 4090)

| Workload / Pipeline Stage | GPU OFF Baseline | CPU SIMD / Multi-Core | Physical **RTX 4090** GPU ON (`cuda` / `vulkan`) | Speedup |
| :--- | :---: | :---: | :--- | :---: |
| **Whole-Project `.c → .dmg` (`Gumbo` & `128-TU`)** | `560.95 ms` (`~4.8s` 128-TU) | `80.9 ms` (`6.78 ms` 128-TU) | **`wsl2-cuda` `93.87 ms`** (`50.93 ms` compile, `10.16x`) · **`win-cuda` 128-TU `6.54 ms` (`19,569 TUs/s`)** | **🚀 `5.98x`–`730x`** |
| **Resident `gpu-daemon` Incremental & `Makefile`** | `1,723–2,326 ms` (11× cold) | `152.9–511.0 ms` (11× CPU) | **`wsl2-cuda` 1-line edit `2.25 ms`** (`5.78 ms` wall) · 11× serial **`24.36 ms`** (`win-cuda` `419.3 ms`) | **🚀 `20.8x`–`70.8x`** |
| **GPU Mach-O `ld -r` Prelink & `Auto-Multi-PCH`** | `SDL3` `6.10s` · `48-TU` `20.1s` | `SDL3` `4.19s` (`258/262` PCH) | **4-way byte-identical** (`cpu == cuda == vk == daemon`), `3,390` relocs **`7.83 ms`**, `109K` relocs `17.6 ms` | **🚀 `1.46x`–`9.78x`** |
| **L1 4 MiB DFA + 32 MiB `codesign` & Bundle Pack** | `Bevy` `2,163 ms` (`879 ms` 21-proc) | `Bevy` `883 ms` (`108.9 ms` DMG) | **RTX 4090 `win-cuda` DFA `1.55 ms` (`2,588 MB/s`, `2.72x` CPU)** · SHA-256 **`5,210 MB/s`** warm | **🚀 `2.45x`–`3.19x`** |
| **8-SDK Cold Synthesis & Swift DAG (`gpu-swift-scan`)** | `2m 31s` (`2 GiB` `ENOSPC`) | `.sdk-shared-pool/` **`10.26s`** | **`964 MiB` disk (`-75%`)** · **RTX 4090 `win-cuda` 128-file Swift DAG `0.36 ms`** (`wsl2-cuda` `0.67 ms`) | **🚀 `20x`–`25x`** |

<details><summary><b>Expand: Standalone All-Platform GPU & Shader Compilation Matrix (Linux · Windows Native · WSL2 · Android · HarmonyOS · iOS)</b></summary>

| Shader / GPU Compilation Chain | 🐧 Linux (`x86_64`/`arm64`) | 🪟 Windows Native (`MSVC`) | 🐧 WSL2 (`GPU-PV`) | 🤖 Android (`Termux`) | 🏵️ HarmonyOS 7 (`musl`) | 📱 iOS/iPadOS (`a-Shell` WASI / Native) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **`GLSL -> SPIR-V` (`0x07230203`)** | ✅ Built-in Rust + `glslc` + **Live Vulkan** | ✅ Built-in Rust + `glslc` + **Live `win-vulkan`** | ✅ Built-in Rust + `glslc` + Vulkan | ✅ Built-in Rust + `libvulkan.so` dispatch | ✅ Built-in Rust + `libvulkan.so` dispatch | ✅ Built-in WASI Pure-Rust (`0.80 ms`, 0-proc) |
| **`HLSL -> SPIR-V` (`[numthreads]` CS 6.0)** | ✅ Built-in Rust + `dxc` + **Live Vulkan** | ✅ Built-in Rust + `dxc` + **Live `win-vulkan`** | ✅ Built-in Rust + `dxc` + Vulkan | ✅ Built-in Rust + `libvulkan.so` dispatch | ✅ Built-in Rust + `libvulkan.so` dispatch | ✅ Built-in WASI Pure-Rust (`0.04 ms`, 0-proc) |
| **`SPIR-V -> MSL` (Apple Metal 3.1 `.metal`)** | ✅ Built-in Rust SSA decoder + `spirv-cross` | ✅ Built-in Rust SSA decoder + `spirv-cross` | ✅ Built-in Rust SSA decoder + `spirv-cross` | ✅ Built-in Rust Metal 3.1 emitter | ✅ Built-in Rust Metal 3.1 emitter | ✅ Built-in WASI Pure-Rust (`0.10 ms`, 0-proc) |
| **`MSL -> AIR` (Darwin `0x0B17C0DE` `.air`)** | ✅ `llvm-as` `air64` bitcode (`2.2 KB`) + Built-in | ✅ Auto BYO `metal.exe` + `llvm-as` `air64` | ✅ WSL2 `/mnt/c` `metal.exe` + `llvm-as` `air64` | ✅ Termux `llvm-as` `air64` + Built-in | ✅ Harmonybrew `llvm-as` `air64` + Built-in | ✅ Built-in WASI Pure-Rust `0x0B17C0DE` bitcode |
| **`AIR -> metallib` (Apple `MTLB` `.metallib`)** | ✅ Built-in Pure-Rust `MTLB` packager (`SHA-256`) | ✅ Auto BYO `metallib.exe` + Built-in `MTLB` | ✅ WSL2 `/mnt/c` `metallib.exe` + Built-in `MTLB` | ✅ Built-in `MTLB` packager + runtime shim | ✅ Built-in `MTLB` packager + runtime shim | ✅ Built-in WASI `MTLB` + `MTLDevice` bridge |
| **`CUDA (.cu) -> PTX` (Zero-`nvcc` `sm_75`)** | ✅ Zero-`nvcc` `clang -x cuda` + Built-in Rust | ✅ Zero-`nvcc` Win Clang `nvptx64` + Built-in | ✅ Zero-`nvcc` Clang `nvptx64` + Built-in | ✅ Termux Clang `nvptx64` + Built-in Rust | ✅ Harmonybrew Clang `nvptx64` + Built-in | ✅ Built-in WASI Pure-Rust PTX64 (`0.07 ms`) |
| **`Mega-Batch + Prelink + gpu-daemon`** | ✅ `cuda` / `vulkan` / 4-way `ld -r` | ✅ **RTX 4090 `win-cuda` + Winsock** | ✅ **RTX 4090 `wsl2-cuda` (`2.25 ms`)** | ✅ `termux-vulkan` + NEON SIMD | ✅ `harmonyos-vulkan` + NEON/WASI | ✅ WASI `+simd128` (`3,746 TUs/s`) |

</details>
## 6. Capability & Credential Boundaries

| Tier | Credentials Needed | What You Can Do | Explicit Boundary |
| :--- | :--- | :--- | :--- |
| **Default (Zero-Secret)** | None (pure-Rust ad-hoc `codesign`) | Compile 14 languages for all 5 Apple OSes, ad-hoc sign, pack `.dmg`/`.pkg`/`.ipa`/`.tipa`/`.xcframework`, run 8-gate DMG & anti-stub verification | **Not** for App Store upload or direct install on stock non-jailbroken iPhones (re-sign via AltStore/SideStore/Tier 1 first) |
| **Optional Tier 1** | `.p12` (+ password or Windows Cert Store) + `.mobileprovision` | Formal Developer ID & Apple Distribution / Ad-Hoc / Development signing (`cert-sha1`), physical iPhone install, Gatekeeper-ready `.app`/`.dmg`/`.pkg` | No Apple Notary or TestFlight upload without Tier 2 |
| **Optional Tier 2** | App Store Connect `.p8` API key (`APPSTORE_*` aliases supported) | Pure-Rust `asc-jwt`, macOS notarization & stapling (`notary-submission-id`), zero-Keychain provisioning (`actions/provision`), concurrent TestFlight upload (`actions/upload-testflight`), unconditional secret shredding (`actions/cleanup-guard`) | Requires Apple Developer Program membership |

## 7. Documentation, Companion Repositories & License

- **[Complete Reference](docs/REFERENCE.md)** — Full inputs/outputs for all 14 Actions (`@v2`, `@v1` compatible), local `apple-cross` & pure-Rust `apple-cross-core` CLIs, 5 non-Mac host platforms (6 execution environments incl. `🏵️ HarmonyOS 7 PC & Phone` & dual-track `📱 iOS/iPadOS a-Shell`), multi-ecosystem builders, and TestFlight / Notarization / `cleanup-guard`.
- **[Engineering Notes & Artifact Ledger](docs/ENGINEERING-NOTES.md)** — Complete engineering findings archive, container runtime verification notes, HarmonyOS 7 & `📱 iOS/iPadOS a-Shell` dual-track audits, and full 25-entry (28 unique SHA-256) `.dmg` + iOS/watchOS/Audio SHA-256 artifact ledger.
- **[Changelog](CHANGELOG.md)** — Full bilingual release history (`v2.1.0` down to `v1.0.0`).

| Need | Recommended Repository | License |
| :--- | :--- | :---: |
| Zero-Mac 5-OS build, signing, notarization, packaging, 8-gate DMG/anti-stub verify & TestFlight upload | [**`ShintoKosei/apple-cross-action`**](https://github.com/ShintoKosei/apple-cross-action) (this repo) | `Apache-2.0` |
| Streamlined LLVM/Clang/LLD `wasm32-wasip1` toolchains for `📱 iOS/iPadOS a-Shell` & WASI | [**`ShintoKosei/llvm-apple-wasi`**](https://github.com/ShintoKosei/llvm-apple-wasi) | `Apache-2.0 WITH LLVM-exception` |
| Headless real iOS / macOS VM boot, live UI-tree/screenshot/audio E2E, or CocoaPods `xcodebuild` | [**`ShintoKosei/xcode-linux-arm-action`**](https://github.com/ShintoKosei/xcode-linux-arm-action) | `GPL-3.0-only` |

> **Compatibility & License**: Listed on GitHub Marketplace as **Apple Cross-Compile & DMG/IPA Packager (Linux)** (formerly `ShintoKosei/macos-cross-action`; `301` redirect, `macos-cross` CLI alias, and floating `@v1` legacy tag preserved alongside `@v2`). Zero npm dependencies (`runs.using: "node24"`), zero redistributed Apple proprietary binaries, powered by a unified pure-Rust + WASI core engine (`crates/apple-cross-core` `v2.1.0`). Licensed under [`Apache-2.0`](LICENSE) ([`NOTICE`](NOTICE) · [`SECURITY.md`](SECURITY.md)). Setting `accept-apple-sdk-license: "true"` confirms acceptance of the [Apple Xcode and Apple SDKs Agreement](https://www.apple.com/legal/sla/docs/xcode.pdf); `dist/post.mjs` and `actions/cleanup-guard` unconditionally wipe staged SDKs and signing secrets at teardown.
