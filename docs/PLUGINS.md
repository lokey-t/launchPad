> 新开发者请从 [开发教程](PLUGIN_DEVELOPMENT.md) 和 [跨 AI skill](skills/launchpad-plugin-development/SKILL.md) 开始。本次新增示例插件只保留在维护者本地，以下历史示例说明不代表本次发布附带示例安装包。

# LaunchPad 插件开发 / Plugin development

当前插件 API 版本为 **1**。支持原生 EXE、复用 .NET 的独立进程插件，以及不执行代码的 Appearance 外观包。搜索、命令、设置面板由宿主绘制；HasWindow 插件可创建独立窗口。外观包通过声明组合绘制效果，详见文末“声明式图标效果”。

## 用户操作

1. 设置 → 插件 → 安装插件，选择 `.qdtplugin` 文件。
2. 在确认框中检查开发者、来源和访问能力，确认后直接导入并启用，无需再次手动启用。
3. 使用插件声明的搜索前缀；主页空白处右键 → 插件快捷操作；文件右键 → 插件操作。
4. 插件卡片可保存文本设置、停用、卸载并查看最近 20 条错误。连续失败 3 次自动停用，重新启用后重置失败计数。

**插件不是安全沙箱。** 独立进程改善故障隔离，但插件原生代码拥有当前用户的系统访问能力。清单权限只限制 LaunchPad 代为执行的接口，不能阻止插件自行读写文件或访问网络。安装包未包含签名认证或商城审核机制，只安装可信来源的插件。

## 最小清单

`.qdtplugin` 是 ZIP，`plugin.json` 必须位于根目录：

```json
{
  "Id": "yourname.plugin",
  "Name": "My plugin",
  "Version": "1.0.0",
  "ApiVersion": 1,
  "Author": "Developer",
  "Description": "What this plugin does",
  "Executable": "MyPlugin.exe",
  "SearchPrefix": "my",
  "Permissions": ["clipboard.write"],
  "Commands": [{"Id": "copy", "Title": "Copy result", "Context": false}],
  "Settings": [{"Key": "label", "Title": "Label", "Default": "Hello"}]
}
```

- `Id` 是稳定的反向域名式标识，小写字母开头，可含数字、点、短横线，3–80 字符。
- `ApiVersion` 与软件版本独立，当前仅支持整数 `1`，未知 API 拒绝安装，不静默运行。
- `Executable` 为包内相对 EXE 路径，不支持绝对路径、`..`、符号链接或命令行脚本入口。
- `SearchPrefix` 可省略。提供时，只有输入以该前缀开头才启动搜索。主程序延迟 250 ms 发起请求，输入改变、清空或隐藏主页时取消旧查询。
- `Commands` 必须声明搜索结果可执行的命令。`Context: true` 出现在文件右键菜单；其余命令出现在主页快捷操作菜单。
- `Settings` 第一阶段支持文本输入，插件自行解释数字或路径；不适合存储密码。所有项有独立“保存”按钮。
- `Permissions` 可声明 `clipboard.write`、`files.open`、`context.read`。没有 `context.read` 时主程序不会传入选中条目的路径。

## 进程协议

每次调用启动一个进程，标准输入传入一行 UTF-8 JSON，然后关闭 stdin。插件输出一行 JSON 响应；收到完整响应后宿主结束 worker，因此不要在响应后安排后台任务。不得把调试日志写入 stdout。stderr 会被持续读取并丢弃，避免阻塞；宿主协议错误与超时写入插件管理日志。

请求例子：

```json
{"ApiVersion":1,"Id":"request-id","Method":"search","Query":"12 * 3","Command":null,"Value":null,"ContextPath":null,"DataDirectory":"C:/.../Plugins/Data/yourname.plugin/files","Settings":{"label":"Hello"}}
```

- `Method` 为 `search` 或 `execute`。`Query` 已去除搜索前缀。
- `execute` 含 `Command`，点击搜索结果时附带对应 `Value`；文件菜单可附带 `ContextPath`。
- 响应必须原样返回请求 `Id`，`ApiVersion` 为 1。

搜索响应：

