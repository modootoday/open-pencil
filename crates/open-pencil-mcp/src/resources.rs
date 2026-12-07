use std::path::{Path, PathBuf};

use open_pencil_core::{CoreError, DocumentEngine, SafeRoot};
use open_pencil_lua::PluginHostApi;
use serde_json::Value;

use crate::protocol::{MAX_RESULT_BYTES, McpResourceDefinition, McpResourceTemplateDefinition};

const MAX_ADVERTISED_RESOURCES: usize = 50;
const MAX_SCAN_DEPTH: usize = 4;

#[derive(Debug)]
pub enum ResourceReadError {
    InvalidUri(String),
    NotFound(String),
    TooLarge { bytes: usize, limit: usize },
    Internal(String),
}

#[must_use]
pub fn list_resource_templates() -> Vec<McpResourceTemplateDefinition> {
    vec![
        McpResourceTemplateDefinition {
            uri_template: "fig://doc/{path}/tree".to_owned(),
            name: "Document Page 0 Tree".to_owned(),
            description: "Flattened node tree for page 0 of a .fig document".to_owned(),
            mime_type: "application/json".to_owned(),
        },
        McpResourceTemplateDefinition {
            uri_template: "fig://doc/{path}/variables".to_owned(),
            name: "Document Variables".to_owned(),
            description: "Variable collections and design variables in a .fig document".to_owned(),
            mime_type: "application/json".to_owned(),
        },
        McpResourceTemplateDefinition {
            uri_template: "fig://doc/{path}/tokens/{format}".to_owned(),
            name: "Design Tokens".to_owned(),
            description: "Design tokens extracted in dtcg, css, tailwind, or json format"
                .to_owned(),
            mime_type: "text/plain".to_owned(),
        },
        McpResourceTemplateDefinition {
            uri_template: "fig://doc/{path}/components".to_owned(),
            name: "Document Components".to_owned(),
            description: "Components and component sets in a .fig document".to_owned(),
            mime_type: "application/json".to_owned(),
        },
        McpResourceTemplateDefinition {
            uri_template: "fig://doc/{path}/fonts".to_owned(),
            name: "Document Fonts".to_owned(),
            description: "Font families, styles, and usage counts in a .fig document".to_owned(),
            mime_type: "application/json".to_owned(),
        },
        McpResourceTemplateDefinition {
            uri_template: "fig://doc/{path}/bindings".to_owned(),
            name: "Document Variable Bindings".to_owned(),
            description: "Layer variable bindings across pages in a .fig document".to_owned(),
            mime_type: "application/json".to_owned(),
        },
    ]
}

#[must_use]
pub fn list_resources(safe_root: Option<&SafeRoot>) -> Vec<McpResourceDefinition> {
    let Some(root) = safe_root else {
        return Vec::new();
    };
    let mut found = Vec::new();
    collect_fig_paths(root.root(), root.root(), 0, &mut found);
    found.sort();

    found
        .into_iter()
        .take(MAX_ADVERTISED_RESOURCES)
        .map(|rel| McpResourceDefinition {
            uri: format!("fig://doc/{rel}/tree"),
            name: format!("{rel} (tree)"),
            description: format!("Page 0 node tree for {rel}"),
            mime_type: "application/json".to_owned(),
        })
        .collect()
}

