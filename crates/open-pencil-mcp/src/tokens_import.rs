use std::collections::HashMap;
use std::path::Path;

use open_pencil_core::{CoreError, DocumentEngine, PatchOp, RgbaColor};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::protocol::tool_result_err;
use crate::tools::{ToolDispatchError, serialize_tool_success};

struct VariableRecord {
    id: String,
    name: String,
    collection_id: String,
    value_type: String,
}

struct IncomingToken {
    id: Option<String>,
    name: String,
    value: Value,
    token_type: Option<String>,
}

#[derive(Serialize)]
struct TokenIssue {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    name: String,
    reason: String,
}

struct LoadedVariables {
    collections: HashMap<String, String>,
    variables: Vec<VariableRecord>,
    mode: Option<String>,
}

/// Imports DTCG JSON or flat token maps against existing document variables and applies `PatchOp::SetVariable*`.
pub(crate) fn run_import_tokens<D: DocumentEngine>(
    engine: &D,
    resolved_in: &Path,
    resolved_out: Option<&Path>,
    mode: Option<&str>,
    tokens_arg: &Value,
    dry_run: bool,
    tool_name: &str,
) -> Result<Value, ToolDispatchError> {
    let parsed_tokens = parse_tokens_argument(tokens_arg)?;
    let incoming = flatten_import_tokens(&parsed_tokens)?;
    if incoming.is_empty() {
        return Err(ToolDispatchError::InvalidParams(
            "argument `tokens` must contain at least one token entry".to_owned(),
        ));
    }

    let loaded = match load_document_variables(engine, resolved_in, mode) {
        Ok(data) => data,
        Err(err) => return Ok(tool_result_err(err.to_string())),
    };
    let collections = loaded.collections;
    let variables = loaded.variables;
    let resolved_mode = loaded.mode;

    let mut by_id: HashMap<String, usize> = HashMap::new();
    let mut by_key: HashMap<String, usize> = HashMap::new();

    for (idx, var) in variables.iter().enumerate() {
        by_id.insert(var.id.clone(), idx);
        let exact_lower = var.name.to_ascii_lowercase();
        by_key.entry(exact_lower).or_insert(idx);

        let segs = split_segments(&var.name);
        let slash_key = segs.join("/");
        let dash_key = segs.join("-");
        by_key.entry(slash_key.clone()).or_insert(idx);
        by_key.entry(dash_key.clone()).or_insert(idx);

        if let Some(col_name) = collections.get(&var.collection_id) {
            let col_slug = slugify(col_name);
            by_key
                .entry(format!("{col_slug}/{slash_key}"))
                .or_insert(idx);
            by_key
                .entry(format!("{col_slug}-{dash_key}"))
                .or_insert(idx);
        }
    }

    let mut ops = Vec::new();
    let mut unmatched = Vec::new();
    let mut skipped = Vec::new();

    for item in incoming {
        let target_idx = item
            .id
            .as_deref()
            .and_then(|id| by_id.get(id).copied())
            .or_else(|| lookup_by_name(&item.name, &by_key));

        let Some(idx) = target_idx else {
            unmatched.push(TokenIssue {
                id: item.id,
                name: item.name,
                reason: "no matching variable in document".to_owned(),
            });
            continue;
        };

        let target = &variables[idx];
        match build_patch_op(target, &item.value, item.token_type.as_deref()) {
            Ok(op) => ops.push(op),
            Err(reason) => skipped.push(TokenIssue {
                id: Some(target.id.clone()),
                name: target.name.clone(),
                reason,
            }),
        }
    }

    if ops.is_empty() {
        let payload = json!({
            "path": resolved_in.display().to_string(),
            "output": resolved_out.map(|p| p.display().to_string()),
            "mode": resolved_mode,
            "dry_run": dry_run,
            "wrote": false,
            "matched_count": 0,
            "ops": ops,
            "unmatched": unmatched,
            "skipped": skipped,
            "patch": Value::Null,
        });
        return serialize_tool_success(Some(tool_name), &payload);
    }

    let report = match engine.patch_file(resolved_in, resolved_out, &ops, dry_run) {
        Ok(report) => report,
        Err(err) => return Ok(tool_result_err(err.to_string())),
    };

    let payload = json!({
        "path": report.input_path,
        "output": report.output_path,
        "mode": resolved_mode,
        "dry_run": report.dry_run,
        "wrote": report.wrote,
        "matched_count": ops.len(),
        "ops": ops,
        "unmatched": unmatched,
        "skipped": skipped,
        "patch": report,
    });
    serialize_tool_success(Some(tool_name), &payload)
}

