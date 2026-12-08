//! Wave 9 MCP tools: scratch `.fig` creation, structural mutation with op-log undo/redo,
//! auto-layout, boolean path operations, PDF export, pixel diffing, and HTML import.
//!
//! Every tool is backed by a [`DocumentEngine`] method, honors the optional [`SafeRoot`]
//! containment for each path argument, and keeps responses within `MAX_RESULT_BYTES`.
//! Tools that depend on an optional cargo feature are only listed when that feature is
//! enabled; calling them in a build without the feature returns a clear `isError` result.

use open_pencil_core::{CoreError, DocumentEngine, SafeRoot, StructuralOp};
use serde_json::{Map, Value, json};

use super::{
    ToolDispatchError, core_result_to_mcp, optional_non_empty_str, required_non_empty_str,
    resolve_path,
};
use crate::protocol::{McpToolDefinition, ToolAnnotations};

/// Maximum number of structural operations accepted by one `fig_mutate` call.
const MAX_MUTATE_OPS: usize = 2048;
/// Maximum bytes accepted for each SVG path argument of `fig_boolean`.
#[cfg(feature = "vector")]
const MAX_SVG_PATH_BYTES: usize = 256 * 1024;
/// Maximum bytes accepted for the HTML source and base CSS of `fig_import_html`.
#[cfg(feature = "html-import")]
const MAX_HTML_BYTES: usize = 4 * 1024 * 1024;
/// Largest accepted viewport edge for layout and HTML import.
#[cfg(any(feature = "layout", feature = "html-import"))]
const MAX_VIEWPORT_EDGE: u32 = 16_384;

/// Names of every tool owned by this module, regardless of enabled cargo features.
pub(super) const WAVE9_TOOL_NAMES: &[&str] = &[
    "fig_create",
    "fig_mutate",
    "fig_undo",
    "fig_redo",
    "fig_history",
    "fig_layout",
    "fig_boolean",
    "fig_export_pdf",
    "fig_diff_pixels",
    "fig_import_html",
];

fn path_property(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}

#[cfg(any(feature = "layout", feature = "pdf", feature = "render"))]
fn page_index_property() -> Value {
    json!({
        "type": "integer",
        "minimum": 0,
        "default": 0,
        "description": "Zero-based page index (defaults to 0)",
    })
}

#[cfg(any(feature = "pdf", feature = "render", feature = "html-import"))]
fn scale_property() -> Value {
    json!({
        "type": "number",
        "default": 1.0,
        "minimum": 0.1,
        "maximum": 8.0,
        "description": "Rasterization scale factor between 0.1 and 8.0",
    })
}

fn tool(
    name: &str,
    description: &str,
    input_schema: Value,
    annotations: ToolAnnotations,
) -> McpToolDefinition {
    McpToolDefinition {
        name: name.to_owned(),
        description: description.to_owned(),
        input_schema,
        annotations,
    }
}

/// Returns the Wave 9 tool definitions enabled by the current cargo feature set.
#[must_use]
pub(super) fn definitions() -> Vec<McpToolDefinition> {
    #[allow(unused_mut)]
    let mut defs = vec![
        tool(
            "fig_create",
            "Create a new scratch .fig document containing a single blank page",
            json!({
                "type": "object",
                "properties": {
                    "path": path_property("Output .fig path to create"),
                    "page_name": {
                        "type": "string",
                        "description": "Optional name of the first page (defaults to Page 1)",
                    },
                },
                "required": ["path"],
            }),
            ToolAnnotations::mutating(),
        ),
        tool(
            "fig_mutate",
            "Apply structural operations (create_node, delete_node, clone_node, reparent_node, patch) to a .fig document, recording an undoable op-log entry by default",
            json!({
                "type": "object",
                "properties": {
                    "path": path_property("Path to the .fig file to mutate in place"),
                    "ops": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": MAX_MUTATE_OPS,
                        "items": {
                            "type": "object",
                            "properties": {
                                "op": {
                                    "type": "string",
                                    "enum": ["create_node", "delete_node", "clone_node", "reparent_node", "patch"],
                                },
                            },
                            "required": ["op"],
                        },
                        "description": "Array of StructuralOp objects tagged by `op`",
                    },
                    "record_oplog": {
                        "type": "boolean",
                        "default": true,
                        "description": "Snapshot the document before writing so the change can be undone (default true)",
                    },
                },
                "required": ["path", "ops"],
            }),
            ToolAnnotations::mutating(),
        ),
        tool(
            "fig_undo",
            "Revert the latest active op-log entry of a .fig document",
            super::path_only_schema("Path to the .fig file to restore"),
            ToolAnnotations::mutating(),
        ),
        tool(
            "fig_redo",
            "Re-apply the latest reverted op-log entry of a .fig document",
            super::path_only_schema("Path to the .fig file to restore"),
            ToolAnnotations::mutating(),
        ),
        tool(
            "fig_history",
            "List recorded op-log entries (newest last) for a .fig document",
            super::path_only_schema("Path to the .fig file"),
            ToolAnnotations::read_only(),
        ),
    ];

    #[cfg(feature = "layout")]
    defs.push(tool(
        "fig_layout",
        "Compute pure-Rust Taffy auto-layout boxes for a page (requires layout feature)",
        json!({
            "type": "object",
            "properties": {
                "path": path_property("Path to the .fig, .jam, or .deck file"),
                "page_index": page_index_property(),
                "viewport_width": {
                    "type": "number",
                    "default": 1440.0,
                    "exclusiveMinimum": 0,
                    "description": "Viewport width in pixels (defaults to 1440)",
                },
                "viewport_height": {
                    "type": "number",
                    "default": 900.0,
                    "exclusiveMinimum": 0,
                    "description": "Viewport height in pixels (defaults to 900)",
                },
            },
            "required": ["path"],
        }),
        ToolAnnotations::read_only(),
    ));

    #[cfg(feature = "vector")]
    defs.push(tool(
        "fig_boolean",
        "Run a 2D boolean operation (union, subtract, intersect, exclude) over two SVG path strings (requires vector feature)",
        json!({
            "type": "object",
            "properties": {
                "op": {
                    "type": "string",
                    "enum": ["union", "subtract", "intersect", "exclude"],
                    "description": "Boolean operation to apply",
                },
                "lhs_svg_path": {
                    "type": "string",
                    "description": "Left-hand SVG path data (d attribute)",
                },
                "rhs_svg_path": {
                    "type": "string",
                    "description": "Right-hand SVG path data (d attribute)",
                },
            },
            "required": ["op", "lhs_svg_path", "rhs_svg_path"],
        }),
        ToolAnnotations::read_only(),
    ));

    #[cfg(feature = "pdf")]
    defs.push(tool(
        "fig_export_pdf",
        "Export a page as a pure-Rust PDF, either writing to output_path or returning base64 (requires pdf feature)",
        json!({
            "type": "object",
            "properties": {
                "path": path_property("Path to the .fig, .jam, or .deck file"),
                "page_index": page_index_property(),
                "scale": scale_property(),
                "output_path": {
                    "type": "string",
                    "description": "Optional output .pdf path; when omitted the PDF is returned as base64",
                },
            },
            "required": ["path"],
        }),
        ToolAnnotations::mutating(),
    ));

    #[cfg(feature = "render")]
    defs.push(tool(
        "fig_diff_pixels",
        "Rasterize a page of two .fig files and report the pixel mismatch ratio with an optional diff PNG (requires render feature)",
        json!({
            "type": "object",
            "properties": {
                "before": path_property("Path to the baseline .fig file"),
                "after": path_property("Path to the updated .fig file"),
                "page_index": page_index_property(),
                "scale": scale_property(),
                "include_diff_png": {
                    "type": "boolean",
                    "default": false,
                    "description": "Include a base64 diff PNG in the report",
                },
            },
            "required": ["before", "after"],
        }),
        ToolAnnotations::read_only(),
    ));

    #[cfg(feature = "html-import")]
    defs.push(tool(
        "fig_import_html",
        "Import HTML + CSS via headless layout into a new .fig document (requires html-import feature)",
        json!({
            "type": "object",
            "properties": {
                "html": {
                    "type": "string",
                    "description": "HTML source to import",
                },
                "output_path": path_property("Output .fig path to write"),
                "page_name": {
                    "type": "string",
                    "description": "Optional page name for the imported content",
                },
                "viewport_width": {
                    "type": "integer",
                    "minimum": 1,
                    "default": 1440,
                    "description": "Viewport width in pixels (defaults to 1440)",
                },
                "viewport_height": {
                    "type": "integer",
                    "minimum": 1,
                    "default": 900,
                    "description": "Viewport height in pixels (defaults to 900)",
                },
                "scale": scale_property(),
                "base_css": {
                    "type": "string",
                    "description": "Optional base CSS applied before the document styles",
                },
            },
            "required": ["html", "output_path"],
        }),
        ToolAnnotations::mutating(),
    ));

    defs
}

