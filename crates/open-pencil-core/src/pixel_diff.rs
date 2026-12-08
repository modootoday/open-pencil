use std::path::Path;

use base64::Engine as _;

use crate::contract::{CoreError, PixelDiffReport};
use open_pencil_fig::Document;

/// Compares rendered RGBA pixels between two `.fig` documents and optionally emits a diff PNG.
pub fn diff_rendered_pages(
    before_path: &Path,
    after_path: &Path,
    before_doc: &Document,
    after_doc: &Document,
    page_index: usize,
    scale: f32,
    include_diff_png: bool,
) -> Result<PixelDiffReport, CoreError> {
    let _ = (
        before_path,
        after_path,
        before_doc,
        after_doc,
        page_index,
        scale,
        include_diff_png,
        base64::engine::general_purpose::STANDARD.encode(b""),
    );
    Err(CoreError::NotImplemented("pixel_diff::diff_rendered_pages"))
}
