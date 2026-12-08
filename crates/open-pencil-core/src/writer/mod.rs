use std::path::Path;

use crate::contract::{CoreError, CreateNodeSpec, MutationReport, StructuralOp};
use crate::safe_root::SafeRoot;

/// Pure-Rust `.fig` scratch document creation helper (Wave 9B implementation target).
pub fn create_blank_fig(
    safe_root: &SafeRoot,
    path: &Path,
    page_name: Option<&str>,
) -> Result<MutationReport, CoreError> {
    let _ = (safe_root, path, page_name);
    Err(CoreError::NotImplemented("writer::create_blank_fig"))
}

/// Applies structural node creation/deletion/cloning/reparenting/patch ops to a `.fig` file.
pub fn mutate_fig_file(
    safe_root: &SafeRoot,
    path: &Path,
    ops: &[StructuralOp],
    record_oplog: bool,
) -> Result<MutationReport, CoreError> {
    let _ = (safe_root, path, ops, record_oplog);
    let _type_hint: Option<CreateNodeSpec> = None;
    Err(CoreError::NotImplemented("writer::mutate_fig_file"))
}