/// Dispatches a Wave 9 tool call; returns `None` when `name` is not owned by this module.
pub(super) fn dispatch<D: DocumentEngine>(
    engine: &D,
    safe_root: Option<&SafeRoot>,
    name: &str,
    args: &Map<String, Value>,
) -> Option<Result<Value, ToolDispatchError>> {
    if !WAVE9_TOOL_NAMES.contains(&name) {
        return None;
    }
    Some(match name {
        "fig_create" => dispatch_create(engine, safe_root, args, name),
        "fig_mutate" => dispatch_mutate(engine, safe_root, args, name),
        "fig_undo" => dispatch_path(safe_root, args, name, |p| engine.undo_fig(p)),
        "fig_redo" => dispatch_path(safe_root, args, name, |p| engine.redo_fig(p)),
        "fig_history" => dispatch_path(safe_root, args, name, |p| engine.history_fig(p)),
        "fig_layout" => dispatch_layout(engine, safe_root, args, name),
        "fig_boolean" => dispatch_boolean(engine, args, name),
        "fig_export_pdf" => dispatch_export_pdf(engine, safe_root, args, name),
        "fig_diff_pixels" => dispatch_diff_pixels(engine, safe_root, args, name),
        "fig_import_html" => dispatch_import_html(engine, safe_root, args, name),
        _ => return None,
    })
}

#[cfg(not(all(
    feature = "layout",
    feature = "vector",
    feature = "pdf",
    feature = "render",
    feature = "html-import"
)))]
fn feature_disabled(tool_name: &str, feature: &str) -> Result<Value, ToolDispatchError> {
    Ok(crate::protocol::tool_result_err(format!(
        "tool `{tool_name}` is unavailable: this build was compiled without the `{feature}` cargo feature"
    )))
}

fn dispatch_path<T: serde::Serialize>(
    safe_root: Option<&SafeRoot>,
    args: &Map<String, Value>,
    tool_name: &str,
    f: impl FnOnce(&std::path::Path) -> Result<T, CoreError>,
) -> Result<Value, ToolDispatchError> {
    let path = required_non_empty_str(args, "path")?;
    let result = resolve_path(safe_root, &path).and_then(|resolved| f(&resolved));
    core_result_to_mcp(Some(tool_name), result)
}

fn dispatch_create<D: DocumentEngine>(
    engine: &D,
    safe_root: Option<&SafeRoot>,
    args: &Map<String, Value>,
    tool_name: &str,
) -> Result<Value, ToolDispatchError> {
    let path = required_non_empty_str(args, "path")?;
    let page_name = optional_non_empty_str(args, "page_name")?;
    let result = resolve_path(safe_root, &path)
        .and_then(|resolved| engine.create_fig(&resolved, page_name.as_deref()));
    core_result_to_mcp(Some(tool_name), result)
}

fn dispatch_mutate<D: DocumentEngine>(
    engine: &D,
    safe_root: Option<&SafeRoot>,
    args: &Map<String, Value>,
    tool_name: &str,
) -> Result<Value, ToolDispatchError> {
    let path = required_non_empty_str(args, "path")?;
    let record_oplog = optional_bool(args, "record_oplog", true)?;
    let ops = parse_structural_ops(args)?;
    let result = resolve_path(safe_root, &path)
        .and_then(|resolved| engine.mutate_fig(&resolved, &ops, record_oplog));
    core_result_to_mcp(Some(tool_name), result)
}

