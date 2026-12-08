//! Pure-Rust `.fig` writer: scratch document creation and structural mutations.
//!
//! * [`create_blank_fig`] synthesizes a one-page document from a built-in Kiwi schema subset.
//! * [`mutate_fig_file`] applies [`StructuralOp`]s to an existing document. Structural edits
//!   (create, delete, clone, reparent) rewrite the `nodeChanges` records they touch and keep
//!   every other record byte for byte; [`StructuralOp::Patch`] reuses the lossless patch path.
//!
//! Every write goes through [`SafeRoot`] containment and an atomic temp-file rename, and every
//! produced archive is re-opened with `open_pencil_fig::Document` before it reaches disk.

mod container;
mod encode;
pub(crate) mod io;
mod model;
mod ops;
mod position;
mod schema;
#[cfg(test)]
mod tests;
mod wire;

use std::collections::BTreeMap;
use std::path::Path;

use crate::contract::{CoreError, MutationReport, StructuralOp};
use crate::oplog;
use crate::patch::{PatchOp, patch_fig_bytes};
use crate::safe_root::SafeRoot;
use crate::writer::container::FigFile;
use crate::writer::encode::{Value, encode_value};
use crate::writer::io::{MAX_FIG_BYTES, atomic_write, read_bounded};
use crate::writer::model::guid_text;
use crate::writer::ops::{Editor, Outcome};

const DEFAULT_PAGE_NAME: &str = "Page 1";
const MAX_PAGE_NAME_CHARS: usize = 256;

fn guid_value(session: u32, local: u32) -> Value {
    Value::Fields(vec![
        ("sessionID", Value::Uint(session)),
        ("localID", Value::Uint(local)),
    ])
}

fn blank_node(guid: (u32, u32), kind: &'static str, name: &str, parent: Option<u32>) -> Value {
    let mut fields = vec![
        ("guid", guid_value(guid.0, guid.1)),
        ("phase", Value::Enum("CREATED")),
        ("type", Value::Enum(kind)),
        ("name", Value::Str(name.to_owned())),
        ("visible", Value::Bool(true)),
        ("opacity", Value::Float(1.0)),
    ];
    if let Some(parent_local) = parent {
        fields.push((
            "parentIndex",
            Value::Fields(vec![
                ("guid", guid_value(0, parent_local)),
                ("position", Value::Str("!".to_owned())),
            ]),
        ));
    }
    Value::Fields(fields)
}

fn validate_page_name(name: &str) -> Result<(), CoreError> {
    if name.trim().is_empty() {
        return Err(CoreError::InvalidPatch(
            "page name must not be empty".to_owned(),
        ));
    }
    if name.chars().count() > MAX_PAGE_NAME_CHARS {
        return Err(CoreError::InvalidPatch(format!(
            "page name exceeds {MAX_PAGE_NAME_CHARS} characters"
        )));
    }
    if name.chars().any(char::is_control) {
        return Err(CoreError::InvalidPatch(
            "page name must not contain control characters".to_owned(),
        ));
    }
    Ok(())
}

/// Pure-Rust `.fig` scratch document creation helper.
///
/// Creates `path` (parents included) inside `safe_root` as a ZIP archive holding `canvas.fig`
/// with a `DOCUMENT` root (`0:0`) and one `CANVAS` page (`0:1`). Existing files are never
/// overwritten.
pub fn create_blank_fig(
    safe_root: &SafeRoot,
    path: &Path,
    page_name: Option<&str>,
) -> Result<MutationReport, CoreError> {
    let resolved = safe_root.resolve(path)?;
    let is_fig = resolved
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("fig"));
    if !is_fig {
        return Err(CoreError::InvalidPatch(
            "scratch documents must use the `.fig` extension".to_owned(),
        ));
    }
    let page_name = page_name.unwrap_or(DEFAULT_PAGE_NAME);
    validate_page_name(page_name)?;
    if resolved.exists() {
        return Err(CoreError::Io(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("`{}` already exists", resolved.display()),
        )));
    }

    let built_in = schema::built_in()?;
    let message_def = encode::definition(&built_in.schema, "Message")?;
    let message = encode_value(
        &built_in.schema,
        message_def,
        &Value::Fields(vec![
            ("type", Value::Enum("NODE_CHANGES")),
            ("sessionID", Value::Uint(0)),
            ("ackID", Value::Uint(0)),
            (
                "nodeChanges",
                Value::Array(vec![
                    blank_node((0, 0), "DOCUMENT", "Document", None),
                    blank_node((0, 1), "CANVAS", page_name, Some(0)),
                ]),
            ),
        ]),
    )?;
    let archive = container::new_archive(&built_in.chunk, &message)?;

    let document = open_pencil_fig::Document::open(&archive)?;
    if document.index.pages.len() != 1 {
        return Err(CoreError::Fig(open_pencil_fig::Error::Message));
    }

    atomic_write(&resolved, &archive)?;
    Ok(MutationReport {
        path: resolved.display().to_string(),
        applied_count: 1,
        created_node_ids: vec![guid_text(0), guid_text(1)],
        deleted_node_ids: Vec::new(),
        op_id: None,
        output_bytes: archive.len(),
    })
}

