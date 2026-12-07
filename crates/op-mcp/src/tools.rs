use std::path::{Path, PathBuf};

use op_core::{CoreError, DocumentEngine, SafeRoot};
use op_lua::PluginHostApi;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::protocol::{McpToolDefinition, tool_result_err, tool_result_ok};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolDispatchError {
    InvalidParams(String),
    UnknownTool(String),
    Internal(String),
}

#[must_use]
pub fn core_tool_definitions() -> Vec<McpToolDefinition> {
    vec![
        McpToolDefinition {
            name: "fig_formats".to_owned(),
            description: "List supported document formats and capabilities".to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {},
            }),
        },
        McpToolDefinition {
            name: "fig_info".to_owned(),
            description:
                "Return document metadata, page summaries, and variable counts for a .fig file"
                    .to_owned(),
            input_schema: path_only_schema("Path to the .fig, .jam, or .deck file"),
        },
        McpToolDefinition {
            name: "fig_pages".to_owned(),
            description: "List pages and occurrence counts in a .fig document".to_owned(),
            input_schema: path_only_schema("Path to the .fig, .jam, or .deck file"),
        },
        McpToolDefinition {
            name: "fig_tree".to_owned(),
            description: "Return the flattened node hierarchy for a page in a .fig document"
                .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Path to the .fig, .jam, or .deck file",
                    },
                    "page_index": {
                        "type": "integer",
                        "minimum": 0,
                        "default": 0,
                        "description": "Zero-based page index (defaults to 0)",
                    },
                    "max_depth": {
                        "type": "integer",
                        "minimum": 0,
                        "description": "Optional maximum traversal depth from the page root",
                    },
                },
                "required": ["path"],
            }),
        },
        McpToolDefinition {
            name: "fig_node".to_owned(),
            description: "Inspect a single node summary by ID on a page".to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Path to the .fig, .jam, or .deck file",
                    },
                    "page_index": {
                        "type": "integer",
                        "minimum": 0,
                        "default": 0,
                        "description": "Zero-based page index (defaults to 0)",
                    },
                    "node_id": {
                        "type": "string",
                        "description": "Canonical node GUID string (for example, 1:2)",
                    },
                },
                "required": ["path", "node_id"],
            }),
        },
        McpToolDefinition {
            name: "fig_find".to_owned(),
            description: "Search layers by case-insensitive substring across name, id, or kind"
                .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Path to the .fig, .jam, or .deck file",
                    },
                    "query": {
                        "type": "string",
                        "description": "Substring to match against layer name, ID, or kind",
                    },
                    "page_index": {
                        "type": "integer",
                        "minimum": 0,
                        "description": "Optional zero-based page index filter",
                    },
                },
                "required": ["path", "query"],
            }),
        },
        McpToolDefinition {
            name: "fig_query".to_owned(),
            description:
                "Query layers using structured selectors (kind:, type:, name:, id:, #, or *)"
                    .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Path to the .fig, .jam, or .deck file",
                    },
                    "selector": {
                        "type": "string",
                        "description": "Structured selector expression",
                    },
                    "page_index": {
                        "type": "integer",
                        "minimum": 0,
                        "description": "Optional zero-based page index filter",
                    },
                },
                "required": ["path", "selector"],
            }),
        },
        McpToolDefinition {
            name: "fig_variables".to_owned(),
            description: "List variable collections and design tokens in a .fig document"
                .to_owned(),
            input_schema: path_only_schema("Path to the .fig, .jam, or .deck file"),
        },
        McpToolDefinition {
            name: "fig_diff".to_owned(),
            description: "Compute a deterministic structural diff between two .fig files on a page"
                .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "before": {
                        "type": "string",
                        "description": "Path to the baseline .fig file",
                    },
                    "after": {
                        "type": "string",
                        "description": "Path to the updated .fig file",
                    },
                    "page_index": {
                        "type": "integer",
                        "minimum": 0,
                        "default": 0,
                        "description": "Zero-based page index to compare (defaults to 0)",
                    },
                },
                "required": ["before", "after"],
            }),
        },
    ]
}

#[must_use]
pub fn all_tool_definitions<P: PluginHostApi>(plugins: &P) -> Vec<McpToolDefinition> {
    let mut defs = core_tool_definitions();
    for spec in plugins.list_mcp_tools() {
        defs.push(McpToolDefinition {
            name: spec.full_name,
            description: spec.description,
            input_schema: spec.input_schema,
        });
    }
    defs
}

