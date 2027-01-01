# Complete Reference: Actions, CLI, Five Hosts, Ecosystems & Production Delivery

[Back to README](../README.md) · [简体中文 README](../README.zh-CN.md) · [Engineering Notes & Artifact Ledger](ENGINEERING-NOTES.md) · [Changelog](../CHANGELOG.md)

This single reference covers every GitHub Action entrypoint (root `action.yml` + 13 sub-actions under `actions/`, floating tag `@v2` with `@v1` retained for compatibility), local CLI (`apple-cross` / `macos-cross`) and pure-Rust `apple-cross-core` subcommands, all **5 non-Mac host platforms (6 execution environments including Windows Native & WSL2)**: `Linux`, `Windows (Native NTFS & WSL2)`, `Android Termux`, `HarmonyOS 7 PC & Phone`, and dual-track `📱 iOS/iPadOS a-Shell`, multi-ecosystem zero-Mac build flows, and optional Tier 1/Tier 2 production signing, provisioning, notarization, TestFlight upload, and unconditional secret shredding.

---

## 1. GitHub Actions Overview (14 Actions Total, `@v2`)

All actions run on **`runs.using: "node24"`** with **zero npm dependencies** and unconditional teardown scrubbing (`dist/post.mjs` or `dist/cleanup-post.mjs`). Floating tag **`@v2`** targets `v2.0.0+` (`@v1` remains available for `v1.8.x` compatibility).

| Action Entrypoint | Role |
| --- | --- |
| `ShintoKosei/apple-cross-action@v2` | All-in-one root action: `setup` -> optional `build-command` -> optional `package` (`action.yml`) |
| `ShintoKosei/apple-cross-action/actions/setup@v2` | Stage 5-OS Apple SDK (`schema=40` / `skip-sdk` / `minimal-stubs`), Rust `apple-cross-core`, LLVM/Swift/Go/Zig wrappers, `rcodesign`, `nsh`, `brew-deps` |
| `ShintoKosei/apple-cross-action/actions/setup-kotlin-native@v2` | Linux `x86_64` Kotlin/Native bytecode overlay (`LINUX_X64`, Kotlin `2.5.0` / CMP `1.13.0`) |
| `ShintoKosei/apple-cross-action/actions/build-xcodeproj@v2` | Zero-secret pure SwiftUI `.xcodeproj` / `.xcworkspace` / `Package.swift` direct compiler -> `.ipa`/`.tipa`/`.dmg` |
| `ShintoKosei/apple-cross-action/actions/build-flutter-ios@v2` | Zero-Mac Flutter iOS compiler (Release/Profile AOT or Debug JIT, SwiftPM, podspec, Cargokit Rust FFI, federated Dart registrant & fonts) -> `.ipa` |
| `ShintoKosei/apple-cross-action/actions/build-rn-ios@v2` | Zero-Mac React Native / Expo iOS compiler (Metro/Expo + Hermes `.hbc` + `React-Core-prebuilt` XCFrameworks + `RCTAppDelegate` + icon font aliases) -> `.ipa` |
| `ShintoKosei/apple-cross-action/actions/build-unity-apple@v2` | Zero-Mac Unity `StandaloneOSX` (`.app` -> Hardened Runtime `.dmg`) & `Unity-iPhone` IL2CPP export -> `.ipa` |
| `ShintoKosei/apple-cross-action/actions/package@v2` | Package, strip, sign, notarize, and verify macOS `.app`, plugins (`.vst3`/`.clap`/`.component`), `.framework`, standalone CLI `binary`, `UDZO` `.dmg`, Flat `.pkg`, `.xcframework.zip`, `.dSYM.zip`, Homebrew Cask/Formula, and `.app.tar.gz` updaters |
| `ShintoKosei/apple-cross-action/actions/package-ipa@v2` | Assemble, strip, align, stage opaque RGB SpringBoard icons (`CFBundleIcons`), bottom-up sign, and verify iOS `.ipa` / `.tipa` + AltStore/SideStore JSON |
| `ShintoKosei/apple-cross-action/actions/package-miniapp@v2` | Package H5/WebView, FinClip (`FinApplet.xcframework`, bring-your-own commercial SDK), or DCloud `uni-app` offline SDK -> `.ipa`/`.tipa` & optional `.dmg` |
| `ShintoKosei/apple-cross-action/actions/provision@v2` | Zero-Keychain App Store Connect API v1 provisioning profile fetch/create & entitlement whitelist alignment |
| `ShintoKosei/apple-cross-action/actions/upload-testflight@v2` | Pure-HTTPS concurrent chunked App Store Connect `v1/buildUploads` + `v1/buildUploadFiles` uploader for iOS `.ipa` & macOS `.pkg` |
| `ShintoKosei/apple-cross-action/actions/verify@v2` | Zero-SDK structural, Mach-O, `stroff % 8 == 0`, `@rpath`, Entitlements, Anti-Stub Authentic UI, `.dmg`, `.pkg`, and `.xcframework` verifier |
| `ShintoKosei/apple-cross-action/actions/cleanup-guard@v2` | Zero-dep `node24` unconditional secret overwrite-shredder (`.p12`/`.p8`/`.mobileprovision`/`.key`/`.pem`/`.pass`) & transient dir cleaner (`post-if: "always()"`) |

---

## 2. Inputs, Outputs & Environment Controls

### 2.1 Root Action (`action.yml`) & `actions/setup@v2`