```json
{"ApiVersion":1,"Id":"request-id","Results":[{"Title":"36","Description":"Click to copy","Command":"copy","Value":"36"}]}
```

执行响应：

```json
{"ApiVersion":1,"Id":"request-id","Results":[],"Action":"clipboard","Value":"36","Message":"Copied"}
```

`Action` 可省略（只显示提示），或为 `clipboard` / `open`。只有用户点击执行时才能返回宿主操作；搜索阶段不允许副作用。`open` 只接受存在的绝对文件/目录路径，拒绝网址和任意 shell 命令。它可以打开可执行文件，因此仍要求用户信任插件。插件无法通过这些接口直接修改应用配置、分类或主题。

单次调用限时 8 秒，全局最多 4 个进程，同一插件串行。响应上限 256 Ki 字符，最多 20 条搜索结果。主程序取消、停用插件和正常退出时会终止活动 worker；这不是限制原生程序自行派生其他进程的系统沙箱。

## .NET SDK 与示例

`PluginSdk/LaunchPad.PluginSdk.csproj` 提供 Request、Response、Result 和 Runner。入口示例：

```csharp
await Runner.Run(request => Task.FromResult(new Response {
    Message = "Hello"
}));
```

Runner 自动回填 Id。插件依赖 SDK 项目，不应引用 LaunchPad 的 WPF 主程序集。

两份完整示例位于 `PluginExamples/`：

- Calculator：输入 `= 12 * 3`，点击结果复制；可设置小数位数。
- PathTools：输入 `path 关键词` 搜索指定目录的直接子项（最多扫描 500 项，不递归）；文件右键复制路径或打开所在目录；快捷操作打开配置目录。

```powershell
./tools/Build-PluginExamples.ps1 -Dotnet dotnet
# 面向未安装 .NET 8 的用户发布，附带独立运行环境：
./tools/Build-PluginExamples.ps1 -Dotnet dotnet -SelfContained
```

输出目录 `bin/PluginExamples/<构建ID>/` 含两个 `.qdtplugin`。默认包需要用户系统安装 .NET 8；LaunchPad 自带的运行环境不等于全局 .NET 安装。使用 `-SelfContained` 可离线独立运行，但插件包会明显变大。

## 数据、更新与边界

插件程序位于 `%AppData%/LaunchPad/Plugins/Packages/<id>`，设置、最近错误与专用 files 目录位于 `Plugins/Data/<id>`。软件自动更新不会覆盖它们。卸载保留数据；再次安装同 ID 时保留设置，通过界面确认导入后启用。相同 Id 的同版或新版包可直接覆盖安装，保留启用状态、设置和数据；没有静默插件自动更新。

应用备份现包含插件程序、设置、快捷键、独立数据及网页持久化存储；主题备份仅保留插件效果引用、参数与备用样式，不携带插件程序。不提供任意主界面 WPF/XAML 注入、插件商城或自动启动的后台常驻服务。独立窗口、用户配置的插件快捷键和声明式图标效果已支持，见后续章节。

## 验证

构建两个示例，再构建 `Tests/Plugins/Fixture/Fixture.csproj` 到独立目录，运行：

```powershell
dotnet run --project Tests/Plugins/PluginTests.csproj -- <示例包目录> <Fixture发布目录>
```

测试只使用临时目录，覆盖安装停用、搜索、执行、设置、权限、失败停用、取消、超时、压缩包越界和卸载数据保留。若使用私有目录中的 .NET SDK，测试子进程需可通过 `DOTNET_ROOT` 找到该运行时。

## English summary

API v1 runs trusted native EXE plugins as on-demand child processes. Use one JSON line per request/response over stdin/stdout, echo the request ID, and exit after replying. LaunchPad owns the UI: search results, context menus, quick actions and text settings. Prefix-based search is debounced and cancellable; calls time out after 8 seconds, three failures disable the plugin, and the last 20 host errors are retained. The import confirmation shows the trust notice and host permissions; confirming imports and enables the plugin in one step. This is process isolation, **not a security sandbox**; declared permissions gate host actions only. Application backups include plugin packages and persistent data; theme backups retain effect references and parameters only. See the two complete examples and SDK above; framework-dependent examples require a system .NET 8 runtime, while `-SelfContained` bundles one.


