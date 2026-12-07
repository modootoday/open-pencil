use std::collections::HashSet;
use std::path::{Path, PathBuf};

use open_pencil_core::{CoreError, DocumentEngine, NodeSummary, PatchOp, SafeRoot};
use open_pencil_lua::{PluginCapability, PluginHostApi};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::protocol::{
    MAX_RESULT_BYTES, McpToolDefinition, ToolAnnotations, tool_result_err, tool_result_ok_budgeted,
};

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
            annotations: ToolAnnotations::read_only(),
        },
        McpToolDefinition {
            name: "fig_info".to_owned(),
            description:
                "Return document metadata, page summaries, and variable counts for a .fig file"
                    .to_owned(),
            input_schema: path_only_schema("Path to the .fig, .jam, or .deck file"),
            annotations: ToolAnnotations::read_only(),
        },
        McpToolDefinition {
            name: "fig_pages".to_owned(),
            description: "List pages and occurrence counts in a .fig document".to_owned(),
            input_schema: path_only_schema("Path to the .fig, .jam, or .deck file"),
            annotations: ToolAnnotations::read_only(),
        },
        McpToolDefinition {
            name: "fig_tree".to_owned(),
            description:
                "Return the flattened node hierarchy for a page with optional subtree, node_types, and cursor pagination"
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
                    "root_id": {
                        "type": "string",
                        "description": "Optional ancestor node ID to extract only its subtree",
                    },
                    "node_types": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional node kinds to retain (case-insensitive)",
                    },
                    "cursor": {
                        "type": "string",
                        "description": "Opaque decimal offset cursor returned as nextCursor",
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Maximum number of nodes returned per page",
                    },
                },
                "required": ["path"],
            }),
            annotations: ToolAnnotations::read_only(),
        },
        McpToolDefinition {
            name: "fig_node".to_owned(),
            description: "Inspect a single node summary by ID on a page".to_owned(),
            input_schema: node_lookup_schema(),
            annotations: ToolAnnotations::read_only(),
        },
        McpToolDefinition {
            name: "fig_node_detail".to_owned(),
            description:
                "Return detailed node properties (bounds, paints, text, layout, bound variables) by ID on a page"
                    .to_owned(),
            input_schema: node_lookup_schema(),
            annotations: ToolAnnotations::read_only(),
        },
        McpToolDefinition {
            name: "fig_page_details".to_owned(),
            description:
                "Return detailed node properties for a page with optional max_depth and cursor pagination"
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
                    "cursor": {
                        "type": "string",
                        "description": "Opaque decimal offset cursor returned as nextCursor",
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Maximum number of node details returned per page",
                    },
                },
                "required": ["path"],
            }),
            annotations: ToolAnnotations::read_only(),
        },
        McpToolDefinition {
            name: "fig_find".to_owned(),
            description:
                "Search layers by case-insensitive substring across name, id, or kind with optional filtering and pagination"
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
                    "node_types": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional node kinds to retain (case-insensitive)",
                    },
                    "cursor": {
                        "type": "string",
                        "description": "Opaque decimal offset cursor",
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Maximum items to return",
                    },
                },
                "required": ["path", "query"],
            }),
            annotations: ToolAnnotations::read_only(),
        },
        McpToolDefinition {
            name: "fig_query".to_owned(),
            description:
                "Query layers using structured selectors (kind:, type:, name:, id:, #, or *) with optional pagination"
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
                    "node_types": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional node kinds to retain (case-insensitive)",
                    },
                    "cursor": {
                        "type": "string",
                        "description": "Opaque decimal offset cursor",
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Maximum items to return",
                    },
                },
                "required": ["path", "selector"],
            }),
            annotations: ToolAnnotations::read_only(),
        },
        McpToolDefinition {
            name: "fig_variables".to_owned(),
            description: "List variable collections and design tokens in a .fig document"
                .to_owned(),
            input_schema: path_only_schema("Path to the .fig, .jam, or .deck file"),
            annotations: ToolAnnotations::read_only(),
        },
        McpToolDefinition {
            name: "fig_resolved_variables".to_owned(),
            description:
                "Return variable collections, modes, and resolved literal values in a .fig document"
                    .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Path to the .fig, .jam, or .deck file",
                    },
                    "mode": {
                        "type": "string",
                        "description": "Optional mode ID or mode name to resolve values against",
                    },
                },
                "required": ["path"],
            }),
            annotations: ToolAnnotations::read_only(),
        },
        McpToolDefinition {
            name: "fig_components".to_owned(),
            description:
                "List components and component sets in a .fig document with optional cursor pagination"
                    .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Path to the .fig, .jam, or .deck file",
                    },
                    "cursor": {
                        "type": "string",
                        "description": "Opaque decimal offset cursor",
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Maximum items to return",
                    },
                },
                "required": ["path"],
            }),
            annotations: ToolAnnotations::read_only(),
        },
        McpToolDefinition {
            name: "fig_bindings".to_owned(),
            description:
                "List layer variable bindings in a .fig document with optional page filter and cursor pagination"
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
                        "description": "Optional zero-based page index filter",
                    },
                    "cursor": {
                        "type": "string",
                        "description": "Opaque decimal offset cursor",
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Maximum items to return",
                    },
                },
                "required": ["path"],
            }),
            annotations: ToolAnnotations::read_only(),
        },
        McpToolDefinition {
            name: "fig_fonts".to_owned(),
            description: "List font families, styles, and usage counts in a .fig document"
                .to_owned(),
            input_schema: path_only_schema("Path to the .fig, .jam, or .deck file"),
            annotations: ToolAnnotations::read_only(),
        },
        McpToolDefinition {
            name: "fig_specs".to_owned(),
            description: "List design specification nodes in a .fig document".to_owned(),
            input_schema: path_only_schema("Path to the .fig, .jam, or .deck file"),
            annotations: ToolAnnotations::read_only(),
        },
        McpToolDefinition {
            name: "fig_diff".to_owned(),
            description: "Compute a deterministic structural diff between two .fig files on a page"
                .to_owned(),
            input_schema: diff_schema(),
            annotations: ToolAnnotations::read_only(),
        },
        McpToolDefinition {
            name: "fig_diff_nodes".to_owned(),
            description:
                "Compute a property-level node diff (added, removed, changed) between two .fig files on a page"
                    .to_owned(),
            input_schema: diff_schema(),
            annotations: ToolAnnotations::read_only(),
        },
        McpToolDefinition {
            name: "fig_preview_patch".to_owned(),
            description:
                "Preview PatchOp changes on a .fig document in dry-run mode without writing to disk"
                    .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Path to the input .fig file",
                    },
                    "ops": {
                        "type": "array",
                        "items": { "type": "object" },
                        "description": "Array of PatchOp objects (rename_node, set_text, set_visible, set_opacity, set_solid_fill, set_variable_*)",
                    },
                },
                "required": ["path", "ops"],
            }),
            annotations: ToolAnnotations::read_only(),
        },
        McpToolDefinition {
            name: "fig_patch".to_owned(),
            description:
                "Losslessly patch targeted fields inside a .fig document (defaults to dry_run: true)"
                    .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Path to the input .fig file",
                    },
                    "output": {
                        "type": "string",
                        "description": "Optional output .fig path (defaults to in-place target when dry_run is false)",
                    },
                    "ops": {
                        "type": "array",
                        "items": { "type": "object" },
                        "description": "Array of PatchOp objects (rename_node, set_text, set_visible, set_opacity, set_solid_fill, set_variable_*)",
                    },
                    "dry_run": {
                        "type": "boolean",
                        "default": true,
                        "description": "Validate and preview changes without modifying disk (default true)",
                    },
                },
                "required": ["path", "ops"],
            }),
            annotations: ToolAnnotations::mutating(),
        },
        #[cfg(feature = "render")]
        McpToolDefinition {
            name: "fig_preview".to_owned(),
            description:
                "Render a page wireframe SVG to PNG and return MCP image content (requires render feature)"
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
                    "scale": {
                        "type": "number",
                        "default": 1.0,
                        "description": "Rasterization scale factor between 0.1 and 8.0",
                    },
                },
                "required": ["path"],
            }),
            annotations: ToolAnnotations::read_only(),
        },
    ]
}

