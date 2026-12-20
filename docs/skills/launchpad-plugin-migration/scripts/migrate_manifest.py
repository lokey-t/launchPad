"""Convert a LaunchPad plugin manifest from API v1 (LaunchPad 1.x, C#) to API v2 (LaunchPad 2.x, Rust).

Standard library only. Usage:
    python migrate_manifest.py <plugin.json | payload-directory> [-o OUTPUT] [--check]

Without -o the converted manifest replaces the input file (a .v1.bak copy is kept).
--check only prints the migration report and exits 1 when manual work is required.
"""
import argparse
import json
import pathlib
import shutil
import sys

RUNTIMES = {"native": "native", "shareddotnet": "native", "appearance": "appearance", "webpage": "webPage"}
RENDERERS = {"neumorphic": "neumorphic", "declarative": "declarative"}
DROPPED_KEYS = {"dotNetMajor"}
EXECUTABLE_RUNTIMES = {"native"}


def camel(key):
    return key[:1].lower() + key[1:] if key else key


def convert(value):
    if isinstance(value, dict):
        return {camel(k): convert(v) for k, v in value.items()}
    if isinstance(value, list):
        return [convert(v) for v in value]
    return value


def is_v1(manifest):
    if manifest.get("apiVersion", manifest.get("ApiVersion")) == 2 and "Id" not in manifest:
        return False
    return True


def migrate(manifest):
    """Return (v2_manifest, notes, manual) where manual lists steps a developer must do by hand."""
    notes, manual = [], []
    if not is_v1(manifest):
        return manifest, ["Manifest is already API v2; nothing to change."], manual
    out = convert(manifest)
    for key in DROPPED_KEYS & out.keys():
        del out[key]
        notes.append(f"Removed `{key}` (not used by API v2).")
    out["apiVersion"] = 2

    raw_runtime = str(manifest.get("Runtime") or manifest.get("runtime") or "Native")
    runtime = RUNTIMES.get(raw_runtime.lower())
    if runtime is None:
        manual.append(f"Unknown runtime `{raw_runtime}`; API v2 supports native, webPage and appearance.")
        runtime = raw_runtime
    out["runtime"] = runtime
    if raw_runtime.lower() == "shareddotnet":
        exe = str(out.get("executable") or "")
        if exe.lower().endswith(".dll"):
            out["executable"] = exe[:-4] + ".exe"
        manual.append(
            "SharedDotNet is removed. Republish the plugin as a standalone EXE "
            "(NativeAOT: `dotnet publish -c Release -r win-x64 -p:PublishAot=true`, or self-contained single file) "
            f"named `{out.get('executable')}`, and switch to the v2 SDK (camelCase JSON). See references/sdk-dotnet.md."
        )
    if runtime in EXECUTABLE_RUNTIMES:
        if "lifetime" not in out:
            out["lifetime"] = "call"
            notes.append(
                "Set `lifetime: \"call\"` (same process model as v1). Consider `\"session\"` for search-as-you-type plugins; "
                "the worker must then loop over request lines until stdin closes."
            )
        manual.append(
            "Update the worker's wire protocol to v2: camelCase field names, `apiVersion: 2`, echo `id`. "
            "Rebuild with the v2 SDK (references/sdk-rust.md or references/sdk-dotnet.md)."
        )
    if runtime == "webPage":
        notes.append("Page messages are unchanged; `context.apiVersion` is now 2 — accept both 1 and 2 if you check it.")

    for style in out.get("iconStyles") or []:
        renderer = str(style.get("renderer") or "")
        mapped = RENDERERS.get(renderer.lower())
        if mapped:
            style["renderer"] = mapped
        else:
            manual.append(f"Icon style `{style.get('id')}` uses unknown renderer `{renderer}`.")
    notes.append("Plugin id is unchanged, so installed settings, hotkeys, data and theme selections carry over.")
    return out, notes, manual


def load(path):
    path = pathlib.Path(path)
    if path.is_dir():
        path = path / "plugin.json"
    return path, json.loads(path.read_text(encoding="utf-8-sig"))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("source")
    parser.add_argument("-o", "--output")
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args(argv)
    path, manifest = load(args.source)
    result, notes, manual = migrate(manifest)
    for line in notes:
        print("note:", line)
    for line in manual:
        print("MANUAL:", line)
    if args.check:
        return 1 if manual else 0
    text = json.dumps(result, ensure_ascii=False, indent=2) + "\n"
    if args.output:
        pathlib.Path(args.output).write_text(text, encoding="utf-8")
    else:
        backup = path.with_suffix(".v1.bak")
        if not backup.exists():
            shutil.copyfile(path, backup)
        path.write_text(text, encoding="utf-8")
    print("wrote", args.output or path)
    return 0


if __name__ == "__main__":
    sys.exit(main())
