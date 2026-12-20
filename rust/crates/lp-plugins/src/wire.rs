use serde_json::Value;

use crate::{PluginError, PluginErrorKind};
use lp_core::plugin_manifest::PluginManifest;

#[derive(Debug, Clone, Default)]
pub struct PluginRequest {
    pub method: String,
    pub query: Option<String>,
    pub command: Option<String>,
    pub value: Option<String>,
    pub context_path: Option<String>,
    pub window_theme: Option<String>,
}

impl PluginRequest {
    pub fn search(query: impl Into<String>) -> Self {
        Self {
            method: "search".to_string(),
            query: Some(query.into()),
            ..Self::default()
        }
    }

    pub fn execute(
        command: impl Into<String>,
        value: Option<String>,
        context_path: Option<String>,
    ) -> Self {
        Self {
            method: "execute".to_string(),
            command: Some(command.into()),
            value,
            context_path,
            ..Self::default()
        }
    }

    pub fn window(theme: &str) -> Self {
        Self {
            method: "window".to_string(),
            window_theme: Some(theme.to_string()),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginResultItem {
    pub title: String,
    pub description: Option<String>,
    pub command: String,
    pub value: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginResponse {
    pub id: String,
    pub results: Vec<PluginResultItem>,
    pub message: Option<String>,
    pub action: Option<String>,
    pub value: Option<String>,
}

fn invalid<T>(msg: &str) -> Result<T, PluginError> {
    Err(PluginError::failed(msg))
}

fn opt_string(
    map: &serde_json::Map<String, Value>,
    key: &str,
    max_chars: usize,
) -> Result<Option<String>, PluginError> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            if s.chars().count() > max_chars {
                invalid("Invalid plugin response")
            } else {
                Ok(Some(s.clone()))
            }
        }
        Some(_) => invalid("Invalid plugin response"),
    }
}

/// Validates a raw response line against the request and the plugin manifest.
pub fn parse_response(
    manifest: &PluginManifest,
    request: &PluginRequest,
    expected_id: &str,
    line: &str,
) -> Result<PluginResponse, PluginError> {
    if line.len() > 262144 {
        return invalid("Plugin response too large");
    }
    let value: Value =
        serde_json::from_str(line).map_err(|_| PluginError::failed("Invalid plugin response"))?;
    let Some(map) = value.as_object() else {
        return invalid("Invalid plugin response");
    };
    let id = match map.get("id").and_then(Value::as_str) {
        Some(id) if id == expected_id => id.to_string(),
        _ => return invalid("Invalid plugin response"),
    };
    if map.get("apiVersion").and_then(Value::as_i64) != Some(2) {
        return invalid("Invalid plugin response");
    }
    let results_arr = match map.get("results") {
        Some(Value::Array(arr)) => arr,
        _ => return invalid("Invalid plugin response"),
    };
    if results_arr.len() > 20 {
        return invalid("Invalid plugin response");
    }
    let command_ids: Vec<&str> = manifest.commands.iter().map(|c| c.id.as_str()).collect();
    let mut results = Vec::with_capacity(results_arr.len());
    for item in results_arr {
        let Some(rm) = item.as_object() else {
            return invalid("Invalid plugin response");
        };
        let title = match rm.get("title").and_then(Value::as_str) {
            Some(t) if !t.trim().is_empty() && t.chars().count() <= 200 => t.to_string(),
            _ => return invalid("Invalid plugin response"),
        };
        let description = opt_string(rm, "description", 2000)?;
        let command = match rm.get("command").and_then(Value::as_str) {
            Some(c) if command_ids.contains(&c) => c.to_string(),
            _ => return invalid("Invalid plugin response"),
        };
        let value = opt_string(rm, "value", 65536)?;
        results.push(PluginResultItem {
            title,
            description,
            command,
            value,
        });
    }
    let message = opt_string(map, "message", 4096)?;
    let response_value = opt_string(map, "value", 65536)?;
    let action = opt_string(map, "action", 32)?;
    if let Some(act) = &action {
        let allowed = request.method == "execute"
            && match act.as_str() {
                "clipboard" => manifest.has_permission("clipboard.write"),
                "open" => manifest.has_permission("files.open"),
                _ => false,
            };
        if !allowed {
            return invalid("Plugin action not permitted");
        }
    }
    Ok(PluginResponse {
        id,
        results,
        message,
        action,
        value: response_value,
    })
}

pub fn request_payload(
    id: &str,
    request: &PluginRequest,
    data_directory: &str,
    language: &str,
    settings: &std::collections::BTreeMap<String, String>,
) -> Result<String, PluginError> {
    let value = serde_json::json!({
        "apiVersion": 2,
        "id": id,
        "method": request.method.as_str(),
        "query": request.query.as_deref(),
        "command": request.command.as_deref(),
        "value": request.value.as_deref(),
        "contextPath": request.context_path.as_deref(),
        "dataDirectory": data_directory,
        "windowTheme": request.window_theme.as_deref(),
        "language": language,
        "settings": settings,
    });
    let text = serde_json::to_string(&value)
        .map_err(|e| PluginError::failed(format!("Unable to serialize plugin request: {e}")))?;
    if text.len() > 262144 {
        return Err(PluginError {
            message: "Request too large".to_string(),
            kind: PluginErrorKind::Failed,
        });
    }
    Ok(text)
}

pub fn cancel_payload(id: &str) -> String {
    serde_json::json!({ "apiVersion": 2, "id": id, "method": "cancel" }).to_string()
}
