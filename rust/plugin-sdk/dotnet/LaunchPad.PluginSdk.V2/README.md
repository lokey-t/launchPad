# LaunchPad.PluginSdk.V2 (.NET / C#)

API v2 SDK for LaunchPad 2.x plugins written in C#. It replaces the v1 `PluginSdk/Protocol.cs`:
same PascalCase properties, serialized as camelCase JSON lines with `apiVersion: 2`.

`Protocol.cs` contains `Request`, `Result`, `Response`, `PluginJsonContext` (System.Text.Json
source generation) and `Runner.Run(...)` which reads stdin until EOF, skips `cancel`
notifications, echoes the request `id` and writes one response line per request. The same
runner works for both `lifetime: "call"` (stdin closes after one request) and
`lifetime: "session"` (stdin stays open for many requests until LaunchPad closes it).

Usage:

```csharp
using LaunchPad.PluginSdk.V2;

await Runner.Run(async request => request.Method switch
{
    "search" => new Response
    {
        Results = { new Result { Title = "36", Description = "Click to copy", Command = "copy", Value = "36" } }
    },
    "execute" => new Response { Action = "clipboard", Value = request.Value, Message = "Copied" },
    _ => new Response { Message = "Unsupported" },
});
```

Reference `Protocol.cs` from your plugin project (or build a small class library). Keep the
project's own `AssemblyName`/output name equal to the manifest `executable` (e.g.
`Calculator.exe`). Never write logs to stdout; stdout is the protocol channel.

## NativeAOT (recommended for native plugins)

LaunchPad 2.x has no shared .NET runtime, so publish a standalone Windows x64 EXE:

```xml
<PropertyGroup>
  <OutputType>WinExe</OutputType>
  <TargetFramework>net8.0</TargetFramework>
  <PublishAot>true</PublishAot>
  <InvariantGlobalization>true</InvariantGlobalization>
  <AssemblyName>MyPlugin</AssemblyName>
</PropertyGroup>
```

```powershell
dotnet publish -c Release -r win-x64 -p:PublishAot=true -o publish
```

Copy `publish/MyPlugin.exe` next to `plugin.json` and `icon.svg`, set `"runtime": "native"`,
`"executable": "MyPlugin.exe"` and `"lifetime": "call"` or `"session"`.

## Self-contained single file (fallback)

WPF/WinForms windows are not NativeAOT-compatible (`hasWindow: true`). Publish a self-contained
single file instead (larger, ≈60–150 MB):

```powershell
dotnet publish -c Release -r win-x64 --self-contained true `
  -p:PublishSingleFile=true -p:IncludeNativeLibrariesForSelfExtract=true -o publish
```

Copy the publish directory next to `plugin.json` (the EXE plus any native DLLs it still needs).
Do not ship old SharedDotNet `.dll` entry points or `.deps.json`: the manifest executable must
end in `.exe` and `runtime` must be `native`.

## Package and verify

```powershell
python LaunchPad/docs/skills/launchpad-plugin-migration/scripts/package_plugin.py <payload-dir> <output.qdtplugin>
```

Inspect, install and test the built `.qdtplugin` in an isolated LaunchPad data directory
(`LAUNCHPAD_DATA_DIR`), never against a real user profile.
