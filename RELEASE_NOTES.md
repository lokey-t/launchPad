# LaunchPad v0.98.1

## 中文

- **优化动画过渡效果**：改进拖拽排序、占位、归位与进入文件夹的衔接；增加预合并文件夹过渡，优化单条目文件夹解散动画。分类插件页面支持缓存、预热与加载过渡。
- **增加并完善插件系统**：支持复用主程序 .NET 8 运行环境、独立窗口、底栏入口、统一 SVG 图标、快捷键、右键管理与同版／新版覆盖安装。新增声明式图标外观扩展和自定义分类页面，可按声明权限只读访问当前分类文件。
- **完善插件与主题、备份的兼容性**：浅色／深色切换保留效果参数；导入插件主题先提示依赖并确认，插件缺失时使用记录的备用样式。备份包含插件程序、设置、快捷键与持久化数据，自动备份记录插件变化；恢复出厂设置覆盖插件和数据，保留备份点。
- **提供插件开发教程与 AI skill**：附带可独立阅读的协议文档、打包工具和适合不同 AI 使用的开发说明。示例插件本次仅作本地 Git 提交，不随本次远程提交或 Release 附件发布。

### 下载

- `LaunchPad-v0.98.1-win-x64-setup.exe`：推荐，NSIS 单 EXE 离线安装或更新。
- `LaunchPad-v0.98.1-win-x64.zip`：包含 .NET 运行环境的便携版。
- `LaunchPad-v0.98.1-win-x64-framework-dependent.zip`：需 .NET 8 Desktop Runtime x64。
- `LaunchPad-plugin-development-v0.98.1.zip`：插件开发教程、跨 AI skill、协议与打包工具，不包含示例插件安装包。

支持 Windows 10 1809 / Windows 11 x64。分类网页插件需 Microsoft Edge WebView2 Runtime。使用增量包时由应用选择匹配的基线；不匹配时回退完整包。原有 v0.98 标签保留，本次正式发行使用 v0.98.1。

旧应用备份可继续恢复；没有插件快照时保留现有插件。旧插件 API v1 保持兼容，未知未来能力不能在旧宿主执行。网页备份涵盖持久化存储，不包含 Cookie、临时会话或浏览器缓存；插件快照和静态素材各限 512 MiB，超限或写入冲突会明确报错，不生成不完整备份。原生插件是可信程序，进程隔离不是安全沙箱。

## English

- **Smoother transitions**: refine drag reordering, placeholders, return and folder-entry animations, including merge previews and one-item folder dissolution. Plugin category pages gain caching, environment warm-up and loading transitions.
- **Expanded plugin system**: shared .NET 8 runtime, standalone windows, dock entries, themed SVG icons, shortcuts, context-menu management and same/new-version replacement. Declarative icon effects and custom category pages support extensibility, with permission-scoped read-only access to the current category's files.
- **Theme and backup compatibility**: light/dark switching preserves effect parameters; theme imports confirm plugin dependencies, and missing effects use the recorded fallback. Backups include plugin code, settings, shortcuts and persistent data; automatic backups track plugin changes. Factory reset removes plugins and data while retaining backup points.
- **Plugin development guide and AI skill**: portable documentation, protocol reference and packaging tools for different AI assistants. Updated example plugins are committed locally only, excluded from this remote source update and Release attachments.

### Downloads

- `LaunchPad-v0.98.1-win-x64-setup.exe`: recommended NSIS offline installer/updater.
- `LaunchPad-v0.98.1-win-x64.zip`: portable package with .NET runtime.
- `LaunchPad-v0.98.1-win-x64-framework-dependent.zip`: requires .NET 8 Desktop Runtime x64.
- `LaunchPad-plugin-development-v0.98.1.zip`: tutorial, cross-AI skill, protocol and packaging tools; no example plugin packages.

Windows 10 1809 / Windows 11 x64. Web category plugins require Microsoft Edge WebView2 Runtime. Bundled deltas are used only for matching baselines, with full-package fallback. The original v0.98 tag remains unchanged; this release is v0.98.1.

Legacy backups remain readable and leave installed plugins intact when no plugin snapshot exists. Existing API v1 plugins remain supported; future features still require a compatible host. Browser backups include persistent storage, not cookies, temporary sessions or caches. Plugin snapshots and static assets are each limited to 512 MiB. Oversized or unstable snapshots fail explicitly instead of silently dropping data. Native plugins are trusted programs; process isolation is not a sandbox.