#[must_use]
pub fn all_tool_definitions<P: PluginHostApi>(plugins: &P) -> Vec<McpToolDefinition> {
    let mut defs = core_tool_definitions();
    let plugin_metas = plugins.list_plugins();
    for spec in plugins.list_mcp_tools() {
        let can_patch = plugin_metas
            .iter()
            .find(|p| p.name == spec.plugin)
            .is_some_and(|p| p.capabilities.contains(&PluginCapability::DocPatch));
        defs.push(McpToolDefinition {
            name: spec.full_name,
            description: spec.description,
            input_schema: spec.input_schema,
            annotations: if can_patch {
                ToolAnnotations::mutating()
            } else {
                ToolAnnotations::read_only()
            },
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
            Ok(value) => serialize_tool_success(Some(name), &value),
            Err(err) => Ok(tool_result_err(err.to_string())),
        };
    }

    match name {
        "fig_formats" => serialize_tool_success(Some(name), &engine.formats()),
        "fig_info" => dispatch_path_tool(safe_root, &args, name, |p| engine.info(p)),
        "fig_pages" => dispatch_path_tool(safe_root, &args, name, |p| engine.pages(p)),
        "fig_tree" => dispatch_fig_tree(engine, safe_root, &args, name),
        "fig_node" => dispatch_node_tool(safe_root, &args, name, |p, page_index, node_id| {
            engine.node(p, page_index, node_id)
        }),
        "fig_node_detail" => {
            dispatch_node_tool(safe_root, &args, name, |p, page_index, node_id| {
                engine.node_detail(p, page_index, node_id)
            })
        }
        "fig_page_details" => dispatch_fig_page_details(engine, safe_root, &args, name),
        "fig_find" => dispatch_fig_find(engine, safe_root, &args, name),
        "fig_query" => dispatch_fig_query(engine, safe_root, &args, name),
        "fig_variables" => dispatch_path_tool(safe_root, &args, name, |p| engine.variables(p)),
        "fig_resolved_variables" => {
            let path = required_non_empty_str(&args, "path")?;
            let mode = optional_non_empty_str(&args, "mode")?;
            let result = resolve_path(safe_root, &path)
                .and_then(|resolved| engine.resolved_variables(&resolved, mode.as_deref()));
            core_result_to_mcp(Some(name), result)
        }
        "fig_components" => dispatch_fig_components(engine, safe_root, &args, name),
        "fig_bindings" => dispatch_fig_bindings(engine, safe_root, &args, name),
        "fig_fonts" => dispatch_path_tool(safe_root, &args, name, |p| engine.fonts(p)),
        "fig_specs" => dispatch_path_tool(safe_root, &args, name, |p| engine.specs(p)),
        "fig_diff" => dispatch_diff_tool(safe_root, &args, name, |before, after, page_index| {
            engine.diff_files(before, after, page_index)
        }),
        "fig_diff_nodes" => {
            dispatch_diff_tool(safe_root, &args, name, |before, after, page_index| {
                engine.diff_nodes(before, after, page_index)
            })
        }
        "fig_preview_patch" => dispatch_fig_preview_patch(engine, safe_root, &args, name),
        "fig_patch" => dispatch_fig_patch(engine, safe_root, &args, name),
        #[cfg(feature = "render")]
        "fig_preview" => dispatch_fig_preview(engine, plugins, safe_root, &args),
        other => Err(ToolDispatchError::UnknownTool(format!(
            "unknown tool: {other}"
        ))),
    }
}

fn dispatch_fig_tree<D: DocumentEngine>(
    engine: &D,
    safe_root: Option<&SafeRoot>,
    args: &Map<String, Value>,
    tool_name: &str,
) -> Result<Value, ToolDispatchError> {
    let path = required_non_empty_str(args, "path")?;
    let page_index = usize_or_default(args, "page_index", 0)?;
    let max_depth = optional_usize(args, "max_depth")?;
    let root_id = optional_non_empty_str(args, "root_id")?;
    let node_types = optional_upper_set(args, "node_types")?;
    let cursor = optional_cursor(args)?;
    let limit = optional_positive_usize(args, "limit")?;

    let mut tree = match resolve_path(safe_root, &path)
        .and_then(|resolved| engine.tree(&resolved, page_index, max_depth))
    {
        Ok(tree) => tree,
        Err(err) => return Ok(tool_result_err(err.to_string())),
    };

    if let Some(target_root) = root_id.as_deref() {
        tree.nodes = extract_subtree(&tree.nodes, target_root);
        if tree.nodes.is_empty() {
            return Ok(tool_result_err(
                CoreError::NotFound(format!("root_id `{target_root}`")).to_string(),
            ));
        }
    }

    if let Some(allowed) = node_types.as_ref() {
        tree.nodes
            .retain(|node| allowed.contains(&node.kind.to_ascii_uppercase()));
    }

    if cursor.is_some() || limit.is_some() {
        let total = tree.nodes.len();
        let start = cursor.unwrap_or(0).min(total);
        let end = limit.map_or(total, |count| start.saturating_add(count).min(total));
        let next_cursor = (end < total).then(|| end.to_string());
        let payload = json!({
            "page_index": tree.page_index,
            "page_name": tree.page_name,
            "total": total,
            "nextCursor": next_cursor,
            "nodes": &tree.nodes[start..end],
        });
        return serialize_tool_success(Some(tool_name), &payload);
    }

    serialize_tool_success(Some(tool_name), &tree)
}

fn dispatch_fig_find<D: DocumentEngine>(
    engine: &D,
    safe_root: Option<&SafeRoot>,
    args: &Map<String, Value>,
    tool_name: &str,
) -> Result<Value, ToolDispatchError> {
    let path = required_non_empty_str(args, "path")?;
    let query = required_str(args, "query")?;
    let page_index = optional_usize(args, "page_index")?;
    let node_types = optional_upper_set(args, "node_types")?;
    let cursor = optional_cursor(args)?;
    let limit = optional_positive_usize(args, "limit")?;

    let mut matches = match resolve_path(safe_root, &path)
        .and_then(|resolved| engine.find(&resolved, &query, page_index))
    {
        Ok(items) => items,
        Err(err) => return Ok(tool_result_err(err.to_string())),
    };

    if let Some(allowed) = node_types.as_ref() {
        matches.retain(|m| allowed.contains(&m.kind.to_ascii_uppercase()));
    }

    paginate_items(tool_name, &matches, cursor, limit)
}

fn dispatch_fig_query<D: DocumentEngine>(
    engine: &D,
    safe_root: Option<&SafeRoot>,
    args: &Map<String, Value>,
    tool_name: &str,
) -> Result<Value, ToolDispatchError> {
    let path = required_non_empty_str(args, "path")?;
    let selector = required_str(args, "selector")?;
    let page_index = optional_usize(args, "page_index")?;
    let node_types = optional_upper_set(args, "node_types")?;
    let cursor = optional_cursor(args)?;
    let limit = optional_positive_usize(args, "limit")?;

    let mut matches = match resolve_path(safe_root, &path)
        .and_then(|resolved| engine.query(&resolved, &selector, page_index))
    {
        Ok(items) => items,
        Err(err) => return Ok(tool_result_err(err.to_string())),
    };

    if let Some(allowed) = node_types.as_ref() {
        matches.retain(|m| allowed.contains(&m.kind.to_ascii_uppercase()));
    }

    paginate_items(tool_name, &matches, cursor, limit)
}

fn dispatch_fig_page_details<D: DocumentEngine>(
    engine: &D,
    safe_root: Option<&SafeRoot>,
    args: &Map<String, Value>,
    tool_name: &str,
) -> Result<Value, ToolDispatchError> {
    let path = required_non_empty_str(args, "path")?;
    let page_index = usize_or_default(args, "page_index", 0)?;
    let max_depth = optional_usize(args, "max_depth")?;
    let cursor = optional_cursor(args)?;
    let limit = optional_positive_usize(args, "limit")?;

    let items = match resolve_path(safe_root, &path)
        .and_then(|resolved| engine.page_details(&resolved, page_index, max_depth))
    {
        Ok(items) => items,
        Err(err) => return Ok(tool_result_err(err.to_string())),
    };

    paginate_items(tool_name, &items, cursor, limit)
}

fn dispatch_fig_components<D: DocumentEngine>(
    engine: &D,
    safe_root: Option<&SafeRoot>,
    args: &Map<String, Value>,
    tool_name: &str,
) -> Result<Value, ToolDispatchError> {
    let path = required_non_empty_str(args, "path")?;
    let cursor = optional_cursor(args)?;
    let limit = optional_positive_usize(args, "limit")?;

    let items =
        match resolve_path(safe_root, &path).and_then(|resolved| engine.components(&resolved)) {
            Ok(items) => items,
            Err(err) => return Ok(tool_result_err(err.to_string())),
        };

    paginate_items(tool_name, &items, cursor, limit)
}

fn dispatch_fig_bindings<D: DocumentEngine>(
    engine: &D,
    safe_root: Option<&SafeRoot>,
    args: &Map<String, Value>,
    tool_name: &str,
) -> Result<Value, ToolDispatchError> {
    let path = required_non_empty_str(args, "path")?;
    let page_index = optional_usize(args, "page_index")?;
    let cursor = optional_cursor(args)?;
    let limit = optional_positive_usize(args, "limit")?;

    let items = match resolve_path(safe_root, &path)
        .and_then(|resolved| engine.bindings(&resolved, page_index))
    {
        Ok(items) => items,
        Err(err) => return Ok(tool_result_err(err.to_string())),
    };

    paginate_items(tool_name, &items, cursor, limit)
}

fn dispatch_path_tool<T: Serialize>(
    safe_root: Option<&SafeRoot>,
    args: &Map<String, Value>,
    tool_name: &str,
    f: impl FnOnce(&Path) -> Result<T, CoreError>,
) -> Result<Value, ToolDispatchError> {
    let path = required_non_empty_str(args, "path")?;
    let result = resolve_path(safe_root, &path).and_then(|resolved| f(&resolved));
    core_result_to_mcp(Some(tool_name), result)
}

fn dispatch_node_tool<T: Serialize>(
    safe_root: Option<&SafeRoot>,
    args: &Map<String, Value>,
    tool_name: &str,
    f: impl FnOnce(&Path, usize, &str) -> Result<T, CoreError>,
) -> Result<Value, ToolDispatchError> {
    let path = required_non_empty_str(args, "path")?;
    let page_index = usize_or_default(args, "page_index", 0)?;
    let node_id = required_non_empty_str(args, "node_id")?;
    let result =
        resolve_path(safe_root, &path).and_then(|resolved| f(&resolved, page_index, &node_id));
    core_result_to_mcp(Some(tool_name), result)
}

fn dispatch_diff_tool<T: Serialize>(
    safe_root: Option<&SafeRoot>,
    args: &Map<String, Value>,
    tool_name: &str,
    f: impl FnOnce(&Path, &Path, usize) -> Result<T, CoreError>,
) -> Result<Value, ToolDispatchError> {
    let before = required_non_empty_str(args, "before")?;
    let after = required_non_empty_str(args, "after")?;
    let page_index = usize_or_default(args, "page_index", 0)?;
    let result = resolve_path(safe_root, &before).and_then(|before_resolved| {
        resolve_path(safe_root, &after)
            .and_then(|after_resolved| f(&before_resolved, &after_resolved, page_index))
    });
    core_result_to_mcp(Some(tool_name), result)
}

fn dispatch_fig_preview_patch<D: DocumentEngine>(
    engine: &D,
    safe_root: Option<&SafeRoot>,
    args: &Map<String, Value>,
    tool_name: &str,
) -> Result<Value, ToolDispatchError> {
    let path = required_non_empty_str(args, "path")?;
    let ops = parse_patch_ops(args)?;
    let resolved_in = match resolve_path(safe_root, &path) {
        Ok(p) => p,
        Err(err) => return Ok(tool_result_err(err.to_string())),
    };
    let result = engine.patch_file(&resolved_in, None, &ops, true);
    core_result_to_mcp(Some(tool_name), result)
}

fn dispatch_fig_patch<D: DocumentEngine>(
    engine: &D,
    safe_root: Option<&SafeRoot>,
    args: &Map<String, Value>,
    tool_name: &str,
) -> Result<Value, ToolDispatchError> {
    let path = required_non_empty_str(args, "path")?;
    let output = optional_non_empty_str(args, "output")?;
    let dry_run = match args.get("dry_run") {
        None | Some(Value::Null) => true,
        Some(Value::Bool(flag)) => *flag,
        Some(_) => {
            return Err(ToolDispatchError::InvalidParams(
                "argument `dry_run` must be a boolean".to_owned(),
            ));
        }
    };
    let ops = parse_patch_ops(args)?;

    let resolved_in = match resolve_path(safe_root, &path) {
        Ok(p) => p,
        Err(err) => return Ok(tool_result_err(err.to_string())),
    };
    let resolved_out = match output {
        Some(out_raw) => match resolve_path(safe_root, &out_raw) {
            Ok(p) => Some(p),
            Err(err) => return Ok(tool_result_err(err.to_string())),
        },
        None => None,
    };

    let result = engine.patch_file(&resolved_in, resolved_out.as_deref(), &ops, dry_run);
    core_result_to_mcp(Some(tool_name), result)
}

fn parse_patch_ops(args: &Map<String, Value>) -> Result<Vec<PatchOp>, ToolDispatchError> {
    let ops_val = args.get("ops").ok_or_else(|| {
        ToolDispatchError::InvalidParams("missing array argument `ops`".to_owned())
    })?;
    serde_json::from_value(ops_val.clone())
        .map_err(|err| ToolDispatchError::InvalidParams(format!("invalid `ops` array: {err}")))
}

fn paginate_items<T: Serialize>(
    tool_name: &str,
    items: &[T],
    cursor: Option<usize>,
    limit: Option<usize>,
) -> Result<Value, ToolDispatchError> {
    if cursor.is_some() || limit.is_some() {
        let total = items.len();
        let start = cursor.unwrap_or(0).min(total);
        let end = limit.map_or(total, |count| start.saturating_add(count).min(total));
        let next_cursor = (end < total).then(|| end.to_string());
        let payload = json!({
            "items": &items[start..end],
            "total": total,
            "nextCursor": next_cursor,
        });
        serialize_tool_success(Some(tool_name), &payload)
    } else {
        serialize_tool_success(Some(tool_name), &items)
    }
}

fn extract_subtree(nodes: &[NodeSummary], root_id: &str) -> Vec<NodeSummary> {
    let mut out = Vec::new();
    let mut root_depth = None;
    for node in nodes {
        match root_depth {
            None => {
                if node.id == root_id {
                    root_depth = Some(node.depth);
                    let mut copy = node.clone();
                    copy.depth = 0;
                    out.push(copy);
                }
            }
            Some(base_depth) => {
                if node.depth <= base_depth {
                    break;
                }
                let mut copy = node.clone();
                copy.depth = node.depth.saturating_sub(base_depth);
                out.push(copy);
            }
        }
    }
    out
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

fn node_lookup_schema() -> Value {
    json!({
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
    })
}

fn diff_schema() -> Value {
    json!({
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
    })
}

fn resolve_path(safe_root: Option<&SafeRoot>, raw: &str) -> Result<PathBuf, CoreError> {
    match safe_root {
        Some(root) => root.resolve(Path::new(raw)),
        None => Ok(PathBuf::from(raw)),
    }
}

fn core_result_to_mcp<T: Serialize>(
    tool_name: Option<&str>,
    result: Result<T, CoreError>,
) -> Result<Value, ToolDispatchError> {
    match result {
        Ok(value) => serialize_tool_success(tool_name, &value),
        Err(err) => Ok(tool_result_err(err.to_string())),
    }
}

pub(crate) fn serialize_tool_success<T: Serialize>(
    tool_name: Option<&str>,
    value: &T,
) -> Result<Value, ToolDispatchError> {
    tool_result_ok_budgeted(tool_name, value, MAX_RESULT_BYTES)
        .map_err(|err| ToolDispatchError::Internal(format!("serialization error: {err}")))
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

fn optional_non_empty_str(
    args: &Map<String, Value>,
    key: &str,
) -> Result<Option<String>, ToolDispatchError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(Some(s.clone())),
        Some(Value::String(_)) => Err(ToolDispatchError::InvalidParams(format!(
            "argument `{key}` must not be empty"
        ))),
        Some(_) => Err(ToolDispatchError::InvalidParams(format!(
            "argument `{key}` must be a string"
        ))),
    }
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

fn optional_positive_usize(
    args: &Map<String, Value>,
    key: &str,
) -> Result<Option<usize>, ToolDispatchError> {
    match optional_usize(args, key)? {
        Some(0) => Err(ToolDispatchError::InvalidParams(format!(
            "argument `{key}` must be at least 1"
        ))),
        other => Ok(other),
    }
}

fn optional_cursor(args: &Map<String, Value>) -> Result<Option<usize>, ToolDispatchError> {
    match args.get("cursor") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => s
            .parse::<usize>()
            .map(Some)
            .map_err(|_| ToolDispatchError::InvalidParams(format!("invalid `cursor` value `{s}`"))),
        Some(_) => Err(ToolDispatchError::InvalidParams(
            "argument `cursor` must be a string".to_owned(),
        )),
    }
}

fn optional_upper_set(
    args: &Map<String, Value>,
    key: &str,
) -> Result<Option<HashSet<String>>, ToolDispatchError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => {
            let mut set = HashSet::new();
            for item in items {
                let Value::String(s) = item else {
                    return Err(ToolDispatchError::InvalidParams(format!(
                        "argument `{key}` entries must be strings"
                    )));
                };
                set.insert(s.to_ascii_uppercase());
            }
            Ok(Some(set))
        }
        Some(_) => Err(ToolDispatchError::InvalidParams(format!(
            "argument `{key}` must be an array of strings"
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

#[cfg(feature = "render")]
fn dispatch_fig_preview<D: DocumentEngine, P: PluginHostApi>(
    engine: &D,
    plugins: &P,
    safe_root: Option<&SafeRoot>,
    args: &Map<String, Value>,
) -> Result<Value, ToolDispatchError> {
    use base64::Engine as _;

    let path = required_non_empty_str(args, "path")?;
    let page_index = usize_or_default(args, "page_index", 0)?;
    #[allow(clippy::cast_possible_truncation)]
    let scale = match args.get("scale") {
        None | Some(Value::Null) => 1.0_f32,
        Some(Value::Number(num)) => num.as_f64().map(|v| v as f32).ok_or_else(|| {
            ToolDispatchError::InvalidParams("argument `scale` must be a number".to_owned())
        })?,
        Some(_) => {
            return Err(ToolDispatchError::InvalidParams(
                "argument `scale` must be a number".to_owned(),
            ));
        }
    };

    let resolved = match resolve_path(safe_root, &path) {
        Ok(p) => p,
        Err(err) => return Ok(tool_result_err(err.to_string())),
    };

    let svg = match try_plugin_svg(plugins, safe_root, &resolved, &path, page_index) {
        Some(svg_text) => svg_text,
        None => {
            let tree = match engine.tree(&resolved, page_index, None) {
                Ok(t) => t,
                Err(err) => return Ok(tool_result_err(err.to_string())),
            };
            open_pencil_core::render::build_page_wireframe_svg(&tree)
        }
    };

    let png = match open_pencil_core::render::render_svg_to_png(&svg, scale) {
        Ok(bytes) => bytes,
        Err(err) => return Ok(tool_result_err(err.to_string())),
    };
    let encoded = base64::engine::general_purpose::STANDARD.encode(&png);
    if encoded.len() > MAX_RESULT_BYTES {
        return Ok(tool_result_err(format!(
            "rendered PNG exceeds {}KB MCP response limit ({}KB); reduce scale",
            MAX_RESULT_BYTES / 1024,
            encoded.len() / 1024
        )));
    }
    Ok(crate::protocol::tool_result_image(encoded, "image/png"))
}

#[cfg(feature = "render")]
fn try_plugin_svg<P: PluginHostApi>(
    plugins: &P,
    safe_root: Option<&SafeRoot>,
    resolved: &Path,
    raw_path: &str,
    page_index: usize,
) -> Option<String> {
    let has_export = plugins
        .list_plugins()
        .iter()
        .any(|p| p.name == "export" && p.hooks.exporters.iter().any(|e| e == "svg"));
    if !has_export {
        return None;
    }
    let file_for_lua = safe_root
        .and_then(|root| resolved.strip_prefix(root.root()).ok())
        .map_or_else(
            || raw_path.to_owned(),
            |rel| rel.to_string_lossy().replace('\\', "/"),
        );
    let out = plugins
        .run_command(
            "export",
            "outline",
            json!({
                "file": file_for_lua,
                "page": page_index,
                "format": "svg",
            }),
        )
        .ok()?;
    out.get("output").and_then(Value::as_str).map(str::to_owned)
}
