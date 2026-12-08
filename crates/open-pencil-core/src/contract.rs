use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::patch::{PatchOp, PatchReport, RgbaColor};

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error(".fig decode error: {0}")]
    Fig(#[from] open_pencil_fig::Error),
    #[error("invalid page index {index} (document has {page_count} pages)")]
    InvalidPage { index: usize, page_count: usize },
    #[error("path escapes workspace root: {0}")]
    PathOutsideRoot(PathBuf),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid patch operation: {0}")]
    InvalidPatch(String),
    #[error("not yet implemented: {0}")]
    NotImplemented(&'static str),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormatInfo {
    pub id: String,
    pub extensions: Vec<String>,
    pub readable: bool,
    pub writable: bool,
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageSummary {
    pub index: usize,
    pub name: String,
    pub occurrence_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentInfo {
    pub path: String,
    pub page_count: usize,
    pub pages: Vec<PageSummary>,
    pub collection_count: usize,
    pub variable_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeSummary {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub depth: usize,
    pub child_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageTree {
    pub page_index: usize,
    pub page_name: String,
    pub nodes: Vec<NodeSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayerMatch {
    pub page_index: usize,
    pub id: String,
    pub name: String,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VariableCollectionSummary {
    pub id: String,
    pub name: String,
    pub mode_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VariableSummary {
    pub id: String,
    pub name: String,
    pub collection_id: String,
    pub value_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VariablesSummary {
    pub collections: Vec<VariableCollectionSummary>,
    pub variables: Vec<VariableSummary>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffEntry {
    pub path: String,
    pub change: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffReport {
    pub before: String,
    pub after: String,
    pub page_index: usize,
    pub entries: Vec<DiffEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NodeBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaintSummary {
    pub kind: String,
    pub visible: bool,
    pub opacity: f64,
    pub color: Option<RgbaColor>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextStyleSummary {
    pub characters: String,
    pub font_family: Option<String>,
    pub font_style: Option<String>,
    pub font_size: Option<f64>,
    pub line_height: Option<f64>,
    pub letter_spacing: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutoLayoutSummary {
    pub mode: String,
    pub item_spacing: f64,
    pub padding_top: f64,
    pub padding_right: f64,
    pub padding_bottom: f64,
    pub padding_left: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeDetail {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub depth: usize,
    pub child_count: usize,
    pub visible: bool,
    pub opacity: f64,
    pub bounds: Option<NodeBounds>,
    pub corner_radius: Option<f64>,
    pub fills: Vec<PaintSummary>,
    pub strokes: Vec<PaintSummary>,
    pub stroke_weight: Option<f64>,
    pub effect_count: usize,
    pub text: Option<TextStyleSummary>,
    pub layout: Option<AutoLayoutSummary>,
    pub bound_variables: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum ResolvedLiteral {
    Color(RgbaColor),
    Number(f64),
    String(String),
    Boolean(bool),
    Unsupported(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VariableModeSummary {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedCollectionSummary {
    pub id: String,
    pub name: String,
    pub default_mode_id: String,
    pub modes: Vec<VariableModeSummary>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedVariableEntry {
    pub id: String,
    pub name: String,
    pub collection_id: String,
    pub value_type: String,
    pub mode_id: String,
    pub resolved: Option<ResolvedLiteral>,
    pub alias_target: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedVariablesReport {
    pub mode: Option<String>,
    pub collections: Vec<ResolvedCollectionSummary>,
    pub variables: Vec<ResolvedVariableEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentSummary {
    pub id: String,
    pub name: String,
    pub page_index: usize,
    pub kind: String,
    pub variant_count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayerBindingSummary {
    pub page_index: usize,
    pub node_id: String,
    pub node_name: String,
    pub field: String,
    pub variable_id: String,
    pub variable_name: Option<String>,
    pub resolved: Option<ResolvedLiteral>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FontSummary {
    pub family: String,
    pub style: String,
    pub usage_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpecSummary {
    pub page_index: usize,
    pub node_id: String,
    pub name: String,
    pub kind: String,
    pub status: Option<String>,
    pub text_preview: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodePropertyDiff {
    pub node_id: String,
    pub node_name: String,
    pub field: String,
    pub before: serde_json::Value,
    pub after: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeDiffReport {
    pub before: String,
    pub after: String,
    pub page_index: usize,
    pub added: Vec<NodeSummary>,
    pub removed: Vec<NodeSummary>,
    pub changed: Vec<NodePropertyDiff>,
}

/// Comprehensive context report for a node including detail, ancestors, and children.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeDescribe {
    pub page_index: usize,
    pub node: NodeDetail,
    pub ancestors: Vec<NodeSummary>,
    pub children: Vec<NodeSummary>,
}

/// Summary of a single layer inside a `.sketch` page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SketchLayerSummary {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub depth: usize,
    pub bounds: Option<NodeBounds>,
    pub is_symbol_master: bool,
}

/// Summary of a page parsed from a `.sketch` ZIP archive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SketchPageSummary {
    pub id: String,
    pub name: String,
    pub layer_count: usize,
    pub layers: Vec<SketchLayerSummary>,
}

/// Summary of a shared text style inside a `.sketch` document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SketchTextStyleSummary {
    pub id: String,
    pub name: String,
    pub font_family: Option<String>,
    pub font_size: Option<f64>,
}

/// Summary of a named color asset inside a `.sketch` document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SketchColorSummary {
    pub name: String,
    pub color: RgbaColor,
}

/// High-level inspection report for a `.sketch` ZIP + JSON document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SketchDocumentSummary {
    pub path: String,
    pub app_version: Option<String>,
    pub page_count: usize,
    pub symbol_count: usize,
    pub pages: Vec<SketchPageSummary>,
    pub text_styles: Vec<SketchTextStyleSummary>,
    pub colors: Vec<SketchColorSummary>,
}

/// Specification for creating a new node inside a `.fig` document.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CreateNodeSpec {
    pub kind: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub corner_radius: Option<f64>,
    pub fill: Option<RgbaColor>,
    pub text: Option<String>,
    pub font_size: Option<f64>,
    pub layout_mode: Option<String>,
    pub item_spacing: Option<f64>,
    pub padding: Option<f64>,
}

/// Structural or property mutation operation against a `.fig` document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum StructuralOp {
    CreateNode {
        spec: CreateNodeSpec,
    },
    DeleteNode {
        node_id: String,
    },
    CloneNode {
        node_id: String,
        new_name: Option<String>,
        parent_id: Option<String>,
    },
    ReparentNode {
        node_id: String,
        new_parent_id: String,
        position: Option<usize>,
    },
    Patch {
        patch: PatchOp,
    },
}

/// Report returned after creating or mutating a `.fig` document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MutationReport {
    pub path: String,
    pub applied_count: usize,
    pub created_node_ids: Vec<String>,
    pub deleted_node_ids: Vec<String>,
    pub op_id: Option<String>,
    pub output_bytes: usize,
}

/// Recorded operation-log entry under `.openpencil/oplog/<doc-hash>/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpLogEntry {
    pub id: String,
    pub timestamp_unix: u64,
    pub action: String,
    pub summary: String,
    pub snapshot_sha256: String,
    pub reverted: bool,
}

/// Report returned after an undo or redo operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpLogActionReport {
    pub action: String,
    pub entry_id: String,
    pub target_path: String,
    pub restored_bytes: usize,
}

/// Supported 2D boolean path operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BooleanOpKind {
    Union,
    Subtract,
    Intersect,
    Exclude,
}

/// Output from a 2D boolean operation over SVG path data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BooleanPathResult {
    pub operation: BooleanOpKind,
    pub svg_path: String,
    pub subpath_count: usize,
    pub bounds: Option<NodeBounds>,
}

/// Single node entry in a computed Taffy auto-layout tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComputedLayoutNode {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub depth: usize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Result of running Taffy auto-layout calculation over a page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComputedLayoutTree {
    pub page_index: usize,
    pub viewport_width: f64,
    pub viewport_height: f64,
    pub nodes: Vec<ComputedLayoutNode>,
}

/// Pixel-level diff comparison summary between two rendered `.fig` documents.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PixelDiffReport {
    pub before: String,
    pub after: String,
    pub width: u32,
    pub height: u32,
    pub total_pixels: u64,
    pub mismatch_pixels: u64,
    pub mismatch_ratio: f64,
    pub diff_png_base64: Option<String>,
}

/// Options for importing HTML + CSS via `meari` headless layout into `.fig`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HtmlImportOptions {
    pub page_name: Option<String>,
    pub viewport_width: u32,
    pub viewport_height: u32,
    pub scale: f32,
    pub base_css: Option<String>,
}

impl Default for HtmlImportOptions {
    fn default() -> Self {
        Self {
            page_name: None,
            viewport_width: 1440,
            viewport_height: 900,
            scale: 1.0,
            base_css: None,
        }
    }
}

/// Summary produced when importing HTML + CSS into a `.fig` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HtmlImportReport {
    pub output_path: String,
    pub page_name: String,
    pub created_nodes: usize,
    pub warnings: Vec<String>,
}

#[must_use]
pub fn supported_formats() -> Vec<FormatInfo> {
    vec![
        FormatInfo {
            id: "fig".to_owned(),
            extensions: vec![".fig".to_owned(), ".jam".to_owned(), ".deck".to_owned()],
            readable: true,
            writable: true,
            notes: "Native Kiwi + Zstd/Deflate .fig inspection and incremental patching via open-pencil-fig".to_owned(),
        },
        FormatInfo {
            id: "sketch".to_owned(),
            extensions: vec![".sketch".to_owned()],
            readable: true,
            writable: false,
            notes: "Pure-Rust ZIP + JSON inspection for .sketch documents (pages, symbols, text styles, colors)".to_owned(),
        },
    ]
}

pub trait DocumentEngine: Send + Sync {
    fn formats(&self) -> Vec<FormatInfo> {
        supported_formats()
    }

    fn info(&self, path: &Path) -> Result<DocumentInfo, CoreError>;
    fn pages(&self, path: &Path) -> Result<Vec<PageSummary>, CoreError>;
    fn tree(
        &self,
        path: &Path,
        page_index: usize,
        max_depth: Option<usize>,
    ) -> Result<PageTree, CoreError>;
    fn node(&self, path: &Path, page_index: usize, node_id: &str)
    -> Result<NodeSummary, CoreError>;
    fn find(
        &self,
        path: &Path,
        query: &str,
        page_index: Option<usize>,
    ) -> Result<Vec<LayerMatch>, CoreError>;
    fn query(
        &self,
        path: &Path,
        selector: &str,
        page_index: Option<usize>,
    ) -> Result<Vec<LayerMatch>, CoreError>;
    fn variables(&self, path: &Path) -> Result<VariablesSummary, CoreError>;
    fn diff_files(
        &self,
        before: &Path,
        after: &Path,
        page_index: usize,
    ) -> Result<DiffReport, CoreError>;
    fn patch_file(
        &self,
        path: &Path,
        output: Option<&Path>,
        ops: &[PatchOp],
        dry_run: bool,
    ) -> Result<PatchReport, CoreError> {
        let _ = (path, output, ops, dry_run);
        Err(CoreError::NotImplemented("patch_file"))
    }
    fn node_detail(
        &self,
        path: &Path,
        page_index: usize,
        node_id: &str,
    ) -> Result<NodeDetail, CoreError> {
        let _ = (path, page_index, node_id);
        Err(CoreError::NotImplemented("node_detail"))
    }
    fn page_details(
        &self,
        path: &Path,
        page_index: usize,
        max_depth: Option<usize>,
    ) -> Result<Vec<NodeDetail>, CoreError> {
        let _ = (path, page_index, max_depth);
        Err(CoreError::NotImplemented("page_details"))
    }
    fn resolved_variables(
        &self,
        path: &Path,
        mode: Option<&str>,
    ) -> Result<ResolvedVariablesReport, CoreError> {
        let _ = (path, mode);
        Err(CoreError::NotImplemented("resolved_variables"))
    }
    fn components(&self, path: &Path) -> Result<Vec<ComponentSummary>, CoreError> {
        let _ = path;
        Err(CoreError::NotImplemented("components"))
    }
    fn bindings(
        &self,
        path: &Path,
        page_index: Option<usize>,
    ) -> Result<Vec<LayerBindingSummary>, CoreError> {
        let _ = (path, page_index);
        Err(CoreError::NotImplemented("bindings"))
    }
    fn fonts(&self, path: &Path) -> Result<Vec<FontSummary>, CoreError> {
        let _ = path;
        Err(CoreError::NotImplemented("fonts"))
    }
    fn specs(&self, path: &Path) -> Result<Vec<SpecSummary>, CoreError> {
        let _ = path;
        Err(CoreError::NotImplemented("specs"))
    }
    fn diff_nodes(
        &self,
        before: &Path,
        after: &Path,
        page_index: usize,
    ) -> Result<NodeDiffReport, CoreError> {
        let _ = (before, after, page_index);
        Err(CoreError::NotImplemented("diff_nodes"))
    }
    fn read_design_text(&self, path: &Path) -> Result<String, CoreError> {
        let _ = path;
        Err(CoreError::NotImplemented("read_design_text"))
    }
    fn ancestors(
        &self,
        path: &Path,
        page_index: usize,
        node_id: &str,
    ) -> Result<Vec<NodeSummary>, CoreError> {
        let _ = (path, page_index, node_id);
        Err(CoreError::NotImplemented("ancestors"))
    }
    fn describe(
        &self,
        path: &Path,
        page_index: usize,
        node_id: &str,
    ) -> Result<NodeDescribe, CoreError> {
        let _ = (path, page_index, node_id);
        Err(CoreError::NotImplemented("describe"))
    }
    fn sketch_inspect(&self, path: &Path) -> Result<SketchDocumentSummary, CoreError> {
        let _ = path;
        Err(CoreError::NotImplemented("sketch_inspect"))
    }
    fn create_fig(
        &self,
        path: &Path,
        page_name: Option<&str>,
    ) -> Result<MutationReport, CoreError> {
        let _ = (path, page_name);
        Err(CoreError::NotImplemented("create_fig"))
    }
    fn mutate_fig(
        &self,
        path: &Path,
        ops: &[StructuralOp],
        record_oplog: bool,
    ) -> Result<MutationReport, CoreError> {
        let _ = (path, ops, record_oplog);
        Err(CoreError::NotImplemented("mutate_fig"))
    }
    fn undo_fig(&self, path: &Path) -> Result<OpLogActionReport, CoreError> {
        let _ = path;
        Err(CoreError::NotImplemented("undo_fig"))
    }
    fn redo_fig(&self, path: &Path) -> Result<OpLogActionReport, CoreError> {
        let _ = path;
        Err(CoreError::NotImplemented("redo_fig"))
    }
    fn history_fig(&self, path: &Path) -> Result<Vec<OpLogEntry>, CoreError> {
        let _ = path;
        Err(CoreError::NotImplemented("history_fig"))
    }
    fn compute_layout(
        &self,
        path: &Path,
        page_index: usize,
        viewport_width: f32,
        viewport_height: f32,
    ) -> Result<ComputedLayoutTree, CoreError> {
        let _ = (path, page_index, viewport_width, viewport_height);
        Err(CoreError::NotImplemented("compute_layout"))
    }
    fn boolean_op(
        &self,
        op: BooleanOpKind,
        lhs_svg_path: &str,
        rhs_svg_path: &str,
    ) -> Result<BooleanPathResult, CoreError> {
        let _ = (op, lhs_svg_path, rhs_svg_path);
        Err(CoreError::NotImplemented("boolean_op"))
    }
    fn export_pdf_bytes(
        &self,
        path: &Path,
        page_index: usize,
        scale: f32,
    ) -> Result<Vec<u8>, CoreError> {
        let _ = (path, page_index, scale);
        Err(CoreError::NotImplemented("export_pdf_bytes"))
    }
    fn diff_pixels(
        &self,
        before: &Path,
        after: &Path,
        page_index: usize,
        scale: f32,
        include_diff_png: bool,
    ) -> Result<PixelDiffReport, CoreError> {
        let _ = (before, after, page_index, scale, include_diff_png);
        Err(CoreError::NotImplemented("diff_pixels"))
    }
    fn import_html_to_fig(
        &self,
        html: &str,
        output_path: &Path,
        options: &HtmlImportOptions,
    ) -> Result<HtmlImportReport, CoreError> {
        let _ = (html, output_path, options);
        Err(CoreError::NotImplemented("import_html_to_fig"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_includes_fig() {
        let formats = supported_formats();
        assert_eq!(formats.len(), 2);
        assert_eq!(formats[0].id, "fig");
        assert!(formats[0].readable);
        assert_eq!(formats[1].id, "sketch");
        assert!(formats[1].readable);
        assert!(!formats[1].writable);
    }
}
