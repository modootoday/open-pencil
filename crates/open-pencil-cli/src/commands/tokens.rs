use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use clap::Subcommand;
use open_pencil_core::{
    DocumentEngine, PatchOp, PatchReport, ResolvedVariablesReport, RgbaColor, SafeRoot,
};
use open_pencil_lua::PluginHostApi;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Cli, CliError, format, rel_path_for_lua};

/// Subcommands under `openpencil tokens`.
#[derive(Debug, Subcommand)]
pub enum TokensCommand {
    /// Import DTCG, flat map, or array token JSON into variables inside a .fig document
    Import {
        /// Path to the input tokens JSON file
        tokens_file: PathBuf,
        /// Path to the target .fig document
        file: PathBuf,
        /// Optional variable mode ID or name context
        #[arg(long)]
        mode: Option<String>,
        /// Write patched .fig output to disk (defaults to dry-run)
        #[arg(long)]
        write: bool,
        /// Optional output path (defaults to in-place target when --write is set)
        #[arg(long)]
        output: Option<PathBuf>,
    },
}

#[derive(Debug, Clone)]
struct IncomingTokenItem {
    id: Option<String>,
    name: String,
    value: Value,
}

/// Token entry that could not be matched to any variable in the document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TokenUnmatchedEntry {
    pub(crate) name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) id: Option<String>,
    pub(crate) reason: String,
}

/// Token entry matched to a variable but skipped due to invalid or incompatible value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TokenSkippedEntry {
    pub(crate) node_id: String,
    pub(crate) name: String,
    pub(crate) reason: String,
}

/// Report returned by `openpencil tokens import`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct TokenImportReport {
    pub(crate) file: String,
    pub(crate) tokens_file: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) mode: Option<String>,
    pub(crate) op_count: usize,
    pub(crate) ops: Vec<PatchOp>,
    pub(crate) unmatched: Vec<TokenUnmatchedEntry>,
    pub(crate) skipped: Vec<TokenSkippedEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) patch: Option<PatchReport>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_tokens<D: DocumentEngine, P: PluginHostApi>(
    cli: &Cli,
    engine: &D,
    plugins: &P,
    action: Option<&TokensCommand>,
    file: Option<&Path>,
    format_name: &str,
    mode: Option<&str>,
    collection: Option<&str>,
    value_type: Option<&str>,
) -> Result<String, CliError> {
    if let Some(TokensCommand::Import {
        tokens_file,
        file,
        mode,
        write,
        output,
    }) = action
    {
        return execute_tokens_import(
            cli,
            engine,
            tokens_file,
            file,
            mode.as_deref(),
            *write,
            output.as_deref(),
        );
    }

    let Some(file) = file else {
        return Err(CliError::InvalidArgument(
            "tokens requires <file> or `import <tokens.json> <file.fig>`".to_owned(),
        ));
    };

    let safe_root = SafeRoot::new(&cli.root)?;
    let input_path = safe_root.resolve(file)?;
    let mut payload = serde_json::Map::new();
    payload.insert(
        "file".to_owned(),
        Value::String(rel_path_for_lua(&safe_root, &input_path)),
    );
    payload.insert("format".to_owned(), serde_json::json!(format_name));
    if let Some(m) = mode {
        payload.insert("mode".to_owned(), serde_json::json!(m));
    }
    if let Some(c) = collection {
        payload.insert("collection".to_owned(), serde_json::json!(c));
    }
    if let Some(vt) = value_type {
        payload.insert("value_type".to_owned(), serde_json::json!(vt));
    }

    let raw = plugins.run_command("tokens", "extract", Value::Object(payload))?;
    if cli.json {
        format::format_json_value(&raw)
    } else {
        format::format_plugin_output(&raw)
    }
}

