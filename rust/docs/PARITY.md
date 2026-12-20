# C# 与 Rust 功能对照

核对范围包括[根 README](../../README.md)、[设置窗口](../../SettingsWindow.xaml)、当前工作区的菜单与事件处理、[用户文档](../../docs/)和各阶段测试记录。以当前 C# 源码为准。路径省略 `crates/` 和各 crate 的 `src/`，UI 和 app 在 [launchpad](../crates/launchpad/src/) 下。

✅ 已有实现和相应验证。⚠️ 有行为差异、依赖环境或仍需手验。❌ 尚未交付。截图只验证可见状态。“审查”表示人工读代码，不能据此认定实体设备或系统变更验证通过。差异记录见 [BEHAVIOR_CHANGES](BEHAVIOR_CHANGES.md)。

## 主窗口、启动与导入

| 功能 | Rust 入口 | 证据 | 状态 |
|---|---|---|---|
| 单实例、再次运行唤出、命名管道转发 | lp-platform/single_instance，app/pipe | M1 管道测试 | ✅ |
| 透明圆角、位置、显隐动画、焦点 | lp-render，app/runner | M1、M10 自检 | ✅ |
| 首次引导、关于页重开 | ui/onboarding，app/popups | M4 截图 | ✅ |
| 分类选中、新建、空白关闭、滚轮和横向拖动 | ui/main_window/category_bar，ui/dialogs | M2 截图及逻辑测试 | ✅ |
| 分类边缘滚动、拖入后定位 | ui/main_window/external_drop，category_bar | M2/M3 自检、横拖和跨分类落点测试，外部拖入待手验 | ⚠️ |
| 小中大图标、自适应列、虚拟网格、滚动与底栏 | ui/main_window/grid_view，status_bar | M2 截图、M10 压测 | ✅ |
| 启动、参数、工作目录、最近打开时间 | lp-platform/launch，ui/main_window/actions | M1/M2 单测和审查，外部应用待手验 | ⚠️ |
| Shell 图标、缓存、自定义图标 | lp-platform/shell_icon，ui/main_window | M1/M2 截图 | ✅ |
| 外部文件、目录、快捷方式、网址导入、去重和分类提示 | lp-platform/import_fs，drop_target，ui/main_window/external_drop | M2 单测，真实拖入待手验 | ⚠️ |
| 打开文件夹、改名、退出恢复焦点、变形过渡 | ui/folder，ui/main_window | M2/M3 截图、鼠标和键盘焦点回归 | ✅ |
| 图片背景下主页和文件夹图标悬停缩放 | ui/main_window/grid_view，ui/folder | [kittest 绘制检查](../crates/launchpad/tests/ui_tests.rs) | ✅ |
| 连续排序、让位、预览、跨分类悬停及边缘滚动 | ui/main_window/drag_layer，lp-core/entries | M3 测试和截图 | ✅ |
| 放入文件夹、悬停展开、拖出收起、Esc 取消 | ui/main_window，ui/folder | M3 自检，M4 回归 | ✅ |

## 菜单、键盘、手柄和托盘

| 功能 | Rust 入口 | 证据 | 状态 |
|---|---|---|---|
| 打开条目、文件夹子项 | ui/menu，ui/main_window/actions | M2 截图、审查 | ✅ |
| 打开位置、复制路径、在终端打开、属性 | ui/menu，lp-platform/launch | 逐项审查，需 Shell 手验 | ⚠️ |
| 改名、选择图标、重置图标、编辑图标外观 | ui/dialogs，ui/icon_appearance，ui/menu | M2、M5 截图 | ✅ |
| 修改分类、移除条目、解散文件夹 | ui/main_window/actions，lp-core/entries | M2 单测、审查 | ✅ |
| 删除磁盘文件的独立确认和回收站调用 | ui/dialogs，ui/main_window/actions | 审查，未操作真实文件 | ⚠️ |
| 空白菜单添加应用、新建分类、设置、按添加时间/名称/打开时间排序 | ui/menu，lp-core/entries | M0 单测、M2 截图，名称排序差异见 M0 | ⚠️ |
| 分类菜单改名、删除 | ui/menu，ui/dialogs | M2 截图、审查 | ✅ |
| 插件上下文命令、停用、卸载提示 | ui/menu，lp-plugins | M6 权限及生命周期测试 | ✅ |
| 方向键、Enter、Esc、BrowserBack、焦点描边、自动滚动 | ui/nav，ui/main_window/actions，app/runner | M2/M8 测试 | ✅ |
| PageUp/PageDown、菜单键、Shift+F10、F3、Ctrl+F、F10 | ui/main_window/actions，app/runner | M2 审查，组合键待手验 | ⚠️ |
| Tab、Alt、设置弹窗方向导航、滑条与文本框按键 | app/runner，ui/settings | 需对照原 WPF 逐控件手验 | ⚠️ |
| XInput 十字键、摇杆、A/B/Back、LB/RB、X/Y、Start、前台轮询 | lp-platform/gamepad，app/runner | M2 映射审查，实体硬件待测 | ⚠️ |
| 托盘显示主界面、打开设置、退出 | lp-platform/tray，app/tray，ui/tray_menu | M4 浅色和深色截图 | ✅ |

