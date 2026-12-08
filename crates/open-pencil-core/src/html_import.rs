use std::path::Path;

use blitz_dom::ComputedTreeSnapshot;
use blitz_html::headless_computed_tree;

use crate::contract::{CoreError, HtmlImportOptions, HtmlImportReport};
use crate::safe_root::SafeRoot;

/// Computes headless layout from HTML+CSS via `meari` and writes a `.fig` document.
pub fn import_html_document(
    safe_root: &SafeRoot,
    html: &str,
    output_path: &Path,
    options: &HtmlImportOptions,
) -> Result<HtmlImportReport, CoreError> {
    let _resolved = safe_root.resolve(output_path)?;
    let snapshot: ComputedTreeSnapshot = headless_computed_tree(
        html,
        options.base_css.as_deref(),
        options.viewport_width,
        options.viewport_height,
        options.scale,
    );
    let _ = snapshot.nodes.len();
    Err(CoreError::NotImplemented(
        "html_import::import_html_document",
    ))
}