| Input | Default | Description |
| --- | --- | --- |
| `accept-apple-sdk-license` | `"false"` | Fail-closed confirmation of the Apple Xcode and Apple SDKs Agreement before downloading Apple CLT SDK components. |
| `skip-sdk` | `"false"` | `<1s` fast path bypassing Apple SDK staging for sign/package/verify-only jobs (zero Apple CDN fetch; license gate exempt when no Apple download occurs). |
| `sdk-mode` | `"full"` | `"full"` (Apple CLT `MacOSX.sdk` + 5-OS synthesis) or `"minimal-stubs"` (Clean-Room zero-CDN minimal symbol stubs for fast offline/CI checks). |
| `sdk-archive-url` / `sdk-archive-sha256` | `""` | Optional HTTPS URL (and pinned SHA-256) to a user-provided `.tar.gz`/`.tar.xz`/`.tar.zst` macOS SDK archive (still enforces license gate). |
| `local-sdk-path` / `sdk-cache-dir` | `""` | Pre-staged local `MacOSX*.sdk` directory or persistent cache directory (`sdk-v2/` namespaced) for cross-job reuse. |
| `sdk-major-version` / `deployment-target` | `""` (resolves to `"latest-universal"`) / `"13.0"` | Apple Software Update CLT selector and `MACOSX_DEPLOYMENT_TARGET` (raised to `14.0` when `install-nsh: "true"` or `nsh.json` is detected). |
| `enable-ios` / `ios-deployment-target` | `"false"` / `"16.0"` | Synthesize zero-Xcode `iPhoneOS.sdk` & `iPhoneSimulator.sdk` (`schema=40`) and export `ios-arm64-*` toolchains. |
| `enable-watchos` / `enable-tvos` / `enable-visionos` / `enable-all-apple-sdks` | `"false"` | Synthesize `WatchOS` (`10.0`), `AppleTVOS` (`17.0`), `XROS` (`2.0`) + Simulators (or all 5 OS families in one step). Generated iOS `27.2+` WidgetKit `.appex` extensions and audio/video bundles natively support **Apple HomeView** with zero additional SDK required. |
| `mirror-profile` / `brew-deps` | `"auto"` / `""` | `"auto"` or `"cn"` mirrors; comma-separated Homebrew Core formulas staged from GHCR macOS bottles (`BREW_SYSROOT_{ARM64,X86_64}`). |
| `install-swift` / `swift-version` | `"false"` / `""` | Install matching `swift.org` toolchain + Darwin SDK bundle (`swift-version` auto-inferred from SDK `.swiftinterface` when omitted). |
| `install-nsh` / `nsh-version` / `install-codesign-shim` / `work-dir` | `"false"` / `""` / `"true"` / `""` | Optional Native Shell (`nsh.dev`), cross-platform `codesign` shim, and auto-scrubbed working directory. |

- **Setup Outputs**: `sdk-path`, `clang-rt-path`, `cmake-toolchain-{arm64,x64,ios-arm64}`, `meson-cross-{arm64,x64,ios-arm64}`, `rcodesign-path`, `dmg-path`, `nsh-path`, `codesign-shim-path`, `ios-sdk-path`, `ios-simulator-sdk-path`, `clang-rt-ios-path`, `watchos-sdk-path`, `tvos-sdk-path`, `visionos-sdk-path`.
- **Key Environment Exports & Controls**:
  - `ZIG_MACOS_SDK_ARGS` / `ZIG_IOS_SDK_ARGS` (legacy glued form) and `ZIG_CC_MACOS_SDK_ARGS` / `ZIG_CC_IOS_SDK_ARGS` (space-separated `-iframework <dir> -F <dir> -L <dir>` for Zig `0.14` `zig cc`).
  - `APPLE_CROSS_AUTO_PCH=0`: Disable Wave-0 Automatic Multi-PCH header closure clustering (enabled by default).
  - `APPLE_CROSS_FLAT_SDK=1`: Force zero-symlink flattened SDK materialization (default on Windows NTFS).
  - `APPLE_CROSS_SYNTH_WORKERS=<N>`: Override multi-SDK synthesis worker count.
  - `APPLE_CROSS_HARMONYOS=1` / `APPLE_CROSS_ASHELL=1` / `ASHELL_WASI_ENGINE=wasmkit` / `APPLE_CROSS_HOST_OVERRIDE=<host>`: Explicit host/runtime controls for HarmonyOS 7 and iOS/iPadOS `a-Shell`.

### 2.2 `actions/package@v2` (macOS `.app`, Plugins, CLI `binary`, `.dmg`, `.pkg`, `.xcframework`)

| Input | Default | Description |
| --- | --- | --- |
| `app-name` / `bundle-id` / `version` / `short-version` / `min-macos-version` | required / `"1.0.0"` / `""` / `"13.0"` | Display/bundle name, `CFBundleIdentifier`, versions, and `LSMinimumSystemVersion`. |
| `bundle-type` / `bundle-extension` | `"app"` / `""` | `"app"` (`.app`), `"plugin"` (`.vst3`/`.clap`/`.component`/`.plugin`/`.driver`/`.bundle`), `"framework"` (`.framework`), or **`"binary"`** (standalone signed CLI Mach-O). |
| `arm64-binary` / `x64-binary` / `universal` / `app-bundle` | `""` / `""` / `"false"` / `""` | Native binaries (split thin `.dmg` default; `universal: "true"` merges via `llvm-lipo`) or pre-built `.app` (Electron 4-Helper auto-detection + virtual `0o120777` `.framework` symlinks, Unity, Godot 4, Avalonia). |
| `jvm-jars-dir` / `main-class` / `main-jar` / `jdk-version` / `jdk-modules` / `jvm-options` / `jvm-arch` | `""` / `"21"` / `"arm64"` | Self-contained `jlink` Temurin macOS JDK bundle + native `JLI_Launch` Mach-O launcher (zero-symlink on NTFS). |
| `icon-path` / `info-plist-path` / `info-plist-extra` / `resources-dir` / `frameworks-dir` | `""` | `.png`/`.icns` (automatically populates `CFBundleIconFile = "AppIcon"` when missing), custom `Info.plist`, extra JSON or `KEY=VALUE` lines, resources, and frameworks. |
| `strip-symbols` / `extract-dsym` / `check-linkage` | `"true"` / `"false"` / `"true"` | `llvm-strip -x`, pre-strip `.dSYM.zip` extraction, headerpad reclamation (Zig `x86_64`), and post-sign linkage & alignment audit. |
| `codesign-identity` / `p12-file` / `p12-base64` / `p12-password` / `cert-sha1` / `windows-cert-thumbprint` / `entitlements-path` | `"adhoc"` / `""` | Zero-secret pure-Rust `codesign` (default `adhoc`) or `.p12` / Windows `CurrentUser\My` formal signing (`cert-sha1` selects an identity from multi-identity `.p12`). |
| `notarize` / `notary-submission-id` / `channels` / `app-store-connect-*` | `"false"` / `""` | Apple Notary + staple (`notary-submission-id` resumes wait/staple without re-uploading), single-build dual-channel `"app-store,developer-id"`, and ASC API credentials (`APPSTORE_*` aliases accepted). |
| `build-dmg` / `dmg-out` / `build-pkg` / `pkg-install-location` / `pkg-scripts-dir` / `installer-p12-*` | `"true"` / `""` / `"false"` / `"/Applications"` | Parallel `zlib-rs` SIMD `UDZO` `.dmg` and Apple Flat `.pkg` controls. |
| `build-xcframework` / `xcframework-name` / `xcframework-slices` / `xcframework-headers` / `xcframework-modulemap` | `"false"` / `""` | Pure-Linux multi-slice `.xcframework.zip` + SwiftPM checksum (`xcframework-slices` accepts per-slice `;headers=<dir>;modulemap=<file>`). |
| `generate-homebrew` / `homebrew-url-{arm64,x64}` / `homebrew-homepage` / `homebrew-desc` / `build-updater-archive` | `"false"` / `""` | Homebrew Cask/Formula `.rb` and post-signing `.app.tar.gz` updater archive. |

