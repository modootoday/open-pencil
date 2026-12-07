use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::patch::{PatchOp, PatchReport};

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

#[must_use]
pub fn supported_formats() -> Vec<FormatInfo> {
    vec![FormatInfo {
        id: "fig".to_owned(),
        extensions: vec![".fig".to_owned(), ".jam".to_owned(), ".deck".to_owned()],
        readable: true,
        writable: true,
        notes: "Native Kiwi + Zstd/Deflate .fig inspection and incremental patching via open-pencil-fig".to_owned(),
    }]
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_includes_fig() {
        let formats = supported_formats();
        assert_eq!(formats.len(), 1);
        assert_eq!(formats[0].id, "fig");
        assert!(formats[0].readable);
    }
}