## 设置窗口

| 页面与选项 | Rust 入口 | 证据 | 状态 |
|---|---|---|---|
| 通用中英切换、操作提示、完成保存 | ui/settings/pages_general，lp-core/i18n | M4 逻辑测试及截图 | ✅ |
| 开机启动、管理员启动、取消授权时还原 | lp-platform/startup，ui/settings/logic | M4 状态测试，UAC 与计划任务待手验 | ⚠️ |
| 最小化到托盘、单击/双击、启动后隐藏、失焦隐藏 | ui/settings/pages_general，app/runner | M4 状态测试及截图 | ✅ |
| 居中、鼠标附近、上次位置 | ui/settings/pages_general，lp-platform/window | M4 测试，多显示器待验 | ⚠️ |
| .lnk 副本与 .url 说明、保留旧配置字段 | ui/settings/pages_general，lp-platform/import_fs | M4.questions 核对现行 XAML | ✅ |
| 文件夹与分类各自悬停 0.3–5 秒、0.5/1/2 秒吸附 | ui/settings/widgets，logic | M4 单测 | ✅ |
| 主热键捕获、更改、冲突、录入期间暂停 | ui/hotkey_dialog，app/hotkeys | M4 测试，系统冲突待手验 | ⚠️ |
| 分类热键设置、改键、清除、允许关闭 | ui/settings/pages_general，app/hotkeys | M4 单测与截图 | ✅ |
| 插件热键设置、清除及冲突 | ui/settings/pages_general，lp-plugins | M6 安装和状态测试 | ✅ |
| 主页主题按钮、打开主题中心、浅/深/系统 | ui/settings/pages_appearance，app/popups_theme | M4/M5 截图 | ✅ |
| 图标小/中/大，动画关闭/快速/均衡/优化 | ui/settings/pages_appearance，lp-core/motion | M0、M4 单测 | ✅ |
| 分类新增、重命名、删除、拖动排序同步主页 | ui/settings/pages_manage | M4 自检 | ✅ |
| 分类页面内容绑定、恢复默认 | ui/settings/page_picker，app/category_pages | M7 截图和桌面集成 | ✅ |
| 备份与恢复、插件管理 | ui/settings/pages_manage，pages_plugins | 见下表 | ⚠️ |
| 关于页版本、路径、引导、检查更新 | ui/settings/pages_manage，app/updates | M4 截图、M9 离线测试，在线待验 | ⚠️ |

## 主题中心与媒体

| 功能 | Rust 入口 | 证据 | 状态 |
|---|---|---|---|
| 全局默认、分类继承、独立覆盖配色/背景/材质 | ui/theme_center，lp-core/theme | M5 测试与四种布局截图 | ✅ |
| 六套预设、编辑配色、HSV、实时预览、应用保存、取消、恢复默认 | ui/theme_center，widgets/color_picker | M5 自检 | ✅ |
| 保存/应用/删除预设，导入/导出 .qdtstylebackup 与素材 | lp-core/theme，app/popups_theme | M5 往返测试 | ✅ |
| 普通/磨砂、模糊强度、颜色深度、70% 默认、保留原背景 | ui/theme_center/view_right，lp-platform/window | [桌面模糊与实时透明度测试](../crates/launchpad/tests/glass_composition.rs)，旧系统回退待手验 | ⚠️ |
| 上传/清除、底色回退、遮罩、分类切换渐变 | ui/background，ui/theme_center | M5 图片截图 | ✅ |
| 图片、GIF、隐藏暂停、视频静音循环、同路径不重开 | lp-platform/media，ui/background | M5/M10 自检，编码器与显存差异 | ⚠️ |
| 图标底色、无边框/阴影/直线、方向与强度、恢复默认 | ui/icon_appearance，widgets/icon_surface | M5 截图 | ✅ |
| 两栏滚动、底部溢出提示 | ui/theme_center/view_left 和 view_right | M10 自检 | ✅ |