- **Outputs**: `app-path`, `app-paths`, `dmg-paths`, `dmg-arm64-path`, `dmg-x64-path`, `dmg-universal-path`, `dsym-paths`, `pkg-paths`, `xcframework-path`, `xcframework-checksum`, `homebrew-path`, `updater-archive-paths`.

### 2.3 `actions/package-ipa@v2` (iOS `.ipa` / `.tipa`)

| Input | Default | Description |
| --- | --- | --- |
| `app-name` / `bundle-id` / `display-name` / `version` / `short-version` / `min-ios-version` | required / `"1"` / `"1.0.0"` / `"16.0"` | Flat iOS `.app` metadata. |
| `arm64-binary` / `app-bundle` / `icon-path` / `info-plist-path` / `info-plist-extra` / `privacy-manifest-path` | `""` | Executable or pre-assembled `.app`, icon (`.png`/`.icns`/`.webp`/`.jpg`/`.appiconset` auto-staged as opaque RGB `@2x`/`@3x` + `CFBundleIcons`), `Info.plist` + JSON/`KEY=VALUE` extras, and `PrivacyInfo.xcprivacy`. |
| `allow-local-networking` / `scene-delegate-class` | `"false"` / `""` | Injects `NSAppTransportSecurity.NSAllowsLocalNetworking = true`; pure-UIKit apps auto-bridge lossless `__AppleCrossSceneBridgeDelegate` with full-bleed `WKWebView`/`GodotView` sync. |
| `resources-dir` / `frameworks-dir` / `bundles-dir` | `""` | Resources, dynamic/static `.framework`/`.xcframework`/`.dylib`, and `.bundle` assets. |
| `codesign-identity` / `p12-*` / `cert-sha1` / `windows-cert-thumbprint` / `mobileprovision-*` / `entitlements-path` / `preserve-raw-entitlements` | `"adhoc"` / `""` / `"false"` | Bottom-up signing for main `.app`, nested `.framework`s, and `.appex` extensions (auto-expands `$(AppIdentifierPrefix)`/`$(CFBundleIdentifier)` & sanitizes entitlements unless `preserve-raw-entitlements: "true"`). |
| `package-format` / `output-dir` / `ipa-out` / `check-linkage` / `altstore-source-out` | `"ipa"` / `"dist-ios"` / `""` / `"true"` / `""` | Emit `.ipa`, `.tipa`, or `"both"` + AltStore/SideStore JSON feed. |

- **Outputs**: `app-path`, `ipa-path`, `tipa-path`, `dsym-paths`, `altstore-source-path`.

### 2.4 `actions/verify@v2` (Zero-SDK Structural & Anti-Stub Gate)

| Input | Default | Description |
| --- | --- | --- |
| `path` / `arches` | required / `""` | Target Mach-O, `.app`/plugin/framework, `.ipa`/`.tipa`, `.dmg`, Flat `.pkg`, or `.xcframework(.zip)`; expected architectures (`arm64`, `x86_64`, `arm64,x86_64`, `universal`). |
| `require-signed` / `check-linkage` / `check-nested` / `entitlements-path` | `"true"` / `"true"` / `"true"` / `""` | Enforce `LC_CODE_SIGNATURE` SuperBlob, `@rpath` closure + 32 non-macOS framework guard, `LC_SYMTAB.stroff % 8 == 0`, nested binary recursion, and embedded `CSSLOT_ENTITLEMENTS` (`0xFADE7171`). |
| `require-authentic-ui` / `ui-stack` / `min-bytes` / `ui-tree-path` | `"false"` / `"auto"` / `""` / `""` | Anti-stub UI authenticity gate (`auto`, `flutter`, `rn`, `expo`, `kmp`, `swiftui`, `uikit`, `dioxus`), payload byte floor (`>= 6 MiB` RN/Expo, `>= 4 MiB` KMP SwiftUI), and optional runtime UI-tree JSON verification. |

### 2.5 Dedicated Builder, Provisioning, TestFlight & Cleanup Sub-Actions

