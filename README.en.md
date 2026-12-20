# LaunchPad v2.0

[中文](README.md) · **English** · [Release notes](docs/releases/v2.0.md) · [GitHub releases](https://github.com/lokey-t/launchPad/releases/tag/v2.0) · [Gitee releases](https://gitee.com/lokey-t/launchPad/releases/tag/v2.0)

LaunchPad is an app launcher for Windows x64. Press **Alt + Space** to search by name, pinyin or initials. Organize apps into categories and folders. Version 2.0 is written in Rust and runs without .NET.

## Download and install

| Package | How to use it |
| --- | --- |
| [Offline installer](https://github.com/lokey-t/launchPad/releases/download/v2.0/LaunchPad-v2.0-win-x64-setup.exe) | Recommended. Run the installer and choose a directory. |
| [Portable ZIP](https://github.com/lokey-t/launchPad/releases/download/v2.0/LaunchPad-v2.0-win-x64.zip) | Extract all files and run `LaunchPad.exe`. Keep `WebView2Loader.dll` in the same directory. |
| [SHA-256 checksums](https://github.com/lokey-t/launchPad/releases/download/v2.0/LaunchPad-v2.0-sha256.txt) | Verify downloads with PowerShell's `Get-FileHash`. |

The `framework-dependent` ZIP is an identical copy for older updaters. Web-based category pages require the WebView2 Runtime. Video backgrounds use the Media Foundation codecs available on your system.

## Upgrading from 1.x

1. Export a backup from Backup and Restore. **API v1 plugins require migration to v2.** Check for compatible versions of the plugins you depend on before upgrading. See the [migration guide](docs/skills/launchpad-plugin-migration/SKILL.md).
2. Check for updates in the old app, or quit it from the tray and run the installer. To update a portable installation manually, extract the entire ZIP into the existing program directory.
3. Your shortcut, app list, icons, backgrounds and theme presets carry over. File search rebuilds its index. Backup imports are limited to 10,000 entries and 512 MiB of uncompressed data. See [compatibility notes](rust/docs/BEHAVIOR_CHANGES.md).

## Quick start

- **Show and hide** with a single click on the tray icon, or restore the window from the taskbar. Enable the floating desktop button under Settings → General → Behavior. If another program uses the default shortcut, open Settings from the tray to change it.
- **Search and navigate** by typing immediately. For example, `jsb` matches 记事本. When the box is empty, use the arrow keys to select an icon and Enter to open it. F3 or Ctrl + F returns to search. XInput controllers are supported.
- **Organize apps** by dragging in files, folders and shortcuts. Drop an icon on another to create a folder, hover over a category to move between categories, or press Esc to cancel.
- **Customize themes** for individual categories with colors, blur, icon styles and image, GIF or video backgrounds. Share presets as `.qdtstylebackup` files.
- **Back up your settings** and assets under `%APPDATA%\LaunchPad`. Enable automatic backups, restore a saved backup or import and export `.qdtbackup` files in Settings.

| Folders and categories | Theme Center |
| --- | --- |
| ![An app folder in dark mode](docs/screenshots/v2-folder.png) | ![Blur and tint controls for a category](docs/screenshots/v2-theme.png) |

## Development

[Build and test](rust/README.en.md) · [Feature matrix](rust/docs/PARITY.md) · [Plugin development](rust/docs/PLUGIN_DEVELOPMENT_V2.md) · [Plugin API v2](rust/docs/PLUGIN_API_V2.md)

The current source, installer and build tools are under [rust/](rust/). The C# project at the repository root remains available for 1.x maintenance and migration testing. [Read the v1.0 documentation](https://github.com/lokey-t/launchPad/blob/v1.0/README.en.md)
