# Rust worker (API v2)

SDK crate: `rust/plugin-sdk/rust/lp-plugin-sdk` in the LaunchPad repository (add it as a path or git dependency). If you cannot use it, implement the protocol in `v1-to-v2.md` with `serde_json`; it is one JSON object per line.

```rust
// Cargo.toml: lp-plugin-sdk = { path = "../LaunchPad/rust/plugin-sdk/rust/lp-plugin-sdk" }
#![windows_subsystem = "windows"] // no console window
use lp_plugin_sdk::{run, Request, Response, PluginResult};

fn main() {
    // `run` reads requests from stdin until it closes (session) or after one request (call),
    // fills in `id`/`apiVersion` on the response, and never writes anything else to stdout.
    run(|req: Request| match req.method.as_str() {
        "search" => {
            let q = req.query.unwrap_or_default();
            Response::results(vec![PluginResult::new(format!("Echo: {q}"), "Copy", "copy", q)])
        }
        "execute" if req.command.as_deref() == Some("copy") => {
            Response::clipboard(req.value.unwrap_or_default(), "Copied")
        }
        _ => Response::message("Unsupported request"),
    });
}
```

Manifest excerpt:

```json
{ "runtime": "native", "executable": "echo.exe", "lifetime": "session", "searchPrefix": "echo",
  "permissions": ["clipboard.write"], "commands": [{ "id": "copy", "title": "Copy", "context": false }] }
```

Build: `cargo build --release`, copy the EXE next to `plugin.json` and `icon.svg`, then run `scripts/package_plugin.py`.

Notes:
- Exact type and helper names are defined by the SDK crate; check its `lib.rs` if they differ from this sketch.
- Persist data only under `req.data_directory`.
- With `lifetime: "session"`, keep per-process state (caches, indexes) between requests, but stay responsive: a new `search` may arrive before the previous one finishes.
