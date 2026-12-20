#![windows_subsystem = "windows"]

use std::path::{Path, PathBuf};

use lp_plugin_sdk::{PluginResult, Request, Response, run};

fn desktop_directory() -> PathBuf {
    let profile = std::env::var_os("USERPROFILE").map(PathBuf::from);
    if let Some(profile) = profile {
        let desktop = profile.join("Desktop");
        if desktop.is_dir() {
            return desktop;
        }
        return profile;
    }
    PathBuf::from(".")
}

fn configured_root(request: &Request) -> PathBuf {
    match request.settings.get("folder") {
        Some(folder) if !folder.trim().is_empty() => PathBuf::from(folder.trim()),
        _ => desktop_directory(),
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn main() {
    run(|request: Request| {
        let root = configured_root(&request);
        match request.method.as_str() {
            "search" => {
                if !root.is_dir() {
                    return Response::default();
                }
                let Ok(entries) = std::fs::read_dir(&root) else {
                    return Response::message("Folder unavailable / 文件夹不可访问");
                };
                let query = request.query.unwrap_or_default().to_lowercase();
                let mut results = Vec::new();
                for entry in entries.take(500).flatten() {
                    let path = entry.path();
                    let name = file_name(&path);
                    if !name.to_lowercase().contains(&query) {
                        continue;
                    }
                    let full = if path.is_absolute() { path } else { root.join(&name) };
                    results.push(PluginResult::new(
                        name,
                        full.to_string_lossy().into_owned(),
                        "open",
                        full.to_string_lossy().into_owned(),
                    ));
                    if results.len() >= 20 {
                        break;
                    }
                }
                Response::results(results)
            }
            "execute" => match request.command.as_deref() {
                Some("copy-path") => match request.context_path {
                    Some(path) => Response::clipboard(path, "Copy path / 复制路径"),
                    None => Response::message("Copy path / 复制路径"),
                },
                Some("parent") => match request.context_path.and_then(|p| {
                    PathBuf::from(p)
                        .parent()
                        .map(|parent| parent.to_string_lossy().into_owned())
                }) {
                    Some(parent) => Response::default().with_action("open", parent),
                    None => Response::default(),
                },
                Some("open") => {
                    let target = request
                        .value
                        .unwrap_or_else(|| root.to_string_lossy().into_owned());
                    Response::default().with_action("open", target)
                }
                _ => Response::message("Unknown command / 未知操作"),
            },
            _ => Response::default(),
        }
    });
}
