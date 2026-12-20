# LaunchPad Rust 行为差异说明（Behavior Changes）

本文记录 Rust 重构版（v2.0+）相较于 C# / WPF 版（v1.x）在需求允许或设计明确规定的前提下所做的行为调整。

## M0: `lp-core`

### 1. 名称排序规则（`entries::sort`）
- **C# 行为**：`EntrySortService.Order` 使用 `StringComparer.Create(CultureInfo.GetCultureInfo("zh-CN"), true)`（依赖 Windows NLS/ICU `zh-CN` 区域排序，通常按拼音序排列汉字，并将英文字符排在汉字之前或按区域权重交叉）。
- **Rust 行为**：按 `M0.md` 规定，使用“无声调拼音全拼 + 原文小写”作为二元组排序键（英文忽略大小写），执行稳定排序（`slice::sort_by`）。汉字按拼音字母序与英文拉丁字母统一交错排序，同音字按原文小写 Unicode 码点稳定区分，大小写仅差异的英文串保持原始相对顺序。

### 2. 应用搜索拼音匹配增强（`search`）
- **C# 行为**：`AppSearchMatcher` 仅对应用名称做 NFKC 规范化、字母数字提取和大小写折叠，通过子串、子序列和一次编辑距离匹配，不支持中文转拼音检索。
- **Rust 行为**：按 `M0.md` 规定保留全部原有匹配等级（精确=0、前缀=1、包含=2、子序列=3、一处拼写错误=4、路径=5），并在名称包含汉字时额外对拼音全拼与拼音首字母进行匹配，命中时归入第 3 级（与子序列同级），且按名称缓存归一化与拼音结果。

### 3. `Unknown` 条目（未知 `kind`）内存表示（`config`）
- **C# 行为**：反序列化前将非 `app` / `folder` 的条目从 `Entries` 剥离并保存在 `LauncherConfig.OriginalDocument` 中，保存时再插回原位。
- **Rust 行为**：`AppEntry::Unknown(serde_json::Value)` 直接保留在 `AppCategory.entries` 的原始下标处；提供 `visible_entries()` 供 UI 隐藏迭代，排序与移动操作跳过 `Unknown` 条目并保持其位置和 `GlobalOrder` 中的 `Id` 不变，序列化时原样输出。

## Windows 启动按钮

- 主窗口使用 Windows 任务栏按钮，收起时最小化，保留任务栏入口。恢复时沿用窗口定位设置。窗口在后台时，第一次单击任务栏图标会按 Windows 惯例切到前台。设置和其他弹窗仍不占用任务栏。
- 托盘左键从双击显示改为单击切换显隐。右键菜单、快捷键及再次运行 EXE 的行为保持不变。
- “设置 → 常规 → 行为”新增可选悬浮按钮，默认关闭。配置字段 `ShowFloatingButton` 和 `FloatingButtonPosition` 分别记录开关及虚拟桌面上的像素坐标，恢复时限制在最近的显示器工作区内。

## M4–M10 兼容性与验收范围

- 快捷方式按当前 SettingsWindow.xaml 提供 .lnk 独立副本和 .url 实际链接说明。旧 README 描述的解析开关在当前 C# 页面已不存在，Rust 保留旧配置字段。设置与弹窗采用 egui，尚未逐控件验证原来的 WPF 方向导航和 Tab 行为。
- 旧版 SharedDotNet 插件不会在 v2 宿主中执行。要迁移清单、改用独立进程协议并重新打包。LanTransfer 示例目前仅完成清单迁移校验，尚未提供 v2 可执行程序。
- GNU 构建使用同目录的 WebView2Loader.dll。网页插件依赖系统 WebView2，缺少任一组件时使用失败提示。原生主界面可单独运行。
- 文件搜索缓存可重建，日期按 UTC 展示。用户目录按 USERPROFILE 默认子目录分级，重定向路径可能被列入普通目录。
- Rust 备份包读取上限为 10000 项及 512 MiB，部分大型 C# 格式包会被拒绝。恢复的保护备份与落盘步骤同步执行。更新提示在设置窗口内显示阶段，暂无逐字节百分比。首版完整包有两个相同内容的文件名，增量只接受更早的 native 基线。
- 视频优先使用与主界面共享的 D3D11 设备。硬件路径初始化或首帧失败时重试 CPU 路径。两者的私有提交均受驱动和系统解码器影响，本机实测及限制见 [Rust 版说明](../README.md)。