## Shared .NET runtime and plugin dock

New lightweight packages may declare `"Runtime":"SharedDotNet"`, `"DotNetMajor":8` and `"Executable":"Calculator.dll"`. They must target the same .NET major version as LaunchPad and use the updated SDK's UTF-8 stream runner. Include the DLL, its dependencies and .deps.json; do not bundle the .NET runtime. Optional `"Icon":"icon.svg"` supplies a monochrome SVG icon tinted with the current theme text color. See the SVG icon specification below. Legacy PNG manifests remain importable and use a monochrome vector fallback in the dock.

LaunchPad starts its own executable in worker mode in a separate process, before WPF or user configuration initialization. This reuses the host deployment's runtime (bundled runtime for self-contained LaunchPad, installed runtime for framework-dependent LaunchPad). Managed and native plugin dependencies resolve from the plugin package. The existing timeout, cancellation and host permission checks remain. This is **not a sandbox**: trusted native/.NET plugins still have the current user's OS access. Packages are extracted only into their own plugin directory and must never overwrite the host runtime. Future incompatible runtime requirements are rejected; use a compatible build or a self-contained native package.

The example build script now creates shared-runtime packages by default; `-SelfContained` retains standalone EXE packaging. Old EXE packages continue to work and are not automatically converted.

Enabled plugins appear in the bottom dock. Clicking opens a host-rendered panel with description, search entry, commands and settings, consistent with the application theme. This first panel does not load arbitrary plugin XAML or HTML. A separate custom plugin UI protocol is not yet provided.

### 中文说明

默认示例包现在复用主程序的 .NET，仍使用独立进程；完整便携版无需用户额外安装 .NET。精简版主程序继续使用系统运行环境。旧 EXE 插件仍可使用，不会自动缩小，需要重新打包。底栏显示已启用插件的单色 SVG 图标（未提供或旧 PNG 时使用统一矢量后备图标），点击进入统一风格的插件面板，可使用搜索、操作与独立设置。当前不支持插件任意注入 XAML/HTML 界面。共享运行环境不等于安全沙箱。


## 独立插件窗口（实验性）

`HasWindow: true` 使底栏点击发送 `Method: "window"`，插件可在独立进程创建自己的窗口。`WindowTheme` 提供启动时的 Light/Dark 基色。窗口请求不使用普通调用的 8 秒期限，也不占普通命令的并发槽位；关闭窗口后插件返回标准响应，停用插件/退出 LaunchPad 会终止进程。仍是可信代码，不是沙箱。原有搜索和 execute 超时保持不变。

独立窗口内的文件和网络访问由插件自行实现，宿主接口权限不能限制其直接系统调用。开发步骤见 [教程](PLUGIN_DEVELOPMENT.md)。


## SVG 图标设计规范 / SVG icon specification

- 清单使用 `"Icon": "icon.svg"`，文件必须随插件包提供。
- 画布建议 `viewBox="0 0 24 24"`，内容留出约 2 px 边距。默认显示 22 px；使用简洁、辨识度高的单色轮廓。
- 推荐 `fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"`。需要实心形状时可用 `fill="currentColor"`。
- 图标本身不添加背景板、描边容器、阴影或渐变。所有绘制颜色均由宿主映射为当前 `TextPrimaryBrush`，随全局和分类主题切换；不要把配色写死在 SVG 中。
- 支持 svg/g/path/rect/circle/ellipse/line/polyline/polygon，以及 title/desc。组可继承 fill/stroke/stroke-width。复杂变换请在设计工具中展开为路径。
- 不支持 script、事件属性、style/CSS、transform、use/href、外链、嵌入图片、滤镜、渐变或 DTD。单文件最大 64 KiB、128 个元素、16 层嵌套；单 path 的 d 最长 16384 字符。
- 旧 PNG 插件仍可导入，底栏以统一矢量图标代替位图，不会删除其原文件。
- 底栏按钮默认透明且无边框；按下时出现短暂背景并淡出，遵循应用动效设置。管理入口为图标加实际运行数量，已启用但空闲的插件不计数。没有安装插件时恢复原提示文本区域。