- **`actions/build-flutter-ios@v2`**: `project-dir`, `flutter-sdk`, `build-mode` (`"release"` | `"profile"` | `"debug"`), `target` (`"lib/main.dart"`), `app-name`, `bundle-id`, `version`, `short-version`, `min-ios-version` (`"16.0"`), `ios-gen-snapshot` (or CLI `--gen-snapshot-bin` for host or matching upstream Flutter Engine `gen_snapshot_arm64`; omit and use `build-mode: "debug"` for seamless JIT mode), `gen-snapshot-url`, `gen-snapshot-sha256`, `gen-snapshot-repo` (`""`), `flutter-storage-base-url`, `tool-cache-dir`, `dart-defines`, `tree-shake-icons`, `strip-symbols`, signing inputs, `output-dir`, `ipa-out`, `check-linkage`. Outputs: `ipa-path`, `app-path`, `engine-version`, `build-mode`, `flutter-xcframework-path`, `app-framework-path`, `plugins-count`.
- **`actions/build-rn-ios@v2`**: `project-dir`, `entry-file`, `app-name`, `bundle-id`, `version`, `short-version`, `min-ios-version`, `build-mode` (`"release"` | `"debug"`), `react-native-version`, `hermes-version`, `hermesc-path`, `allow-hermesc-source-build` (`"true"` — builds MIT `facebook/hermes` on ARM64 Linux/Termux), `prebuilt-xcframeworks-dir`, `prebuilt-manifest-json`, `tool-cache-dir`, `skip-js-bundle`, `js-bundle-path`, `strip-symbols`, signing inputs, `output-dir`, `ipa-out`, `check-linkage`. Outputs: `ipa-path`, `app-path`, `js-bundle-path`, `hermesc-path`, `react-xcframework-dir`.
- **`actions/build-unity-apple@v2`**: `platform` (`"ios"` | `"macos"`), `project-dir`, `app-name`, `bundle-id`, `version`, `short-version`, `min-macos-version`, `min-ios-version`, `jobs`, `use-pch`, `strip-symbols`, signing inputs, `entitlements-path`, `preserve-raw-entitlements`, `output-dir`, `dmg-out`, `ipa-out`, `check-linkage`. Outputs: `app-path`, `dmg-path`, `ipa-path`, `entitlements-path`, `compiled-units`.
- **`actions/build-xcodeproj@v2`**: `project-path`, `workspace-path`, `package-path`, `scheme`, `target`, `configuration`, `platform` (`ios`/`macos`/`watchos`/`tvos`/`visionos`), `arch`, `bundle-id`, `version`, `short-version`, `deployment-target`, `scene-delegate-class`, `allow-skip-proprietary-assets`, signing inputs, `output-dir`, `ipa-out`, `create-tipa`, `dmg-out`, `altstore-source-out`, `check-linkage`. Outputs: `binary-path`, `app-path`, `ipa-path`, `tipa-path`, `dmg-path`, `altstore-source-path`.
- **`actions/setup-kotlin-native@v2`**: `kotlin-version` (`"2.5.0"`), `compose-version`, `targets` (`"macos_arm64"`), `konan-data-dir`, `sdk-path`, `ios-sdk-path`, `ios-simulator-sdk-path`, `mirror-profile`. Outputs: `init-script`, `gradle-args`, `konan-dir`, `overlay-repo`.
- **`actions/package-miniapp@v2`**: `engine` (`"webview"` | `"finclip"` *(bring-your-own commercial SDK)* | `"uniapp"`), `app-name`, `bundle-id`, `www-dir`, `respect-safe-area`, `build-macos-dmg`, FinClip/uni-app inputs, signing & AltStore inputs. Outputs: `app-path`, `ipa-path`, `tipa-path`, `dmg-arm64-path`, `altstore-source-path`.
- **`actions/provision@v2`**: `bundle-id`, ASC credentials (`APPSTORE_*` aliases supported), `profile-type` (`IOS_APP_STORE`, `IOS_APP_DEVELOPMENT`, `IOS_APP_ADHOC`, `MAC_APP_STORE`, `MAC_APP_DIRECT`), `profile-name`, `certificate-type`, `device-udid`, `device-name`, `p12-password`, `reuse-existing-profile`, `create-certificate`, `entitlements-in`, `entitlements-out`, `preserve-raw-entitlements`, `output-dir`. Outputs: `mobileprovision-path`, `entitlements-path`, `team-id`, `profile-uuid`, `profile-name`, `p12-path`, `certificate-id`.
- **`actions/upload-testflight@v2`**: `artifact-path` (`.ipa` or `.pkg`), `platform` (`auto`/`IOS`/`MAC_OS`), `app-id`, `bundle-id`, `short-version`, `build-number`, `auto-build-number`, `upload-id` (resumable), ASC credentials, `concurrency` (`"4"`), `max-retries` (`"5"`), `wait-for-processing`, `poll-timeout-seconds`, `poll-interval-seconds`, `testflight-groups`, `whats-new`, `locale`. Outputs: `upload-id`, `upload-file-id`, `build-id`, `build-number`, `processing-state`, `platform`, `sha256`, `testflight-groups-attached`.
- **`actions/cleanup-guard@v2`**: `secret-paths`, `transient-dirs`, `scrub-manifest-path`, `shred-passes` (`"1"` cryptographic random pass + final zero pass + `fsyncSync` + `ftruncateSync` + `unlinkSync`). Outputs: `manifest-path`, `registered-secret-count`, `registered-transient-count`.

---

## 3. Local CLI (`apple-cross`) & Pure-Rust `apple-cross-core` CLI

### 3.1 Unified Local CLI (`./bin/apple-cross` & `.\bin\apple-cross.ps1 [--native]`)

`bin/macos-cross*` aliases are retained for 100% backward compatibility.