fn parse_structural_ops(args: &Map<String, Value>) -> Result<Vec<StructuralOp>, ToolDispatchError> {
    let ops_val = args.get("ops").ok_or_else(|| {
        ToolDispatchError::InvalidParams("missing array argument `ops`".to_owned())
    })?;
    if !ops_val.is_array() {
        return Err(ToolDispatchError::InvalidParams(
            "argument `ops` must be an array of StructuralOp objects".to_owned(),
        ));
    }
    let ops: Vec<StructuralOp> = serde_json::from_value(ops_val.clone())
        .map_err(|err| ToolDispatchError::InvalidParams(format!("invalid `ops` array: {err}")))?;
    if ops.is_empty() {
        return Err(ToolDispatchError::InvalidParams(
            "argument `ops` must contain at least one operation".to_owned(),
        ));
    }
    if ops.len() > MAX_MUTATE_OPS {
        return Err(ToolDispatchError::InvalidParams(format!(
            "argument `ops` exceeds the limit of {MAX_MUTATE_OPS} operations per call"
        )));
    }
    Ok(ops)
}

fn optional_bool(
    args: &Map<String, Value>,
    key: &str,
    default: bool,
) -> Result<bool, ToolDispatchError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(flag)) => Ok(*flag),
        Some(_) => Err(ToolDispatchError::InvalidParams(format!(
            "argument `{key}` must be a boolean"
        ))),
    }
}

/// Reads an optional finite number within `min..=max`, falling back to `default`.
#[cfg(any(
    feature = "layout",
    feature = "pdf",
    feature = "render",
    feature = "html-import"
))]
#[allow(clippy::cast_possible_truncation)]
fn bounded_f32(
    args: &Map<String, Value>,
    key: &str,
    default: f32,
    min: f32,
    max: f32,
) -> Result<f32, ToolDispatchError> {
    let invalid = || {
        ToolDispatchError::InvalidParams(format!(
            "argument `{key}` must be a number between {min} and {max}"
        ))
    };
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Number(num)) => {
            let value = num.as_f64().ok_or_else(invalid)? as f32;
            if value.is_finite() && (min..=max).contains(&value) {
                Ok(value)
            } else {
                Err(invalid())
            }
        }
        Some(_) => Err(invalid()),
    }
}

/// Reads an optional viewport edge in `1..=MAX_VIEWPORT_EDGE`, falling back to `default`.
#[cfg(feature = "html-import")]
fn viewport_edge(
    args: &Map<String, Value>,
    key: &str,
    default: u32,
) -> Result<u32, ToolDispatchError> {
    let Some(raw) = super::optional_usize(args, key)? else {
        return Ok(default);
    };
    u32::try_from(raw)
        .ok()
        .filter(|value| (1..=MAX_VIEWPORT_EDGE).contains(value))
        .ok_or_else(|| {
            ToolDispatchError::InvalidParams(format!(
                "argument `{key}` must be between 1 and {MAX_VIEWPORT_EDGE}"
            ))
        })
}

fn dispatch_layout<D: DocumentEngine>(
    engine: &D,
    safe_root: Option<&SafeRoot>,
    args: &Map<String, Value>,
    tool_name: &str,
) -> Result<Value, ToolDispatchError> {
    #[cfg(feature = "layout")]
    {
        let path = required_non_empty_str(args, "path")?;
        let page_index = super::usize_or_default(args, "page_index", 0)?;
        #[allow(clippy::cast_precision_loss)]
        let max_edge = MAX_VIEWPORT_EDGE as f32;
        let width = bounded_f32(args, "viewport_width", 1440.0, 1.0, max_edge)?;
        let height = bounded_f32(args, "viewport_height", 900.0, 1.0, max_edge)?;
        let result = resolve_path(safe_root, &path)
            .and_then(|resolved| engine.compute_layout(&resolved, page_index, width, height));
        core_result_to_mcp(Some(tool_name), result)
    }
    #[cfg(not(feature = "layout"))]
    {
        let _ = (engine, safe_root, args);
        feature_disabled(tool_name, "layout")
    }
}

fn dispatch_boolean<D: DocumentEngine>(
    engine: &D,
    args: &Map<String, Value>,
    tool_name: &str,
) -> Result<Value, ToolDispatchError> {
    #[cfg(feature = "vector")]
    {
        let op_raw = required_non_empty_str(args, "op")?;
        let op: open_pencil_core::BooleanOpKind = serde_json::from_value(Value::String(
            op_raw.to_ascii_lowercase(),
        ))
        .map_err(|_| {
            ToolDispatchError::InvalidParams(format!(
                "argument `op` must be one of union, subtract, intersect, exclude (got `{op_raw}`)"
            ))
        })?;
        let lhs = required_non_empty_str(args, "lhs_svg_path")?;
        let rhs = required_non_empty_str(args, "rhs_svg_path")?;
        for (key, value) in [("lhs_svg_path", &lhs), ("rhs_svg_path", &rhs)] {
            if value.len() > MAX_SVG_PATH_BYTES {
                return Err(ToolDispatchError::InvalidParams(format!(
                    "argument `{key}` exceeds {} KiB",
                    MAX_SVG_PATH_BYTES / 1024
                )));
            }
        }
        core_result_to_mcp(Some(tool_name), engine.boolean_op(op, &lhs, &rhs))
    }
    #[cfg(not(feature = "vector"))]
    {
        let _ = (engine, args);
        feature_disabled(tool_name, "vector")
    }
}

