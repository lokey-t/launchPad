#![windows_subsystem = "windows"]

//! Integration-test fixture plugin for the lp-plugins host tests.

use std::time::Duration;

use lp_plugin_sdk::{PluginResult, Request, Response, run_concurrent};

fn sleep_ms(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn main() {
    run_concurrent(|request: Request| {
        eprintln!(
            "fixture-stderr {} {}",
            request.method,
            request.command.as_deref().unwrap_or("")
        );
        match request.method.as_str() {
            "search" => {
                let query = request.query.clone().unwrap_or_default();
                if query.starts_with("slow") {
                    sleep_ms(1800);
                }
                if query == "many" {
                    let results = (0..21)
                        .map(|i| {
                            PluginResult::new(format!("r{i}"), "too many", "copy", format!("{i}"))
                        })
                        .collect();
                    return Response::results(results);
                }
                if query == "empty" {
                    return Response::default();
                }
                let digits = request.settings.get("digits").cloned().unwrap_or_default();
                Response::results(vec![PluginResult::new(
                    format!("echo:{query}"),
                    format!("digits={digits}"),
                    "copy",
                    query.to_lowercase(),
                )])
            }
            "execute" => match request.command.as_deref() {
                Some("copy") => {
                    Response::clipboard(request.value.clone().unwrap_or_default(), "Copied")
                }
                Some("open") => Response::default()
                    .with_action("open", request.value.clone().unwrap_or_default()),
                Some("ctx") => {
                    let ctx = request
                        .context_path
                        .clone()
                        .unwrap_or_else(|| "<none>".to_string());
                    Response::message(format!("ctx:{ctx}"))
                }
                Some("settings") => {
                    let digits = request.settings.get("digits").cloned().unwrap_or_default();
                    Response::message(format!("digits={digits}"))
                }
                Some("info") => {
                    let theme = request.window_theme.clone().unwrap_or_default();
                    Response::message(format!(
                        "lang={};theme={};dir={}",
                        request.language, theme, request.data_directory
                    ))
                }
                Some("crash") => std::process::exit(3),
                Some("big") => Response::message("x".repeat(300_000)),
                Some("hang") => {
                    sleep_ms(30_000);
                    Response::message("late")
                }
                Some("wait") => {
                    sleep_ms(600);
                    Response::message("waited")
                }
                _ => Response::message("unknown command"),
            },
            "window" => {
                sleep_ms(120);
                Response::message("window-closed")
            }
            _ => Response::default(),
        }
    });
}