| Subcommand | Description |
| --- | --- |
| `setup` / `env` / `build` / `doctor` | Stage/reuse persistent local cache, print shell exports (`bash`/`powershell`), run commands under cross env, or emit host/Rust/TLS diagnostics (`--json`, `--github-annotations`). |
| `package` / `package-ipa` / `miniapp` | Package macOS `.app`/`.dmg`/`.pkg`/`.xcframework`/`binary`, iOS `.ipa`/`.tipa`, or H5/FinClip/uni-app bundles. |
| `xcodebuild` (`build-xcodeproj`) / `build-swiftpm` | Direct `.xcodeproj`/`.xcworkspace`/`Package.swift` compilation to `.ipa`/`.tipa`/`.dmg`. |
| `build-flutter-ios` / `build-rn-ios` / `build-unity-apple` | Dedicated zero-Mac Flutter, React Native/Expo, and Unity Apple builders (same engine as the sub-actions). |
| `build-godot-apple` / `build-tauri-ios` | Headless Godot 4 (macOS Universal `.dmg` + iOS `.ipa`) and Tauri v2 (direct `staticlib` iOS `.ipa` bypassing `xcode-script` + macOS `.dmg`). |
| `ashell-wasi` / `ashell-relay-init` | iOS/iPadOS `a-Shell` WASI driver and one-command `~/Documents/.relay.json` (`0o600`) generator. |
| `provision` / `upload-testflight` / `sideload` | ASC API v1 provisioning, concurrent chunked TestFlight uploads, and SideStore/AltStore/USB-WiFi sideloading. |
| `verify` / `extract-tbd` / `deploy-idroid` / `remote-test` | Zero-SDK verification (`--require-authentic-ui`, `--ui-stack`, `--min-bytes`), Clean-Room TBD v4 extraction, local `iDroid` staging, and remote E2E dispatch. |

### 3.2 `apple-cross-core` Three-Target Build & CLI Subcommands (`rustc >= 1.85.0`, Zero C Deps)

All flags below are verified directly against `crates/apple-cross-core/src/main.rs`, `crates/apple-cross-core/src/bundle_pipeline.rs`, `crates/apple-cross-core/subcrates/core-sdk/src/auto_pch.rs`, `crates/apple-cross-core/subcrates/core-sdk/src/gpu_cc.rs`, `crates/apple-cross-core/subcrates/core-macho/src/gpu_runtime.rs`, `crates/apple-cross-core/subcrates/core-macho/src/gpu_kernels.rs`, and `crates/apple-cross-core/subcrates/core-archive/src/dmg_pack.rs` (`22` functional subcommands + `codesign-adhoc` alias + `version`; 5-member workspace with `default-members` and `.cargo/config.toml` `+simd128`):

```bash
# 1. Native host build (Linux / Windows Native & WSL2 / Android Termux / HarmonyOS 7)
cargo build --release --manifest-path crates/apple-cross-core/Cargo.toml

# 2. WASI Preview 1 build with SIMD128 (enabled by default in crates/apple-cross-core/.cargo/config.toml)
RUSTFLAGS="-C target-feature=+simd128" cargo build --release --target wasm32-wasip1 --manifest-path crates/apple-cross-core/Cargo.toml

# 3. Native iOS ARM64 Mach-O build (jailbroken OpenSSH / Procursus & container native mode)
cargo build --release --target aarch64-apple-ios --manifest-path crates/apple-cross-core/Cargo.toml

# Full 5-member workspace test suite
cargo test --workspace --release --locked --manifest-path crates/apple-cross-core/Cargo.toml

# Core CLI subcommands (JSON stdout)
apple-cross-core version
apple-cross-core doctor [--project-dir <dir>] [--github-annotations] [--json]
apple-cross-core synth-sdks --macos-sdk <MacOSX.sdk> --output-dir <out_dir> [--platforms <csv>] [--flat|--symlinks] [--threads <n>]
apple-cross-core driver <stem> [--config <json>] -- <args...>
apple-cross-core macho-align [--check-only] <path...>
apple-cross-core macho-verify [--require-codesign|--no-require-codesign] [--strict-codesign] [--arch <csv>] [--platform <csv>] [--require-authentic-ui --ui-stack <stack>] <path...>
apple-cross-core codesign <target_path> [--identifier <id>] [--entitlements-xml-file <plist>] [--ext-entitlements <name.appex=plist>] [--hardened-runtime] [--deep]
apple-cross-core plan-pch --spec <plan-pch.json | ->
apple-cross-core dmg-pack --app-bundle <App.app> --output <out.dmg> [--volume-name <name>] [--level 6] [--threads <n>]
apple-cross-core bundle-pipeline --spec <bundle-pipeline.json | -> [--threads <n>]
apple-cross-core gpu-probe [--gpu-backend auto|cuda|vulkan|cpu]
apple-cross-core gpu-bench [--gpu-backend auto|cuda|vulkan|cpu] [--tu-count 64] [--macho-mb 16]
apple-cross-core gpu-compile --input <src.c|src.m> --output <out.o> [--platform macos|ios|tvos|watchos|xros] [--deployment-target 16.0] [--gpu-backend auto|cuda|vulkan|cpu]
apple-cross-core gpu-swift-scan --inputs <dir_or_swift_files> [--gpu-backend auto|cuda|vulkan|cpu]
apple-cross-core gpu-hybrid-compile --spec <hybrid-compile.json | -> [--threads <n>]
apple-cross-core asc-jwt --key-id <KID> --issuer-id <ISS> (--private-key-file <AuthKey.p8> | --private-key-base64 <b64>) [--audience appstoreconnect-v1] [--ttl 1140]
apple-cross-core udzo-compress --input <raw.iso> --output <out.dmg> [--volume-name <name>] [--level 6] [--threads <n>]
apple-cross-core zip-pack --input <app_dir> --output <out.zip> [--prefix <pfx>] [--restore-framework-symlinks]
apple-cross-core framework-symlinks --root <app_dir>
apple-cross-core entitlements-sanitize --input <in.plist> --output <out.plist> [--mode adhoc|profile] [--bundle-id <id>] [--team-id <id>] [--profile <mobileprovision>]
apple-cross-core certs-inspect --p12 <bundle.p12> [--password-file <pass.txt>]
apple-cross-core cache-gc --cache-dir <dir> [--max-size-gib 20] [--max-unused-days 7] [--dry-run]
apple-cross-core fetch-clt-range --url <https_url> --output <path> [--sha256 <hex>] [--range-start <n>] [--range-end <n>]
```

- `codesign-adhoc` is kept as an exact alias of `codesign`. Built-in pure-Rust `codesign` signs thin 64-bit, Universal2 Fat, and nested `.app`/`.framework`/`.appex` bundles with automatic 8B `stroff` / 16B `LC_CODE_SIGNATURE` alignment, `_CodeSignature/CodeResources` (including virtual `<symlink>` entries on NTFS), and pure-Rust ASN.1 DER entitlements (`0xFADE7172`), eliminating external `rcodesign` downloads for zero-secret ad-hoc signing.

