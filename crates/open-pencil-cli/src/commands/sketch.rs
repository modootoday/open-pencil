use std::fmt::Write as _;
use std::path::Path;

use open_pencil_core::{
    CoreError, DocumentInfo, NodeSummary, PageSummary, PageTree, SketchDocumentSummary,
};

pub(crate) fn is_sketch_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("sketch"))
}

pub(crate) fn sketch_to_document_info(summary: &SketchDocumentSummary) -> DocumentInfo {
    let pages = sketch_to_pages(summary);
    DocumentInfo {
        path: summary.path.clone(),
        page_count: pages.len(),
        pages,
        collection_count: 0,
        variable_count: 0,
    }
}

pub(crate) fn sketch_to_pages(summary: &SketchDocumentSummary) -> Vec<PageSummary> {
    summary
        .pages
        .iter()
        .enumerate()
        .map(|(index, page)| PageSummary {
            index,
            name: page.name.clone(),
            occurrence_count: page.layer_count,
        })
        .collect()
}

pub(crate) fn sketch_to_page_tree(
    summary: &SketchDocumentSummary,
    page_index: usize,
    max_depth: Option<usize>,
) -> Result<PageTree, CoreError> {
    let page = summary
        .pages
        .get(page_index)
        .ok_or(CoreError::InvalidPage {
            index: page_index,
            page_count: summary.pages.len(),
        })?;

    let mut nodes = Vec::new();
    for (idx, layer) in page.layers.iter().enumerate() {
        if max_depth.is_some_and(|limit| layer.depth > limit) {
            continue;
        }
        let mut child_count = 0usize;
        for next in &page.layers[idx + 1..] {
            if next.depth <= layer.depth {
                break;
            }
            if next.depth == layer.depth + 1 {
                child_count += 1;
            }
        }
        nodes.push(NodeSummary {
            id: layer.id.clone(),
            name: layer.name.clone(),
            kind: layer.kind.clone(),
            depth: layer.depth,
            child_count,
        });
    }

    Ok(PageTree {
        page_index,
        page_name: page.name.clone(),
        nodes,
    })
}

pub(crate) fn format_sketch_summary(summary: &SketchDocumentSummary) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Sketch: {}", summary.path);
    let version = summary.app_version.as_deref().unwrap_or("-");
    let _ = writeln!(out, "App version: {version}");
    let _ = writeln!(out, "Pages: {}", summary.page_count);
    for (idx, page) in summary.pages.iter().enumerate() {
        let _ = writeln!(
            out,
            "  [{idx}] {} ({} layer(s))",
            page.name, page.layer_count
        );
        for layer in &page.layers {
            let indent = "  ".repeat(layer.depth + 2);
            let sym = if layer.is_symbol_master {
                " [symbol]"
            } else {
                ""
            };
            let _ = writeln!(
                out,
                "{indent}{} [{}] {}{}",
                layer.id, layer.kind, layer.name, sym
            );
        }
    }
    let _ = writeln!(out, "Symbols: {}", summary.symbol_count);
    let _ = writeln!(out, "Text styles: {}", summary.text_styles.len());
    let _ = write!(out, "Colors: {}", summary.colors.len());
    out
}