```xml
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"
     fill="none" stroke="currentColor" stroke-width="1.75"
     stroke-linecap="round" stroke-linejoin="round">
  <path d="M3 7H21M16 2L21 7 16 12M21 17H3M8 12L3 17 8 22"/>
</svg>
```

Use a 24×24 viewBox, 1.75 px rounded strokes and currentColor. Keep the icon monochrome without a background tile. The host uses its current text brush for both fills and strokes. Only the passive geometry subset above is supported; no scripts, CSS, transforms, references, raster content or external resources. Legacy PNG packages use a vector fallback. The manager badge counts active worker processes, not merely enabled plugins.


## 插件快捷键与升级 / Shortcuts and upgrades

清单可声明 `"SupportsHotkey": true`。用户可在设置 → 快捷键中配置插件的全局快捷键，动作与点击底栏图标一致：HasWindow 插件打开自己的窗口，其他插件打开宿主面板。默认未配置快捷键；停用或卸载后注销系统热键，启用后恢复。快捷键存放在插件独立 state.json 中，不由插件指定或静默修改；界面检查主快捷键、分类、其他插件和系统占用冲突。

同一 Id 的新版或同版包可覆盖安装。导入确认会显示新包的权限；先完成解压与校验，再取消旧进程、替换程序目录。保留启用状态、设置、快捷键和 Data 文件夹，失败时恢复旧程序；拒绝降级覆盖。升级中暂不接受该插件的新调用。底栏右键可禁用或删除插件；删除有确认并保留独立数据。

Declare `SupportsHotkey: true` to offer a user-configured global shortcut for the dock entry. Disabled/uninstalled plugins have no registered shortcut. Packages with the same Id and equal/newer versions can replace installed code after validation, preserving state and data. Active workers are stopped before replacement; failures roll back the code directory. Downgrades are rejected.

## 外观插件 / Appearance plugins

新拟态外观扩展无需后台进程，包内只需清单、可选 SVG 图标和说明。打包方法见 [开发教程](PLUGIN_DEVELOPMENT.md)。

清单设置 `Runtime: "Appearance"`，省略 Executable，并声明：
```json
"IconStyles": [{ "Id": "neumorphic", "Name": "新拟态", "Renderer": "Neumorphic" }]
```

启用后，主题中心的图标外观 → 边框样式显示此选项。宿主负责绘制跟随主题的双向柔和阴影，不执行插件代码。外观插件不能声明窗口、快捷键、命令、权限、搜索或设置。支持 Neumorphic 渲染器和下述 Declarative v1 组合渲染器。模式以 `plugin:插件Id:样式Id` 保存；停用或卸载后回退到记录的备用样式（旧主题没有记录时为无边框），保留选择，重新启用即可恢复。安装此插件需要支持 Appearance 的新版主程序。

Appearance packages contain declarations and assets only, with no executable or worker process. Enable the plugin to add its styles to Theme Center → Icon appearance → Border style. The host renders the currently supported Neumorphic style using the theme palette. Saved style IDs survive disable/uninstall and resume when the plugin is enabled again. Older hosts must be updated before importing these packages.

## 声明式图标效果 / Declarative icon effects

第一阶段绘制扩展支持 `Renderer: "Declarative"`，无需为每个新组合更新主程序。字段定义见 `Plugins/IconEffectDefinition.cs`，打包方式见 [开发教程](PLUGIN_DEVELOPMENT.md)。导入并启用后在主题中心 → 图标外观 → 边框样式选择效果，调整强度、装饰线宽、动画速度，悬停或按下预览体验交互。材质是图标装饰，不是 Windows 跨窗口模糊。

最小贡献（加入 Appearance 清单的 IconStyles 数组）：

```json
{
  "Id": "my-glow",
  "Name": "我的光晕",
  "Renderer": "Declarative",
  "Effect": {
    "Version": 1,
    "Layers": [
      { "Kind": "Shadow", "Color": "$accent", "Blur": 8, "Opacity": 0.45 },
      { "Kind": "Fill", "Color": "$surface" },
      { "Kind": "Stroke", "Color": "$accent", "Width": 1.5 }
    ],
    "Hover": { "Scale": 1.04, "Y": -2, "Duration": 200 },
    "Press": { "Scale": 0.94, "Duration": 100 },
    "PulseOpacity": 0.8,
    "PulseDuration": 1600
  }
}
```

