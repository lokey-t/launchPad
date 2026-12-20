# .NET worker (API v2) — migrating SharedDotNet plugins

LaunchPad 2.x has no shared .NET runtime. Publish the plugin as a standalone Windows EXE and declare `runtime: "native"`.

SDK source: `rust/plugin-sdk/dotnet/LaunchPad.PluginSdk.V2/` in the LaunchPad repository (copy the project or reference it). It replaces `PluginSdk/Protocol.cs` (v1). Types mirror v1 with camelCase JSON: `Request`, `Response`, `Result`, `Runner`.

## Steps

1. Replace the v1 SDK reference with the v2 SDK. Keep your handler logic; property names in C# stay PascalCase, the SDK serializes camelCase.
2. Entry point:

```csharp
using LaunchPad.PluginSdk.V2;

// Runner.Run handles both lifetimes: one request for "call", a loop until stdin closes for "session".
await Runner.Run(async request => request.Method switch
{
    "search"  => new Response { Results = { new Result { Title = "36", Description = "Copy", Command = "copy", Value = "36" } } },
    "execute" => new Response { Action = "clipboard", Value = request.Value, Message = "Copied" },
    _          => new Response { Message = "Unsupported" },
});
```

3. Project settings for NativeAOT (smallest, fastest start; WPF/WinForms are **not** AOT-compatible):

```xml
<PropertyGroup>
  <OutputType>WinExe</OutputType>
  <TargetFramework>net8.0</TargetFramework>
  <PublishAot>true</PublishAot>
  <InvariantGlobalization>true</InvariantGlobalization>
</PropertyGroup>
```

```text
dotnet publish -c Release -r win-x64 -p:PublishAot=true -o publish
```

   Use source-generated `System.Text.Json` contexts (the SDK provides one) — reflection-based serialization is trimmed under AOT.

4. Plugins with a WPF/WinForms window (`hasWindow: true`) cannot use NativeAOT. Publish self-contained single file instead:

```text
dotnet publish -c Release -r win-x64 --self-contained true -p:PublishSingleFile=true -p:IncludeNativeLibrariesForSelfExtract=true -o publish
```

   This is larger (≈ 60–150 MB). Consider rewriting window UIs as a `webPage` plugin or a Rust/other native EXE if size matters.

5. Package `publish/<Name>.exe` (plus any native DLLs it still needs), `plugin.json`, `icon.svg` with `scripts/package_plugin.py`. Do not ship `.deps.json`/`.dll` assemblies from the old SharedDotNet layout.

## Wire format reminder

Request `{"apiVersion":2,"id":"…","method":"search","query":"…","dataDirectory":"…","windowTheme":"Light","language":"zh-CN","settings":{}}`
Response `{"apiVersion":2,"id":"…","results":[{"title":"…","description":"…","command":"…","value":"…"}]}`