fn apply_structural_run(
    current: &[u8],
    run: &[&StructuralOp],
    outcome: &mut Outcome,
) -> Result<Vec<u8>, CoreError> {
    let file = FigFile::parse(current)?;
    let mut editor = Editor::new(&file.schema, &file.message)?;
    for op in run {
        editor.apply(op, outcome)?;
    }
    let message = editor.finish()?;
    let rebuilt = file.rebuild(current, &message)?;
    open_pencil_fig::Document::open(&rebuilt)?;
    Ok(rebuilt)
}

fn apply_ops(bytes: &[u8], ops: &[StructuralOp]) -> Result<(Vec<u8>, Outcome), CoreError> {
    let mut current = bytes.to_vec();
    let mut outcome = Outcome::default();
    let mut rest = ops;
    while let Some(first) = rest.first() {
        if matches!(first, StructuralOp::Patch { .. }) {
            let run_len = rest
                .iter()
                .take_while(|op| matches!(op, StructuralOp::Patch { .. }))
                .count();
            let patches: Vec<PatchOp> = rest[..run_len]
                .iter()
                .filter_map(|op| match op {
                    StructuralOp::Patch { patch } => Some(patch.clone()),
                    _ => None,
                })
                .collect();
            current = patch_fig_bytes(&current, &patches)?.0;
            rest = &rest[run_len..];
        } else {
            let run_len = rest
                .iter()
                .take_while(|op| !matches!(op, StructuralOp::Patch { .. }))
                .count();
            let run: Vec<&StructuralOp> = rest[..run_len].iter().collect();
            current = apply_structural_run(&current, &run, &mut outcome)?;
            rest = &rest[run_len..];
        }
    }
    Ok((current, outcome))
}

fn op_label(op: &StructuralOp) -> &'static str {
    match op {
        StructuralOp::CreateNode { .. } => "create_node",
        StructuralOp::DeleteNode { .. } => "delete_node",
        StructuralOp::CloneNode { .. } => "clone_node",
        StructuralOp::ReparentNode { .. } => "reparent_node",
        StructuralOp::Patch { .. } => "patch",
    }
}

fn summarize(ops: &[StructuralOp]) -> String {
    let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
    for op in ops {
        *counts.entry(op_label(op)).or_default() += 1;
    }
    let parts: Vec<String> = counts
        .into_iter()
        .map(|(label, count)| format!("{label} x{count}"))
        .collect();
    format!("{} op(s): {}", ops.len(), parts.join(", "))
}

/// Applies structural node creation/deletion/cloning/reparenting/patch ops to a `.fig` file.
///
/// Ops run in order and the file is only replaced when all of them succeed. With
/// `record_oplog`, the pre- and post-mutation bytes are journaled under
/// `<root>/.openpencil/oplog/` before the document is replaced, enabling undo and redo.
pub fn mutate_fig_file(
    safe_root: &SafeRoot,
    path: &Path,
    ops: &[StructuralOp],
    record_oplog: bool,
) -> Result<MutationReport, CoreError> {
    if ops.is_empty() {
        return Err(CoreError::InvalidPatch(
            "at least one structural operation is required".to_owned(),
        ));
    }
    let resolved = safe_root.resolve(path)?;
    let original = read_bounded(&resolved, MAX_FIG_BYTES)?;
    let (mutated, outcome) = apply_ops(&original, ops)?;
    if mutated.len() as u64 > MAX_FIG_BYTES {
        return Err(CoreError::Fig(open_pencil_fig::Error::TooLarge));
    }

    let op_id = if record_oplog {
        Some(oplog::record_entry(
            safe_root,
            &resolved,
            &original,
            &mutated,
            "mutate",
            &summarize(ops),
        )?)
    } else {
        None
    };
    if let Err(err) = atomic_write(&resolved, &mutated) {
        if let Some(id) = &op_id {
            let _ = oplog::discard_entry(safe_root, &resolved, id);
        }
        return Err(err);
    }

    Ok(MutationReport {
        path: resolved.display().to_string(),
        applied_count: ops.len(),
        created_node_ids: outcome.created,
        deleted_node_ids: outcome.deleted,
        op_id,
        output_bytes: mutated.len(),
    })
}
