# API v1 → v2 field mapping

Source of truth: `rust/docs/PLUGIN_API_V2.md`. All keys become camelCase (first letter lowercased); values keep their meaning unless listed.

## Manifest (`plugin.json`)

| v1 | v2 | Notes |
| --- | --- | --- |
| `Id` | `id` | Must stay identical to keep user data. |
| `Name`, `Version`, `Author`, `Description`, `Icon` | `name`, `version`, `author`, `description`, `icon` | |
| `ApiVersion: 1` | `apiVersion: 2` | Hosts reject unknown versions. |
| `Runtime: "Native"` | `runtime: "native"` | |
| `Runtime: "SharedDotNet"` | `runtime: "native"` | Republish as EXE; `executable` ends in `.exe`. |
| `Runtime: "WebPage"` | `runtime: "webPage"` | |
| `Runtime: "Appearance"` | `runtime: "appearance"` | |
| `DotNetMajor` | — | Removed. |
| `Executable` | `executable` | Relative `.exe` inside the package. |
| — | `lifetime` | `"call"` (default) or `"session"`; native only. |
| `SearchPrefix`, `HasWindow`, `SupportsHotkey` | `searchPrefix`, `hasWindow`, `supportsHotkey` | |
| `Permissions` | `permissions` | Values unchanged: `clipboard.write`, `files.open`, `context.read`, `category.files.read`. |
| `Commands[{Id,Title,Context}]` | `commands[{id,title,context}]` | |
| `Settings[{Key,Title,Default}]` | `settings[{key,title,default}]` | |
| `Pages[{Id,Name,Entry}]` | `pages[{id,name,entry}]` | |
| `IconStyles[{Id,Name,Renderer,Effect}]` | `iconStyles[{id,name,renderer,effect}]` | `renderer`: `neumorphic` / `declarative`. |

### Declarative effect

`Version, Layers, Hover, Press, PulseOpacity, PulseDuration` → `version, layers, hover, press, pulseOpacity, pulseDuration`.
Layer `Kind, Shape, Color, Gradient[{Color,Offset}], Angle, Opacity, Width, Blur, X, Y, Radius, Spacing` → `kind, shape, color, gradient[{color,offset}], angle, opacity, width, blur, x, y, radius, spacing`.
Motion `Duration, Scale, Rotation, X, Y, Opacity` → camelCase. **Enum values do not change**: `Fill/Stroke/Shadow/Noise/Stripes`, `RoundedRectangle/Ellipse`, `$surface/$accent/$text/$background`, `#RRGGBB/#AARRGGBB`. Ranges are unchanged.

## Worker request

| v1 | v2 |
| --- | --- |
| `ApiVersion: 1` | `apiVersion: 2` |
| `Id`, `Method`, `Query`, `Command`, `Value`, `ContextPath`, `DataDirectory`, `WindowTheme`, `Settings` | `id`, `method`, `query`, `command`, `value`, `contextPath`, `dataDirectory`, `windowTheme`, `settings` |
| — | `language` (`zh-CN` / `en-US`) |
| `Method`: `search`/`execute`/`window` | same, plus `cancel` (session only, no reply required) |

## Worker response

| v1 | v2 |
| --- | --- |
| `ApiVersion`, `Id`, `Results[{Title,Description,Command,Value}]`, `Message`, `Action`, `Value` | `apiVersion`, `id`, `results[{title,description,command,value}]`, `message`, `action`, `value` |

`action` remains `clipboard` / `open` / omitted, allowed only for `execute` and gated by permissions. Limits are unchanged: 8 s per call (not for `window`), 256 KiB per response, 20 results, 4 concurrent workers, 3 consecutive failures disable the plugin.

## Process model

- v1: one process per call.
- v2 `call`: identical to v1.
- v2 `session`: one long-lived process; requests and responses are matched by `id`; the host may send a newer `search` that supersedes an older one (optionally preceded by `cancel`); stdin closes after 60 s idle, on disable/uninstall/upgrade or when LaunchPad exits, followed by termination after 2 s.

## Web page messages

Unchanged (`context`, `ready`, `visibility`, `files.list`, `files.read`, `files.result`). `context.apiVersion` is 2.
