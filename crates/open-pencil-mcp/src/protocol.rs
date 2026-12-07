use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const INTERNAL_ERROR: i64 = -32603;

pub const MCP_PROTOCOL_VERSION: &str = "2025-03-26";

/// Maximum serialized UTF-8 byte budget for a single MCP tool or resource response (~900 KB).
pub const MAX_RESULT_BYTES: usize = 900_000;

#[derive(Debug, Clone, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    #[serde(default)]
    pub id: Option<Value>,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct JsonRpcError {
    pub code: i64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: &'static str,
    pub id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

impl JsonRpcResponse {
    #[must_use]
    pub const fn ok(id: Value, result: Value) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            result: Some(result),
            error: None,
        }
    }

    #[must_use]
    pub fn err(id: Value, code: i64, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message: message.into(),
            }),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ToolAnnotations {
    pub read_only_hint: bool,
    pub destructive_hint: bool,
    pub idempotent_hint: bool,
    pub open_world_hint: bool,
}

impl ToolAnnotations {
    #[must_use]
    pub const fn read_only() -> Self {
        Self {
            read_only_hint: true,
            destructive_hint: false,
            idempotent_hint: true,
            open_world_hint: false,
        }
    }

    #[must_use]
    pub const fn mutating() -> Self {
        Self {
            read_only_hint: false,
            destructive_hint: true,
            idempotent_hint: false,
            open_world_hint: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub annotations: ToolAnnotations,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpResourceDefinition {
    pub uri: String,
    pub name: String,
    pub description: String,
    pub mime_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpResourceTemplateDefinition {
    pub uri_template: String,
    pub name: String,
    pub description: String,
    pub mime_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpPromptArgument {
    pub name: String,
    pub description: String,
    pub required: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpPromptDefinition {
    pub name: String,
    pub description: String,
    pub arguments: Vec<McpPromptArgument>,
}

#[must_use]
pub fn tool_result_ok(text: impl Into<String>) -> Value {
    json!({
        "content": [
            {
                "type": "text",
                "text": text.into(),
            }
        ],
        "isError": false,
    })
}

#[must_use]
pub fn tool_result_image(base64_data: impl Into<String>, mime_type: impl Into<String>) -> Value {
    json!({
        "content": [
            {
                "type": "image",
                "data": base64_data.into(),
                "mimeType": mime_type.into(),
            }
        ],
        "isError": false,
    })
}

#[must_use]
pub fn tool_result_err(message: impl Into<String>) -> Value {
    json!({
        "content": [
            {
                "type": "text",
                "text": message.into(),
            }
        ],
        "isError": true,
    })
}

/// Serializes `value` within `max_bytes`; returns structured `isError: true` guidance when exceeded.
pub fn tool_result_ok_budgeted<T: Serialize>(
    tool_name: Option<&str>,
    value: &T,
    max_bytes: usize,
) -> Result<Value, serde_json::Error> {
    let pretty = serde_json::to_string_pretty(value)?;
    if pretty.len() > max_bytes {
        let label =
            tool_name.map_or_else(|| "Result".to_owned(), |n| format!("Result from \"{n}\""));
        let payload = json!({
            "error": format!(
                "{label} is too large ({}KB, limit {}KB). Narrow the request with max_depth/root_id/node_types/cursor/limit, fig_node, or fig_find.",
                pretty.len() / 1024,
                max_bytes / 1024
            ),
            "bytes": pretty.len(),
            "limitBytes": max_bytes,
            "hints": ["max_depth", "root_id", "node_types", "cursor", "limit", "fig_node", "fig_find"],
        });
        return Ok(tool_result_err(payload.to_string()));
    }
    Ok(tool_result_ok(pretty))
}
