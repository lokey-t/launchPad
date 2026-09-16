# LaunchPad plugin contract (v0.98.1 / API 1)

## Package and manifest

A `.qdtplugin` is a ZIP with `plugin.json` at its root. Maximum compressed size 200 MiB, expanded size 512 MiB and 4096 files. Paths are relative, at most 220 characters, with ASCII letters/digits/underscore/dot/hyphen components beginning with a letter/digit/underscore. No traversal, absolute paths, reserved Windows names, duplicate case-insensitive paths or symlinks. Manifest maximum: 64 KiB. Host validation is authoritative.

Common manifest fields (PascalCase):

```json
{"Id":"yourname.plugin","Name":"My plugin","Version":"1.0.0","ApiVersion":1,"Author":"Your name","Description":"Purpose","Runtime":"WebPage","Icon":"icon.svg","Pages":[{"Id":"main","Name":"My page","Entry":"index.html"}],"Permissions":[]}
```

`Id`: lowercase letter followed by 2–79 lowercase letters, digits, dots or hyphens; no `..`. Use stable IDs across upgrades. Version is numeric, not a prerelease suffix. Supported runtimes are Native (default), SharedDotNet, Appearance, WebPage.

SVG icons must be passive monochrome geometry with a viewBox. Use paths, lines and simple shapes with stroke/fill; no scripts, remote references, images or foreignObject. The host uses the current theme text color and displays a small unframed dock icon. New packages should use SVG; legacy PNG manifests remain supported through a vector dock fallback.

## Native / SharedDotNet

Native: `Executable: "MyPlugin.exe"`. SharedDotNet: `Runtime: "SharedDotNet"`, `DotNetMajor: 8`, `Executable: "MyPlugin.dll"`. Shared plugins run out-of-process with the host's .NET 8 runtime. Include the DLL, private dependencies and `.deps.json`; do not reference LaunchPad.dll. For WPF windows use the Windows desktop target and an STA UI thread.

Optional fields:

```json
{"SearchPrefix":"my ","HasWindow":false,"SupportsHotkey":true,"Permissions":["clipboard.write","context.read"],"Commands":[{"Id":"copy","Title":"Copy","Context":false}],"Settings":[{"Key":"label","Title":"Label","Default":"Hello"}]}
```

Permissions: `clipboard.write`, `files.open`, `context.read`. These gate host-mediated actions only; native code is trusted, not sandboxed. `Context:true` commands appear in file menus. HasWindow causes the dock/shortcut to send a `window` request. Users assign shortcuts; plugins cannot silently set them. Settings values are strings, up to 4096 characters; never use them as password storage.

Each invocation starts a worker. Read one UTF-8 JSON line from stdin; write one UTF-8 response line to stdout with matching Id and ApiVersion 1. Do not log to stdout. Stderr is drained. Ordinary calls time out after 8 seconds; window calls live until the window closes, cancellation or plugin disable. There are at most 4 ordinary workers and one active request per plugin. Respond only after a standalone window closes, because the host terminates the worker after the response.

Request:

```json
{"ApiVersion":1,"Id":"request-id","Method":"search","Query":"hello","Command":null,"Value":null,"ContextPath":null,"DataDirectory":"C:/.../Plugins/Data/yourname.plugin/files","WindowTheme":"Light","Settings":{"label":"Hello"}}
```

Methods: search, execute, window. Query has its prefix removed. Execute contains a declared Command and optional Value/ContextPath. ContextPath requires context.read. WindowTheme is Light/Dark, not the complete custom palette.

Responses:

```json
{"ApiVersion":1,"Id":"request-id","Results":[{"Title":"Hello","Description":"Copy this","Command":"copy","Value":"Hello"}]}
{"ApiVersion":1,"Id":"request-id","Results":[],"Action":"clipboard","Value":"Hello","Message":"Copied"}
```

Action may be omitted or be clipboard/open. Only execute may request host side effects. Open accepts an existing absolute local file/directory, not a URL or shell command. Results: at most 20; response: at most 256 Ki characters. Three consecutive failures disable the plugin; cancellation requested by the user is not an error. Persist files under DataDirectory. Same/new package versions replace code after validation while preserving enabled state, settings, shortcuts and data; downgrade installation is rejected.

## Appearance

No Executable, commands, settings, permissions, search, HasWindow or SupportsHotkey. Up to 8 uniquely named styles; IDs are lowercase letter followed by 1–39 lowercase letters/digits/hyphens.

```json
{"Id":"yourname.soft-icons","Name":"Soft icons","Version":"1.0.0","ApiVersion":1,"Runtime":"Appearance","IconStyles":[{"Id":"soft","Name":"Soft","Renderer":"Neumorphic"}],"Permissions":[]}
```

