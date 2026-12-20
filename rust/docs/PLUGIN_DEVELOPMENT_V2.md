# LaunchPad 插件开发指南（API v2）

本文是 LaunchPad 2.x（Rust 版宿主）的插件开发教程。**权威协议规范是 [PLUGIN_API_V2.md](PLUGIN_API_V2.md)**：本文与其冲突时，以协议文档为准。从 v1 插件迁移请直接阅读仓库 `docs/skills/launchpad-plugin-migration/SKILL.md`（迁移脚本与字段映射），设置页 v1 卡片的"查看迁移说明"按钮也会打开它。

## 1. 选择扩展点

| runtime | 适用场景 | 是否运行程序 |
| --- | --- | --- |
| `webPage` | 用本地 HTML/CSS/JS 替换某个分类的内容区；无可执行文件、无网络与系统 API。 | 否 |
| `appearance` | 声明图标边框/效果样式（`neumorphic` 新拟态或 `declarative` 声明式图层）；宿主渲染，非任意着色器。 | 否 |
| `native` | Windows EXE，UTF-8 JSON stdin/stdout 协议；Rust/C# 或任何满足协议的语言。 | 是 |

按扩展点选择 runtime。native 程序在当前用户权限下运行。权限声明控制宿主提供的接口，无法隔离 EXE 自己调用的操作系统接口。只安装可信来源的程序。

## 2. 最小 manifest（v2，camelCase）

`plugin.json` 必须位于包根目录。字段与校验规则（ID 正则、相对路径规则、`iconStyles` 上限 8、声明式效果数值范围等）见 [PLUGIN_API_V2.md](PLUGIN_API_V2.md) §清单校验。计算器示例（`rust/examples/plugins/calculator/plugin.json`）：

```json
{
  "id": "sample.calculator",
  "name": "Calculator / 计算器",
  "version": "1.0.0",
  "apiVersion": 2,
  "author": "LaunchPad examples",
  "description": "Type = followed by arithmetic / 输入 = 后跟算式，例如 = 12 * 3",
  "runtime": "native",
  "executable": "Calculator.exe",
  "lifetime": "session",
  "icon": "icon.svg",
  "searchPrefix": "=",
  "permissions": ["clipboard.write"],
  "commands": [
    { "id": "copy", "title": "Calculator help / 计算器用法", "context": false }
  ],
  "settings": [
    { "key": "digits", "title": "Decimal places (0–10) / 小数位数（0–10）", "default": "4" }
  ]
}
```

要点：

- `id` 全小写稳定（`^[a-z][a-z0-9.-]{2,79}$`）。**升级时不要改 id**：设置、快捷键、`Data` 数据目录与主题选择（`plugin:<id>:<style>`）都按 id 继承。
- `searchPrefix`：主搜索框输入该前缀 + 关键词后 250ms 去抖触发插件搜索；结果展示在应用结果下方的"插件结果"区。
- `supportsHotkey: true` 的插件可在 设置 → 快捷键 中登记全局热键（存于 `state.json`，与主界面/分类/其他插件冲突时会被拒绝）。
- `hasWindow: true` 的 native 插件可响应 `window` 请求打开自己的窗口（该请求不受 8 秒超时约束，进程也不占用 4 个并发槽位之一）。
- 权限只有四个：`clipboard.write`、`files.open`、`context.read`（读上下文路径）、`category.files.read`（webPage 分类文件）。未授权的 `action`/`contextPath` 会被宿主丢弃。
- 状态存于 `<数据目录>\Plugins\Data\<id>\state.json`（enabled、failures、最近 20 条错误、settings、hotkey），未知字段会被原样保留；插件自有数据写入请求中下发的 `dataDirectory`。

## 3. native 插件与进程协议

每次请求一行 UTF-8 JSON（camelCase：`apiVersion`、`id`、`method`、`query`、`command`、`value`、`contextPath`、`dataDirectory`、`windowTheme`、`language`、`settings`），回复同为一行并回显 `id`。`method` 为 `search` / `execute` / `window`。stdout 是协议通道，**日志一律写 stderr**。

`lifetime` 二选一：

- `call`：一请求一进程，8 秒超时，响应即杀进程（宿主以 Job Object 兜底回收）。
- `session`：进程常驻、按 id 并行应答；新搜索会先 `{"apiVersion":2,"id":…,"method":"cancel"}` 取消上一个；空闲 60 秒关 stdin、再 2 秒不退出则终止。搜索类插件建议 session。

**不要手写 JSON**，用 SDK：

- **Rust**：`rust/plugin-sdk/rust/lp-plugin-sdk`（workspace 成员 crate）。`run(handler)` 处理 call；`run_concurrent(handler)` 处理 session 并自动忽略 cancel。示例见 `rust/examples/plugins/calculator` 与 `pathtools` 的 `src/main.rs`。
- **C#/.NET**：`rust/plugin-sdk/dotnet/LaunchPad.PluginSdk.V2/Protocol.cs`（含 NativeAOT / self-contained 发布命令）。LaunchPad 2.x 没有共享 .NET 运行时，SharedDotNet DLL 需重新发布为独立 EXE。

失败与隔离：连续 3 次失败自动停用（卡片会显示错误日志）；全局最多 4 个并发插件进程；单条响应 ≤ 256 KiB / ≤ 20 条结果。

## 4. appearance 插件（图标样式）