fn dispatch_export_pdf<D: DocumentEngine>(
    engine: &D,
    safe_root: Option<&SafeRoot>,
    args: &Map<String, Value>,
    tool_name: &str,
) -> Result<Value, ToolDispatchError> {
    #[cfg(feature = "pdf")]
    {
        use base64::Engine as _;

        use crate::protocol::MAX_RESULT_BYTES;

        let path = required_non_empty_str(args, "path")?;
        let page_index = super::usize_or_default(args, "page_index", 0)?;
        let scale = bounded_f32(args, "scale", 1.0, 0.1, 8.0)?;
        let output_path = optional_non_empty_str(args, "output_path")?;

        let resolved_in = match resolve_path(safe_root, &path) {
            Ok(p) => p,
            Err(err) => return Ok(crate::protocol::tool_result_err(err.to_string())),
        };
        let resolved_out = match output_path.as_deref() {
            Some(raw) => {
                let Some(root) = safe_root else {
                    return Ok(crate::protocol::tool_result_err(
                        "writing `output_path` requires a configured workspace safe_root"
                            .to_owned(),
                    ));
                };
                match root.resolve(std::path::Path::new(raw)) {
                    Ok(p) => Some(p),
                    Err(err) => return Ok(crate::protocol::tool_result_err(err.to_string())),
                }
            }
            None => None,
        };

        let pdf = match engine.export_pdf_bytes(&resolved_in, page_index, scale) {
            Ok(bytes) => bytes,
            Err(err) => return Ok(crate::protocol::tool_result_err(err.to_string())),
        };

        if let Some(out) = resolved_out {
            let write = (|| -> std::io::Result<()> {
                if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
                    std::fs::create_dir_all(parent)?;
                }
                let file_name = out
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("export.pdf");
                let tmp = out.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));
                if let Err(err) = std::fs::write(&tmp, &pdf) {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(err);
                }
                if let Err(err) = std::fs::rename(&tmp, &out) {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(err);
                }
                Ok(())
            })();
            if let Err(err) = write {
                return Ok(crate::protocol::tool_result_err(format!(
                    "failed to write PDF: {err}"
                )));
            }
            let payload = json!({
                "path": path,
                "output_path": out.display().to_string(),
                "page_index": page_index,
                "bytes": pdf.len(),
                "mime_type": "application/pdf",
            });
            return super::serialize_tool_success(Some(tool_name), &payload);
        }

        let encoded = base64::engine::general_purpose::STANDARD.encode(&pdf);
        if encoded.len() > MAX_RESULT_BYTES {
            return Ok(crate::protocol::tool_result_err(format!(
                "exported PDF exceeds {}KB MCP response limit ({}KB); pass `output_path` or reduce scale",
                MAX_RESULT_BYTES / 1024,
                encoded.len() / 1024
            )));
        }
        let payload = json!({
            "path": path,
            "page_index": page_index,
            "bytes": pdf.len(),
            "mime_type": "application/pdf",
            "pdf_base64": encoded,
        });
        super::serialize_tool_success(Some(tool_name), &payload)
    }
    #[cfg(not(feature = "pdf"))]
    {
        let _ = (engine, safe_root, args);
        feature_disabled(tool_name, "pdf")
    }
}

fn dispatch_diff_pixels<D: DocumentEngine>(
    engine: &D,
    safe_root: Option<&SafeRoot>,
    args: &Map<String, Value>,
    tool_name: &str,
) -> Result<Value, ToolDispatchError> {
    #[cfg(feature = "render")]
    {
        let before = required_non_empty_str(args, "before")?;
        let after = required_non_empty_str(args, "after")?;
        let page_index = super::usize_or_default(args, "page_index", 0)?;
        let scale = bounded_f32(args, "scale", 1.0, 0.1, 8.0)?;
        let include_diff_png = optional_bool(args, "include_diff_png", false)?;
        let result = resolve_path(safe_root, &before).and_then(|before_path| {
            resolve_path(safe_root, &after).and_then(|after_path| {
                engine.diff_pixels(
                    &before_path,
                    &after_path,
                    page_index,
                    scale,
                    include_diff_png,
                )
            })
        });
        core_result_to_mcp(Some(tool_name), result)
    }
    #[cfg(not(feature = "render"))]
    {
        let _ = (engine, safe_root, args);
        feature_disabled(tool_name, "render")
    }
}