---

# LaunchPad v0.98

## 中文

- **新增实验性插件功能**：支持插件安装与管理、搜索扩展、文件右键菜单、主页快捷操作及独立设置；提供 SDK、开发文档和两个示例。双击 `.qdtplugin` 可进入导入确认，确认后导入并启用。插件按需运行于独立进程，支持超时终止、错误日志与连续失败停用；原生插件仅应来自可信来源，进程隔离不是安全沙箱。
- **优化文件夹逻辑**：拖出、移动或移除条目后，文件夹只剩一个条目时自动解散，剩余条目保留原文件夹位置和自身显示设置；清理空文件夹，保留文件夹内排序与新建流程。
- **优化开机自启速度**：优先使用无延迟登录计划任务，保留注册表启动回退；延迟创建设置窗口，减少启动阶段工作量。实际启动时间取决于系统环境。
- **优化扩展文件图标**：插件、主题和备份分别使用紫色拼图、青色调色盘和蓝色备份箱角标，支持多尺寸显示；补充主题文件双击导入和系统文件夹图标。

本次为代码版本提交，安装包及 Release 附件尚未发布。

## English

- **Experimental plugins**: install and manage plugins with search, file context-menu actions, home quick actions and independent settings. Includes an SDK, documentation and two examples. Double-click `.qdtplugin` to confirm import and enable it. On-demand worker processes support timeouts, error logs and automatic disabling after repeated failures. Native plugins must be trusted; process isolation is not a security sandbox.
- **Folder behavior**: folders automatically dissolve when moving or removing items leaves one entry. The remaining entry retains the folder's position and its own appearance. Empty folders are removed while folder creation and internal sorting remain supported.
- **Startup performance**: prefer an immediate logon scheduled task with registry fallback, and defer settings-window creation. Actual startup time depends on the system.
- **File-type icons**: distinct purple puzzle, teal palette and blue archive badges identify plugin, theme and backup files at multiple sizes. Theme files support double-click import; system folders have a dedicated icon.

This is a source version submission. Installer and Release assets have not been published.

---

# LaunchPad v0.97.1

## 中文

- **更新增量更新方式**：将变化和新增的文件合并为一个 ZIP，每种部署类型只需一个增量包和一份清单，减少发行附件数量。保留双站下载、SHA-256 校验及失败回滚；版本不适用或文件校验失败时自动回退完整包。
- **缩减安装包大小**：安装器改为 NSIS，单 EXE 离线安装包从约 129 MB 缩减到约 45 MB，体积减少约 65%。保留原有界面风格、中英文、目录选择和旧版更新，配置与备份不受影响。

### 下载

- `LaunchPad-v0.97.1-win-x64-setup.exe`：推荐，单 EXE 离线安装或更新。
- `LaunchPad-v0.97.1-win-x64.zip`：包含运行环境的便携版。
- `LaunchPad-v0.97.1-win-x64-framework-dependent.zip`：需要 .NET 8 Desktop Runtime x64 的精简便携版。

支持 Windows 10 / 11 x64。安装包和 ZIP 均在 GitHub、Gitee 提供。v0.97 通过原有完整包方式升级，本版及后续版本支持合并增量 ZIP。增量 ZIP 和清单由应用自动使用，无需手动下载。历史发行版保持不变。

## English

- **Updated incremental delivery**: changed and added files are bundled into one ZIP, with one delta archive and one manifest per deployment flavor. This reduces release attachments while retaining mirror failover, SHA-256 checks and rollback. Unsupported baselines or failed verification fall back to a full package.
- **Smaller installer**: NSIS reduces the single EXE offline installer from approximately 129 MB to 45 MB, about 65% smaller. The existing visual style, Chinese/English UI, folder selection and in-place upgrades are retained; settings and backups are preserved.

### Downloads

- `LaunchPad-v0.97.1-win-x64-setup.exe`: recommended single EXE offline installation or upgrade.
- `LaunchPad-v0.97.1-win-x64.zip`: portable package with runtime included.
- `LaunchPad-v0.97.1-win-x64-framework-dependent.zip`: smaller portable package requiring .NET 8 Desktop Runtime x64.

Windows 10 / 11 x64. Setup and ZIP packages are available on both GitHub and Gitee. v0.97 migrates through its existing full-package update path; this and future versions support bundled deltas. Delta ZIPs and manifests are consumed automatically by the app. Historical releases are unchanged.
