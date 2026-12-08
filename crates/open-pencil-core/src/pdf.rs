use pdf_writer::Pdf;

use crate::contract::CoreError;
use open_pencil_fig::Document;

/// Exports a `.fig` page as a deterministic pure-Rust PDF byte buffer via `pdf-writer`.
pub fn export_page_pdf_bytes(
    doc: &Document,
    page_index: usize,
    scale: f32,
) -> Result<Vec<u8>, CoreError> {
    let _ = (doc, page_index, scale);
    let _pdf = Pdf::new();
    Err(CoreError::NotImplemented("pdf::export_page_pdf_bytes"))
}
