# LaunchPad 插件 API v2

Rust 版 LaunchPad（v2.0+）只运行 `ApiVersion: 2` 的插件。v1 包可以导入到磁盘并显示“需要迁移”，**不会执行**。迁移方法见 `docs/skills/launchpad-plugin-migration/SKILL.md`。

## 1. 与 v1 的差异总览

| 项 | v1 | v2 |
| --- | --- | --- |
| 包格式 | `.qdtplugin`（ZIP，根目录 plugin.json） | 不变 |
| 清单字段命名 | PascalCase | **camelCase** |
| ApiVersion | 1 | `apiVersion: 2` |
| Runtime | Native / SharedDotNet / Appearance / WebPage | **native / webPage / appearance**（移除 SharedDotNet） |
| 进程模型 | 每次调用启动一个进程 | `lifetime: "call"`（同 v1）或 **`"session"`**（常驻，多请求复用，搜索输入不再反复启动进程） |
| 协议 | 一行请求、一行响应、PascalCase | JSON Lines，camelCase，session 模式支持多请求、`cancel` 通知 |
| 声明式效果 | Effect.Version 1 | 不变（字段改 camelCase） |
| 网页插件消息 | `window.chrome.webview` 消息协议 | **不变**（只需改清单） |

.NET 插件迁移方式：用 NativeAOT 或 self-contained 单文件发布为 EXE，`runtime: "native"`。

## 2. 清单

```json
{
  "id": "yourname.calc",
  "name": "Calculator",
  "version": "1.0.0",
  "apiVersion": 2,
  "author": "Developer",
  "description": "...",
  "runtime": "native",
  "executable": "calc.exe",
  "lifetime": "session",
  "icon": "icon.svg",
  "searchPrefix": "=",
  "hasWindow": false,
  "supportsHotkey": false,
  "permissions": ["clipboard.write"],
  "commands": [{ "id": "copy", "title": "Copy", "context": false }],
  "settings": [{ "key": "digits", "title": "Decimals", "default": "4" }],
  "iconStyles": [],
  "pages": []
}
```

校验规则沿用 v1（`Plugins/PluginService.cs`）：id 正则 `^[a-z][a-z0-9.\-]{2,79}$`；executable 为包内相对 `.exe`，禁止绝对路径、`..`、符号链接；权限 `clipboard.write` / `files.open` / `context.read` / `category.files.read`；pages ≤ 8；iconStyles 的 `renderer` 为 `neumorphic` 或 `declarative`；SVG 图标规范不变。各 runtime 允许的字段与 v1 相同（webPage/appearance 不得声明 executable、commands 等）。未知字段保留但忽略。

`lifetime` 仅 native 有效，默认 `"call"`。

## 3. 进程协议（native）

编码：UTF-8，无 BOM，每条消息一行 JSON，`\n` 结尾。stdout 只能写协议消息；stderr 被读取并丢弃（最近错误写插件日志）。

### 请求

```json
{"apiVersion":2,"id":"r-17","method":"search","query":"12*3","command":null,"value":null,
 "contextPath":null,"dataDirectory":"C:/.../Plugins/Data/yourname.calc/files",
 "windowTheme":"Light","language":"zh-CN","settings":{"digits":"4"}}
```

`method`: `search` | `execute` | `window` | `cancel`（仅 session，`{"method":"cancel","id":"r-17"}` 表示取消该请求，插件可不回复）。

### 响应

```json
{"apiVersion":2,"id":"r-17","results":[{"title":"36","description":"Click to copy","command":"copy","value":"36"}],
 "message":null,"action":null,"value":null}
```

`action`: 省略 | `clipboard` | `open`，语义与限制同 v1（只在 execute 时生效、需对应权限、open 仅接受存在的绝对路径）。

### 生命周期

- **call**：宿主写一行请求后关闭 stdin，读到一行响应即结束进程（同 v1）。
- **session**：首次需要时启动；宿主可连续发送请求，插件按任意顺序回复（以 id 对应）。stdin 关闭即应退出。宿主在插件停用、升级、卸载、LaunchPad 退出或空闲 60 秒后关闭 stdin，2 秒未退出则终止进程。
- 限制：每次调用 8 秒（`window` 不限时且不占并发槽）；全局最多 4 个活动进程；同一插件的 search 请求新请求会取消旧请求；单条响应 ≤ 256 KiB；结果 ≤ 20 条；连续失败 3 次自动停用。
- 宿主对 search 输入去抖 250 ms。

## 4. 网页插件（webPage）

清单示例：

```json
{"id":"yourname.notes","name":"Notes","version":"1.0.0","apiVersion":2,"runtime":"webPage",
 "pages":[{"id":"notes","name":"Notes","entry":"index.html"}],"permissions":["category.files.read"]}
```

页面内消息协议（`context`、`ready`、`visibility`、`files.list`、`files.read`、`files.result`）、虚拟源、CSP、缓存与资源限制**与 v1 完全一致**，见 `docs/PLUGINS.md` “分类网页插件”及之后章节。`context.apiVersion` 改为 2。

## 5. 外观插件（appearance）

```json
{"id":"yourname.glow","name":"Glow","version":"1.0.0","apiVersion":2,"runtime":"appearance",
 "iconStyles":[{"id":"my-glow","name":"我的光晕","renderer":"declarative",
   "effect":{"version":1,"layers":[{"kind":"Shadow","color":"$accent","blur":8,"opacity":0.45}],
             "hover":{"scale":1.04,"y":-2,"duration":200},"press":{"scale":0.94,"duration":100},
             "pulseOpacity":0.8,"pulseDuration":1600}}]}
```

字段含义与取值范围同 `Plugins/IconEffectDefinition.cs`，仅改为 camelCase；枚举值（`Fill`/`Stroke`/`Shadow`/`Noise`/`Stripes`、`RoundedRectangle`/`Ellipse`）保持原样。主题中保存的样式键仍为 `plugin:<id>:<styleId>`，因此用户已有主题设置在插件迁移后（id 不变）自动恢复。

## 6. 数据目录

与 v1 相同：`%AppData%\LaunchPad\Plugins\Packages\<id>`、`Plugins\Data\<id>`（`state.json`、`files\`）、`Plugins\WebProfiles\<id>`。同 id 的 v2 包可直接覆盖已安装的 v1 包，保留设置、快捷键和数据。