### 图层与颜色

图层按数组顺序绘制在图标内容下方、原有底色上方。支持 `Fill` 填充、`Stroke` 外描边、`Shadow` 柔和扩散阴影、`Noise` 固定颗粒纹理、`Stripes` 拉丝纹理。阴影仅是本图层的扩散绘制，不采样桌面或其他窗口。纹理内建生成，不加载任意图片、脚本、XAML、着色器或外部网址。

| 字段 | 范围 / 说明 |
| --- | --- |
| Shape | RoundedRectangle（默认）或 Ellipse |
| Color | `#RRGGBB`、`#AARRGGBB`，或主题颜色变量 |
| Gradient | 可选 2–8 个 `{ Color, Offset }`，Offset 为 0–1 且递增；覆盖 Color |
| Angle | -360–360°，控制渐变或条纹方向，默认 45 |
| Opacity | 0–1，默认 1 |
| Width | 0–8，描边/条纹宽度，默认 1 |
| Blur | 0–16，阴影扩散，默认 6 |
| X / Y | -16–16，图层偏移，默认 0 |
| Radius | 0–0.5，相对于图标短边的圆角比例，默认 0.2 |
| Spacing | 3–24，纹理条纹间距，默认 6 |

尺寸使用 WPF DIP（随系统缩放），单个渲染表面限制为 512×512。颜色变量：`$surface` 当前主题背景色、`$accent` 强调色、`$text` 文字色、`$background` 图标底色（含有效底色不透明度及单项覆盖）。所有类型最多 12 层，阴影固定 12 个采样层、颗粒固定 180 点。绘制结果缓存并冻结，仅在尺寸、主题或参数变化时重建。

### 交互动画与参数

Hover、Press 的字段均可省略：Duration 默认 180 ms（50–2000）；Scale 默认 1（0.8–1.2）；Rotation 默认 0（-30–30°）；X / Y 默认 0（-12–12）；Opacity 默认 1（0–1）。这些变换仅作用于装饰层，不修改图标内容、布局占位、命中范围或宿主拖拽动画。

PulseOpacity 默认 1（不循环；最小 0.3），PulseDuration 默认 1600 ms（500–10000），往复改变装饰层不透明度。鼠标离开/失去捕获恢复交互状态。隐藏、卸载控件或停用插件时停止动画；遵循软件动效模式和系统减少动画设置。最终时长也受用户设置的动画速度影响。

用户参数以 `ThemeProfile.IconEffects["plugin:插件Id:样式Id"]` 保存：Strength（0–1）、BorderScale（0.25–2）、Speed（0.25–2），默认均为 1。独立于插件包，支持全局/分类主题、预设导入导出。参数编辑可取消、保存或恢复默认值。停用/卸载只去除绘制，不删除已选模式及参数；再次启用恢复。主题文件不携带插件包本身，目标设备需安装对应插件。

### 验证和兼容性

清单在导入和读取时验证图层种类、颜色、数量和数值边界，拒绝未知渲染器及 Effect.Version；绘制异常恢复原有底色和图标内容。现有 Neumorphic 包及 EXE/SharedDotNet 插件保持兼容。旧版宿主不认识 Declarative 时会拒绝此插件，需要先更新软件。

此阶段允许通过配置组合新效果，**不提供任意代码算法、WPF 注入或系统窗口材质接口**。实验性代码绘制需要单独的执行隔离、资源预算和兼容协议，不能通过在声明中嵌入代码启用。

```powershell
dotnet run --project Tests/DeclarativeEffects/DeclarativeEffectsTests.csproj -- <CreativeIconEffects.qdtplugin 路径>
```

测试使用临时配置，覆盖包校验、分类隔离、主题导入导出、实际参数界面保存、鼠标动效、关闭动效与停用恢复。

### English

`Renderer: "Declarative"` with `Effect.Version: 1` accepts up to 12 passive Fill/Stroke/Shadow/Noise/Stripes layers. Compose new materials and border appearances without new host code. Solid colors and ordered linear gradients may reference `$surface`, `$accent`, `$text`, or `$background` (including effective per-icon background opacity). Shadow diffusion and textures are generated locally; no external assets or executable drawing code is loaded.

