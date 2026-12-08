use taffy::prelude::TaffyTree;

use crate::contract::{ComputedLayoutTree, CoreError};
use open_pencil_fig::Document;

/// Computes Flexbox auto-layout boxes for a page using pure-Rust `taffy`.
pub fn compute_page_layout(
    doc: &Document,
    page_index: usize,
    viewport_width: f32,
    viewport_height: f32,
) -> Result<ComputedLayoutTree, CoreError> {
    let _ = (doc, page_index, viewport_width, viewport_height);
    let _tree: TaffyTree<()> = TaffyTree::new();
    Err(CoreError::NotImplemented("layout::compute_page_layout"))
}
