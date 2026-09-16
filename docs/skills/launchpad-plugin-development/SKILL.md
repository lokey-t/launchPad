---
name: launchpad-plugin-development
description: Develop and package LaunchPad desktop application plugins, including native or shared .NET workers, declarative icon effects and custom category web pages. Use for LaunchPad .qdtplugin development, not plugins for the AI assistant itself.
---

# LaunchPad plugin development

This skill is plain Markdown and can be used with any AI that can read files and generate code. It targets LaunchPad v0.98.1, plugin API 1. Read [the protocol reference](references/api.md) for the chosen runtime. Do not assume newer APIs exist merely because a user requests a capability.

## Choose the extension point

- **WebPage**: replace a category's content area with local HTML/CSS/JS. No executable, network or system APIs. Optional `category.files.read` grants chunked read access to entries in the bound category only.
- **Appearance**: add icon border/effect choices using `Neumorphic` or declarative layers. No executable. This is host-rendered decoration, not arbitrary shaders or Windows backdrop materials.
- **SharedDotNet**: trusted .NET 8 worker DLL, using the host's runtime in a separate process. Prefer this for small C# plugins; include dependencies and `.deps.json`, not a bundled runtime.
- **Native**: trusted Windows EXE implementing UTF-8 JSON stdin/stdout. Use the user's preferred language if it can provide this contract. Process isolation does not restrict the executable's OS access.

Choose the simplest runtime that provides the requested feature. If the request crosses an unsupported boundary, explain that boundary and offer a supported design; do not invent manifest fields, host APIs or permissions. Ask only for missing functional choices that affect the implementation.

## Implement

1. Use a stable lowercase plugin ID, numeric package Version and `ApiVersion: 1`. Keep package paths relative and ASCII-safe. Put `plugin.json` at the archive root.
2. Read the corresponding runtime section in the protocol reference. For shared .NET workers, use the repository's `PluginSdk/Protocol.cs` or implement the documented wire protocol directly; never reference the WPF host assembly.
3. Use a passive monochrome SVG icon. Let the host tint dock icons. Page UI should consume `context.theme`, language and motion settings and use rounded controls with restrained animation. Native windows receive `WindowTheme`, not the full page theme contract.
4. Persist important changes immediately. Worker data belongs in the supplied `DataDirectory`; page localStorage/IndexedDB is isolated by plugin and category. Do not rely on page unload, visibility messages or keeping a window open as the only save mechanism.
5. Retain stable IDs and data schemas across upgrades. Ignore unknown request fields and preserve unknown persistent fields when rewriting them. Package Version, API version and the host version are separate. Do not claim future-host compatibility without testing its actual contract.

## Package and verify

Use `python scripts/package_plugin.py <payload-directory> <output.qdtplugin>` from this skill folder. The helper checks paths, duplicates, entry presence and archive limits; the LaunchPad import validator remains authoritative for permissions, SVG and declarative schemas. Supply only deployment files, not source build trees, credentials, caches or a .NET runtime unless a self-contained Native package is intentional.

Validate import before execution; enable only within the user's authorized test scope. Test the visible behavior, missing permissions, disabled state, cancellation, same/new-version replacement and persistence. For page plugins also test language/theme changes, hide/resume and another category's file access being rejected. For appearance plugins test light/dark, motion off, missing-plugin fallback and theme roundtrip. Use isolated host data for automated tests; do not reset or restore a user's real configuration to test a plugin.

Deliver the `.qdtplugin`, its source, build steps and actual limitations. Publishing code or uploading packages needs the user's request; developing a plugin alone does not authorize publication. The repository's private development examples are not required to use this skill.