Hover, press and optional opacity pulse animate decorations only. Layout, icon artwork and hit testing remain controlled by the host. Hidden/unloaded/disabled effects stop animations; app/system animation preferences apply. Strength, stroke scale and speed have live previews, are saved per theme/style, and survive category overrides, theme archives, plugin disable and reinstallation. Theme archives do not bundle plugins. Invalid declarations are rejected and rendering failures fall back to the original icon background. This phase does not expose arbitrary code rendering or cross-window material effects.

## 分类网页插件 / Category page plugins

`Runtime: "WebPage"` 提供本地 HTML/CSS/JavaScript 分类页面。设置 → 分类管理 → 页面内容可绑定某个分类；默认文件列表始终可恢复，原条目不删除。运行依赖 Windows 10 1809+ 和 Microsoft Edge WebView2 Runtime。宿主使用 WebView2CompositionControl，以便与 WPF 透明窗口、导航及弹层共同显示。

```json
{
  "Id": "yourname.workspace",
  "Name": "Workspace",
  "Version": "1.0.0",
  "ApiVersion": 1,
  "Runtime": "WebPage",
  "Pages": [{ "Id": "home", "Name": "Home", "Entry": "index.html" }]
}
```

网页包不声明 Executable、Commands、Settings、IconStyles、HasWindow、SupportsHotkey 或 SearchPrefix；这些字段可省略。Permissions 可省略，或仅声明 `category.files.read` 以只读访问绑定分类。Pages 最多 8 页，Id 为 2–40 位小写字母开头的字母/数字/短横线，Name 最多 60 字符，Entry 必须是包内相对 `.html` 路径且不超过 2 MiB。支持包内 HTML、CSS、JS、JSON、PNG、JPEG、WebP、SVG、WOFF2，单资源最多 8 MiB，路径遵循现有包路径验证。

页面位于按插件 Id 和分类 Id 派生的独立 HTTPS 虚拟源。宿主拦截资源请求，只读取当前插件包允许类型的文件；不向网页提供宿主对象。CSP 限制外网请求、框架、worker、对象、表单提交，禁止跨源导航、新窗口、下载、浏览器权限请求和 WebRTC 接口。脚本与样式可内联，也可引用同包文件。不提供任意文件路径、进程启动或系统剪贴板接口。SVG 作为网页资源受页面策略约束；清单 Icon 的 SVG 仍受宿主被动图标解析规范限制。不要把原生插件的系统访问能力与网页插件混为一谈。

页面初始化协议：

```javascript
window.chrome.webview.addEventListener('message', event => {
  const data = event.data;
  if (data.type === 'context') {
    // data.apiVersion === 1
    // data.category: { id, name }，仅当前分类，不包含文件或其他分类
    // data.theme: { surface, accent, text, mode }，mode 为 Light / Dark
    // data.language: 当前语言代码
    // data.motion: 是否允许动效
    // data.viewport: { width, height }，单位 DIP
    // data.active: true
  }
});
window.chrome.webview.postMessage({ type: 'ready' });
```

宿主在加载完成、页面请求 ready、尺寸和主题更新时发送 context。除 ready 外，还支持下述受权限控制的 files.list / files.read。消息最大 2048 字符。使用 `textContent` 显示名称等数据，不把数据拼接成 HTML 或执行代码。

切换分类、搜索、隐藏主窗口时缓存已加载页面并暂停浏览器；停用、更新、卸载插件时清除缓存。隐藏或释放前尝试发送 `{type:'visibility', active:false}`，但不能依赖该消息完成保存，应在编辑发生时立即保存。LocalStorage/IndexedDB 按插件及分类隔离，WebView 配置存放于 `Plugins/WebProfiles/<plugin-id>`，保留于停用/升级/卸载后，加入应用备份，但不加入主题备份。最近 3 个分类页面保留在内存中，只有一个活动页面，缓存命中时直接恢复原页面、输入和滚动状态。隐藏页面调用 TrySuspendAsync 暂停浏览器；暂停失败或尚未加载完成的页面直接释放。缓存超过 3 个时淘汰最近最少使用的页面，闲置超过 10 分钟的隐藏页面也会释放，因此仍需在编辑发生时持久化重要数据。单页面生命周期最多传送 64 MiB 的包内资源，同时最多处理 8 个资源读取请求；磁盘读取在后台完成。ready 消息限流为每 200 ms 最多一次上下文回复。

