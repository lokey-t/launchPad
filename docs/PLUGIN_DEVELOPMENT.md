# LaunchPad 插件开发教程 / Plugin development guide

面向 LaunchPad v0.98.1、插件 API 1。无需使用指定的 AI，也无需获得私有示例插件。完整的协议与限制见 [API 参考](skills/launchpad-plugin-development/references/api.md)，源码校验器位于 `Plugins/PluginService.cs`。

## 选择开发方式

| 目标 | Runtime | 工具 |
| --- | --- | --- |
| 分类待办、便签、自定义文件视图 | WebPage | HTML/CSS/JavaScript，无需编译 |
| 新拟态或声明式图标效果 | Appearance | JSON + SVG，无需后台程序 |
| 搜索、文件菜单、独立工具窗口 | SharedDotNet | .NET 8 SDK，复用主程序运行环境 |
| 使用其他语言访问系统功能 | Native | 能生成 Windows EXE 的语言／工具链 |

原生和共享 .NET 插件是可信程序，权限声明不限制它们直接访问操作系统。网页插件不能联网，只能在声明权限后读取绑定分类中的文件。声明式外观不能添加任意 GPU 着色器或跨窗口材质。

## 从零制作一个分类页面

新建一个干净目录，放入以下两个文件。文件内容是教程片段，不需要下载独立示例插件。

`plugin.json`：

```json
{"Id":"yourname.notes","Name":"我的便签","Version":"1.0.0","ApiVersion":1,"Runtime":"WebPage","Pages":[{"Id":"notes","Name":"便签","Entry":"index.html"}],"Permissions":[]}
```

`index.html`：

```html
<!doctype html><html><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<style>body{margin:0;padding:24px;font:15px system-ui;background:var(--surface);color:var(--text)}textarea{box-sizing:border-box;width:100%;min-height:220px;border:1px solid currentColor;border-radius:16px;padding:16px;background:transparent;color:inherit;font:inherit;resize:vertical}</style>
<h1 id="title">便签</h1><textarea id="note" aria-label="便签"></textarea>
<script>
const note=document.getElementById('note');
note.value=localStorage.getItem('note')||'';
note.addEventListener('input',()=>localStorage.setItem('note',note.value));
window.chrome.webview.addEventListener('message',({data})=>{
 if(data.type!=='context')return;
 document.documentElement.style.setProperty('--surface',data.theme.surface);
 document.documentElement.style.setProperty('--text',data.theme.text);
 document.documentElement.style.colorScheme=data.theme.mode==='Dark'?'dark':'light';
 const label=data.language.startsWith('en')?'Notes':'便签';
 document.getElementById('title').textContent=label;note.setAttribute('aria-label',label);
});
window.chrome.webview.postMessage({type:'ready'});
</script></html>
```

用 Python 3 打包（只需标准库，输出位于源目录外）：

```text
python docs/skills/launchpad-plugin-development/scripts/package_plugin.py my-notes my-notes-1.0.0.qdtplugin
```

在软件中导入并启用，然后在分类管理的“页面内容”中选择该页面。测试文字编辑、切换分类、深浅色、语言和重启后的数据。若需要文件列表，在清单声明 `category.files.read` 并使用参考中的 files.list/files.read 协议；不能传入任意绝对路径。

## 开发共享 .NET 或其他语言插件

共享 .NET 目标为 .NET 8，发布时 `--self-contained false -p:UseAppHost=false`，在清单声明 Runtime SharedDotNet、DotNetMajor 8 和 DLL 入口。仅打包发布目录中的程序集、依赖与 deps 文件，避免把整个 SDK 或运行时放入包内。原生插件需要 EXE 入口；Python/Node 脚本本身不是支持的入口，若封装为 EXE 则需自行包含依赖。

每次调用读取一行 UTF-8 请求 JSON，返回一行响应 JSON，回填请求 Id。不要将日志写到 stdout。可引用仓库 `PluginSdk`，也可按协议用其他语言实现。独立窗口要在关闭后返回响应；提前回复会让宿主结束进程。具体字段与权限见 API 参考。

## 让不同 AI 协作

下载 Release 中 `LaunchPad-plugin-development-v0.98.1.zip`，或者复制仓库 `docs/skills/launchpad-plugin-development/` 整个目录。支持 SKILL.md 的工具可按其说明安装这个目录；不支持 skill 的 AI 可以直接阅读 SKILL.md 和 references/api.md，并把下面这段要求作为任务描述：

> 阅读 LaunchPad 插件开发 skill 和协议参考，为我制作【功能描述】插件。先选择支持该功能的 Runtime，不虚构宿主接口。提供完整源代码、构建方式和 .qdtplugin，界面跟随主题、语言与动画偏好。在隔离数据中验证导入、停用、升级和持久化，不上传或发布任何内容，除非我明确要求。

图标按被动单色 SVG 规范设计。打包器只检查通用结构，最终仍须通过主程序导入校验。开发完成后请说明实际验证结果，以及系统权限、运行环境或数据兼容性限制。

## English

This guide targets LaunchPad v0.98.1 / API 1. Choose WebPage for local category UI, Appearance for host-rendered icon effects, SharedDotNet for lightweight .NET 8 workers, or Native for trusted Windows executables. The complete [portable protocol reference](skills/launchpad-plugin-development/references/api.md) covers manifest fields, requests/responses, file permissions, persistence and limits.

The two-file notes tutorial above needs no compiler or private sample. Package its payload with the standard-library Python helper, import/enable it, and select it as a category's page content. The page saves each edit immediately and consumes the host's theme and language messages.

For shared .NET, publish framework-dependent without an apphost, package your DLL and dependencies, and declare SharedDotNet / DotNetMajor 8. For other languages, implement the UTF-8 JSON line protocol in a Windows EXE. Do not send diagnostic output to stdout or reply before a standalone window has closed.

Use the complete skill directory with any skill-aware assistant, or attach SKILL.md plus its references to another AI. Ask it to choose a supported runtime, provide source/build instructions and a .qdtplugin, honor theme/language/motion, and test against isolated data. Plugin development does not imply permission to publish code or reset real user settings. The latest private example plugins are intentionally not included in this remote release; these instructions and packaging tools are self-contained.