manifest 中 `iconStyles`（≤8 项）声明样式：`renderer: "neumorphic"`（宿主内置新拟态效果，无 effect 字段）或 `"declarative"`（`effect` 图层模型，1–12 层 Fill/Stroke/Shadow/Noise/Stripes，形状 RoundedRectangle/Ellipse，支持 hover/press/pulse 动效）。数值范围与调色板变量（`$accent` 等）以 [PLUGIN_API_V2.md](PLUGIN_API_V2.md) 为准；C# 版渲染规则参考仓库 `Plugins/IconEffectDefinition.cs` 与 `Controls/DeclarativeIconDrawing.cs`。

- 启用后，样式出现在 主题中心与图标外观弹窗 的边框列表（`plugin:<id>:<styleId>`），并可通过 强度 / 装饰线宽 / 动画速度 滑条调节（存于主题 `IconEffects`）。
- 主题保存了对未启用/已卸载插件的引用时，自动回退 `icon_fallback_mode` 并在边框列表中提示。
- 图标用单色 SVG（子集规范见仓库 `docs/PLUGINS.md`"SVG 图标设计规范"：无脚本/样式/transform，元素与属性白名单，≤64 KiB / ≤128 元素），宿主按状态着色。示例：`rust/examples/plugins/creative-icon-effects`、`neumorphic-icons`。

## 5. 打包与本地验证

- 打包为 `.qdtplugin`（ZIP：`plugin.json` + `icon.svg` + 可执行文件 / 页面）：
  - Rust 示例：在 `rust/` 下运行 `powershell tools/Build-Plugins.ps1`，产物输出到 `rust/target/plugins/`。
  - 任意语言：`python docs/skills/launchpad-plugin-migration/scripts/package_plugin.py <payload-dir> <output.qdtplugin>`（v1 manifest 会被拒绝）。
- 安装：主窗口底栏"管理插件"或 设置 → 插件 → 安装插件…；导入前会显示开发者、来源、权限与信任提示；更新包不允许降级。
- 自动化测试务必用隔离数据目录（`LAUNCHPAD_DATA_DIR`/`LAUNCHPAD_LOCAL_DIR` 指向临时目录），不要读写真实 `%AppData%\LaunchPad`。

## 6. 为分类提供本地网页

从 [CategoryDesk](../examples/plugins/categorydesk/) 开始。安装并启用后，在设置 → 分类管理 → 页面内容选择示例页。当前示例显示分类名称和文件清单。试验时只绑定临时文件所在的分类。

1. 在清单的 `pages` 中指定稳定的页面 id、本地入口和名称，资源放在包内并用相对路径引用。只在需要分类文件时声明 `category.files.read`。准备可在网络请求被拒绝时正常工作的页面。
2. 先监听 `window.chrome.webview` 的 `message`，再发 `{type:"ready"}`。收到 `context` 后按 `apiVersion`、主题、语言和当前分类更新视图。重复收到上下文时应替换旧视图。收到 `visibility` 隐藏通知时暂停计时器。
3. 用 `files.list` 分页获取授权条目，每次 1 至 100 项。用返回的文件 id 读取数据，每次最多 65536 字节。宿主会重新核对分类和权限。不要传磁盘路径或用文件名构造 HTML。
4. 给每个请求生成独立的 `requestId`，只处理当前页面和分类仍在等待的 `files.result`。先检查 `ok`，切换分类后丢弃过期回复。示例中的固定 id 只用于演示单次请求。

```js
const bridge = window.chrome.webview
function readChunk(id, offset, requestId) {
  bridge.postMessage({type: "files.read", id, offset, count: 65536, requestId})
}
```

宿主按页面来源管理存储。备份前将需要保留的状态写入 localStorage，避免将缓存当作持久存储。若页面不能显示，先检查包是否启用、入口是否存在，再核对 WebView2 Runtime 与 GNU 构建目录旁的 WebView2Loader.dll。

## 7. 离线验证

在 rust 目录执行下列命令。最后一项需要 Windows 桌面、WebView2 和本地加载器，使用独立测试配置。它覆盖授权、页面切换、挂起恢复和存储恢复。

```powershell
./tools/Build-Plugins.ps1
cargo test --offline -p lp-plugins
./tools/Build-LaunchPad.ps1 -DebugBuild
cargo test --offline -p launchpad --test m7_composition -- --ignored --nocapture
```

排查 native 插件时先从命令行给 EXE 输入一行与 SDK 一致的请求，检查 stdout 是否仅包含一行 JSON 以及响应 id 是否匹配。再在宿主中验证快速改词、关闭面板、重复打开、停用、升级及保留设置。检查日志前先移除用户路径与文件内容。

## 8. 仓库内参考

- 协议与校验权威规范：[PLUGIN_API_V2.md](PLUGIN_API_V2.md)
- Rust SDK：`rust/plugin-sdk/rust/lp-plugin-sdk/src/lib.rs`
- C# SDK：`rust/plugin-sdk/dotnet/LaunchPad.PluginSdk.V2/`
- 可运行示例：`rust/examples/plugins/{calculator,pathtools}`（native）、`{categorydesk,creative-icon-effects,neumorphic-icons}`（webPage/appearance 清单迁移件）
- v1 → v2 迁移：`docs/skills/launchpad-plugin-migration/SKILL.md`（`migrate_manifest.py` 自动改写清单并保留 `plugin.v1.bak`）
- 开发规范 skill：`docs/skills/launchpad-plugin-development/SKILL.md`