加载失败/运行进程失败/首次加载超过 20 秒时回退文件列表，提供重试和永久恢复入口。缺少运行时时提供官方组件下载网页入口。插件不可用时保留绑定，启用后可恢复。网页区域不支持外部文件拖放，避免与主页导入混淆；在现有文件拖拽期间悬停切换分类，暂缓加载网页，以保留原文件放置目标。主程序搜索时显示原文件列表，清空搜索后恢复页面。页面键盘输入和滚动由网页组件处理。

维护者使用本地分类工作台包进行以下回归测试（样例包不随本次远程发布提供）；不依赖私有示例的开发步骤见 [教程](PLUGIN_DEVELOPMENT.md)：

```powershell
dotnet run --project Tests/CategoryPages/CategoryPageTests.csproj -- <CategoryDesk.qdtplugin 路径>
```

Tests use isolated temporary data and real WebView2 rendering. WebPage packages contribute local HTML pages only, bound through category settings. The host preserves original files and restores their list on failure or plugin disable. Category/plugin-specific origins isolate browser storage. An optional category.files.read permission grants read-only access to entries in the bound category via ID-based messages. No arbitrary filesystem paths, writes, shell, clipboard or network bridge is exposed. Up to three loaded category pages are cached and suspended on switch, search or hide; eviction, plugin changes and app exit dispose them. Save changes promptly rather than relying on unload notifications. Browser storage is not part of app/theme backups. The included Category Desk sample provides bilingual theme-aware tasks, notes and category file previews.


### 分类文件只读接口 / Category file read API

清单增加 `"Permissions": ["category.files.read"]`。导入或升级确认框会显示这项访问能力；旧包没有此权限，保持无法读取文件。context.capabilities.categoryFilesRead 表示当前是否获得访问能力。

```javascript
window.chrome.webview.postMessage({
  type: 'files.list', requestId: 'list-1', offset: 0, limit: 100
});
window.chrome.webview.postMessage({
  type: 'files.read', requestId: 'read-1', id: '列表返回的条目 Id',
  offset: 0, count: 65536
});
window.chrome.webview.addEventListener('message', ({data}) => {
  if (data.type !== 'files.result') return;
  // { requestId, ok, result, error }
});
```

- files.list：每页 1–100 项，返回 `{items, nextOffset}`；nextOffset 为 null 时结束。每项有 id、name、kind、folderId、extension、size、readable，不暴露绝对路径。kind 为 file / directory / folder / missing。folder 是启动台的分组，分组里的文件也会返回，以 folderId 关联；磁盘目录不递归展开。
- files.read：按条目 Id 读取，返回 `{id, offset, size, base64, eof}`，offset/size 单位为字节；单次 1–65536 字节，可继续分块读取完整文件，无整文件大小限制。网页使用 atob 解码；文本应作为文本显示，避免执行文件中的 HTML 或脚本。
- 同页面最多 4 个并发文件请求；忙碌返回 busy。其余错误码：access_denied / file_unavailable / invalid_request。页面隐藏或关闭取消读取，不再发送内容。每次调用及返回前检查绑定、插件启用状态、权限和当前分类成员；跨分类 Id、已移除条目、路径字符串不能绕过检查。
- 只读常规文件，不执行快捷方式或应用，不写入/删除文件，不递归读取磁盘目录，不跟随符号链接或连接点。磁盘文件若不存在或无法读取会返回错误，原分类条目不受影响。仅页面请求才读取内容，不随 context 自动传送文件。
- 文件列表入口仅在至少安装一个包含 Pages 的插件时显示。已停用的页面插件仍可在弹窗中看到，但不能选用；最后一个页面插件卸载后入口隐藏。弹窗允许取消、保存、恢复默认列表，并沿用主题颜色、圆角卡片和应用动效。