fn execute_tokens_import<D: DocumentEngine>(
    cli: &Cli,
    engine: &D,
    tokens_file: &Path,
    file: &Path,
    mode: Option<&str>,
    write: bool,
    output: Option<&Path>,
) -> Result<String, CliError> {
    let safe_root = SafeRoot::new(&cli.root)?;
    let tokens_path = safe_root.resolve(tokens_file)?;
    let input_path = safe_root.resolve(file)?;
    let output_path = output.map(|out| safe_root.resolve(out)).transpose()?;

    let raw_tokens = std::fs::read_to_string(&tokens_path)?;
    let tokens_json: Value = serde_json::from_str(&raw_tokens)?;
    let resolved = engine.resolved_variables(&input_path, mode)?;

    let (ops, unmatched, skipped) = plan_token_import_ops(&resolved, &tokens_json);
    let patch = if ops.is_empty() {
        None
    } else {
        Some(engine.patch_file(&input_path, output_path.as_deref(), &ops, !write)?)
    };

    let report = TokenImportReport {
        file: rel_path_for_lua(&safe_root, &input_path),
        tokens_file: rel_path_for_lua(&safe_root, &tokens_path),
        mode: resolved.mode.or_else(|| mode.map(ToOwned::to_owned)),
        op_count: ops.len(),
        ops,
        unmatched,
        skipped,
        patch,
    };
    format::render_output(cli.json, &report, format_token_import)
}

fn slugify(text: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "token".to_owned()
    } else {
        out
    }
}

fn split_segments(name: &str) -> Vec<String> {
    let mut segments: Vec<String> = name
        .split(['/', '.'])
        .map(slugify)
        .filter(|s| !s.is_empty())
        .collect();
    if segments.is_empty() {
        segments.push("token".to_owned());
    }
    segments
}

fn flatten_import_tokens(value: &Value) -> Vec<IncomingTokenItem> {
    let mut items = Vec::new();
    match value {
        Value::Array(arr) => {
            for entry in arr {
                if let Some(obj) = entry.as_object() {
                    let id = obj.get("id").and_then(Value::as_str).map(ToOwned::to_owned);
                    let name = obj
                        .get("name")
                        .or_else(|| obj.get("key"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let val = obj
                        .get("value")
                        .or_else(|| obj.get("$value"))
                        .cloned()
                        .unwrap_or(Value::Null);
                    items.push(IncomingTokenItem {
                        id,
                        name,
                        value: val,
                    });
                }
            }
        }
        Value::Object(_) => walk_token_tree(value, "", &mut items),
        _ => {}
    }
    items
}

fn walk_token_tree(node: &Value, prefix: &str, out: &mut Vec<IncomingTokenItem>) {
    let Some(obj) = node.as_object() else {
        return;
    };
    if let Some(val) = obj.get("$value") {
        out.push(IncomingTokenItem {
            id: None,
            name: prefix.to_owned(),
            value: val.clone(),
        });
        return;
    }

    let mut keys: Vec<&String> = obj.keys().filter(|k| !k.starts_with('$')).collect();
    keys.sort();
    for key in keys {
        let child = &obj[key];
        let next_prefix = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}/{key}")
        };
        if child.is_object() {
            walk_token_tree(child, &next_prefix, out);
        } else {
            out.push(IncomingTokenItem {
                id: None,
                name: next_prefix,
                value: child.clone(),
            });
        }
    }
}

#[allow(clippy::cast_possible_truncation)]
fn parse_color_value(val: &Value) -> Option<RgbaColor> {
    match val {
        Value::String(s) => RgbaColor::from_hex(s.trim()).ok(),
        Value::Object(obj) => {
            let r = obj.get("r")?.as_f64()? as f32;
            let g = obj.get("g")?.as_f64()? as f32;
            let b = obj.get("b")?.as_f64()? as f32;
            let a = obj.get("a").and_then(Value::as_f64).unwrap_or(1.0) as f32;
            if [r, g, b, a].into_iter().all(f32::is_finite) {
                Some(RgbaColor {
                    r: r.clamp(0.0, 1.0),
                    g: g.clamp(0.0, 1.0),
                    b: b.clamp(0.0, 1.0),
                    a: a.clamp(0.0, 1.0),
                })
            } else {
                None
            }
        }
        _ => None,
    }
}

#[allow(clippy::cast_possible_truncation)]
fn parse_float_value(val: &Value) -> Option<f32> {
    let parsed = match val {
        Value::Number(num) => num.as_f64()? as f32,
        Value::String(s) => s.trim().parse::<f32>().ok()?,
        _ => return None,
    };
    parsed.is_finite().then_some(parsed)
}

fn parse_bool_token(val: &Value) -> Option<bool> {
    match val {
        Value::Bool(flag) => Some(*flag),
        Value::String(s) => s.trim().parse::<bool>().ok(),
        _ => None,
    }
}

