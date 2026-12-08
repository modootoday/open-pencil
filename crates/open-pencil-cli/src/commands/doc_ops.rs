use std::path::Path;

use open_pencil_core::{DocumentEngine, SafeRoot, StructuralOp};

use crate::{Cli, CliError, format};

/// Largest accepted size for an `--ops-json` file or `@file` path argument.
const MAX_INPUT_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// Reads a UTF-8 text file located inside `safe_root`, enforcing [`MAX_INPUT_FILE_BYTES`].
pub(crate) fn read_text_inside_root(
    safe_root: &SafeRoot,
    candidate: &Path,
    limit: u64,
) -> Result<String, CliError> {
    let resolved = safe_root.resolve(candidate)?;
    let len = std::fs::metadata(&resolved)?.len();
    if len > limit {
        return Err(CliError::InvalidArgument(format!(
            "`{}` is {len} bytes, which exceeds the {limit} byte limit",
            candidate.display()
        )));
    }
    Ok(std::fs::read_to_string(&resolved)?)
}

/// Writes `bytes` to `path`, creating missing parent directories.
pub(crate) fn write_bytes_creating_parents(path: &Path, bytes: &[u8]) -> Result<(), CliError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, bytes)?;
    Ok(())
}

/// Parses `--ops-json` input, which is either inline JSON or a path to a JSON file.
///
/// Accepted shapes: an array of `StructuralOp` objects, a single `StructuralOp` object, or an
/// object with an `ops` array.
pub(crate) fn parse_structural_ops(
    safe_root: &SafeRoot,
    raw: &str,
) -> Result<Vec<StructuralOp>, CliError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CliError::InvalidArgument(
            "--ops-json must not be empty".to_owned(),
        ));
    }
    let text = if trimmed.starts_with('[') || trimmed.starts_with('{') {
        trimmed.to_owned()
    } else {
        read_text_inside_root(safe_root, Path::new(trimmed), MAX_INPUT_FILE_BYTES)?
    };
    let value: serde_json::Value = serde_json::from_str(&text)?;
    let array = match value {
        serde_json::Value::Array(_) => value,
        serde_json::Value::Object(mut map) if map.contains_key("ops") => {
            map.remove("ops").unwrap_or_default()
        }
        serde_json::Value::Object(_) => serde_json::Value::Array(vec![value]),
        _ => {
            return Err(CliError::InvalidArgument(
                "--ops-json must be a JSON array of structural operations".to_owned(),
            ));
        }
    };
    let ops: Vec<StructuralOp> = serde_json::from_value(array)?;
    if ops.is_empty() {
        return Err(CliError::InvalidArgument(
            "--ops-json must contain at least one operation".to_owned(),
        ));
    }
    Ok(ops)
}

pub(crate) fn execute_create<D: DocumentEngine>(
    cli: &Cli,
    engine: &D,
    file: &Path,
    page_name: Option<&str>,
) -> Result<String, CliError> {
    let safe_root = SafeRoot::new(&cli.root)?;
    let path = safe_root.resolve(file)?;
    let report = engine.create_fig(&path, page_name)?;
    format::render_output(cli.json, &report, format::format_mutation)
}

pub(crate) fn execute_mutate<D: DocumentEngine>(
    cli: &Cli,
    engine: &D,
    file: &Path,
    ops_json: &str,
    no_oplog: bool,
) -> Result<String, CliError> {
    let safe_root = SafeRoot::new(&cli.root)?;
    let path = safe_root.resolve(file)?;
    let ops = parse_structural_ops(&safe_root, ops_json)?;
    let report = engine.mutate_fig(&path, &ops, !no_oplog)?;
    format::render_output(cli.json, &report, format::format_mutation)
}

pub(crate) fn execute_undo<D: DocumentEngine>(
    cli: &Cli,
    engine: &D,
    file: &Path,
) -> Result<String, CliError> {
    let safe_root = SafeRoot::new(&cli.root)?;
    let path = safe_root.resolve(file)?;
    let report = engine.undo_fig(&path)?;
    format::render_output(cli.json, &report, format::format_oplog_action)
}

pub(crate) fn execute_redo<D: DocumentEngine>(
    cli: &Cli,
    engine: &D,
    file: &Path,
) -> Result<String, CliError> {
    let safe_root = SafeRoot::new(&cli.root)?;
    let path = safe_root.resolve(file)?;
    let report = engine.redo_fig(&path)?;
    format::render_output(cli.json, &report, format::format_oplog_action)
}

pub(crate) fn execute_history<D: DocumentEngine>(
    cli: &Cli,
    engine: &D,
    file: &Path,
) -> Result<String, CliError> {
    let safe_root = SafeRoot::new(&cli.root)?;
    let path = safe_root.resolve(file)?;
    let entries = engine.history_fig(&path)?;
    format::render_output(cli.json, &entries, |items| format::format_history(items))
}

#[cfg(feature = "layout")]
pub(crate) fn execute_layout<D: DocumentEngine>(
    cli: &Cli,
    engine: &D,
    file: &Path,
    page: usize,
    width: f32,
    height: f32,
) -> Result<String, CliError> {
    for (label, value) in [("--width", width), ("--height", height)] {
        if !value.is_finite() || value <= 0.0 {
            return Err(CliError::InvalidArgument(format!(
                "{label} must be a positive finite number, got {value}"
            )));
        }
    }
    let safe_root = SafeRoot::new(&cli.root)?;
    let path = safe_root.resolve(file)?;
    let tree = engine.compute_layout(&path, page, width, height)?;
    format::render_output(cli.json, &tree, format::format_computed_layout)
}

#[cfg(feature = "vector")]
pub(crate) fn execute_boolean<D: DocumentEngine>(
    cli: &Cli,
    engine: &D,
    op: &str,
    lhs: &str,
    rhs: &str,
) -> Result<String, CliError> {
    let kind: open_pencil_core::BooleanOpKind = serde_json::from_value(serde_json::Value::String(
        op.to_ascii_lowercase(),
    ))
    .map_err(|_| {
        CliError::InvalidArgument(format!(
            "boolean operation must be one of union, subtract, intersect, exclude (got `{op}`)"
        ))
    })?;
    let safe_root = SafeRoot::new(&cli.root)?;
    let lhs_path = load_path_data(&safe_root, lhs)?;
    let rhs_path = load_path_data(&safe_root, rhs)?;
    let result = engine.boolean_op(kind, &lhs_path, &rhs_path)?;
    format::render_output(cli.json, &result, format::format_boolean)
}

/// Resolves SVG path data given literally or as `@<file>` inside the workspace root.
#[cfg(feature = "vector")]
fn load_path_data(safe_root: &SafeRoot, raw: &str) -> Result<String, CliError> {
    const MAX_PATH_DATA_BYTES: u64 = 256 * 1024;
    let data = match raw.strip_prefix('@') {
        Some(file) => read_text_inside_root(safe_root, Path::new(file), MAX_PATH_DATA_BYTES)?,
        None => raw.to_owned(),
    };
    let data = data.trim().to_owned();
    if data.is_empty() {
        return Err(CliError::InvalidArgument(
            "SVG path data must not be empty".to_owned(),
        ));
    }
    if u64::try_from(data.len()).unwrap_or(u64::MAX) > MAX_PATH_DATA_BYTES {
        return Err(CliError::InvalidArgument(format!(
            "SVG path data exceeds the {MAX_PATH_DATA_BYTES} byte limit"
        )));
    }
    Ok(data)
}
