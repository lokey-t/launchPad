//! LaunchPad plugin API v2 SDK for Rust workers.
//!
//! `run` reads JSON-lines requests from stdin until EOF (covering both `call` and `session`
//! lifetimes), fills in `id` / `apiVersion` on each response and never writes anything else
//! to stdout.

use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const API_VERSION: u32 = 2;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Request {
    pub id: String,
    pub api_version: u32,
    pub method: String,
    pub query: Option<String>,
    pub command: Option<String>,
    pub value: Option<String>,
    pub context_path: Option<String>,
    pub data_directory: String,
    pub window_theme: Option<String>,
    pub language: String,
    pub settings: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PluginResult {
    pub title: String,
    pub description: Option<String>,
    pub command: String,
    pub value: Option<String>,
}

impl PluginResult {
    pub fn new(
        title: impl Into<String>,
        description: impl Into<String>,
        command: impl Into<String>,
        value: impl Into<String>,
    ) -> Self {
        let description = description.into();
        let value = value.into();
        Self {
            title: title.into(),
            description: (!description.is_empty()).then_some(description),
            command: command.into(),
            value: (!value.is_empty()).then_some(value),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Response {
    pub results: Vec<PluginResult>,
    pub message: Option<String>,
    pub action: Option<String>,
    pub value: Option<String>,
    id: Option<String>,
}

impl Response {
    pub fn results(results: Vec<PluginResult>) -> Self {
        Self {
            results,
            ..Self::default()
        }
    }

    pub fn clipboard(value: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            action: Some("clipboard".to_string()),
            value: Some(value.into()),
            message: Some(message.into()),
            ..Self::default()
        }
    }

    pub fn open(value: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            action: Some("open".to_string()),
            value: Some(value.into()),
            message: Some(message.into()),
            ..Self::default()
        }
    }

    pub fn message(text: impl Into<String>) -> Self {
        Self {
            message: Some(text.into()),
            ..Self::default()
        }
    }

    pub fn with_message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }

    pub fn with_action(mut self, action: impl Into<String>, value: impl Into<String>) -> Self {
        self.action = Some(action.into());
        self.value = Some(value.into());
        self
    }

    fn to_wire(&self, id: &str) -> String {
        let results: Vec<Value> = self
            .results
            .iter()
            .map(|r| {
                json!({
                    "title": r.title,
                    "description": r.description,
                    "command": r.command,
                    "value": r.value,
                })
            })
            .collect();
        let value = json!({
            "apiVersion": API_VERSION,
            "id": id,
            "results": results,
            "message": self.message,
            "action": self.action,
            "value": self.value,
        });
        value.to_string()
    }
}

/// Serves requests from `reader` and writes one JSON line per non-cancel request to `writer`.
pub fn serve<R: BufRead, W: Write, F>(
    mut reader: R,
    writer: &mut W,
    mut handler: F,
) -> io::Result<()>
where
    F: FnMut(Request) -> Response,
{
    let mut line = String::new();
    loop {
        line.clear();
        let read = reader.read_line(&mut line)?;
        if read == 0 {
            break;
        }
        let trimmed = line.trim().trim_start_matches('\u{feff}');
        if trimmed.is_empty() {
            continue;
        }
        let Ok(request) = serde_json::from_str::<Request>(trimmed) else {
            continue;
        };
        if request.method == "cancel" {
            continue;
        }
        let response = handler(request.clone());
        let payload = response.to_wire(&request.id);
        writer.write_all(payload.as_bytes())?;
        writer.write_all(b"\n")?;
        writer.flush()?;
    }
    Ok(())
}

/// Runs the handler for every stdin request until stdin closes (both `call` and `session`).
pub fn run<F>(handler: F)
where
    F: FnMut(Request) -> Response,
{
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let _ = serve(stdin.lock(), &mut out, handler);
}

/// Concurrent variant of [`run`]: each non-cancel request is handled on its own thread and
/// responses are written under a shared lock (ids keep responses matched). Useful for
/// `session` plugins with slow searches that should remain responsive to newer requests.
pub fn run_concurrent<F>(handler: F)
where
    F: Fn(Request) -> Response + Send + Sync + 'static,
{
    let handler = std::sync::Arc::new(handler);
    let stdout = std::sync::Arc::new(std::sync::Mutex::new(io::stdout()));
    let stdin = io::stdin();
    let mut line = String::new();
    let mut threads = Vec::new();
    loop {
        line.clear();
        let read = match stdin.lock().read_line(&mut line) {
            Ok(n) => n,
            Err(_) => break,
        };
        if read == 0 {
            break;
        }
        let trimmed = line.trim().trim_start_matches('\u{feff}');
        if trimmed.is_empty() {
            continue;
        }
        let Ok(request) = serde_json::from_str::<Request>(trimmed) else {
            continue;
        };
        if request.method == "cancel" {
            continue;
        }
        let handler = std::sync::Arc::clone(&handler);
        let stdout = std::sync::Arc::clone(&stdout);
        threads.push(std::thread::spawn(move || {
            let response = handler(request.clone());
            let payload = response.to_wire(&request.id);
            if let Ok(mut out) = stdout.lock() {
                let _ = out.write_all(payload.as_bytes());
                let _ = out.write_all(b"\n");
                let _ = out.flush();
            }
        }));
    }
    for thread in threads {
        let _ = thread.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serve_session_multiple_requests_echo_ids_and_skip_cancel() {
        let input = concat!(
            "\u{feff}{\"apiVersion\":2,\"id\":\"r-1\",\"method\":\"search\",\"query\":\"12*3\",\"settings\":{\"digits\":\"4\"}}\n",
            "{\"apiVersion\":2,\"id\":\"r-1\",\"method\":\"cancel\"}\n",
            "{\"apiVersion\":2,\"id\":\"r-2\",\"method\":\"execute\",\"command\":\"copy\",\"value\":\"36\"}\n"
        );
        let mut out = Vec::new();
        serve(
            io::Cursor::new(input.as_bytes()),
            &mut out,
            |req| match req.method.as_str() {
                "search" => {
                    Response::results(vec![PluginResult::new("36", "Click to copy", "copy", "36")])
                }
                "execute" => Response::clipboard(req.value.unwrap_or_default(), "Copied"),
                _ => Response::message("Unsupported"),
            },
        )
        .unwrap();
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["apiVersion"], 2);
        assert_eq!(lines[0]["id"], "r-1");
        assert_eq!(lines[0]["results"][0]["title"], "36");
        assert_eq!(lines[1]["id"], "r-2");
        assert_eq!(lines[1]["action"], "clipboard");
        assert_eq!(lines[1]["value"], "36");
        assert_eq!(lines[1]["message"], "Copied");
    }

    #[test]
    fn serve_call_single_request() {
        let input = "{\"apiVersion\":2,\"id\":\"only\",\"method\":\"search\",\"query\":\"x\"}\n";
        let mut out = Vec::new();
        serve(io::Cursor::new(input.as_bytes()), &mut out, |_| {
            Response::message("Hello")
        })
        .unwrap();
        let line = String::from_utf8(out).unwrap();
        let v: Value = serde_json::from_str(line.trim()).unwrap();
        assert_eq!(v["id"], "only");
        assert_eq!(v["message"], "Hello");
        assert_eq!(v["results"], Value::Array(vec![]));
    }

    #[test]
    fn request_fields_parse_snake_case() {
        let req: Request = serde_json::from_str(
            "{\"apiVersion\":2,\"id\":\"r-1\",\"method\":\"execute\",\"command\":\"copy\",\"value\":\"v\",\"contextPath\":\"C:/x\",\"dataDirectory\":\"D:/data\",\"windowTheme\":\"Light\",\"language\":\"zh-CN\",\"settings\":{\"a\":\"b\"}}",
        )
        .unwrap();
        assert_eq!(req.method, "execute");
        assert_eq!(req.context_path.as_deref(), Some("C:/x"));
        assert_eq!(req.data_directory, "D:/data");
        assert_eq!(req.window_theme.as_deref(), Some("Light"));
        assert_eq!(req.language, "zh-CN");
        assert_eq!(req.settings.get("a").map(String::as_str), Some("b"));
    }
}