Neumorphic uses the built-in theme-aware renderer and no Effect field. Declarative requires `Renderer:"Declarative"` with Effect.Version 1. Supported layers are Fill, Stroke, Shadow, Noise, Stripes, at most 12 layers. Shapes: RoundedRectangle/Ellipse. Colors: #RRGGBB/#AARRGGBB or $surface/$accent/$text/$background; short hex colors are rejected. Gradient stops must be ordered (at most 8). Blur up to 16, stroke width up to 8 and bounded offsets. For exact declarative field names use the host's `Plugins/IconEffectDefinition.cs` (included as IconEffectDefinition.cs.txt alongside this file); do not invent shader or XAML fields.

The saved selection is `plugin:<pluginId>:<styleId>`. Theme IconEffects stores user Strength (0–1), BorderScale (.25–2) and Speed (.25–2). The host implements hover/press/pulse and honors motion-off. Effects decorate surfaces without shrinking artwork. Theme exports preserve selections and parameters, not plugin packages. Missing effects use IconFallbackMode when available, keeping the plugin selection for re-enable.

## WebPage

No Executable, native commands/settings/styles, search, HasWindow or SupportsHotkey. Pages: at most 8, unique lowercase IDs of 2–40 characters; Name at most 60; Entry is a package-local .html file up to 2 MiB. Only optional permission: category.files.read. No permission means no category file bridge.

Supported package resource extensions: html, css, js, json, png, jpg, jpeg, webp, svg, woff2; each resource <=8 MiB. Page origin is an isolated virtual HTTPS origin derived from plugin+category IDs. It is not an internet server. Package-local resources only; no network fetch, external navigation, iframe, worker, media, browser downloads, browser permissions or WebRTC. No host object, shell, arbitrary path or clipboard API. Bundle dependencies instead of loading CDNs.

Register the message listener before requesting context:

```javascript
window.chrome.webview.addEventListener('message', ({data}) => {
  if (data.type === 'context') {
    // category:{id,name}, language, theme:{surface,accent,text,mode},
    // motion:boolean, viewport:{width,height}, active:true,
    // capabilities:{categoryFilesRead:boolean}, apiVersion:1
  }
  if (data.type === 'visibility') {
    // active:false -> pause work; active:true -> resume.
  }
});
window.chrome.webview.postMessage({type:'ready'});
```

Apply context updates repeatedly, not only once. Escape file names with textContent. Honor motion and language. Save important edits immediately: unload and visibility delivery are not guaranteed. Three recently used pages are cached; inactive pages are suspended, then evicted after ten minutes or under the LRU limit. Plugin disable/update/uninstall clears views. Warming prepares environments only; do not assume first page load is instant.

### Category files (read-only)

Check capabilities.categoryFilesRead. Request IDs are unique strings of 1–80 characters. JSON request size <=2048 characters, at most 4 pending file requests.

```javascript
window.chrome.webview.postMessage({type:'files.list',requestId:'list-1',offset:0,limit:100});
window.chrome.webview.postMessage({type:'files.read',requestId:'read-1',id:'item-id',offset:0,count:65536});
```

Reply: `{type:'files.result',requestId,ok,result,error}`. List result: `{items,nextOffset}`; items have id, name, kind, folderId, extension, size, readable. Virtual folder children are included; disk directories are metadata-only. No absolute path is exposed. Read result: `{id,offset,size,base64,eof}`. Read at most 65536 bytes per call, iterating offsets for larger files. Access is rechecked against current category membership, binding, permission and enabled state. Other categories, arbitrary disk paths and symbolic links are rejected. Handle access_denied, file_unavailable, invalid_request and busy; cancel stale UI requests after switching views.

## Persistence and compatibility

Packages live in Plugins/Packages, native state/data in Plugins/Data, browser storage in Plugins/WebProfiles under the user's LaunchPad data directory. Uninstall preserves plugin data, while factory reset removes plugins and data but preserves backups. Full application backups include plugin packages, state, hotkeys and persistent data; old backups without a plugin snapshot leave current plugins intact. Theme archives never install executable code.

Web backup covers LocalStorage, IndexedDB and file storage, not Cookie/network state, caches or temporary sessions. Active localStorage is additionally captured through the browser protocol. Plugin snapshots and static assets are each limited to 512 MiB; unstable or oversized snapshots fail explicitly and can retry. Do not store session secrets in exportable plugin data.

Version API contracts independently from package/host versions. Keep API 1 supported, preserve unknown settings fields and use schema migration for your own data. Existing native packages still work; an old host cannot execute newly introduced runtime/features. Test upgrades and backup roundtrips rather than promising all future versions are compatible.