---

## 4. Five Non-Mac Host Platforms (6 Execution Environments Including Windows Native & WSL2)

| Host | Detection & Binary Mode | Key Host-Specific Behavior |
| --- | --- | --- |
| **🐧 Linux (`x86_64` & `arm64`)** | Native ELF (`ubuntu-24.04`, `ubuntu-24.04-arm`, Docker) | Full 5-OS synthesis, Swift 6.4+, LLVM `21->18`, ARM64 `hermesc` auto source-build, `x86_64` KMP (`konanc`). |
| **🪟 Windows (Native NTFS & WSL2)** | **Native (`--native`)**: PE32+ `.exe` drivers + `@args.rsp`; **WSL2 (`ext4`)**: Linux ELF + `sanitize_wsl_path()` | **Native**: zero UAC / zero Developer Mode (`ReparsePoint == 0`, `0` CRLF `.tbd`), `ZIG_CC_MACOS_SDK_ARGS`, `main:` scope auto-prefix for `rcodesign.exe`, Windows `CurrentUser\My` cert store (`windows-cert-thumbprint`), virtual `0o120777` `.framework` symlinks in `.dmg`/`.zip`. **WSL2**: strips Windows `/mnt/*` `PATH` leakage and provides full Linux toolchain parity (Swift 6.4+, ObjC, C++ Metal, KMP, Flutter, RN, Unity, Godot, Electron, Python, `.NET`) with direct Windows drive artifact writeback. |
| **🤖 Android Termux (`aarch64` Bionic)** | Native `aarch64` ELF (`os.link`-guarded) | Termux LLVM 21 + 10 Rust drivers, Go `1.27+` CGO, Swift 6.4 overlay, `schema=40` 8-SDK (`17.59s`–`23.99s` cold / `0.01s` warm), unrooted build (`root` only for local `iDroid` deploy). |
| **🏵️ HarmonyOS 7 PC & Phone (`ohos-musl`)** | Native `uname -s` (`HarmonyOS`/`OpenHarmony`), `/storage/Users/currentUser/.harmonybrew`, `/system/etc/param`, or `APPLE_CROSS_HARMONYOS=1` | **Dynamic `musl` `libc.so` linkage** (strips `-C target-feature=+crt-static`), **8 MiB Rayon thread stacks**, split Harmonybrew `opt/llvm/bin` + `opt/lld/bin` LLVM 19+ discovery overriding legacy `ohos-sdk` LLVM 15, automatic `LD_LIBRARY_PATH` injection, `/proc/mounts` `noexec` auto-relocation, CMake `Platform/HarmonyOS.cmake` guard, pure-Rust `codesign` & `asc-jwt`, and **automatic WASI fallback via `wasmtime`/`iwasm`** on HarmonyOS phones when native LLVM 19+ is absent. |
| **📱 iOS/iPadOS `a-Shell` (Dual-Track)** | **Track A**: `sys.platform == "ios"`, `APP_SANDBOX_CONTAINER_ID`, `ASHELL_ENV`, `APPLE_CROSS_ASHELL=1`; **Track B**: Procursus `/var/jb/usr/bin`, `SSH_CONNECTION`, or `iDroid` `ikernel` | **Track A (Non-Jailbroken App Store WASI)**: `src/ashell_wasi_driver.py` using `ShintoKosei/llvm-apple-wasi` + `apple-cross-core.wasm` in `~/Library/bin/` (`wasm` WebKit JIT with automatic `wasmkit` fallback); **Track B (Jailbroken OpenSSH / Container Native)**: bypasses Wasm sandbox and runs native `aarch64-apple-ios` Mach-O `apple-cross-core` directly. |

### 4.1 iOS / iPadOS `a-Shell` Dual-Track & WASI Driver (`python3 -m src.ashell_wasi_driver`)

Designed specifically for iOS `ios_system` constraints (zero `os.fork`, zero `ProcessPoolExecutor`, zero `#!/bin/sh` wrappers, `lg2` git fallback, `os.path.realpath()` `/private/var/...` pure-LF `@args.rsp`, hard concurrency cap `<= 2` to prevent iOS Jetsam kills):

- **Automatic 2-Step Compile/Link Split**: Splits mixed compile+link invocations into independent single-process WASI calls (`clang-apple.wasm -c` -> `.o`, then `ld64-lld.wasm` -> Mach-O) across all 5 Apple OS families (`macos`, `ios`, `tvos`, `watchos`, `xros` + Simulators), including Godot `.pck` / staticlib linking and `-needed_framework WebKit` preservation under `-dead_strip_dylibs`.
- **Standalone CLI & Relay Setup**:
  ```bash
  apple-cross ashell-relay-init                                    # generates 0o600 ~/Documents/.relay.json
  python3 -m src.ashell_wasi_driver detect
  python3 -m src.ashell_wasi_driver fetch --dest-dir ~/Library/bin --require-core-wasm
  python3 -m src.ashell_wasi_driver synth-sdks --core-wasm ~/Library/bin/apple-cross-core.wasm --macos-sdk ./MacOSX.sdk --output-dir ./sdks --flat
  python3 -m src.ashell_wasi_driver build --target-os ios --sdk-root ./sdks/iPhoneOS.sdk -- main.m -framework UIKit -o MyApp
  python3 -m src.ashell_wasi_driver codesign --core-wasm ~/Library/bin/apple-cross-core.wasm --deep --target MyApp.app
  python3 -m src.ashell_wasi_driver pack --core-wasm ~/Library/bin/apple-cross-core.wasm --mode zip-pack --input MyApp.app --output MyApp.zip
  python3 -m src.ashell_wasi_driver upload-testflight -- --artifact-path MyApp.ipa
  python3 -m src.ashell_wasi_driver relay --url https://<device-ip>:8765 --token "$ASHELL_RELAY_TOKEN" --exec "uname -a"
  ```

---

## 5. Multi-Ecosystem Zero-Mac Build Guides

