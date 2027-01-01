# apple-cross-action

**零 Mac、零 Xcode、零密钥 —— 在 5 大非 Mac 宿主平台上完成五大 Apple 系统的编译、签名、打包、验签与 TestFlight 交付。**

[English](README.md) · **简体中文**

[![CI](https://img.shields.io/github/actions/workflow/status/ShintoKosei/apple-cross-action/ci.yml?branch=main&logo=githubactions&logoColor=white&label=CI)](https://github.com/ShintoKosei/apple-cross-action/actions/workflows/ci.yml) [![Rust Core](https://img.shields.io/github/actions/workflow/status/ShintoKosei/apple-cross-action/rust-core.yml?branch=main&logo=rust&logoColor=white&label=Rust%20Core)](https://github.com/ShintoKosei/apple-cross-action/actions/workflows/rust-core.yml)
[![GPU: NVIDIA CUDA](https://img.shields.io/badge/GPU-NVIDIA%20CUDA%20PTX64-76B900?logo=nvidia&logoColor=white)](docs/REFERENCE.md) [![GPU: Vulkan SPIR-V](https://img.shields.io/badge/GPU-Vulkan%20SPIR--V-AC162C?logo=vulkan&logoColor=white)](docs/REFERENCE.md)
[![Shaders: Apple Metal 3.1](https://img.shields.io/badge/Shaders-Apple%20Metal%203.1-1D1D1F?logo=apple&logoColor=white)](docs/REFERENCE.md) [![WASI: simd128](https://img.shields.io/badge/WASI-simd128-654FF0?logo=webassembly&logoColor=white)](https://github.com/ShintoKosei/llvm-apple-wasi)
[![Marketplace](https://img.shields.io/badge/Marketplace-apple--cross--action-2563EB?logo=githubactions&logoColor=white)](https://github.com/marketplace/actions/macos-cross-compile-dmg-packager-linux)
[![Release](https://img.shields.io/github/v/release/ShintoKosei/apple-cross-action?display_name=tag&logo=github&logoColor=white&label=Release)](https://github.com/ShintoKosei/apple-cross-action/releases) [![License: Apache-2.0](https://img.shields.io/badge/License-Apache--2.0-2563EB?logo=apache&logoColor=white)](LICENSE)

直接在 **Linux、Windows、Android、HarmonyOS、iPhone/iPad 系统或设备，以及 GitHub Actions** 上，将 **14 门语言** 代码编译、签名并打包为可安装的 **macOS（`.dmg`/`.pkg`）**、**iOS/iPadOS（`.ipa`/`.tipa`）** 及 **watchOS / tvOS / visionOS** 产物；默认无需苹果账号与证书即可开箱出包，按需填入 `.p12`/`.p8` 即可接入正式签名、公证与 TestFlight 上架。

> **5 大非 Mac 宿主平台**（共 6 种运行环境：`Linux` · `Windows（原生与 WSL2）` · `Android Termux` · `HarmonyOS 7` · `📱 iOS/iPadOS a-Shell`）× **五大 Apple 目标系统**（`macOS` · `iOS/iPadOS` · `watchOS` · `tvOS` · `visionOS`）× **14 门编程语言** —— 由纯 Rust 内核 **`apple-cross-core`** 驱动（`v2.1.0` / `@v2`，**`29` 项子命令**，**NVIDIA CUDA 与 Vulkan GPU 硬件加速**）。

## 一、核心管线与五宿主 × 五端矩阵

```mermaid
flowchart LR
    S["1. Setup 环境装配<br/>五端 SDK (schema=40)<br/>skip-sdk / Rust 内核"] --> B["2. 14 门语言 + GPU 构建<br/>CUDA/Vulkan Mega-Batch 与热守护<br/>Swift / ObjC / C / C++ / Rust / Zig..."]
    B --> P["3. GPU 预链接、签名与封包<br/>4 路一致 GPU ld -r + 8B 对齐<br/>纯 Rust codesign · .dmg / .ipa"]
    P --> V["4. 验签与交付<br/>8 门 DMG 与反桩 UI<br/>公证与 TestFlight<br/>cleanup-guard 粉碎"]
```

| 非 Mac 宿主平台（共 6 种运行环境） | 目标 Apple 系统（`schema=40`） | 核心工具链与运行亮点 | 权限需求 |
| :--- | :--- | :--- | :---: |
| **🐧 Linux（`x86_64` 与 `arm64`）** | 全部五端 + 模拟器 | 14 门语言全量能力：Swift 6.4+、LLVM `21->18`、Flutter、RN/Expo（ARM64 `hermesc`）、KMP（`x86_64`）、`.NET / Avalonia`、Godot、Unity、Electron | 零特权 |
| **🪟 Windows（原生 NTFS 与 WSL2）** | 全部五端 + 模拟器（`ReparsePoint == 0`） | **原生（`--native`）**：Win64 LLVM + Rust/PE `.exe` 垫片、Windows 证书库、虚拟 `.framework` 软链；**WSL2（`ext4`）**：完整 Linux 能力（Swift 6.4+、KMP、Flutter） | **免 UAC / 免开发者模式** |
| **🤖 Android Termux（`aarch64`）** | 全部五端 + 模拟器（冷合成 `17.6s`） | Termux LLVM 21 + Rust 驱动、Go `1.27+` CGO、Swift 6.4 叠层、C/Rust/Python/Expo *（缺 `aarch64` KMP）* | 免 Root 编译 |
| **🏵️ HarmonyOS 7 PC 与手机（`ohos-musl`）** | 全部五端 + 模拟器（冷 `30.1s` / 热 `0.02s`） | 动态 `musl` Rust（`35/35`）、Harmonybrew LLVM 23 + `ld64.lld`、五端 `SDL3`+`zlib` 实测打通；手机端自动回退 `wasmtime` WASI | 零 Root |
| **📱 iOS/iPadOS a-Shell（双轨模式）** | 全部五端 + 模拟器 | **轨道 A（App Store WASI）**：零 `fork` `clang-apple.wasm` + `ld64-lld.wasm`（`wasm` -> `wasmkit`）；**轨道 B（已越狱/原生）**：直调 `aarch64-apple-ios` Mach-O | 应用沙盒 / SSH |

- **全目标覆盖与 HomeView**：输出 `macOS`（`arm64`/`x86_64`/Universal2 `.app`/`.dmg`/Flat `.pkg`/`.clap`/`.vst3`/`.component`/独立 CLI `binary`）、`iOS`/`iPadOS`、`watchOS`、`tvOS`、`visionOS` 与多切片 `.xcframework`。产出的 iOS `27.2+` WidgetKit `.appex` 小组件与音视频包原生支持 **Apple HomeView**（无需额外独立 SDK）。
- **生产实证**：[`ShintoKosei/Opuix`](https://github.com/ShintoKosei/Opuix) 迁移至免费 `ubuntu-24.04` Runner 后，已签名原生 macOS `.dmg` 体积从 **`67.41 MiB`** 降至 **`10.89 MiB`**（实测 macOS `11.06 MiB` + iOS `12.12 MiB` `.ipa`），macOS CI 费用彻底归零。

## 二、真实开源全量兼容矩阵（`🍎 macOS .dmg` 与 `📱 iOS / 多端`）

### 🍎 macOS `.dmg` 全语言矩阵（**14 门语言 / 25 项真实开源矩阵条目 / 28 件独立 SHA-256 `.dmg` — 100% 全过 8 项免挂载深度门禁**）

以下全部 `.dmg` 均来自 **100% 真实上游开源仓库**，全部通过 8 项自动化免挂载深度门禁（`UDIF koly+mish+CRC-32`、`Info.plist` + 有效 `.icns`、`/Applications` 软链、8B Mach-O 对齐与零宿主路径泄漏、纯 Rust 深度 `codesign` + `macho-verify --strict-codesign --check-nested`、零断链软链与 NTFS `ReparsePoint == 0`、`0o755` 可执行权限）：

<details><summary><b>展开查看：14 门语言 / 25 项开源项目 / 28 件独立 SHA-256 macOS .dmg 完整验收表</b></summary>

| 语言与框架 | 真实开源项目 | 架构与体积 | 关键突破点 | 状态 |
| :--- | :--- | :---: | :--- | :---: |
| **🧡 Swift（SwiftPM）** | `SwiftFormat`（`nicklockwood/SwiftFormat`） | `Universal2` · `3.33 MiB` | `Swift 6.4.4` 编译 `194+1` 个纯 Swift 文件、官方 `.icns`、8/8 门禁全绿 | ✅ 已出包验签 |
| **💙 Objective-C（AppKit/Cocoa）** | `KnockKnock`（`objective-see/KnockKnock`） | `Universal2` · `3.05 MiB` | `54` 个 `.m` / `0` `.swift`、`-fobjc-arc -fmodules` + 上游 `libDumpBTM.a` | ✅ 已出包验签 |
| **⚙️ C / CMake** | `SDL3 Snake`（`libsdl-org/SDL` 3.4.22） | `Universal2` · `2.29 MiB` | 官方 `01-snake`（WSL2、HarmonyOS 7 与 `📱 iOS/iPadOS a-Shell` 三通）+ 纯 Rust `codesign` | ✅ 已出包验签 |
| **🎮 C++ / ObjC++ Metal** | `Dear ImGui Metal`（`ocornut/imgui`） | `Universal2` · `1.20 MiB` | 官方 `example_apple_metal` 链接 `AppKit`/`Metal`/`MetalKit`/`QuartzCore` | ✅ 已出包验签 |
| **🦀 Rust（Dioxus / Bevy / Tauri v2）** | `Dioxus TodoMVC` · `Bevy 2D` · `Tauri v2` | `Universal2` `3.79` / `34.09 MiB` · `arm64` `0.52 MiB` | Cargo 直接交叉编译 + `.icns` + 绕开 `xcode-script`，3/3 全过 8/8 门禁 | ✅ 已出包验签 |
| **⚡ Zig（`0.14` / `sokol-zig`）** | `ZLS`（`zigtools/zls`） · `PacmanZig`（`floooh`） | `Universal2` · `2.66 MiB` · `0.62 MiB` | 纯原生 Windows（`ReparsePoint == 0`）+ Mach-O 头部回收与 Metal 双端 `.dmg` | ✅ 已出包验签 |
| **🐹 Go CGO（AppKit/Metal）** | `Fyne Demo`（`fyne-io/fyne`） | `Universal2` · `22.86–23.21 MiB` | WSL2 与 Windows 原生双宿主构建（`-B none`、`ReparsePoint == 0`），2/2 过 8 门 | ✅ 已出包验签 |
| **💜 Kotlin/Native 2.5 与 CMP** | `Opuix Gallery`（`ShintoKosei/Opuix`） | `arm64` · `11.06 MiB` | 零 JVM Compose `1.13.0` + Skiko `0.150.2` Metal（生产已上线），8/8 门禁 | ✅ 已出包验签 |
| **☕ Java 21 `jlink`** | `LibGDX SuperJumper`（`libgdx`） | `arm64` · `34.80 MiB` | `24` 个上游 `.java` + Temurin JDK 21 `jlink`，**30 Mach-O** Windows 纯 Rust 深签 | ✅ 已出包验签 |
| **🟣 C# / .NET 11** | `Avalonia SimpleToDo`（`AvaloniaUI`） | `Universal2` · `52.17 MiB` | **18 个 Universal2 Mach-O** 全量纯 Rust 深签 + SIMD `UDZO`，8/8 门禁 | ✅ 已出包验签 |
| **🌐 TypeScript（Electron / Bun / nsh / H5）** | `Electron Quick Start` · `Bun Marked` · `nsh-miuix` · `2048` | `arm64` `118.25` / `67.90` / `20.18` / `0.65 MiB` | **14 Mach-O + 14 条框架软链完整**（`ReparsePoint == 0`），`__BUN` 零截断重签 | ✅ 已出包验签 |
| **🐍 Python 3.13** | `BeeWare Toga`（`beeware/toga`） | `Universal2` · `28.94 MiB` | 内嵌 `Python.framework 3.13`，**88 Mach-O** 全量纯 Rust 深签且 0 断链 | ✅ 已出包验签 |
| **🐦 Dart / Flutter 与 🤖 Godot 4** | `LocalSend` · `Dodge the Creeps` | `Universal2` · `22.12 MiB` · `58.19 MiB` | Universal2 Rust FFI + `flutter_assets`/`AssetManifest.bin` 与 Godot 4.4 Universal2 | ✅ 已出包验签 |
| **🕹️ Unity 与 LÖVE 2D** | `Daggerfall Unity` · `UltraStar Play` · `Mari0 (LÖVE)` | `50.49` / `218.27` / `13.44 MiB` | Win 原生与 WSL2 双通 8/8 门禁、零软链 ONNX `@rpath` 修复（`7` / `10` / `11` Mach-O） | ✅ 已出包验签 |

</details>

### 📱 iOS / watchOS / 音频插件五宿主真实开源项目矩阵

**状态图例**：**`🟢 已跑通`**（像素级目视确认真实界面与交互正常，0 崩溃） · **`✅ 已出包验签`**（编译、对齐、签名与结构门禁全通过） · **`⏳ 待接入`**（宿主机工具链接入排期中） · **`⚪ 上游受限`**（上游工具链暂不支持该宿主）

<details><summary><b>展开查看：17 项 iOS / watchOS / 专业音频插件五宿主完整兼容矩阵</b></summary>

| 开源项目 *（技术栈）* | 已核验产物 | 🐧 Linux | 🪟 Windows（原生与 WSL2） | 🤖 Android Termux | 🏵️ HarmonyOS 7 | 📱 iOS/iPadOS a-Shell |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: |
| **LocalSend** *（Flutter AOT + Rust FFI）* | `35.66 MiB` AOT `.ipa` · `56.24 MiB` JIT `.ipa` | 🟢 已跑通 | 🟢 已跑通<br/>*（WSL2；原生无 Swift）* | ✅ 已出包验签 | ⏳ 待接入 | ⚪ 上游受限<br/>无 WASI 链 |
| **Opuix** *（Compose Multiplatform）* | `11.06 MiB` `.dmg` · `12.12 MiB` `.ipa` | 🟢 已跑通 | 🟢 已跑通<br/>*（WSL2；原生无 KMP）* | ⚪ 上游受限<br/>无 ARM KMP | ⚪ 上游受限<br/>无 ARM KMP | ⚪ 上游受限<br/>无 WASI 链 |
| **PeopleInSpace** *（KMP + SwiftUI）* | `10.28 MiB` `.ipa` | 🟢 已跑通 | 🟢 已跑通<br/>*（WSL2；原生无 KMP）* | ⚪ 上游受限<br/>无 ARM KMP | ⚪ 上游受限<br/>无 ARM KMP | ⚪ 上游受限<br/>无 WASI 链 |
| **ExpoNavigation / Expo** *（RN 0.81.5 + 3 Tab + Hermes）* | `7.32 MiB` 3-Tab `.ipa` · `7.81 MiB` `.ipa` | 🟢 已跑通 | 🟢 已跑通<br/>*（原生 + WSL2）* | ✅ 已出包验签 | ⏳ 待接入 | ⏳ 待接入 |
| **Tauri v2 App** *（Rust + WebKit）* | `1.59 MiB` `.ipa` · `0.52 MiB` `.dmg` | 🟢 已跑通 | 🟢 已跑通<br/>*（WSL2）* | ⏳ 待接入 | ⏳ 待接入 | ⚪ 上游受限<br/>无 WASI 链 |
| **Dioxus TodoMVC** *（Rust + WKWebView）* | `1.60 MiB` `.ipa` · `3.79 MiB` `.dmg` | 🟢 已跑通 | 🟢 已跑通<br/>*（原生 + WSL2）* | ✅ 已出包验签 | ⏳ 待接入 | ⚪ 上游受限<br/>无 WASI 链 |
| **Godot 4 Demo** *（竖屏 Metal + 触控）* | `58.19 MiB` `.dmg` · `23.58 MiB` `.ipa` | 🟢 已跑通 | 🟢 已跑通<br/>*（WSL2）* | ⏳ 待接入 | ⏳ 待接入 | ⏳ 待接入 |
| **SDL3** *（C / CMake + Metal）* | `iOS / tvOS / visionOS .ipa` · `6-Slice .xcframework` · `2.29 MiB .dmg` | 🟢 已跑通 | 🟢 已跑通<br/>*（原生 + WSL2）* | 🟢 已跑通 | 🟢 已跑通 | 🟢 已跑通 |
| **Fyne** *（Go CGO）* | `.ipa` · `22.86–23.21 MiB` `.dmg` | 🟢 已跑通 | 🟢 已跑通<br/>*（原生 + WSL2）* | 🟢 已跑通 | ⏳ 待接入 | ⚪ 上游受限<br/>无 WASI 链 |
| **PacmanZig** *（Zig + Sokol Metal）* | `319 KB` `.ipa` · `649 KB` Universal2 `.dmg` | 🟢 已跑通 | 🟢 已跑通<br/>*（原生 + WSL2）* | ⏳ 待接入 | ⏳ 待接入 | ⏳ 待接入 |
| **VLCPlayer** *（真 `MobileVLCKit 3.7.5` `36.83 MiB`）* | `16.46 MiB` `.ipa`（`libvlc 3.0.24`） | 🟢 已跑通 | 🟢 已跑通<br/>*（原生 + WSL2）* | ⏳ 待接入 | ⏳ 待接入 | ⏳ 待接入 |
| **Game 2048** *（`package-miniapp` `WKWebView`）* | `712 KB` `.ipa` · `687 KB` `.dmg` · AltStore JSON | 🟢 已跑通 | 🟢 已跑通<br/>*（原生 + WSL2）* | ⏳ 待接入 | ⏳ 待接入 | ⏳ 待接入 |
| **Unity 6000 Trampoline** *（真 `228.5 MiB` Runtime + IL2CPP）* | `15.19 MiB` `.ipa`（`42.90 MiB` `UnityFramework`） | ✅ 已出包验签 | ✅ 已出包验签<br/>*（WSL2）* | ⏳ 待接入 | ⏳ 待接入 | ⏳ 待接入 |
| **Bevy Mobile / 2D** *（Rust + wgpu Metal）* | `34.09 MiB` `.dmg` · `23.79 MiB` `.ipa` | ✅ 已出包验签 | ✅ 已出包验签<br/>*（WSL2）* | ⏳ 待接入 | ⏳ 待接入 | ⚪ 上游受限<br/>无 WASI 链 |
| **Element X** *（Swift 6 / 27 SPM）* | `120.51 MiB` `.ipa`（5 FW + 2 `.appex`） | ✅ 已出包验签 | ✅ 已出包验签<br/>*（WSL2；原生无 Swift）* | ⏳ 待接入 | ⏳ 待接入 | ⚪ 上游受限<br/>无 WASI 链 |
| **WatchNotes** *（watchOS 10 SwiftUI）* | `3.10 MiB` watchOS `.ipa`（`Assets.car`） | ✅ 已出包验签 | ✅ 已出包验签<br/>*（WSL2）* | ⏳ 待接入 | ⏳ 待接入 | ⚪ 上游受限<br/>无 WASI 链 |
| **ClapSawDemo 与 DISTRHO/DPF** *（Universal2 专业音频）* | `90 KB` `.clap` · `62 KB` `.vst3` · `49 KB` `.component` `.pkg` | ✅ 已出包验签 | ✅ 已出包验签<br/>*（WSL2）* | ⏳ 待接入 | ⏳ 待接入 | ⏳ 待接入 |

</details>

> **实测口径**：`🟢 已跑通` 代表已在 ARM64 iOS `27.2.1` 环境完成冷启、真实界面渲染与交互验证（`0` 崩溃），容器测试环境细节与完整产物 SHA-256 台账统一归档于 [docs/ENGINEERING-NOTES.md](docs/ENGINEERING-NOTES.md)；正式上架前请在实体 iPhone 使用证书签名冒烟。

## 三、快速上手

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
          platform: ios          # 或设为 "macos" 直出并行 zlib-rs SIMD UDZO .dmg
          create-tipa: "true"
```

```bash
# 本机统一 CLI（Linux、Windows/WSL2、Android Termux、HarmonyOS 7）：
./bin/apple-cross doctor
./bin/apple-cross setup --accept-apple-sdk-license --enable-ios --install-swift
eval "$(./bin/apple-cross env)"
./bin/apple-cross package-ipa --app-name MyApp --bundle-id com.example.myapp --arm64-binary build/MyApp
# 纯原生 Windows PowerShell（零 WSL2、免 UAC、NTFS ReparsePoint == 0）：
#   .\bin\apple-cross.ps1 --native setup --accept-apple-sdk-license --enable-ios
```

<details><summary><b>可选第二层工作流：自动签发 -> Flutter iOS 构建 -> 反桩真 UI 校验 -> 直传 TestFlight + 密钥粉碎</b></summary>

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

## 四、Action 可用参数一览（`@v2`）

全部 14 个 Action 统一基于零 npm 依赖 `node24` 运行时（`@v1` 继续保留兼容 `v1.8.x`），完整输入、输出与环境变量详见[全量参考手册](docs/REFERENCE.md)：

<details><summary><b>展开查看：全部 14 个 @v2 Action 核心参数与默认值速查表</b></summary>

| Action 分组 | 核心可用参数与默认值 | 作用说明 |
| :--- | :--- | :--- |
| **`actions/setup@v2`**（及根 `@v2`） | `accept-apple-sdk-license`（`"false"`）、`skip-sdk`（`"false"`）、`sdk-mode`（`"full"` \| `"minimal-stubs"`）、`sdk-cache-dir`、`sdk-major-version`（自动最新）、`deployment-target`（`"13.0"`）、`enable-ios`（`"false"`）、`enable-watchos` / `enable-tvos` / `enable-visionos` / `enable-all-apple-sdks`、`install-swift` / `swift-version`、`brew-deps`、`mirror-profile`（`"auto"` \| `"cn"`） | 装配并缓存五端 SDK（`schema=40`）或 `<1s` 免 CDN 路径、纯 Rust 核心、LLVM/Swift/Go/Zig 包装器与 Homebrew 依赖瓶 |
| **`actions/package@v2`**（macOS） | `app-name`、`bundle-id`、`version`（`"1.0.0"`）、`bundle-type`（`"app"` \| `"plugin"` \| `"framework"` \| `"binary"`）、`arm64-binary` / `x64-binary` / `universal`（`"false"`）、`app-bundle`、`icon-path`、`info-plist-extra`、`codesign-identity`（`"adhoc"`）、`p12-base64` / `p12-password` / `cert-sha1` / `windows-cert-thumbprint`、`entitlements-path`、`build-dmg`（`"true"`）、`build-pkg`、`build-xcframework`、`channels`（如 `"app-store,developer-id"`）、`notarize` / `notary-submission-id` | 剥离、对齐、签名、公证并打包 macOS `.app`、`.dmg`、Flat `.pkg`、`.clap`/`.vst3`/`.component`、`.xcframework.zip`、`.dSYM.zip`、CLI `binary` 与 Homebrew Cask |
| **`actions/package-ipa@v2`**（iOS） | `app-name`、`bundle-id`、`min-ios-version`（`"16.0"`）、`arm64-binary` / `app-bundle`、`icon-path`（自动生成不透明 RGB `@2x`/`@3x` 与 `CFBundleIcons`）、`info-plist-extra`、`allow-local-networking`（`"false"`）、`scene-delegate-class`、`resources-dir` / `frameworks-dir`、`codesign-identity`（`"adhoc"`）、`p12-*` / `cert-sha1` / `mobileprovision-*` / `entitlements-path` / `preserve-raw-entitlements`、`package-format`（`"ipa"` \| `"tipa"` \| `"both"`） | 组装、8B `stroff` 对齐、注入全尺寸不透明桌面图标与 Scene 桥接、自底向上签名并输出 `.ipa` / `.tipa` |
| **生态构建器**（`build-xcodeproj`、`build-flutter-ios`、`build-rn-ios`、`build-unity-apple`、`setup-kotlin-native`、`package-miniapp`） | `project-path` / `project-dir`、`platform`（`"ios"` \| `"macos"` \| `"watchos"` \| `"tvos"` \| `"visionos"`）、`build-mode`（`"release"` \| `"profile"` \| `"debug"`）、`ios-gen-snapshot`、`allow-hermesc-source-build`（`"true"`）、`create-tipa`、`use-pch`（`"true"`）、`kotlin-version`（`"2.5.0"`）、`engine`（`"webview"` \| `"finclip"` *（自备商用 SDK）* \| `"uniapp"`） | 零 Mac 端到端构建 SwiftUI/SwiftPM、Flutter（AOT 与 Debug JIT）、RN/Expo（Hermes `.hbc`）、Unity、KMP 与小程序 |
| **验签、直传与粉碎**（`verify`、`provision`、`upload-testflight`、`cleanup-guard`） | `path`、`arches`、`require-signed`（`"true"`）、`require-authentic-ui`（`"false"`）、`ui-stack`；`bundle-id`、`profile-type`（`"IOS_APP_STORE"`）、`app-store-connect-key-id` / `issuer-id` / `private-key`；`artifact-path`、`auto-build-number`、`testflight-groups`、`whats-new`；`secret-paths`、`transient-dirs`、`shred-passes`（`"1"`） | 免 SDK 结构与反桩真 UI 校验、免钥匙串 ASC 自动签发、并发分片直传 TestFlight 以及 `node24` 无条件密钥覆写粉碎 |

</details>

## 五、🦀 纯 Rust 核心、GPU Mega-Batch 编译器、Mach-O 预链接器与着色器矩阵

`crates/apple-cross-core` 是**零 C 构建依赖、零外部 FFI crate** 的 5 成员纯 Rust 微工作区（`edition = "2024"`、**`rustc >= 1.85.0`** MSRV），内置免 `nvcc` **2-Dispatch `Mega-Batch` GPU 编译器**（完整 `CType::FnPtr` 函数指针代数、`float`/`double`/`CGFloat`、非脆弱 ObjC 类，**3.3 万行 `google/gumbo-parser` 100% 纯 GPU 零回退通过**）、**4 路逐字节一致 GPU 并行 Mach-O `ld -r` 预链接器（`gpu-prelink`）**、**常驻热显存守护进程（`gpu-daemon`，`256 MiB` 内存 `.o` 缓存）** 及 **6 链路全平台着色器/CUDA 编译器**（`is_authentic_air` 防空壳守卫）：

```bash
# 1. 三目标构建：本机原生（Linux / Win 原生与 WSL2 / Termux / HarmonyOS 7）· WASI (+simd128, a-Shell) · iOS 原生 Mach-O
cargo build --release --manifest-path crates/apple-cross-core/Cargo.toml
RUSTFLAGS="-C target-feature=+simd128" cargo build --release --target wasm32-wasip1 --manifest-path crates/apple-cross-core/Cargo.toml
cargo build --release --target aarch64-apple-ios --manifest-path crates/apple-cross-core/Cargo.toml

# 2. 运行 56 项工作区单测、整项目开/关 GPU 对照构建、常驻热显存守护进程与 6 链路着色器自检
cargo test --workspace --release --locked --manifest-path crates/apple-cross-core/Cargo.toml
./crates/apple-cross-core/target/release/apple-cross-core gpu-build-project --spec project.json --ab-compare
./crates/apple-cross-core/target/release/apple-cross-core gpu-daemon start --gpu-backend auto
./crates/apple-cross-core/target/release/apple-cross-core shader-matrix --run-self-test
```

- **发版门禁快照（`v2.1.0`）**：5 成员工作区共 **`29` 项子命令**（新增 `gpu-mega-compile`、`gpu-prelink`、`gpu-build-project`、`gpu-daemon`、`shader-compile`、`shader-matrix` 及 `compile_commands.json` 直读；**Rust `56 passed, 0 failed, 0 clippy warnings`**，`wasm32-wasip1` `+simd128` **`3.13 MiB`（`3,278,358 B`）**，双端 `pytest` **`359 passed, 0 failed`**，NTFS `ReparsePoint == 0`）。

### ⚡ 整项目 GPU 关闭 vs GPU 开启构建速度对比（物理 NVIDIA RTX 4090 双端实测）

| 真实工程 / 构建管线阶段 | 关闭加速基线（GPU OFF） | 无独显 CPU SIMD / 多核 | 物理 **RTX 4090** 开启加速（`cuda` / `vulkan`） | 实测加速比 |
| :--- | :---: | :---: | :--- | :---: |
| **整项目 `.c → .dmg`（`Gumbo` 与 `128-TU`）** | `560.95 ms`（128-TU `~4.8s`） | `80.9 ms`（128-TU `6.78 ms`） | **`wsl2-cuda` `93.87 ms`**（编译 `50.93 ms`，`10.16x`）· **`win-cuda` 128-TU `6.54 ms`（`19,569 TUs/s`）** | **🚀 `5.98x`–`730x`** |
| **`gpu-daemon` 增量重编与 `Makefile` 逐文件** | `1,723–2,326 ms`（11× 冷启） | `152.9–511.0 ms`（11× CPU） | **`wsl2-cuda` 改 1 行重编 `2.25 ms`**（端到端 `5.78 ms`）· 11× 串行 **`24.36 ms`**（`win-cuda` `419.3 ms`） | **🚀 `20.8x`–`70.8x`** |
| **GPU Mach-O `ld -r` 预链接与 `Auto-Multi-PCH`** | `SDL3` `6.10s` · `48-TU` `20.1s` | `SDL3` `4.19s`（`258/262` PCH） | **双端 4 路逐字节一致**（`cpu == cuda == vk == daemon`），`3,390` 重定位 **`7.83 ms`**、`109K` 重定位 `17.6 ms` | **🚀 `1.46x`–`9.78x`** |
| **L1 4 MiB DFA + 32 MiB `codesign` 与封包** | `Bevy` `2,163 ms`（21 进程 `879 ms`） | `Bevy` `883 ms`（DMG `108.9 ms`） | **RTX 4090 `win-cuda` DFA `1.55 ms`（`2,588 MB/s`，`2.72x` CPU）** · 热态 SHA-256 **`5,210 MB/s`** | **🚀 `2.45x`–`3.19x`** |
| **8-SDK 全家桶冷合成与 Swift DAG 拓扑扫描** | `2m 31s`（`2 GiB` 爆盘） | `.sdk-shared-pool/` **`10.26s`** | **仅占 `964 MiB`（省 `75%`）** · **RTX 4090 `win-cuda` 128 文件 Swift DAG `0.36 ms`**（`wsl2-cuda` `0.67 ms`） | **🚀 `20x`–`25x`** |

<details><summary><b>展开查看：独立全平台 GPU 与着色器编译能力矩阵（Linux · Windows Native · WSL2 · Android · HarmonyOS · iOS）</b></summary>

| 着色器 / GPU 编译链路 | 🐧 Linux (`x86_64`/`arm64`) | 🪟 Windows Native (`MSVC`) | 🐧 WSL2 (`GPU-PV`) | 🤖 Android (`Termux`) | 🏵️ HarmonyOS 7 (`musl`) | 📱 iOS/iPadOS (`a-Shell` WASI / 原生) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **`GLSL -> SPIR-V` (`0x07230203`)** | ✅ 内置纯 Rust + `glslc` + **Vulkan 实跑** | ✅ 内置纯 Rust + `glslc` + **`win-vulkan` 实跑** | ✅ 内置纯 Rust + `glslc` + Vulkan | ✅ 内置纯 Rust + `libvulkan.so` 实跑 | ✅ 内置纯 Rust + `libvulkan.so` 实跑 | ✅ 内置 WASI 纯 Rust（`0.80 ms` 零子进程） |
| **`HLSL -> SPIR-V` (`[numthreads]` CS 6.0)** | ✅ 内置纯 Rust + `dxc` + **Vulkan 实跑** | ✅ 内置纯 Rust + `dxc` + **`win-vulkan` 实跑** | ✅ 内置纯 Rust + `dxc` + Vulkan | ✅ 内置纯 Rust + `libvulkan.so` 实跑 | ✅ 内置纯 Rust + `libvulkan.so` 实跑 | ✅ 内置 WASI 纯 Rust（`0.04 ms` 零子进程） |
| **`SPIR-V -> MSL`（Apple Metal 3.1 `.metal`）** | ✅ 内置纯 Rust SSA 反编译 + `spirv-cross` | ✅ 内置纯 Rust SSA 反编译 + `spirv-cross` | ✅ 内置纯 Rust SSA 反编译 + `spirv-cross` | ✅ 内置纯 Rust Metal 3.1 生成器 | ✅ 内置纯 Rust Metal 3.1 生成器 | ✅ 内置 WASI 纯 Rust（`0.10 ms` 零子进程） |
| **`MSL -> AIR`（Darwin `0x0B17C0DE` `.air`）** | ✅ `llvm-as` `air64` 位码（`2.2 KB`）+ 内置 | ✅ 自动探测官方 `metal.exe` + `llvm-as` `air64` | ✅ 跨 `/mnt/c` 调 `metal.exe` + `llvm-as` `air64` | ✅ Termux `llvm-as` `air64` + 内置位码 | ✅ Harmonybrew `llvm-as` `air64` + 内置 | ✅ 内置 WASI 纯 Rust `0x0B17C0DE` 位码合成 |
| **`AIR -> metallib`（Apple `MTLB` `.metallib`）** | ✅ 内置纯 Rust `MTLB` 封包器（含 `SHA-256`） | ✅ 自动探测 `metallib.exe` + 内置 `MTLB` 封包 | ✅ 跨 `/mnt/c` `metallib.exe` + 内置 `MTLB` | ✅ 内置纯 Rust `MTLB` 封包 + 运行时桥接 | ✅ 内置纯 Rust `MTLB` 封包 + 运行时桥接 | ✅ 内置 WASI `MTLB` 封包 + `MTLDevice` 桥接 |
| **`CUDA (.cu) -> PTX`（免 `nvcc` `sm_75`）** | ✅ 免 `nvcc` `clang -x cuda` + 内置纯 Rust | ✅ 免 `nvcc` Win Clang `nvptx64` + 内置纯 Rust | ✅ 免 `nvcc` Clang `nvptx64` + 内置纯 Rust | ✅ Termux Clang `nvptx64` + 内置纯 Rust | ✅ Harmonybrew Clang `nvptx64` + 内置纯 Rust | ✅ 内置 WASI 纯 Rust PTX64 生成（`0.07 ms`） |
| **`Mega-Batch + Prelink + gpu-daemon`** | ✅ `cuda` / `vulkan` / 4 路 `ld -r` | ✅ **RTX 4090 `win-cuda` + Winsock** | ✅ **RTX 4090 `wsl2-cuda`（`2.25 ms`）** | ✅ `termux-vulkan` + NEON SIMD | ✅ `harmonyos-vulkan` + NEON/WASI | ✅ WASI `+simd128`（`3,746 TUs/s`） |

</details>
## 六、三层能力与凭据边界声明

| 能力层级 | 所需凭据 | 支持能力 | 明确边界 |
| :--- | :--- | :--- | :--- |
| **默认层级（零密钥）** | 无（纯 Rust `codesign` 自签名） | 14 门语言五端编译、自签名、打包 `.dmg`/`.pkg`/`.ipa`/`.tipa`/`.xcframework`、8 门 DMG 与反桩真 UI 校验 | **不可**直接上传 App Store 或直装未越狱实体 iPhone（需经 AltStore/SideStore 或第一层重签） |
| **可选第一层（证书签名）** | `.p12`（密码或 Windows 证书库）+ `.mobileprovision` | 正式 Developer ID 与 Apple Distribution / Ad-Hoc / Development 签名（`cert-sha1`）、实体 iPhone 安装、Gatekeeper 就绪 `.app`/`.dmg`/`.pkg` | 不含云端公证与 TestFlight 直传（需叠加第二层） |
| **可选第二层（ASC `.p8` API）** | App Store Connect API `.p8` 密钥（兼容 `APPSTORE_*` 别名） | 纯 Rust `asc-jwt`、macOS 公证与装订（`notary-submission-id`）、免钥匙串自动签发描述文件（`actions/provision`）、并发直传 TestFlight（`actions/upload-testflight`）、无条件密钥粉碎（`actions/cleanup-guard`） | 需具备有效 Apple Developer Program 会员资格 |

## 七、完整文档、姊妹仓与开源许可

- **[全量参考手册](docs/REFERENCE.md)** — 全部 14 个 Action（`@v2`，兼容 `@v1`）输入输出、`apple-cross` 与纯 Rust `apple-cross-core` CLI、5 大非 Mac 宿主平台（含 Windows 原生与 WSL2 双轨共 6 种运行环境，覆盖 `🏵️ HarmonyOS 7 PC 与手机` 与双轨 `📱 iOS/iPadOS a-Shell`）、多生态构建与 TestFlight / 公证 / `cleanup-guard`。
- **[工程发现与实测台账](docs/ENGINEERING-NOTES.md)** — 全量工程发现归档、容器运行环境边界说明、HarmonyOS 7 与 `📱 iOS/iPadOS a-Shell` 双轨实机审计及完整 25 项（28 件独立 SHA-256）`.dmg` 与 iOS/watchOS/音频产物 SHA-256 台账。
- **[版本更新日志](CHANGELOG.md)** — 完整中英双语发布历史（`v2.1.0` 至 `v1.0.0`）。

| 场景需求 | 推荐仓库 | 许可证 |
| :--- | :--- | :---: |
| 零 Mac 五端编译、签名、公证、全格式打包、8 门 DMG/反桩校验与 TestFlight 直传 | [**`ShintoKosei/apple-cross-action`**](https://github.com/ShintoKosei/apple-cross-action)（本仓） | `Apache-2.0` |
| 面向 `📱 iOS/iPadOS a-Shell` 与 WASI 的精简 LLVM/Clang/LLD `wasm32-wasip1` 工具链 | [**`ShintoKosei/llvm-apple-wasi`**](https://github.com/ShintoKosei/llvm-apple-wasi) | `Apache-2.0 WITH LLVM-exception` |
| 无头真 iOS / macOS 虚拟机启动、实时 UI 树/截屏/音频 E2E 或 CocoaPods `xcodebuild` | [**`ShintoKosei/xcode-linux-arm-action`**](https://github.com/ShintoKosei/xcode-linux-arm-action) | `GPL-3.0-only` |

> **兼容性与开源许可**：GitHub Marketplace 注册名称为 **Apple Cross-Compile & DMG/IPA Packager (Linux)**（原名 `ShintoKosei/macos-cross-action`，永久 `301` 重定向、`macos-cross` CLI 与 `@v1` 浮动标签与 `@v2` 同步保留可用）。零 npm 依赖（`runs.using: "node24"`）、零苹果专有二进制再分发，统一由纯 Rust + WASI 核心引擎（`crates/apple-cross-core` `v2.1.0`）驱动。本项目基于 [`Apache-2.0`](LICENSE) 协议开源（[`NOTICE`](NOTICE) · [`SECURITY.md`](SECURITY.md)）。设置 `accept-apple-sdk-license: "true"` 即表示确认接受 [Apple Xcode and Apple SDKs Agreement](https://www.apple.com/legal/sla/docs/xcode.pdf)；任务结束时 `dist/post.mjs` 与 `actions/cleanup-guard` 会无条件擦除临时 SDK 与全部签名密钥。