## 应用、文件与插件搜索

| 功能 | Rust 入口 | 证据 | 状态 |
|---|---|---|---|
| 应用及文件夹内应用、精确/缩写/模糊/拼音、前 30 项 | lp-core/search，ui/search | M0/M2 测试，拼音增强见差异 | ✅ |
| 文件匹配、层级排序、收窄、取消、总数和前 100 条 | lp-search | M8 单测与十万条压测 | ✅ |
| 首次扫描、缓存、文件变更、刷新、溢出重建、磁盘变化 | lp-search | M8 临时目录测试，整盘与热插拔待验 | ⚠️ |
| 文件图标、路径、日期、大小、索引状态和空态 | lp-platform/file_icons，ui/search | M8 截图，日期用 UTC | ⚠️ |
| Enter 选择再确认、应用启动、文件定位、Esc 清空 | ui/main_window/actions，lp-platform/explorer | M8 kittest，真实 Explorer 待手验 | ⚠️ |
| 安装、来源与权限提示、升级、启停、设置、错误、卸载 | lp-plugins/package，ui/settings/pages_plugins | M6 单测、截图 | ✅ |
| 插件栏、宿主面板、搜索前缀、快捷操作、窗口 | ui/plugin_panel，ui/main_window/plugin_host | M6 示例包和截图，外部窗口待验 | ⚠️ |
| call/session、并发、取消、超时、权限过滤、失败停用 | lp-plugins/process，wire | M6 集成测试 | ✅ |
| SVG、声明式效果、新拟态、强度/线宽/速度、停用回退 | widgets/icon_surface，ui/icon_appearance | M6 校验及悬停截图 | ✅ |
| 分类网页、虚拟源、CSP、上下文、授权文件、缓存与挂起 | lp-plugins/pages，app/category_pages | M7/M9 WebView2 集成测试 | ✅ |
| 页面失败回退、缺少运行时或加载器 | app/category_pages，ui/main_window/category_page | M7 无 DLL 自检，进程崩溃未测 | ⚠️ |
| API v1 识别、迁移、Rust 与 .NET SDK | lp-plugins，plugin-sdk | M6 六份清单，.NET 打包待验 | ⚠️ |
| LanTransfer 独立可执行示例 | 仅有 M6 清单迁移测试 | 缺少 v2 可运行示例 | ❌ |

## 配置、备份与发布

| 功能 | Rust 入口 | 证据 | 状态 |
|---|---|---|---|
| config.json 迁移、保留未知字段与条目、排序不丢失 | lp-core/config，entries | M0 单测、M9 迁移脚本 | ✅ |
| Icons、Backgrounds、ThemePresets、ThemeAssets、Backups 分目录 | lp-platform/paths，lp-services/backup | M5/M9 往返测试 | ✅ |
| 自动备份、手动保存、命名、导入、导出、删除、保留策略 | app/backups，lp-services/backup | M9 集成测试 | ✅ |
| 旧包及 Format 2、插件快照、localStorage、保护备份、恢复、回滚 | lp-core/backup_format，lp-services/backup | M9 集成与浏览器测试，容量差异 | ⚠️ |
| 恢复出厂保留备份、双击备份关联 | app/popups，app/pipe，lp-platform/registry | M9 审查，系统关联与重启待验 | ⚠️ |
| 自动/手动检查、忽略、稍后、双源、进度与取消 | app/updates，lp-services/update | M9 离线测试，线上待验 | ⚠️ |
| 增量选择、完整回退、哈希、替换、清理与回滚 | lp-core/update_manifest，lp-services/update | M9 临时目录测试，无正式 Rust 基线 | ⚠️ |
| NSIS 目录选择、旧版迁移、保留数据、卸载、完整包与校验 | installer/LaunchPad.nsi，tools | M9 构建及迁移，实际安装卸载待验 | ⚠️ |
