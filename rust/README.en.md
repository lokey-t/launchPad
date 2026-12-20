# LaunchPad 2.0

[中文](README.md) · [Feature matrix](docs/PARITY.md) · [Compatibility notes](docs/BEHAVIOR_CHANGES.md) · [Plugin guide](docs/PLUGIN_DEVELOPMENT_V2.md)

A Windows x64 launcher built with Rust, egui, D3D11 and DirectComposition. It supports categories, folders, drag and drop, app and file search, themes, plugins, backups and updates. The launcher runs without .NET. Category pages use WebView2 Runtime. Video backgrounds use Windows Media Foundation codecs.

## Show and hide LaunchPad

Click the LaunchPad taskbar icon to restore the window. Click again while it is in the foreground to minimize it. To keep the icon after quitting, right-click it and select **Pin to taskbar**.

Single-click the tray icon to show or hide the launcher. Right-click it for Settings or Exit. For an optional third button, turn on **Show floating desktop button** in **Settings → General → Behavior**. It starts at the bottom left of the desktop and remembers where you drag it.

## Build and try an isolated instance

Run these commands in the rust directory using PowerShell 7. You need Rust 1.100 or later, a Windows linker and locally cached dependencies matching Cargo.lock. For a first build, run `cargo fetch --locked` to populate the cache. On GNU targets the build script places the SDK's WebView2Loader.dll next to the executable.

```powershell
./tools/Build-LaunchPad.ps1
$run = Join-Path $PWD "target/demo/$([guid]::NewGuid())"
$env:LAUNCHPAD_DATA_DIR = Join-Path $run 'config'
$env:LAUNCHPAD_LOCAL_DIR = Join-Path $run 'cache'
$env:LAUNCHPAD_PLUGIN_PACKAGES_DIR = Join-Path $run 'packages'
$env:LAUNCHPAD_NO_REGISTER = '1'
$env:LAUNCHPAD_SELF_TEST_DIR = Join-Path $run 'shots'
./target/release/LaunchPad.exe --self-test
```

Self-test opens temporary windows and writes screenshots and a report under shots. The environment variables apply to this shell and its children. To run interactively, omit `--self-test` when no other instance is running. Keep the directory overrides during evaluation. Otherwise both versions share the same user configuration. Use a separate program directory because regular startup checks for legacy runtime migration markers.

## Check and package locally

```powershell
cargo fmt --all -- --check
cargo clippy --offline --workspace --all-targets -- -D warnings
cargo test --offline --workspace
cargo build --offline --release
./tools/perf.ps1
./tools/Build-Plugins.ps1
./tools/Build-Release.ps1 -Version 2.0
```

The benchmark requires an interactive desktop and writes to target/perf. Packaging uses NSIS 3 (pass its path via `-MakeNsis`) and creates local files under target/releases. It does not publish anything.

## Local measurements

| Entries | Startup ms | Show ms | Visible commit MiB | Visible private WS MiB | Hidden private WS MiB |
|---:|---:|---:|---:|---:|---:|
| 100 | 161.43 | 8.03 | 67.91 | 20.32 | 1.12 |
| 5000 | 175.64 | 9.56 | 71.83 | 22.62 | 1.04 |

Both configurations use synthetic entries and no category web pages. Timings start at program entry or receipt of the show request and end at first presentation. They exclude physical hotkey delivery. A 1080p H.264 background scaled to 900×506 on the GPU used 0.20% system CPU. Private commit increased by 66.65 MiB, above the 40 MiB target. Results vary by GPU, decoder and workload.

## Layout and compatibility

- In [crates](crates/), launchpad owns the UI, lp-core manages configuration and rules, lp-platform wraps Windows, lp-render draws the interface, lp-search indexes files, lp-plugins runs extensions and lp-services handles backup and update operations.
- [plugin-sdk](plugin-sdk/) and [examples/plugins](examples/plugins/) contain interfaces and samples. [installer](installer/) and [tools](tools/) contain packaging and verification scripts.
- Legacy settings, unknown fields, icons, backgrounds, theme presets and backups are supported. Backup reads are limited to 10,000 entries and 512 MiB. File search rebuilds its cache and displays UTC dates.
- API v1 plugins need migration and repackaging. The standalone LanTransfer sample is pending. Installation, removal, live incremental updates and some OS interactions still require validation.