### 5.1 Flutter iOS (`actions/build-flutter-ios@v2`)

1. Reads `bin/internal/engine.version`, caches Google GCS `Flutter.xcframework` (`ios-release`, `ios-profile`, or `ios` Debug) with zero-symlink extraction and `0o755` permissions.
2. Discovers Pub Workspace `.dart_tool/package_config.json`, generates federated iOS Dart plugin registration (`dart_plugin_registrant.dart` + pre-startup entrypoint wrapper), runs `frontend_server.dart.snapshot` -> `app.dill`, and auto-bundles `MaterialIcons-Regular.otf`, dependency `flutter.fonts` / `flutter.assets` under `packages/<pkg>/...`, `FontManifest.json`, `AssetManifest.json`, and Flutter 3.24+ binary `AssetManifest.bin`.
3. **Release / Profile AOT** (supply host or matching upstream Flutter Engine `gen_snapshot_arm64` via `ios-gen-snapshot` / `--gen-snapshot-bin`, or headless ARM64 `libikernel.so`) or seamless **Debug JIT** (`build-mode: "debug"` -> `kernel_blob.bin`) when no AOT `gen_snapshot` binary is provided.
4. Discovers Flutter 3.24+ SwiftPM plugins, legacy `.podspec` plugins, and **Cargokit** Rust FFI (`librust_lib_*.a` linked via `-Wl,-force_load` AND wrapped as embedded `Frameworks/<name>.framework/<name>` for `flutter_rust_bridge` v2 `DynamicLibrary.open()`), compiles `Main.storyboardc` with `$top` `IBFilesOwner -> sceneViewController` outlets, auto-discovers `AppIcon.appiconset`, and verifies via `ui_stack="flutter"`.

### 5.2 React Native & Expo iOS (`actions/build-rn-ios@v2`)

- Bundles JS/TS via Metro/Expo, compiles `main.jsbundle` -> Hermes `.hbc` (verifying 64-bit big-endian magic `>Q` `0xc61fbc03c103191f`), and auto-builds MIT `facebook/hermes` via CMake (`-DCMAKE_POLICY_VERSION_MINIMUM=3.5`) + Ninja on ARM64 Linux/Termux when npm `hermesc` arch mismatches.
- Stages `React.xcframework`, `ReactNativeDependencies.xcframework`, `ReactNativeHeaders.xcframework`, and `hermes.xcframework`, auto-links `EXPO_VECTOR_ICON_FONT_ALIAS_OBJC` (`UIFont`/`UIFontDescriptor` OpenType `name`-table alias bridge for all 19 `@expo/vector-icons` TTFs), compiles `RCTAppDelegate`, and passes `verify_rn_ipa_authenticity()` (`>= 6 MiB`).

### 5.3 Kotlin Multiplatform (`SwiftExport` & Compose Skiko Metal)

- **`actions/setup-kotlin-native@v2`** unlocks `macos_arm64`, `ios_arm64`, and `ios_simulator_arm64` on Linux `x86_64` / WSL2 (`Kotlin 2.5.0`, `Compose Multiplatform 1.13.0`, `Skiko 0.150.2`, `Gradle 9.9.4`).
- **SwiftExport + Upstream SwiftUI (`PeopleInSpace`)**: Builds `:ios-export:linkSwiftExportBinaryReleaseStaticIosArm64` and compiles upstream SwiftUI with `-package-name Shared -target arm64-apple-ios18.0`.
- **Compose Multiplatform Skiko Metal (`ShintoKosei/Opuix`)**: Produces zero-JVM macOS `.dmg` and iOS `.ipa`.

### 5.4 Swift, ObjC, C/C++ Metal, Zig, Go CGO, Unity, Godot 4, Tauri v2, Bevy, Electron, Java 21, `.NET` & Python

- **Swift (`SwiftPM`) & Objective-C (`AppKit/Cocoa`)**: Cross-compile pure Swift (`macos-{arm64,x64}-swiftc`, targeting `x86_64-apple-macosx14.0` to avoid arm64-only CLT 26 `libswiftCompatibilityPacks.a`) and pure ObjC (`macos-{arm64,x64}-clang -fobjc-arc -fmodules`) into Universal2 `.dmg`s.
- **Zig `0.14` (`ZIG_CC_MACOS_SDK_ARGS`)**: Cross-compile Universal2 macOS binaries on Windows Native (`ReparsePoint == 0`) or Linux; `package_macos.py` automatically reclaims 16B headerpad from empty `LC_FUNCTION_STARTS` for pure-Rust `codesign`.
- **Unity (`actions/build-unity-apple@v2`)**: `platform: "macos"` restores NTFS-lost `0o755` bits + Hardened Runtime JIT entitlements -> `UDZO` `.dmg`; `platform: "ios"` precompiles Objective-C++ PCH (`-c`), compiles IL2CPP C++/ObjC++ in parallel, links `UnityFramework.framework` + `Unity-iPhone`, aligns `stroff % 8 == 0`, and signs `.ipa`.
- **Godot 4 (`apple-cross build-godot-apple`)**: Caches official `godot` CLI + `export_templates.tpz` (zero NTFS symlinks); exports Universal `arm64+x86_64` `.dmg` and portrait native Metal iOS `.ipa` with `libgodot.a` + `MoltenVK.xcframework`, weak `godot_ios_plugins_*` hooks, `-weak_framework MetalFX`, and full-bleed `GDTView`/`GodotView` touch alignment.
- **Tauri v2 (`apple-cross build-tauri-ios`)**: Invokes `cargo rustc --target aarch64-apple-ios --lib --crate-type staticlib` directly (bypassing macOS-only `xcode-script`), links `-Wl,-needed_framework,WebKit`, attaches full-bleed `WKWebView` Scene bridge + `UILaunchScreen: {}`, and signs `.ipa` / macOS `.dmg`.
- **Bevy (Rust Metal)**: Cross-compile macOS Universal2 (`universal: "true"`) and iOS staticlib (`RUSTFLAGS="-A dangerous_implicit_autorefs"` for Bevy `v0.15.3` on Rust `1.94+`).
- **Electron (`v45.8.2`+, Windows NTFS & Linux/WSL2)**: Bottom-up signs `Electron Framework.framework` + all 4 Helper `.app`s with V8 JIT Hardened Runtime entitlements and injects real POSIX `0o120777` virtual framework symlinks inside `.dmg` (Rock Ridge `SL`+`PX`) and `.zip` while keeping NTFS disk `ReparsePoint == 0`.
- **`.NET 9/10/11` NativeAOT (`ilc`) & CocoaPods `:http`**: `src/dotnet_ios_aot_builder.py` runs MSBuild managed IL + pure-LF `@ilc.rsp` + `ld64.lld` (bypassing `NETSDK1147`) and stages vendor `:http` XCFrameworks (e.g. `MobileVLCKit.xcframework`).
- **Audio Plugins (`.clap` / `.vst3` / `.component`)**: Universal2 `MH_BUNDLE` via `actions/package@v2` (`bundle-type: "plugin"`, `build-pkg: "true"`, `pkg-install-location: "/Library/Audio/Plug-Ins/CLAP"`).

