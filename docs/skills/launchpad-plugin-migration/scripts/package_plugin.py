"""Package a deployable LaunchPad API v2 plugin payload; Python standard library only."""
import argparse
import json
import pathlib
import re
import tempfile
import zipfile


def package(source, destination):
    source = source.resolve(strict=True)
    destination = destination.resolve()
    if source == destination or source in destination.parents:
        raise ValueError("Keep output outside the payload directory")
    if destination.suffix.lower() != ".qdtplugin":
        raise ValueError("Output must end in .qdtplugin")
    if destination.exists():
        raise ValueError("Output exists; choose a new path")
    files = []
    seen = set()
    total = 0
    for path in sorted(source.rglob("*")):
        if path.is_symlink():
            raise ValueError("Linked payload entries are not allowed")
        if path.is_dir():
            continue
        relative = path.relative_to(source).as_posix()
        if len(relative) > 220 or any(not re.fullmatch(r"[a-zA-Z0-9_][a-zA-Z0-9_.-]*", p) or p.endswith(".") or re.match(r"^(CON|PRN|AUX|NUL|COM[0-9]|LPT[0-9])(?:[.]|$)", p, re.I) for p in relative.split("/")):
            raise ValueError("Unsupported payload path: " + relative)
        if relative.lower() in seen:
            raise ValueError("Case-insensitive duplicate: " + relative)
        seen.add(relative.lower())
        total += path.stat().st_size
        files.append((path, relative))
    if len(files) > 4096 or total > 512 * 1024 * 1024:
        raise ValueError("Payload exceeds host limits")
    manifest_path = source / "plugin.json"
    if manifest_path.stat().st_size > 65536:
        raise ValueError("Manifest exceeds 64 KiB")
    manifest = json.loads(manifest_path.read_text(encoding="utf-8-sig"))
    if "Id" in manifest or manifest.get("apiVersion") != 2:
        raise ValueError("This is an API v1 manifest; run migrate_manifest.py first")
    plugin_id = manifest.get("id", "")
    if not re.fullmatch(r"[a-z][a-z0-9.-]{2,79}", plugin_id) or ".." in plugin_id:
        raise ValueError("Invalid plugin id")
    if not re.fullmatch(r"[0-9]+[.][0-9]+(?:[.][0-9]+){0,2}", manifest.get("version", "")):
        raise ValueError("Use a numeric version")
    runtime = manifest.get("runtime", "native")
    if runtime not in ("native", "appearance", "webPage"):
        raise ValueError("Unsupported runtime (API v2: native, appearance, webPage)")
    if manifest.get("lifetime", "call") not in ("call", "session"):
        raise ValueError("lifetime must be call or session")
    names = {relative for _, relative in files}
    required = [manifest.get("icon")]
    if runtime == "native":
        entry = manifest.get("executable", "")
        if not entry.lower().endswith(".exe"):
            raise ValueError("native plugins need an .exe executable")
        required.append(entry)
    else:
        if manifest.get("executable"):
            raise ValueError("appearance/webPage packages do not use an executable")
        required.extend(p.get("entry") for p in manifest.get("pages", []))
    if any(item not in names for item in required if item):
        raise ValueError("Missing declared entry or icon")
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=destination.parent, suffix=".tmp", delete=False) as temp:
        temp_path = pathlib.Path(temp.name)
    try:
        with zipfile.ZipFile(temp_path, "w", zipfile.ZIP_DEFLATED) as archive:
            for path, relative in files:
                archive.write(path, relative)
        if temp_path.stat().st_size > 200 * 1024 * 1024:
            raise ValueError("Compressed package exceeds 200 MiB")
        # Exclusive destination creation avoids silently replacing a package.
        with destination.open("xb") as output, temp_path.open("rb") as data:
            import shutil
            shutil.copyfileobj(data, output)
    finally:
        temp_path.unlink(missing_ok=True)
    return destination


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("payload", type=pathlib.Path)
    parser.add_argument("output", type=pathlib.Path)
    args = parser.parse_args()
    print(package(args.payload, args.output))