fn dispatch_import_html<D: DocumentEngine>(
    engine: &D,
    safe_root: Option<&SafeRoot>,
    args: &Map<String, Value>,
    tool_name: &str,
) -> Result<Value, ToolDispatchError> {
    #[cfg(feature = "html-import")]
    {
        let html = required_non_empty_str(args, "html")?;
        let output_path = required_non_empty_str(args, "output_path")?;
        let page_name = optional_non_empty_str(args, "page_name")?;
        let base_css = match args.get("base_css") {
            None | Some(Value::Null) => None,
            Some(Value::String(css)) => Some(css.clone()),
            Some(_) => {
                return Err(ToolDispatchError::InvalidParams(
                    "argument `base_css` must be a string".to_owned(),
                ));
            }
        };
        if html.len() > MAX_HTML_BYTES
            || base_css
                .as_ref()
                .is_some_and(|css| css.len() > MAX_HTML_BYTES)
        {
            return Err(ToolDispatchError::InvalidParams(format!(
                "arguments `html` and `base_css` must each be at most {} MiB",
                MAX_HTML_BYTES / (1024 * 1024)
            )));
        }
        let options = open_pencil_core::HtmlImportOptions {
            page_name,
            viewport_width: viewport_edge(args, "viewport_width", 1440)?,
            viewport_height: viewport_edge(args, "viewport_height", 900)?,
            scale: bounded_f32(args, "scale", 1.0, 0.1, 8.0)?,
            base_css,
        };
        let result = resolve_path(safe_root, &output_path)
            .and_then(|resolved| engine.import_html_to_fig(&html, &resolved, &options));
        core_result_to_mcp(Some(tool_name), result)
    }
    #[cfg(not(feature = "html-import"))]
    {
        let _ = (engine, safe_root, args);
        feature_disabled(tool_name, "html-import")
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use open_pencil_core::{
        DiffReport, DocumentInfo, LayerMatch, MockDocumentEngine, NodeSummary, OpLogEntry,
        PageSummary, PageTree, VariablesSummary,
    };
    use open_pencil_lua::{MockPluginHost, PluginHostApi};

    use super::*;
    use crate::{McpServer, ToolPolicy};

    type MockServer = McpServer<MockDocumentEngine, MockPluginHost>;

    fn server() -> MockServer {
        McpServer::new(MockDocumentEngine, MockPluginHost)
    }

    fn unique_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "open-pencil-mcp-wave9-{label}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    fn rooted_server(dir: &Path) -> MockServer {
        match SafeRoot::new(dir) {
            Ok(root) => server().with_safe_root(root),
            Err(_) => server(),
        }
    }

    #[allow(clippy::needless_pass_by_value)]
    fn rpc<D: DocumentEngine, P: PluginHostApi>(
        server: &McpServer<D, P>,
        method: &str,
        params: Value,
    ) -> Value {
        let request = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        server
            .handle_line(&request.to_string())
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .unwrap_or(Value::Null)
    }

    #[allow(clippy::needless_pass_by_value)]
    fn call<D: DocumentEngine, P: PluginHostApi>(
        server: &McpServer<D, P>,
        name: &str,
        arguments: Value,
    ) -> Value {
        rpc(
            server,
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        )
    }

    fn text(resp: &Value) -> String {
        resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }

    fn body(resp: &Value) -> Value {
        serde_json::from_str(&text(resp)).unwrap_or(Value::Null)
    }

    fn listed_tools<D: DocumentEngine, P: PluginHostApi>(server: &McpServer<D, P>) -> Vec<Value> {
        rpc(server, "tools/list", json!({}))["result"]["tools"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    fn assert_is_error(resp: &Value, needle: &str) {
        assert_eq!(resp["result"]["isError"], true, "expected isError: {resp}");
        assert!(
            text(resp).contains(needle),
            "expected `{needle}` in `{}`",
            text(resp)
        );
    }

    #[test]
    fn lists_always_on_tools_and_gates_feature_tools() {
        let tools = listed_tools(&server());
        let find = |name: &str| tools.iter().find(|t| t["name"] == name).cloned();

        for name in [
            "fig_create",
            "fig_mutate",
            "fig_undo",
            "fig_redo",
            "fig_history",
        ] {
            let def = find(name);
            assert!(def.is_some(), "missing always-on tool {name}");
            let def = def.unwrap_or(Value::Null);
            assert_eq!(def["inputSchema"]["type"], "object");
            assert!(def["inputSchema"]["required"].is_array());
        }
        assert_eq!(
            find("fig_history").map(|t| t["annotations"]["readOnlyHint"].clone()),
            Some(json!(true))
        );
        assert_eq!(
            find("fig_mutate").map(|t| t["annotations"]["readOnlyHint"].clone()),
            Some(json!(false))
        );

        assert_eq!(find("fig_layout").is_some(), cfg!(feature = "layout"));
        assert_eq!(find("fig_boolean").is_some(), cfg!(feature = "vector"));
        assert_eq!(find("fig_export_pdf").is_some(), cfg!(feature = "pdf"));
        assert_eq!(find("fig_diff_pixels").is_some(), cfg!(feature = "render"));
        assert_eq!(
            find("fig_import_html").is_some(),
            cfg!(feature = "html-import")
        );

        let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
        for owned in WAVE9_TOOL_NAMES {
            assert!(
                names.iter().filter(|n| *n == owned).count() <= 1,
                "duplicate tool {owned}"
            );
        }
    }

    #[test]
    fn create_reports_mock_mutation_and_validates_arguments() {
        let server = server();
        let created = call(
            &server,
            "fig_create",
            json!({ "path": "new.fig", "page_name": "Landing" }),
        );
        assert_eq!(created["result"]["isError"], false);
        let report = body(&created);
        assert_eq!(report["path"], "new.fig");
        assert_eq!(report["created_node_ids"][0], "0:1");
        assert_eq!(report["op_id"], "op:mock-create");

        let without_name = call(&server, "fig_create", json!({ "path": "new.fig" }));
        assert_eq!(without_name["result"]["isError"], false);

        let missing = call(&server, "fig_create", json!({}));
        assert_eq!(missing["error"]["code"], -32602);
        let empty_name = call(
            &server,
            "fig_create",
            json!({ "path": "new.fig", "page_name": "  " }),
        );
        assert_eq!(empty_name["error"]["code"], -32602);
        let bad_name = call(
            &server,
            "fig_create",
            json!({ "path": "new.fig", "page_name": 7 }),
        );
        assert_eq!(bad_name["error"]["code"], -32602);
    }

    #[test]
    fn mutate_undo_redo_history_flow_with_mock_engine() {
        let server = server();
        let ops = json!([
            {
                "op": "create_node",
                "spec": { "kind": "FRAME", "name": "Card", "width": 320.0, "height": 200.0 },
            },
            { "op": "delete_node", "node_id": "1:9" },
            { "op": "clone_node", "node_id": "1:2", "new_name": "Card copy" },
            { "op": "reparent_node", "node_id": "1:2", "new_parent_id": "0:1", "position": 0 },
            { "op": "patch", "patch": { "op": "rename_node", "node_id": "1:2", "name": "Hero" } },
        ]);
        let mutated = call(
            &server,
            "fig_mutate",
            json!({ "path": "demo.fig", "ops": ops }),
        );
        assert_eq!(mutated["result"]["isError"], false, "{mutated}");
        let report = body(&mutated);
        assert_eq!(report["applied_count"], 5);
        assert_eq!(report["op_id"], "op:mock-mutate");

        let no_oplog = call(
            &server,
            "fig_mutate",
            json!({
                "path": "demo.fig",
                "ops": [{ "op": "delete_node", "node_id": "1:2" }],
                "record_oplog": false,
            }),
        );
        assert_eq!(no_oplog["result"]["isError"], false);
        assert_eq!(body(&no_oplog)["applied_count"], 1);

        let undo = body(&call(&server, "fig_undo", json!({ "path": "demo.fig" })));
        assert_eq!(undo["action"], "undo");
        assert_eq!(undo["target_path"], "demo.fig");
        let redo = body(&call(&server, "fig_redo", json!({ "path": "demo.fig" })));
        assert_eq!(redo["action"], "redo");
        let history = body(&call(&server, "fig_history", json!({ "path": "demo.fig" })));
        assert_eq!(history[0]["id"], "op:mock-mutate");
        assert_eq!(history[0]["reverted"], false);

        for tool in ["fig_undo", "fig_redo", "fig_history"] {
            let missing = call(&server, tool, json!({}));
            assert_eq!(missing["error"]["code"], -32602, "{tool}");
        }
    }

    #[test]
    fn mutate_rejects_invalid_ops_payloads() {
        let server = server();
        let invalid_params =
            |args: Value| call(&server, "fig_mutate", args)["error"]["code"].clone();

        assert_eq!(invalid_params(json!({ "path": "demo.fig" })), -32602);
        assert_eq!(
            invalid_params(json!({ "path": "demo.fig", "ops": "nope" })),
            -32602
        );
        assert_eq!(
            invalid_params(json!({ "path": "demo.fig", "ops": [] })),
            -32602
        );
        assert_eq!(
            invalid_params(json!({ "path": "demo.fig", "ops": [{ "op": "explode" }] })),
            -32602
        );
        assert_eq!(
            invalid_params(json!({
                "path": "demo.fig",
                "ops": [{ "op": "delete_node", "node_id": "1:2" }],
                "record_oplog": "yes",
            })),
            -32602
        );
        let too_many: Vec<Value> = (0..=MAX_MUTATE_OPS)
            .map(|_| json!({ "op": "delete_node", "node_id": "1:2" }))
            .collect();
        assert_eq!(
            invalid_params(json!({ "path": "demo.fig", "ops": too_many })),
            -32602
        );
    }

    #[test]
    fn writer_tools_enforce_safe_root_containment() {
        let dir = unique_dir("containment");
        let server = rooted_server(&dir);

        let escape = "../escape.fig";
        let ops = json!([{ "op": "delete_node", "node_id": "1:2" }]);
        for (tool, args) in [
            ("fig_create", json!({ "path": escape })),
            ("fig_mutate", json!({ "path": escape, "ops": ops })),
            ("fig_undo", json!({ "path": escape })),
            ("fig_redo", json!({ "path": escape })),
            ("fig_history", json!({ "path": escape })),
        ] {
            let resp = call(&server, tool, args);
            assert_is_error(&resp, "escapes workspace root");
        }

        let inside = call(&server, "fig_create", json!({ "path": "scratch/new.fig" }));
        assert_eq!(inside["result"]["isError"], false);
        assert!(
            body(&inside)["path"]
                .as_str()
                .unwrap_or_default()
                .contains("scratch")
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tool_policy_disables_wave9_tools() {
        let mut policy = ToolPolicy::default();
        policy.disabled_tools.insert("fig_mutate".to_owned());
        policy.disabled_tools.insert("fig_undo".to_owned());
        let limited = server().with_tool_policy(policy);

        let names: Vec<String> = listed_tools(&limited)
            .iter()
            .filter_map(|t| t["name"].as_str().map(str::to_owned))
            .collect();
        assert!(!names.iter().any(|n| n == "fig_mutate"));
        assert!(!names.iter().any(|n| n == "fig_undo"));
        assert!(names.iter().any(|n| n == "fig_redo"));

        let blocked = call(
            &limited,
            "fig_mutate",
            json!({ "path": "demo.fig", "ops": [{ "op": "delete_node", "node_id": "1:2" }] }),
        );
        assert_eq!(blocked["error"]["code"], -32602);
        assert!(
            blocked["error"]["message"]
                .as_str()
                .unwrap_or_default()
                .contains("disabled by tool policy")
        );
        let allowed = call(&limited, "fig_redo", json!({ "path": "demo.fig" }));
        assert_eq!(allowed["result"]["isError"], false);

        let no_eval = server().with_tool_policy(ToolPolicy {
            allow_eval: false,
            ..ToolPolicy::default()
        });
        let still_allowed = call(&no_eval, "fig_history", json!({ "path": "demo.fig" }));
        assert_eq!(still_allowed["result"]["isError"], false);
    }

    /// Delegates required reads to the mock engine while returning oversized payloads.
    struct HugeEngine;

    impl DocumentEngine for HugeEngine {
        fn info(&self, path: &Path) -> Result<DocumentInfo, CoreError> {
            MockDocumentEngine.info(path)
        }
        fn pages(&self, path: &Path) -> Result<Vec<PageSummary>, CoreError> {
            MockDocumentEngine.pages(path)
        }
        fn tree(
            &self,
            path: &Path,
            page_index: usize,
            max_depth: Option<usize>,
        ) -> Result<PageTree, CoreError> {
            MockDocumentEngine.tree(path, page_index, max_depth)
        }
        fn node(
            &self,
            path: &Path,
            page_index: usize,
            node_id: &str,
        ) -> Result<NodeSummary, CoreError> {
            MockDocumentEngine.node(path, page_index, node_id)
        }
        fn find(
            &self,
            path: &Path,
            query: &str,
            page_index: Option<usize>,
        ) -> Result<Vec<LayerMatch>, CoreError> {
            MockDocumentEngine.find(path, query, page_index)
        }
        fn query(
            &self,
            path: &Path,
            selector: &str,
            page_index: Option<usize>,
        ) -> Result<Vec<LayerMatch>, CoreError> {
            MockDocumentEngine.query(path, selector, page_index)
        }
        fn variables(&self, path: &Path) -> Result<VariablesSummary, CoreError> {
            MockDocumentEngine.variables(path)
        }
        fn diff_files(
            &self,
            before: &Path,
            after: &Path,
            page_index: usize,
        ) -> Result<DiffReport, CoreError> {
            MockDocumentEngine.diff_files(before, after, page_index)
        }
        fn history_fig(&self, _path: &Path) -> Result<Vec<OpLogEntry>, CoreError> {
            Ok((0..20_000)
                .map(|idx| OpLogEntry {
                    id: format!("op:{idx}"),
                    timestamp_unix: 0,
                    action: "mutate".to_owned(),
                    summary: "padding padding padding padding".to_owned(),
                    snapshot_sha256: "0".repeat(64),
                    reverted: false,
                })
                .collect())
        }
        fn export_pdf_bytes(
            &self,
            _path: &Path,
            _page_index: usize,
            _scale: f32,
        ) -> Result<Vec<u8>, CoreError> {
            Ok(vec![b'%'; 2 * 1024 * 1024])
        }
    }

    #[test]
    fn history_response_is_size_guarded() {
        let server = McpServer::new(HugeEngine, MockPluginHost);
        let resp = call(&server, "fig_history", json!({ "path": "demo.fig" }));
        assert_is_error(&resp, "too large");
    }

    #[test]
    fn engine_errors_surface_as_tool_errors() {
        struct Failing;
        impl DocumentEngine for Failing {
            fn info(&self, path: &Path) -> Result<DocumentInfo, CoreError> {
                MockDocumentEngine.info(path)
            }
            fn pages(&self, path: &Path) -> Result<Vec<PageSummary>, CoreError> {
                MockDocumentEngine.pages(path)
            }
            fn tree(
                &self,
                path: &Path,
                page: usize,
                depth: Option<usize>,
            ) -> Result<PageTree, CoreError> {
                MockDocumentEngine.tree(path, page, depth)
            }
            fn node(&self, path: &Path, page: usize, id: &str) -> Result<NodeSummary, CoreError> {
                MockDocumentEngine.node(path, page, id)
            }
            fn find(
                &self,
                path: &Path,
                q: &str,
                page: Option<usize>,
            ) -> Result<Vec<LayerMatch>, CoreError> {
                MockDocumentEngine.find(path, q, page)
            }
            fn query(
                &self,
                path: &Path,
                q: &str,
                page: Option<usize>,
            ) -> Result<Vec<LayerMatch>, CoreError> {
                MockDocumentEngine.query(path, q, page)
            }
            fn variables(&self, path: &Path) -> Result<VariablesSummary, CoreError> {
                MockDocumentEngine.variables(path)
            }
            fn diff_files(&self, a: &Path, b: &Path, page: usize) -> Result<DiffReport, CoreError> {
                MockDocumentEngine.diff_files(a, b, page)
            }
        }

        // Default trait methods report `NotImplemented`, which must become `isError`.
        let server = McpServer::new(Failing, MockPluginHost);
        for (tool, args) in [
            ("fig_create", json!({ "path": "a.fig" })),
            (
                "fig_mutate",
                json!({ "path": "a.fig", "ops": [{ "op": "delete_node", "node_id": "1:2" }] }),
            ),
            ("fig_undo", json!({ "path": "a.fig" })),
            ("fig_redo", json!({ "path": "a.fig" })),
            ("fig_history", json!({ "path": "a.fig" })),
        ] {
            assert_is_error(&call(&server, tool, args), "not yet implemented");
        }
    }

    #[cfg(not(feature = "layout"))]
    #[test]
    fn layout_reports_disabled_feature() {
        let resp = call(&server(), "fig_layout", json!({ "path": "demo.fig" }));
        assert_is_error(&resp, "`layout` cargo feature");
    }

    #[cfg(not(feature = "vector"))]
    #[test]
    fn boolean_reports_disabled_feature() {
        let resp = call(
            &server(),
            "fig_boolean",
            json!({ "op": "union", "lhs_svg_path": "M0 0", "rhs_svg_path": "M1 1" }),
        );
        assert_is_error(&resp, "`vector` cargo feature");
    }

    #[cfg(not(feature = "pdf"))]
    #[test]
    fn export_pdf_reports_disabled_feature() {
        let resp = call(&server(), "fig_export_pdf", json!({ "path": "demo.fig" }));
        assert_is_error(&resp, "`pdf` cargo feature");
    }

    #[cfg(not(feature = "render"))]
    #[test]
    fn diff_pixels_reports_disabled_feature() {
        let resp = call(
            &server(),
            "fig_diff_pixels",
            json!({ "before": "a.fig", "after": "b.fig" }),
        );
        assert_is_error(&resp, "`render` cargo feature");
    }

    #[cfg(not(feature = "html-import"))]
    #[test]
    fn import_html_reports_disabled_feature() {
        let resp = call(
            &server(),
            "fig_import_html",
            json!({ "html": "<p>x</p>", "output_path": "out.fig" }),
        );
        assert_is_error(&resp, "`html-import` cargo feature");
    }

    #[cfg(feature = "layout")]
    #[test]
    fn layout_returns_computed_boxes_and_validates_viewport() {
        let server = server();
        let resp = call(
            &server,
            "fig_layout",
            json!({
                "path": "demo.fig",
                "page_index": 2,
                "viewport_width": 800.0,
                "viewport_height": 600,
            }),
        );
        assert_eq!(resp["result"]["isError"], false);
        let tree = body(&resp);
        assert_eq!(tree["page_index"], 2);
        assert_eq!(tree["viewport_width"], 800.0);
        assert_eq!(tree["viewport_height"], 600.0);
        assert_eq!(tree["nodes"][0]["id"], "1:2");

        let defaults = body(&call(&server, "fig_layout", json!({ "path": "demo.fig" })));
        assert_eq!(defaults["viewport_width"], 1440.0);
        assert_eq!(defaults["viewport_height"], 900.0);

        for bad in [
            json!({ "path": "demo.fig", "viewport_width": 0 }),
            json!({ "path": "demo.fig", "viewport_height": -5 }),
            json!({ "path": "demo.fig", "viewport_width": "wide" }),
            json!({ "path": "demo.fig", "viewport_width": 1.0e9 }),
            json!({ "path": "demo.fig", "page_index": -1 }),
        ] {
            assert_eq!(call(&server, "fig_layout", bad)["error"]["code"], -32602);
        }

        let dir = unique_dir("layout");
        let escaped = call(
            &rooted_server(&dir),
            "fig_layout",
            json!({ "path": "../outside.fig" }),
        );
        assert_is_error(&escaped, "escapes workspace root");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(feature = "vector")]
    #[test]
    fn boolean_runs_all_ops_and_validates_inputs() {
        let server = server();
        for op in ["union", "subtract", "intersect", "exclude", "UNION"] {
            let resp = call(
                &server,
                "fig_boolean",
                json!({ "op": op, "lhs_svg_path": "M0 0 L10 0 L10 10 Z", "rhs_svg_path": "M5 5 L15 5 L15 15 Z" }),
            );
            assert_eq!(resp["result"]["isError"], false, "{op}");
            let result = body(&resp);
            assert_eq!(result["operation"], op.to_ascii_lowercase());
            assert_eq!(result["svg_path"], "M0 0 L10 0 L10 10 Z");
        }

        for bad in [
            json!({ "op": "merge", "lhs_svg_path": "M0 0", "rhs_svg_path": "M1 1" }),
            json!({ "lhs_svg_path": "M0 0", "rhs_svg_path": "M1 1" }),
            json!({ "op": "union", "rhs_svg_path": "M1 1" }),
            json!({ "op": "union", "lhs_svg_path": "M0 0", "rhs_svg_path": " " }),
            json!({
                "op": "union",
                "lhs_svg_path": "M".repeat(MAX_SVG_PATH_BYTES + 1),
                "rhs_svg_path": "M1 1",
            }),
        ] {
            assert_eq!(call(&server, "fig_boolean", bad)["error"]["code"], -32602);
        }
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn export_pdf_returns_base64_or_writes_inside_root() {
        use base64::Engine as _;

        let dir = unique_dir("pdf");
        let server = rooted_server(&dir);

        let inline = call(
            &server,
            "fig_export_pdf",
            json!({ "path": "demo.fig", "page_index": 1, "scale": 2.0 }),
        );
        assert_eq!(inline["result"]["isError"], false, "{inline}");
        let payload = body(&inline);
        assert_eq!(payload["mime_type"], "application/pdf");
        assert_eq!(payload["page_index"], 1);
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(payload["pdf_base64"].as_str().unwrap_or_default())
            .unwrap_or_default();
        assert!(decoded.starts_with(b"%PDF-"));
        assert_eq!(payload["bytes"], decoded.len());

        let written = call(
            &server,
            "fig_export_pdf",
            json!({ "path": "demo.fig", "output_path": "out/page.pdf" }),
        );
        assert_eq!(written["result"]["isError"], false, "{written}");
        let report = body(&written);
        assert!(report.get("pdf_base64").is_none());
        let on_disk = std::fs::read(dir.join("out").join("page.pdf")).unwrap_or_default();
        assert!(on_disk.starts_with(b"%PDF-"));
        assert_eq!(report["bytes"], on_disk.len());

        let escaped = call(
            &server,
            "fig_export_pdf",
            json!({ "path": "demo.fig", "output_path": "../evil.pdf" }),
        );
        assert_is_error(&escaped, "escapes workspace root");
        assert!(!dir.join("..").join("evil.pdf").exists());
        let escaped_in = call(&server, "fig_export_pdf", json!({ "path": "../demo.fig" }));
        assert_is_error(&escaped_in, "escapes workspace root");

        for bad in [
            json!({ "path": "demo.fig", "scale": 0.0 }),
            json!({ "path": "demo.fig", "scale": 99 }),
            json!({ "path": "demo.fig", "scale": "big" }),
            json!({ "path": "demo.fig", "output_path": " " }),
        ] {
            assert_eq!(
                call(&server, "fig_export_pdf", bad)["error"]["code"],
                -32602
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(feature = "pdf")]
    #[test]
    fn export_pdf_inline_response_is_size_guarded() {
        let server = McpServer::new(HugeEngine, MockPluginHost);
        let resp = call(&server, "fig_export_pdf", json!({ "path": "demo.fig" }));
        assert_is_error(&resp, "output_path");
    }

    #[cfg(feature = "render")]
    #[test]
    fn diff_pixels_reports_mismatch_summary() {
        let server = server();
        let resp = call(
            &server,
            "fig_diff_pixels",
            json!({
                "before": "a.fig",
                "after": "b.fig",
                "page_index": 1,
                "scale": 0.5,
                "include_diff_png": true,
            }),
        );
        assert_eq!(resp["result"]["isError"], false, "{resp}");
        let report = body(&resp);
        assert_eq!(report["before"], "a.fig");
        assert_eq!(report["after"], "b.fig");
        assert_eq!(report["mismatch_pixels"], 0);
        assert_eq!(report["total_pixels"], 64_000);

        for bad in [
            json!({ "before": "a.fig" }),
            json!({ "after": "b.fig" }),
            json!({ "before": "a.fig", "after": "b.fig", "scale": 0.01 }),
            json!({ "before": "a.fig", "after": "b.fig", "include_diff_png": 1 }),
        ] {
            assert_eq!(
                call(&server, "fig_diff_pixels", bad)["error"]["code"],
                -32602
            );
        }

        let dir = unique_dir("diffpx");
        let rooted = rooted_server(&dir);
        for args in [
            json!({ "before": "../a.fig", "after": "b.fig" }),
            json!({ "before": "a.fig", "after": "../b.fig" }),
        ] {
            assert_is_error(
                &call(&rooted, "fig_diff_pixels", args),
                "escapes workspace root",
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(feature = "html-import")]
    #[test]
    fn import_html_builds_options_and_enforces_containment() {
        let dir = unique_dir("html");
        let server = rooted_server(&dir);

        let resp = call(
            &server,
            "fig_import_html",
            json!({
                "html": "<div>Hello</div>",
                "output_path": "imports/hello.fig",
                "page_name": "Hello",
                "viewport_width": 800,
                "viewport_height": 600,
                "scale": 2.0,
                "base_css": "body { margin: 0 }",
            }),
        );
        assert_eq!(resp["result"]["isError"], false, "{resp}");
        let report = body(&resp);
        assert_eq!(report["page_name"], "Hello");
        assert_eq!(report["created_nodes"], 1);
        assert!(
            report["output_path"]
                .as_str()
                .unwrap_or_default()
                .contains("hello.fig")
        );

        let defaults = body(&call(
            &server,
            "fig_import_html",
            json!({ "html": "<p>x</p>", "output_path": "d.fig" }),
        ));
        assert_eq!(defaults["page_name"], "Imported");

        let escaped = call(
            &server,
            "fig_import_html",
            json!({ "html": "<p>x</p>", "output_path": "../evil.fig" }),
        );
        assert_is_error(&escaped, "escapes workspace root");

        for bad in [
            json!({ "output_path": "o.fig" }),
            json!({ "html": "<p>x</p>" }),
            json!({ "html": " ", "output_path": "o.fig" }),
            json!({ "html": "<p>x</p>", "output_path": "o.fig", "viewport_width": 0 }),
            json!({ "html": "<p>x</p>", "output_path": "o.fig", "viewport_height": 99999 }),
            json!({ "html": "<p>x</p>", "output_path": "o.fig", "scale": 20 }),
            json!({ "html": "<p>x</p>", "output_path": "o.fig", "base_css": 5 }),
            json!({ "html": "<p>x</p>", "output_path": "o.fig", "page_name": "" }),
            json!({
                "html": "x".repeat(MAX_HTML_BYTES + 1),
                "output_path": "o.fig",
            }),
        ] {
            assert_eq!(
                call(&server, "fig_import_html", bad)["error"]["code"],
                -32602
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