pub fn dispatch_tool_call<D: DocumentEngine, P: PluginHostApi>(
    engine: &D,
    plugins: &P,
    safe_root: Option<&SafeRoot>,
    name: &str,
    arguments: Value,
) -> Result<Value, ToolDispatchError> {
    let Value::Object(args) = arguments else {
        return Err(ToolDispatchError::InvalidParams(
            "arguments must be an object".to_owned(),
        ));
    };

    if name.starts_with("plugin:") {
        return match plugins.call_mcp_tool(name, Value::Object(args)) {
            Ok(value) => serialize_tool_success(&value),
            Err(err) => Ok(tool_result_err(err.to_string())),
        };
    }

    match name {
        "fig_formats" => serialize_tool_success(&engine.formats()),
        "fig_info" => {
            let path = required_non_empty_str(&args, "path")?;
            let result = resolve_path(safe_root, &path).and_then(|resolved| engine.info(&resolved));
            core_result_to_mcp(result)
        }
        "fig_pages" => {
            let path = required_non_empty_str(&args, "path")?;
            let result =
                resolve_path(safe_root, &path).and_then(|resolved| engine.pages(&resolved));
            core_result_to_mcp(result)
        }
        "fig_tree" => {
            let path = required_non_empty_str(&args, "path")?;
            let page_index = usize_or_default(&args, "page_index", 0)?;
            let max_depth = optional_usize(&args, "max_depth")?;
            let result = resolve_path(safe_root, &path)
                .and_then(|resolved| engine.tree(&resolved, page_index, max_depth));
            core_result_to_mcp(result)
        }
        "fig_node" => {
            let path = required_non_empty_str(&args, "path")?;
            let page_index = usize_or_default(&args, "page_index", 0)?;
            let node_id = required_non_empty_str(&args, "node_id")?;
            let result = resolve_path(safe_root, &path)
                .and_then(|resolved| engine.node(&resolved, page_index, &node_id));
            core_result_to_mcp(result)
        }
        "fig_find" => {
            let path = required_non_empty_str(&args, "path")?;
            let query = required_str(&args, "query")?;
            let page_index = optional_usize(&args, "page_index")?;
            let result = resolve_path(safe_root, &path)
                .and_then(|resolved| engine.find(&resolved, &query, page_index));
            core_result_to_mcp(result)
        }
        "fig_query" => {
            let path = required_non_empty_str(&args, "path")?;
            let selector = required_str(&args, "selector")?;
            let page_index = optional_usize(&args, "page_index")?;
            let result = resolve_path(safe_root, &path)
                .and_then(|resolved| engine.query(&resolved, &selector, page_index));
            core_result_to_mcp(result)
        }
        "fig_variables" => {
            let path = required_non_empty_str(&args, "path")?;
            let result =
                resolve_path(safe_root, &path).and_then(|resolved| engine.variables(&resolved));
            core_result_to_mcp(result)
        }
        "fig_diff" => {
            let before = required_non_empty_str(&args, "before")?;
            let after = required_non_empty_str(&args, "after")?;
            let page_index = usize_or_default(&args, "page_index", 0)?;
            let result = resolve_path(safe_root, &before).and_then(|before_resolved| {
                resolve_path(safe_root, &after).and_then(|after_resolved| {
                    engine.diff_files(&before_resolved, &after_resolved, page_index)
                })
            });
            core_result_to_mcp(result)
        }
        other => Err(ToolDispatchError::UnknownTool(format!(
            "unknown tool: {other}"
        ))),
    }
}

fn path_only_schema(description: &str) -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": {
                "type": "string",
                "description": description,
            },
        },
        "required": ["path"],
    })
}

fn resolve_path(safe_root: Option<&SafeRoot>, raw: &str) -> Result<PathBuf, CoreError> {
    match safe_root {
        Some(root) => root.resolve(Path::new(raw)),
        None => Ok(PathBuf::from(raw)),
    }
}

fn core_result_to_mcp<T: Serialize>(
    result: Result<T, CoreError>,
) -> Result<Value, ToolDispatchError> {
    match result {
        Ok(value) => serialize_tool_success(&value),
        Err(err) => Ok(tool_result_err(err.to_string())),
    }
}

fn serialize_tool_success<T: Serialize>(value: &T) -> Result<Value, ToolDispatchError> {
    let pretty = serde_json::to_string_pretty(value)
        .map_err(|err| ToolDispatchError::Internal(format!("serialization error: {err}")))?;
    Ok(tool_result_ok(pretty))
}

fn required_str(args: &Map<String, Value>, key: &str) -> Result<String, ToolDispatchError> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| ToolDispatchError::InvalidParams(format!("missing string argument `{key}`")))
}

fn required_non_empty_str(
    args: &Map<String, Value>,
    key: &str,
) -> Result<String, ToolDispatchError> {
    let value = required_str(args, key)?;
    if value.trim().is_empty() {
        return Err(ToolDispatchError::InvalidParams(format!(
            "argument `{key}` must not be empty"
        )));
    }
    Ok(value)
}

fn optional_usize(
    args: &Map<String, Value>,
    key: &str,
) -> Result<Option<usize>, ToolDispatchError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(num)) => num
            .as_u64()
            .and_then(|v| usize::try_from(v).ok())
            .map(Some)
            .ok_or_else(|| {
                ToolDispatchError::InvalidParams(format!(
                    "argument `{key}` must be a non-negative integer"
                ))
            }),
        Some(_) => Err(ToolDispatchError::InvalidParams(format!(
            "argument `{key}` must be a non-negative integer"
        ))),
    }
}

fn usize_or_default(
    args: &Map<String, Value>,
    key: &str,
    default: usize,
) -> Result<usize, ToolDispatchError> {
    optional_usize(args, key).map(|opt| opt.unwrap_or(default))
}