fn collect_fig_paths(base: &Path, current: &Path, depth: usize, out: &mut Vec<String>) {
    if depth > MAX_SCAN_DEPTH || out.len() >= MAX_ADVERTISED_RESOURCES {
        return;
    }
    let Ok(entries) = std::fs::read_dir(current) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    paths.sort();

    for path in paths {
        if out.len() >= MAX_ADVERTISED_RESOURCES {
            return;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with('.') || name == "target" || name == "node_modules" {
            continue;
        }
        if path.is_dir() {
            collect_fig_paths(base, &path, depth + 1, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "fig" | "jam" | "deck"))
            && let Ok(rel) = path.strip_prefix(base)
        {
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

pub fn read_resource<D: DocumentEngine, P: PluginHostApi>(
    engine: &D,
    plugins: &P,
    safe_root: Option<&SafeRoot>,
    uri: &str,
) -> Result<Value, ResourceReadError> {
    read_resource_with_budget(engine, plugins, safe_root, uri, MAX_RESULT_BYTES)
}

pub fn read_resource_with_budget<D: DocumentEngine, P: PluginHostApi>(
    engine: &D,
    plugins: &P,
    safe_root: Option<&SafeRoot>,
    uri: &str,
    max_bytes: usize,
) -> Result<Value, ResourceReadError> {
    let rest = uri.strip_prefix("fig://doc/").ok_or_else(|| {
        ResourceReadError::InvalidUri(format!("unsupported resource URI scheme `{uri}`"))
    })?;

    let (raw_path, mime_type, text) = if let Some(prefix) = rest.strip_suffix("/tree") {
        read_json_resource(safe_root, prefix, |resolved| engine.tree(resolved, 0, None))?
    } else if let Some(prefix) = rest.strip_suffix("/variables") {
        read_json_resource(safe_root, prefix, |resolved| engine.variables(resolved))?
    } else if let Some(prefix) = rest.strip_suffix("/components") {
        read_json_resource(safe_root, prefix, |resolved| engine.components(resolved))?
    } else if let Some(prefix) = rest.strip_suffix("/fonts") {
        read_json_resource(safe_root, prefix, |resolved| engine.fonts(resolved))?
    } else if let Some(prefix) = rest.strip_suffix("/bindings") {
        read_json_resource(safe_root, prefix, |resolved| {
            engine.bindings(resolved, None)
        })?
    } else if let Some((prefix, format)) = split_tokens_suffix(rest) {
        let doc_path = decode_percent(prefix)?;
        let resolved = resolve_contained(safe_root, &doc_path)?;
        let text = render_tokens_resource(engine, plugins, &resolved, &doc_path, format)?;
        let mime = if matches!(format, "dtcg" | "json") {
            "application/json"
        } else {
            "text/plain"
        };
        (doc_path, mime, text)
    } else {
        return Err(ResourceReadError::NotFound(format!(
            "unrecognized fig resource suffix in `{uri}`"
        )));
    };

    let _ = raw_path;
    if text.len() > max_bytes {
        return Err(ResourceReadError::TooLarge {
            bytes: text.len(),
            limit: max_bytes,
        });
    }

    Ok(serde_json::json!({
        "contents": [
            {
                "uri": uri,
                "mimeType": mime_type,
                "text": text,
            }
        ]
    }))
}

fn read_json_resource<T: serde::Serialize>(
    safe_root: Option<&SafeRoot>,
    prefix: &str,
    f: impl FnOnce(&Path) -> Result<T, CoreError>,
) -> Result<(String, &'static str, String), ResourceReadError> {
    let doc_path = decode_percent(prefix)?;
    let resolved = resolve_contained(safe_root, &doc_path)?;
    let value = f(&resolved).map_err(map_core_err)?;
    let serialized = serde_json::to_string_pretty(&value)
        .map_err(|err| ResourceReadError::Internal(err.to_string()))?;
    Ok((doc_path, "application/json", serialized))
}

fn split_tokens_suffix(rest: &str) -> Option<(&str, &str)> {
    let idx = rest.rfind("/tokens/")?;
    let prefix = &rest[..idx];
    let format = &rest[idx + "/tokens/".len()..];
    if prefix.is_empty() || format.is_empty() || format.contains('/') {
        return None;
    }
    Some((prefix, format))
}

fn render_tokens_resource<D: DocumentEngine, P: PluginHostApi>(
    engine: &D,
    plugins: &P,
    resolved_path: &Path,
    rel_or_raw: &str,
    format: &str,
) -> Result<String, ResourceReadError> {
    if !matches!(format, "css" | "tailwind" | "dtcg" | "json") {
        return Err(ResourceReadError::InvalidUri(format!(
            "unsupported tokens format `{format}` (expected css, tailwind, dtcg, or json)"
        )));
    }
    if format == "json" {
        let vars = engine.variables(resolved_path).map_err(map_core_err)?;
        return serde_json::to_string_pretty(&vars)
            .map_err(|err| ResourceReadError::Internal(err.to_string()));
    }

    if plugins
        .list_plugins()
        .iter()
        .any(|p| p.name == "tokens" && p.commands.iter().any(|c| c.name == "extract"))
    {
        let out = plugins
            .run_command(
                "tokens",
                "extract",
                serde_json::json!({
                    "file": rel_or_raw,
                    "format": format,
                }),
            )
            .map_err(|err| ResourceReadError::Internal(err.to_string()))?;
        if let Some(output_val) = out.get("output") {
            return match output_val {
                Value::String(s) => Ok(s.clone()),
                other => serde_json::to_string_pretty(other)
                    .map_err(|err| ResourceReadError::Internal(err.to_string())),
            };
        }
    }

    let vars = engine.variables(resolved_path).map_err(map_core_err)?;
    serde_json::to_string_pretty(&vars).map_err(|err| ResourceReadError::Internal(err.to_string()))
}

fn resolve_contained(
    safe_root: Option<&SafeRoot>,
    raw: &str,
) -> Result<PathBuf, ResourceReadError> {
    match safe_root {
        Some(root) => root.resolve(Path::new(raw)).map_err(map_core_err),
        None => {
            if raw.split(['/', '\\']).any(|seg| seg == "..") {
                return Err(ResourceReadError::InvalidUri(format!(
                    "path traversal forbidden in `{raw}`"
                )));
            }
            Ok(PathBuf::from(raw))
        }
    }
}

fn map_core_err(err: CoreError) -> ResourceReadError {
    match err {
        CoreError::PathOutsideRoot(p) => {
            ResourceReadError::InvalidUri(format!("path escapes workspace root: {}", p.display()))
        }
        CoreError::NotFound(msg) => ResourceReadError::NotFound(msg),
        other => ResourceReadError::Internal(other.to_string()),
    }
}

fn decode_percent(input: &str) -> Result<String, ResourceReadError> {
    if input.is_empty() {
        return Err(ResourceReadError::InvalidUri(
            "empty document path in URI".to_owned(),
        ));
    }
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hi = bytes.get(i + 1).ok_or_else(|| {
                ResourceReadError::InvalidUri(format!("truncated percent escape in `{input}`"))
            })?;
            let lo = bytes.get(i + 2).ok_or_else(|| {
                ResourceReadError::InvalidUri(format!("truncated percent escape in `{input}`"))
            })?;
            let hex = [*hi, *lo];
            let hex_str = std::str::from_utf8(&hex).map_err(|_| {
                ResourceReadError::InvalidUri(format!("invalid escape in `{input}`"))
            })?;
            let val = u8::from_str_radix(hex_str, 16).map_err(|_| {
                ResourceReadError::InvalidUri(format!("invalid hex escape in `{input}`"))
            })?;
            out.push(val);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out)
        .map_err(|_| ResourceReadError::InvalidUri(format!("non-UTF8 URI path in `{input}`")))
}
