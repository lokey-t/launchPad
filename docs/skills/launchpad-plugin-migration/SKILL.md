---
name: launchpad-plugin-migration
description: Migrate a LaunchPad desktop launcher plugin (.qdtplugin) from API v1 (LaunchPad 1.x, C#/WPF) to API v2 (LaunchPad 2.x, Rust). Use when an old plugin shows "需要迁移 / needs migration", when converting plugin.json, SharedDotNet workers, native workers, web page plugins or appearance plugins to the new host.
---

# LaunchPad plugin migration (API v1 → v2)

Plain Markdown; usable by any AI or developer that can read files and run Python 3. LaunchPad 2.x only runs `apiVersion: 2` packages. v1 packages stay on disk and show “需要迁移 / needs migration”; they never run. Keep the plugin **id** unchanged: settings, hotkeys, the `Data` folder, web storage and theme selections (`plugin:<id>:<style>`) then carry over automatically when the v2 package is installed over the old one.

Authoritative contract: `rust/docs/PLUGIN_API_V2.md` in the LaunchPad repository. Field mapping: [references/v1-to-v2.md](references/v1-to-v2.md).

## 1. Identify the plugin type

Read `plugin.json` (`Runtime`, default `Native`):

| v1 Runtime | v2 runtime | Work required |
| --- | --- | --- |
| `WebPage` | `webPage` | Manifest only. Page messages are unchanged; `context.apiVersion` becomes 2. |
| `Appearance` | `appearance` | Manifest only. `Neumorphic`/`Declarative` → `neumorphic`/`declarative`; effect fields become camelCase, enum values (`Shadow`, `Ellipse`, `$accent`…) stay. |
| `Native` (EXE) | `native` | Manifest + worker protocol: camelCase JSON, `apiVersion: 2`. Rebuild. |
| `SharedDotNet` (DLL) | `native` | Republish as a standalone EXE (NativeAOT or self-contained single file) and switch to the v2 protocol. There is no shared .NET runtime in LaunchPad 2.x. |

## 2. Convert the manifest

```text
python scripts/migrate_manifest.py <payload-dir-or-plugin.json> --check   # report only
python scripts/migrate_manifest.py <payload-dir-or-plugin.json>           # rewrite in place, keeps plugin.v1.bak
```

The script renames keys to camelCase (including commands, settings, pages, iconStyles, effect layers and gradient stops), maps runtimes and renderers, removes `DotNetMajor`, sets `apiVersion: 2`, adds `lifetime: "call"` for native plugins and prints every `MANUAL:` step that remains. Do not hand-edit values other than those it reports.

## 3. Update executable workers (native / former SharedDotNet)

1. Protocol: one UTF-8 JSON object per line on stdin/stdout; camelCase fields (`apiVersion`, `id`, `method`, `query`, `command`, `value`, `contextPath`, `dataDirectory`, `windowTheme`, `language`, `settings`); responses echo `id` with `apiVersion: 2` and use `results`, `message`, `action`, `value`. Never write logs to stdout.
2. Choose a lifetime:
   - `call` (default, same as v1): read one request, write one response, exit.
   - `session` (recommended for search-as-you-type): keep reading lines until stdin closes, answer each request by `id`, ignore or honour `{"method":"cancel","id":…}`. The host closes stdin after 60 s idle.
3. Use an SDK instead of hand-written JSON:
   - Rust: [references/sdk-rust.md](references/sdk-rust.md)
   - C#/.NET: [references/sdk-dotnet.md](references/sdk-dotnet.md) (NativeAOT publish)
4. `hasWindow` plugins still receive `method: "window"` and must reply only after their window closes.

## 4. Package

```text
python scripts/package_plugin.py <payload-dir> <output.qdtplugin>
```

It refuses v1 manifests, checks paths/limits and that the declared executable, pages and icon exist. The LaunchPad import validator remains authoritative.

## 5. Verify (in an isolated LaunchPad data directory, never the user's real profile)

- Import the new package over the installed v1 plugin: it must keep enabled state, settings, hotkey and data.
- Exercise search prefix, every command (including context-menu commands with `context.read`), settings save, `window` (if any), disable/enable, uninstall (data retained).
- Web pages: theme/language switch, hide/resume, files.list/files.read permission behaviour.
- Appearance: light/dark, motion off, theme export/import keeps the selection.
- Report what was verified and any limitation. Publishing requires the user's explicit request.

---

## 中文速览

LaunchPad 2.x（Rust 版）只运行 `apiVersion: 2` 插件；旧插件不会执行，界面显示“需要迁移”。**保持插件 id 不变**，安装 v2 包覆盖旧包即可继承设置、快捷键、数据与主题中的效果选择。

1. 运行 `python scripts/migrate_manifest.py <目录或 plugin.json> --check` 查看需要处理的项目，去掉 `--check` 即自动改写清单（保留 `plugin.v1.bak`）。
2. 网页插件、外观插件：只需改清单。
3. 原生 EXE 插件：协议字段改为 camelCase、`apiVersion: 2`，用 v2 SDK 重新编译；搜索类插件建议 `lifetime: "session"`（常驻进程，循环读取请求，stdin 关闭即退出）。
4. SharedDotNet 插件：2.x 不再内置 .NET 运行时，改用 NativeAOT（`dotnet publish -c Release -r win-x64 -p:PublishAot=true`）或自包含单文件发布为 EXE，`runtime` 为 `native`。
5. `python scripts/package_plugin.py <目录> <输出.qdtplugin>` 打包，并在隔离数据目录中验证覆盖安装、命令、设置、停用与卸载保留数据。
