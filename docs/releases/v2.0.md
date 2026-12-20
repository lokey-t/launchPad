# LaunchPad v2.0

## 中文

LaunchPad 2.0 是首个用 Rust 重写的正式版，面向 Windows x64。主程序无需安装 .NET 运行时。

### 新版亮点

- **打开就能搜。** 唤出后可直接输入，支持用全拼或拼音首字母查找中文应用。例如，输入 `jsb` 就能找到“记事本”。搜索框为空时，按方向键即可切换到图标导航。
- **多了两种打开方式。** 收起后可从任务栏重新打开，也可以在“设置 → 常规 → 行为”中开启桌面悬浮按钮。按钮可拖动并记住位置。单击托盘图标即可打开或收起启动台。
- **拖拽和菜单更顺手。** 拖动图标时更容易看清目标分类，改进了文件夹内的焦点切换，修复了在图标右键子菜单之间移动时可能出现的崩溃。
- **主题调整可实时预览。** 磨砂强度和玻璃颜色深度可分别调整。视频背景优先使用 GPU 加速，收起窗口后暂停播放。

### 从 1.x 升级

- 建议升级前导出备份。2.0 沿用原有配置、图标、背景和主题预设，文件搜索索引会重新建立。导入备份的上限为 10,000 项、解压后合计 512 MiB。
- 新用户默认使用 `Alt + 空格` 唤出。升级时保留已保存的快捷键。若快捷键被占用，可通过托盘打开设置进行修改。
- **旧版插件需要迁移。** 2.0 采用插件 API v2，无法直接运行 v1 插件。依赖旧插件的用户请先确认已有兼容版本。网页分类需要 WebView2 Runtime。

### 下载

推荐使用 `LaunchPad-v2.0-win-x64-setup.exe` 离线安装。便携版请下载 `LaunchPad-v2.0-win-x64.zip` 并完整解压。带 `framework-dependent` 的 ZIP 供旧版更新器识别，内容与便携版相同，任选其一即可。本次升级使用完整包。

## English

LaunchPad 2.0 is the first stable release rewritten in Rust for Windows x64. The launcher runs without a .NET runtime.

### Highlights

- **Start typing as soon as LaunchPad opens.** Find Chinese app names using full pinyin or initials. For example, type `jsb` to find 记事本. With the search box empty, press an arrow key to navigate icons.
- **Open LaunchPad from the taskbar or a floating desktop button.** Enable the button under Settings → General → Behavior and drag it into place. LaunchPad remembers its position. A single click on the tray icon shows or hides the launcher.
- **Drag between categories more easily.** The target category stays visible while dragging. Folder navigation handles focus more consistently. Fixed a crash when switching between icon context submenus.
- **Preview theme changes as you adjust them.** Control blur and glass tint independently. Video backgrounds use GPU acceleration when available and pause when the window is hidden.

### Upgrading from 1.x

- Export a backup before upgrading. LaunchPad reuses your settings, icons, backgrounds and theme presets, and rebuilds the file search index. Backup imports are limited to 10,000 entries and 512 MiB of uncompressed data.
- New installations use `Alt + Space` by default. Existing shortcuts are preserved. If the shortcut is already in use, open Settings from the tray to change it.
- **Plugins require migration.** LaunchPad 2.0 uses plugin API v2 and cannot run v1 plugins directly. Check for compatible versions of any plugins you rely on before upgrading. Web-based category pages require the WebView2 Runtime.

### Downloads

Use `LaunchPad-v2.0-win-x64-setup.exe` for offline installation. For a portable copy, extract all files from `LaunchPad-v2.0-win-x64.zip`. The `framework-dependent` ZIP is identical and exists for older updaters. You only need one download. This upgrade uses a full package.