---

## 6. Production Signing, Provisioning, Notarization, TestFlight & Cleanup Guard

| Tier | Credentials Required | Capabilities |
| --- | --- | --- |
| **Default (Zero-Secret)** | None (`adhoc` — powered by built-in pure-Rust `apple-cross-core codesign`) | Compile all 5 Apple OS families, align Mach-O, ad-hoc sign, pack `.dmg`/`.pkg`/`.ipa`/`.tipa`/`.xcframework`, verify & container-test |
| **Tier 1 (Certificates)** | `.p12` (+ password or Windows `CurrentUser\My` `windows-cert-thumbprint`) + optional `.mobileprovision` | Formal Developer ID / Apple Distribution / Ad-Hoc / Development signing, multi-identity `cert-sha1` selection (`certs-inspect`), physical iPhone install, Gatekeeper-ready bundles |
| **Tier 2 (ASC API `.p8`)** | App Store Connect Key ID, Issuer UUID, `.p8` Private Key (`APPSTORE_*` aliases supported) | Pure-Rust ES256 JWT (`apple-cross-core asc-jwt`, zero `openssl`/`cryptography` C ext), zero-Keychain provisioning (`actions/provision@v2`), outer `.dmg` signing + resumable Apple Notarization (`notary-submission-id`), dual-channel `channels: "app-store,developer-id"`, concurrent chunked TestFlight/App Store uploads (`actions/upload-testflight@v2`, `v1/buildUploads` + `auto-build-number`), and unconditional `node24` overwrite-shredding (`actions/cleanup-guard@v2`) |

> Every `APPSTORE_*` secret is masked via `::add-mask::`, passed via `0o700` dir + `0o600` `--p12-password-file` (never plaintext CLI args), and overwrite-shredded (cryptographic random pass + zero pass + `fsyncSync` + `ftruncateSync(0)` + `unlinkSync`) by `actions/cleanup-guard@v2` (`post-if: "always()"`), refusing to touch filesystem roots, `$HOME`, `$GITHUB_WORKSPACE`, ancestor directories, or `$RUNNER_TEMP`.

### Whole-Project Mega-Batch GPU Compiler, GPU Mach-O Prelinker, Warm-VRAM Daemon & Shader Matrix (`v2.1.0`, `29` Subcommands)

- `crates/apple-cross-core/subcrates/core-macho/src/gpu_kernels.rs` & `crates/apple-cross-core/subcrates/core-macho/src/gpu_runtime.rs`: 68-opcode Apple Silicon `arm64` parallel machine-code encoder + `gpu_macho_reloc_remap` relocation kernel (`PTX64 sm_75` + `SPIR-V 1.0`) backed by persistent pinned host memory (`cuMemHostAlloc`), 16 MiB VRAM arena, async `CUstream`, and mapped Vulkan `VkArena`.
- `crates/apple-cross-core/subcrates/core-sdk/src/gpu_cc.rs` (`gpu-mega-compile`, `gpu-compile`, `gpu-hybrid-compile`, `gpu-bench`): Whole-Project 2-Dispatch Mega-Batch C99/ObjC -> `arm64` Mach-O `.o` compiler (`CType::FnPtr` function pointers, `float`/`double`/`CGFloat`, `union`, variadic ABI, compound literals, and non-fragile ObjC classes; opt-in via `APPLE_CROSS_GPU_CC=1` with per-TU Fail-Open fallback).
- `crates/apple-cross-core/subcrates/core-macho/src/gpu_linker.rs` (`gpu-prelink --inputs a.o,b.o -o merged.o --gpu-backend auto [--daemon]`): 4-way byte-identical GPU parallel Mach-O `ld -r` sub-linker coalescing `.o`/`.a` archives, `__cstring` tail substrings, and C++20 `N_WEAK_DEF` weak symbols while preserving `MH_SUBSECTIONS_VIA_SYMBOLS` atom boundaries.
- `crates/apple-cross-core/src/gpu_daemon.rs` (`gpu-daemon start|status|stop --gpu-backend auto`, `gpu-build-project --spec project.json --ab-compare`): Resident warm-VRAM & `256 MiB` header-tracked content-addressed RAM `.o` cache daemon over authenticated `127.0.0.1` loopback IPC (`APPLE_CROSS_GPU_DAEMON=1` / `--daemon`, `900s` default idle timeout) plus single-process whole-project GPU OFF vs GPU ON A/B benchmarking.
- `crates/apple-cross-core/subcrates/core-sdk/src/shader_pipeline.rs` (`shader-compile`, `shader-matrix --run-self-test`): 6-chain graphics & compute shader pipeline across Linux, Windows Native, WSL2, Android Termux, HarmonyOS 7, and `📱 iOS/iPadOS a-Shell` (`glsl-to-spirv`, `hlsl-to-spirv`, `spirv-to-msl`, `msl-to-air`, `air-to-metallib`, `cuda-to-ptx`) with `is_authentic_air` anti-stub protection.
