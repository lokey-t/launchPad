# LaunchPad 2.0

[English](README.en.md) · [功能对照](docs/PARITY.md) · [行为差异](docs/BEHAVIOR_CHANGES.md) · [插件开发](docs/PLUGIN_DEVELOPMENT_V2.md)

Windows x64 应用启动器，使用 Rust、egui、D3D11 和 DirectComposition。支持分类和文件夹、连续拖拽、应用和本地文件搜索、主题中心、插件、备份和更新。普通启动器无需 .NET。分类网页需要 WebView2 Runtime，视频依赖系统 Media Foundation 解码器。

## 打开和收起启动台

运行时，单击任务栏上的 LaunchPad 图标即可还原窗口，在前台时再单击即可收起。若要在退出程序后保留入口，右键图标并选择“固定到任务栏”。

单击系统托盘图标也能打开或收起启动台。右键菜单可打开设置或彻底退出。在“设置 → 常规 → 行为”中开启“显示桌面悬浮按钮”，可使用第三个入口。按钮初始位于桌面左下角，拖动后会记住位置。

## 构建与隔离运行

在仓库的 rust 目录执行。首次构建时可先运行 `cargo fetch --locked` 填充依赖缓存。需要 Rust 1.100 或更新版、Windows 链接器和本机已缓存的 Cargo.lock 依赖。此处用 PowerShell 7。GNU 构建脚本会把 SDK 的 WebView2Loader.dll 放到 EXE 旁。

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

自检会显示测试窗口，结束后在 shots 中留下截图和报告。命令中的变量仅对当前终端及其子进程生效。交互运行可在没有其他实例时去掉 `--self-test`。不设置目录变量时，新旧版本共享用户配置。试用请保持隔离。运行目录也应与现有安装分开，正常启动会检查旧版运行时的迁移标记。

## 验证与本地打包

```powershell
cargo fmt --all -- --check
cargo clippy --offline --workspace --all-targets -- -D warnings
cargo test --offline --workspace
cargo build --offline --release
./tools/perf.ps1
./tools/Build-Plugins.ps1
./tools/Build-Release.ps1 -Version 2.0
```

性能测试需交互桌面，输出在 target/perf。安装包需 NSIS 3，可用 `-MakeNsis` 指定编译器路径，输出在 target/releases。发布脚本仅生成本地文件。

## 本机性能

| 条目 | 启动 ms | 唤出 ms | 显示私有提交 MiB | 显示私有工作集 MiB | 隐藏私有工作集 MiB |
|---:|---:|---:|---:|---:|---:|
| 100 | 161.43 | 8.03 | 67.91 | 20.32 | 1.12 |
| 5000 | 175.64 | 9.56 | 71.83 | 22.62 | 1.04 |

两档均为合成配置。计时从程序入口或收到显示请求开始，到首次呈现结束。没有模拟物理按键，也未绑定网页。1080p H.264 背景经 GPU 缩放至 900×506，系统 CPU 占用 0.20%，私有提交增加 66.65 MiB，超过 40 MiB 目标。这些数据来自本机合成测试，实际占用受显卡、解码器和负载影响。

## 目录与兼容性

- [crates](crates/) 内的 launchpad 负责窗口和交互，lp-core 负责配置及规则，lp-platform 封装 Windows 接口，lp-render 负责绘制，lp-search 管理索引，lp-plugins 运行扩展，lp-services 管理备份和更新。
- [plugin-sdk](plugin-sdk/) 和 [examples/plugins](examples/plugins/) 提供接口与示例。[installer](installer/) 和 [tools](tools/) 包含安装器和本地构建工具。
- 支持旧配置、未知字段、图标、背景、主题预设及备份。读取备份上限为 10000 项、512 MiB。文件搜索缓存重建，日期按 UTC 展示。
- v1 插件需要迁移并重新打包。LanTransfer 独立程序尚未迁移。安装、卸载、真实跨版本增量更新及系统级交互仍需验收。