CategoryDesk 1.1.0 adds a file section with refresh, text and image previews. Its inline preview caps text at 1 MiB and images at 8 MiB; these are sample UI limits, not total-file limits of the chunked API. Only explicit category entry IDs are accepted; there is no path-based filesystem bridge, directory traversal, write or execute operation. Virtual launcher folder children are included; disk directories are metadata-only. Losing membership, binding or permission revokes access. Install/upgrade confirmation displays the new read permission.


### 加载过渡与缓存 / Loading and cache lifecycle

主窗口显示后在空闲阶段预热已绑定页面插件的浏览器环境，最多 3 个；预热不加载插件脚本，也不读取分类文件。首次显示使用主题骨架与轻微呼吸/旋转动效，加载成功后短暂交接到真实页面，关闭应用动效时显示静态占位。用户可点击“显示文件列表”取消本次加载，绑定保留，可重试。缓存命中不显示加载占位、不人为延迟显示。

页面恢复时收到 visibility(active:true) 和最新 context；暂停时收到 visibility(active:false)。插件应取消自己的等待状态，恢复时按需刷新列表，不要清空用户未提交的输入。宿主隐藏后拒绝新增文件请求并取消进行中的读取；暂停消息是尽力发送，不能代替即时存储。CategoryDesk 1.2.0 示例已加入恢复时刷新文件列表和隐藏时取消等待。

Environment prewarming does not execute plugin scripts. Cold opens use a theme-aware skeleton that can be cancelled; warm opens reuse the live page without an artificial animation delay. Hidden pages are suspended using WebView2 and disposed if suspension fails. Caching is bounded to three pages, with inactive expiry after ten minutes. Plugins should process visibility messages, persist edits promptly and refresh only necessary data on resume. The runtime can still impose cold-start latency; cache reuse does not guarantee instantaneous first launch.


### 备份兼容性 / Backup compatibility

应用备份保持 `.qdtbackup` 和 `config.json`，新信封为 FormatVersion 2 / PluginSnapshotVersion 1，`plugins/Packages`、`plugins/Data`、`plugins/WebProfiles` 保存插件程序和持久化文件。网页存储包含 LocalStorage、IndexedDB 与文件存储；活动页面的 LocalStorage 额外通过浏览器协议提取实时值，恢复时在页面脚本执行前应用，避免浏览器延迟落盘造成笔记丢失。浏览器缓存、锁文件、Cookie、网络状态和临时会话不保存。捕获时校验文件集合及两次读取的内容，检测写入或占用时不生成不完整备份，自动备份稍后重试。静态素材和插件快照各限制 512 MiB，超限明确报错，不静默省略。插件更改会触发自动检查，独立文件修改由周期检查发现。必须先启用自动备份。

恢复先停止插件进程并关闭网页，保存恢复前备份，再通过暂存目录与回滚目录替换插件。旧备份没有插件快照时保留现有插件。新备份恢复插件集合（不是合并安装），因此可恢复到备份中原有的插件版本。恢复出厂设置移除全部插件和数据，保留备份点。备份可能含可执行程序，只恢复可信来源的文件。

插件 API v1 和旧 Native / SharedDotNet / Appearance / WebPage 清单继续使用现有验证与调用规则。未知插件状态字段保留；不支持的未来插件包保留在备份和磁盘中，但不会绕过宿主校验运行。旧主程序可以读取新信封的配置和素材，但不具备后来新增的插件恢复能力；无法保证尚未实现的新 API 在旧宿主执行。未来升级应保留 v1 读取器，增加迁移器而不是复用已有版本号改变含义。

Application backups include plugin packages, state, hotkeys, data and persistent browser storage. Theme archives include references, effect parameters and the preceding built-in border style only. Importing or applying a plugin theme requires confirmation. Missing/disabled effects use the saved fallback without deleting their settings. Legacy themes without fallback metadata use no border; their historical style cannot be reconstructed.

Older application backups leave installed plugins untouched. Format 2 restores the plugin snapshot after stopping workers and closing browser views, with directory rollback on commit failure. Unsupported future plugins are retained but never executed by bypassing validation. Existing API v1 remains supported; older hosts cannot implement features introduced after their release.