fn plan_token_import_ops(
    report: &ResolvedVariablesReport,
    tokens_json: &Value,
) -> (
    Vec<PatchOp>,
    Vec<TokenUnmatchedEntry>,
    Vec<TokenSkippedEntry>,
) {
    let col_names: HashMap<&str, &str> = report
        .collections
        .iter()
        .map(|c| (c.id.as_str(), c.name.as_str()))
        .collect();

    let mut by_id: HashMap<&str, usize> = HashMap::new();
    let mut by_key: HashMap<String, usize> = HashMap::new();

    for (idx, var) in report.variables.iter().enumerate() {
        by_id.insert(var.id.as_str(), idx);
        by_key.insert(var.name.to_ascii_lowercase(), idx);
        let segs = split_segments(&var.name);
        let slash_key = segs.join("/");
        let dash_key = segs.join("-");
        by_key.entry(slash_key.clone()).or_insert(idx);
        by_key.entry(dash_key.clone()).or_insert(idx);
        if let Some(col_name) = col_names.get(var.collection_id.as_str()) {
            let col_slug = slugify(col_name);
            by_key
                .entry(format!("{col_slug}/{slash_key}"))
                .or_insert(idx);
            by_key
                .entry(format!("{col_slug}-{dash_key}"))
                .or_insert(idx);
        }
    }

    let incoming = flatten_import_tokens(tokens_json);
    let mut ops = Vec::new();
    let mut unmatched = Vec::new();
    let mut skipped = Vec::new();

    for item in incoming {
        let target_idx = item
            .id
            .as_deref()
            .and_then(|id| by_id.get(id).copied())
            .or_else(|| {
                if item.name.is_empty() {
                    return None;
                }
                let lower = item.name.to_ascii_lowercase();
                by_key.get(&lower).copied().or_else(|| {
                    let segs = split_segments(&item.name);
                    by_key
                        .get(&segs.join("/"))
                        .or_else(|| by_key.get(&segs.join("-")))
                        .copied()
                })
            });

        let Some(idx) = target_idx else {
            unmatched.push(TokenUnmatchedEntry {
                name: item.name,
                id: item.id,
                reason: "no matching variable in document".to_owned(),
            });
            continue;
        };

        let target = &report.variables[idx];
        let vtype = target.value_type.to_ascii_uppercase();
        match vtype.as_str() {
            "COLOR" => match parse_color_value(&item.value) {
                Some(color) => ops.push(PatchOp::SetVariableColor {
                    node_id: target.id.clone(),
                    color,
                }),
                None => skipped.push(TokenSkippedEntry {
                    node_id: target.id.clone(),
                    name: target.name.clone(),
                    reason: "invalid color value (expected #RRGGBB, #RRGGBBAA, or {r,g,b,a})"
                        .to_owned(),
                }),
            },
            "FLOAT" | "NUMBER" => match parse_float_value(&item.value) {
                Some(value) => ops.push(PatchOp::SetVariableFloat {
                    node_id: target.id.clone(),
                    value,
                }),
                None => skipped.push(TokenSkippedEntry {
                    node_id: target.id.clone(),
                    name: target.name.clone(),
                    reason: "invalid numeric value".to_owned(),
                }),
            },
            "BOOLEAN" => match parse_bool_token(&item.value) {
                Some(value) => ops.push(PatchOp::SetVariableBoolean {
                    node_id: target.id.clone(),
                    value,
                }),
                None => skipped.push(TokenSkippedEntry {
                    node_id: target.id.clone(),
                    name: target.name.clone(),
                    reason: "invalid boolean value (expected true or false)".to_owned(),
                }),
            },
            "STRING" => {
                let text = match &item.value {
                    Value::String(s) => s.clone(),
                    Value::Null => String::new(),
                    other => other.to_string(),
                };
                ops.push(PatchOp::SetVariableString {
                    node_id: target.id.clone(),
                    value: text,
                });
            }
            other => skipped.push(TokenSkippedEntry {
                node_id: target.id.clone(),
                name: target.name.clone(),
                reason: format!("PatchOp does not support variable type {other}"),
            }),
        }
    }

    (ops, unmatched, skipped)
}

fn format_token_import(report: &TokenImportReport) -> String {
    let mut out = format!(
        "Token import {} <- {} ({} op(s), {} unmatched, {} skipped)",
        report.file,
        report.tokens_file,
        report.op_count,
        report.unmatched.len(),
        report.skipped.len()
    );
    if let Some(patch) = &report.patch {
        let _ = write!(out, "\n{}", format::format_patch(patch));
    }
    out
}
