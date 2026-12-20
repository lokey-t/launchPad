# LaunchPad v2.0

**中文** · [English](README.en.md) · [更新说明](docs/releases/v2.0.md) · [GitHub 下载](https://github.com/lokey-t/launchPad/releases/tag/v2.0) · [Gitee 下载](https://gitee.com/lokey-t/launchPad/releases/tag/v2.0)

LaunchPad 是一款 Windows x64 应用启动台。按 **Alt + 空格**，输入应用名、拼音或首字母即可搜索，也可以用分类和文件夹整理应用。2.0 采用 Rust 重写，主程序无需安装 .NET。

## 下载与安装

| 版本 | 使用方法 |
| --- | --- |
| [离线安装包](https://github.com/lokey-t/launchPad/releases/download/v2.0/LaunchPad-v2.0-win-x64-setup.exe) | 推荐。运行安装程序，选择安装目录。 |
| [便携版 ZIP](https://github.com/lokey-t/launchPad/releases/download/v2.0/LaunchPad-v2.0-win-x64.zip) | 完整解压，保留同目录的 `WebView2Loader.dll`，运行 `LaunchPad.exe`。 |
| [SHA-256 校验文件](https://github.com/lokey-t/launchPad/releases/download/v2.0/LaunchPad-v2.0-sha256.txt) | 可用 PowerShell 的 `Get-FileHash` 核对下载内容。 |

另一个文件名带 `framework-dependent` 的 ZIP 供旧版更新器识别，内容与便携版相同。网页分类需要 WebView2 Runtime，视频背景依赖系统可用的 Media Foundation 解码器。

## 从 1.x 升级

1. 先在“备份与恢复”中导出备份。**v1 插件需要迁移到 API v2**。如果依赖旧插件，升级前请先确认兼容版本是否可用。开发者可参阅[迁移指南](docs/skills/launchpad-plugin-migration/SKILL.md)。
2. 可从旧版检查更新，或从托盘退出旧版后手动安装。手动更新便携版时，将 ZIP 完整解压到原程序目录。
3. 新版沿用已保存的快捷键、应用列表、图标、背景和主题预设。文件搜索索引会重建。备份包导入上限为 10,000 项、解压后合计 512 MiB。详见[兼容性说明](rust/docs/BEHAVIOR_CHANGES.md)。

## 常用操作

- **唤出与收起**　单击托盘图标切换显隐，也可从任务栏恢复。可在“设置 → 常规 → 行为”中启用桌面悬浮按钮。默认快捷键如被占用，可通过托盘进入设置修改。
- **搜索与导航**　直接输入 `jsb` 可匹配“记事本”。搜索框为空时按方向键选择图标，按 Enter 打开。F3 或 Ctrl + F 返回搜索框。支持 XInput 手柄导航。
- **整理应用**　把文件、目录和快捷方式拖入启动台。将图标拖到另一图标上可创建文件夹，悬停分类标签可跨分类移动，按 Esc 取消拖动。
- **主题中心**　可为单个分类设置配色、磨砂、图标外观和图片、GIF 或视频背景。主题预设可通过 `.qdtstylebackup` 导入导出。
- **配置与备份**　配置和素材保存在 `%APPDATA%\LaunchPad`。开启自动备份后，可在设置中恢复备份点，或导入和导出 `.qdtbackup` 文件。

| 文件夹与分类 | 主题中心 |
| --- | --- |
| ![深色模式下的应用文件夹](docs/screenshots/v2-folder.png) | ![单独调整分类的磨砂与颜色](docs/screenshots/v2-theme.png) |

## 开发

[构建与测试](rust/README.md) · [功能对照](rust/docs/PARITY.md) · [插件开发](rust/docs/PLUGIN_DEVELOPMENT_V2.md) · [插件 API v2](rust/docs/PLUGIN_API_V2.md)

2.0 源码、安装脚本和构建工具位于 [rust/](rust/)。根目录保留 1.x 的 C# 工程，供旧版维护和迁移验证使用。[查看 v1.0 文档](https://github.com/lokey-t/launchPad/blob/v1.0/README.md)