fn load_document_variables<D: DocumentEngine>(
    engine: &D,
    resolved_in: &Path,
    mode: Option<&str>,
) -> Result<LoadedVariables, CoreError> {
    match engine.resolved_variables(resolved_in, mode) {
        Ok(report) => {
            let collections = report
                .collections
                .into_iter()
                .map(|c| (c.id, c.name))
                .collect();
            let variables = report
                .variables
                .into_iter()
                .map(|v| VariableRecord {
                    id: v.id,
                    name: v.name,
                    collection_id: v.collection_id,
                    value_type: v.value_type,
                })
                .collect();
            Ok(LoadedVariables {
                collections,
                variables,
                mode: report.mode,
            })
        }
        Err(CoreError::NotImplemented(_)) => {
            let summary = engine.variables(resolved_in)?;
            let collections = summary
                .collections
                .into_iter()
                .map(|c| (c.id, c.name))
                .collect();
            let variables = summary
                .variables
                .into_iter()
                .map(|v| VariableRecord {
                    id: v.id,
                    name: v.name,
                    collection_id: v.collection_id,
                    value_type: v.value_type,
                })
                .collect();
            Ok(LoadedVariables {
                collections,
                variables,
                mode: mode.map(str::to_owned),
            })
        }
        Err(err) => Err(err),
    }
}

fn parse_tokens_argument(tokens_arg: &Value) -> Result<Value, ToolDispatchError> {
    match tokens_arg {
        Value::Object(_) | Value::Array(_) => Ok(tokens_arg.clone()),
        Value::String(raw) => serde_json::from_str::<Value>(raw).map_err(|err| {
            ToolDispatchError::InvalidParams(format!("invalid JSON in `tokens` string: {err}"))
        }),
        _ => Err(ToolDispatchError::InvalidParams(
            "argument `tokens` must be a JSON object, array, or JSON string".to_owned(),
        )),
    }
}

fn flatten_import_tokens(tokens: &Value) -> Result<Vec<IncomingToken>, ToolDispatchError> {
    let mut items = Vec::new();
    match tokens {
        Value::Array(arr) => {
            for entry in arr {
                let Value::Object(obj) = entry else {
                    return Err(ToolDispatchError::InvalidParams(
                        "entries in `tokens` array must be objects".to_owned(),
                    ));
                };
                let id = obj.get("id").and_then(Value::as_str).map(str::to_owned);
                let name = obj
                    .get("name")
                    .or_else(|| obj.get("key"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let value = obj
                    .get("$value")
                    .or_else(|| obj.get("value"))
                    .cloned()
                    .ok_or_else(|| {
                        ToolDispatchError::InvalidParams(
                            "array token entry is missing `value` or `$value`".to_owned(),
                        )
                    })?;
                let token_type = obj
                    .get("$type")
                    .or_else(|| obj.get("type"))
                    .or_else(|| obj.get("value_type"))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                items.push(IncomingToken {
                    id,
                    name,
                    value,
                    token_type,
                });
            }
        }
        Value::Object(obj) => {
            walk_token_object(obj, "", None, &mut items);
        }
        _ => {
            return Err(ToolDispatchError::InvalidParams(
                "argument `tokens` must be a DTCG JSON object, flat map, or array".to_owned(),
            ));
        }
    }
    Ok(items)
}

fn walk_token_object(
    obj: &Map<String, Value>,
    prefix: &str,
    inherited_type: Option<&str>,
    out: &mut Vec<IncomingToken>,
) {
    let current_type = obj.get("$type").and_then(Value::as_str).or(inherited_type);

    if let Some(value) = obj.get("$value") {
        if !prefix.is_empty() {
            out.push(IncomingToken {
                id: None,
                name: prefix.to_owned(),
                value: value.clone(),
                token_type: current_type.map(str::to_owned),
            });
        }
        return;
    }

    let mut keys: Vec<&String> = obj.keys().filter(|k| !k.starts_with('$')).collect();
    keys.sort();

    for key in keys {
        let Some(child) = obj.get(key) else {
            continue;
        };
        let next_prefix = if prefix.is_empty() {
            key.clone()
        } else {
            format!("{prefix}/{key}")
        };
        match child {
            Value::Object(child_obj) => {
                walk_token_object(child_obj, &next_prefix, current_type, out);
            }
            other => {
                out.push(IncomingToken {
                    id: None,
                    name: next_prefix,
                    value: other.clone(),
                    token_type: current_type.map(str::to_owned),
                });
            }
        }
    }
}

fn lookup_by_name(name: &str, by_key: &HashMap<String, usize>) -> Option<usize> {
    if name.trim().is_empty() {
        return None;
    }
    let lower = name.to_ascii_lowercase();
    if let Some(&idx) = by_key.get(&lower) {
        return Some(idx);
    }
    let segs = split_segments(name);
    let slash_key = segs.join("/");
    let dash_key = segs.join("-");
    by_key
        .get(&slash_key)
        .or_else(|| by_key.get(&dash_key))
        .copied()
}

fn build_patch_op(
    target: &VariableRecord,
    value: &Value,
    declared_type: Option<&str>,
) -> Result<PatchOp, String> {
    let vtype = target.value_type.to_ascii_uppercase();
    if let Some(dtcg_type) = declared_type
        && !is_type_compatible(dtcg_type, &vtype)
    {
        return Err(format!(
            "token $type `{dtcg_type}` is incompatible with variable type {vtype}"
        ));
    }

    match vtype.as_str() {
        "COLOR" => parse_color_value(value).map(|color| PatchOp::SetVariableColor {
            node_id: target.id.clone(),
            color,
        }),
        "FLOAT" | "NUMBER" => parse_float_value(value).map(|val| PatchOp::SetVariableFloat {
            node_id: target.id.clone(),
            value: val,
        }),
        "STRING" => parse_string_value(value).map(|val| PatchOp::SetVariableString {
            node_id: target.id.clone(),
            value: val,
        }),
        "BOOLEAN" | "BOOL" => parse_bool_value(value).map(|val| PatchOp::SetVariableBoolean {
            node_id: target.id.clone(),
            value: val,
        }),
        other => Err(format!("PatchOp does not support variable type {other}")),
    }
}

fn is_type_compatible(declared_type: &str, target_type: &str) -> bool {
    match declared_type.trim().to_ascii_lowercase().as_str() {
        "color" => target_type == "COLOR",
        "number" | "float" | "dimension" => matches!(target_type, "FLOAT" | "NUMBER"),
        "string" | "fontfamily" => target_type == "STRING",
        "boolean" | "bool" => matches!(target_type, "BOOLEAN" | "BOOL"),
        _ => false,
    }
}

fn parse_color_value(value: &Value) -> Result<RgbaColor, String> {
    match value {
        Value::String(hex) => RgbaColor::from_hex(hex.trim()).map_err(|err| err.to_string()),
        Value::Object(obj) => {
            if let (Some(r), Some(g), Some(b)) = (
                obj.get("r").and_then(Value::as_f64),
                obj.get("g").and_then(Value::as_f64),
                obj.get("b").and_then(Value::as_f64),
            ) {
                let a = obj.get("a").and_then(Value::as_f64).unwrap_or(1.0);
                return Ok(RgbaColor {
                    r: clamp_channel(r),
                    g: clamp_channel(g),
                    b: clamp_channel(b),
                    a: clamp_channel(a),
                });
            }
            if let Some(components) = obj.get("components").and_then(Value::as_array)
                && components.len() >= 3
                && let (Some(r), Some(g), Some(b)) = (
                    components[0].as_f64(),
                    components[1].as_f64(),
                    components[2].as_f64(),
                )
            {
                let a = obj.get("alpha").and_then(Value::as_f64).unwrap_or(1.0);
                return Ok(RgbaColor {
                    r: clamp_channel(r),
                    g: clamp_channel(g),
                    b: clamp_channel(b),
                    a: clamp_channel(a),
                });
            }
            Err("invalid color object (expected {r,g,b,a?} or DTCG {components})".to_owned())
        }
        _ => Err("invalid color value (expected #RRGGBB, #RRGGBBAA, or color object)".to_owned()),
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "color channels are clamped to [0.0, 1.0] before f32 conversion"
)]
fn clamp_channel(val: f64) -> f32 {
    if !val.is_finite() {
        return 0.0;
    }
    val.clamp(0.0, 1.0) as f32
}

fn parse_float_value(value: &Value) -> Result<f32, String> {
    let parsed = match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    };
    let num = parsed
        .filter(|n| n.is_finite())
        .ok_or_else(|| "invalid numeric value for FLOAT variable".to_owned())?;
    #[expect(
        clippy::cast_possible_truncation,
        reason = "PatchOp::SetVariableFloat stores f32 values matching Kiwi floatValue"
    )]
    Ok(num as f32)
}

fn parse_string_value(value: &Value) -> Result<String, String> {
    match value {
        Value::String(s) => Ok(s.clone()),
        Value::Number(n) => Ok(n.to_string()),
        Value::Bool(b) => Ok(b.to_string()),
        _ => Err("invalid string value for STRING variable".to_owned()),
    }
}

fn parse_bool_value(value: &Value) -> Result<bool, String> {
    match value {
        Value::Bool(b) => Ok(*b),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err("invalid boolean string (expected `true` or `false`)".to_owned()),
        },
        _ => Err("invalid boolean value for BOOLEAN variable".to_owned()),
    }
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
    let mut segs: Vec<String> = name
        .split(['/', '.'])
        .filter(|part| !part.trim().is_empty())
        .map(slugify)
        .collect();
    if segs.is_empty() {
        segs.push("token".to_owned());
    }
    segs
}
