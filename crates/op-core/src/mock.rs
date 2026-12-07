use std::path::Path;

use crate::contract::{
    CoreError, DiffEntry, DiffReport, DocumentEngine, DocumentInfo, LayerMatch, NodeSummary,
    PageSummary, PageTree, VariableCollectionSummary, VariableSummary, VariablesSummary,
};

#[derive(Debug, Default, Clone)]
pub struct MockDocumentEngine;

impl DocumentEngine for MockDocumentEngine {
    fn info(&self, path: &Path) -> Result<DocumentInfo, CoreError> {
        Ok(DocumentInfo {
            path: path.display().to_string(),
            page_count: 1,
            pages: self.pages(path)?,
            collection_count: 1,
            variable_count: 1,
        })
    }

    fn pages(&self, _path: &Path) -> Result<Vec<PageSummary>, CoreError> {
        Ok(vec![PageSummary {
            index: 0,
            name: "Page 1".to_owned(),
            occurrence_count: 2,
        }])
    }

    fn tree(
        &self,
        _path: &Path,
        page_index: usize,
        _max_depth: Option<usize>,
    ) -> Result<PageTree, CoreError> {
        if page_index > 0 {
            return Err(CoreError::InvalidPage {
                index: page_index,
                page_count: 1,
            });
        }
        Ok(PageTree {
            page_index: 0,
            page_name: "Page 1".to_owned(),
            nodes: vec![
                NodeSummary {
                    id: "0:1".to_owned(),
                    name: "Page 1".to_owned(),
                    kind: "CANVAS".to_owned(),
                    depth: 0,
                    child_count: 1,
                },
                NodeSummary {
                    id: "1:2".to_owned(),
                    name: "Card".to_owned(),
                    kind: "FRAME".to_owned(),
                    depth: 1,
                    child_count: 0,
                },
            ],
        })
    }

    fn node(
        &self,
        _path: &Path,
        page_index: usize,
        node_id: &str,
    ) -> Result<NodeSummary, CoreError> {
        if page_index > 0 {
            return Err(CoreError::InvalidPage {
                index: page_index,
                page_count: 1,
            });
        }
        if node_id == "1:2" {
            return Ok(NodeSummary {
                id: "1:2".to_owned(),
                name: "Card".to_owned(),
                kind: "FRAME".to_owned(),
                depth: 1,
                child_count: 0,
            });
        }
        Err(CoreError::NotFound(node_id.to_owned()))
    }

    fn find(
        &self,
        _path: &Path,
        query: &str,
        page_index: Option<usize>,
    ) -> Result<Vec<LayerMatch>, CoreError> {
        if matches!(page_index, Some(idx) if idx > 0) {
            return Err(CoreError::InvalidPage {
                index: page_index.unwrap_or_default(),
                page_count: 1,
            });
        }
        if "Card".to_lowercase().contains(&query.to_lowercase()) {
            Ok(vec![LayerMatch {
                page_index: 0,
                id: "1:2".to_owned(),
                name: "Card".to_owned(),
                kind: "FRAME".to_owned(),
            }])
        } else {
            Ok(Vec::new())
        }
    }

    fn query(
        &self,
        path: &Path,
        selector: &str,
        page_index: Option<usize>,
    ) -> Result<Vec<LayerMatch>, CoreError> {
        self.find(path, selector, page_index)
    }

    fn variables(&self, _path: &Path) -> Result<VariablesSummary, CoreError> {
        Ok(VariablesSummary {
            collections: vec![VariableCollectionSummary {
                id: "col:1".to_owned(),
                name: "Tokens".to_owned(),
                mode_count: 1,
            }],
            variables: vec![VariableSummary {
                id: "var:1".to_owned(),
                name: "surface/primary".to_owned(),
                collection_id: "col:1".to_owned(),
                value_type: "COLOR".to_owned(),
            }],
        })
    }

    fn diff_files(
        &self,
        before: &Path,
        after: &Path,
        page_index: usize,
    ) -> Result<DiffReport, CoreError> {
        Ok(DiffReport {
            before: before.display().to_string(),
            after: after.display().to_string(),
            page_index,
            entries: vec![DiffEntry {
                path: "1:2".to_owned(),
                change: "unchanged".to_owned(),
            }],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_engine_returns_deterministic_data() {
        let engine = MockDocumentEngine;
        let info = engine.info(Path::new("demo.fig")).unwrap();
        assert_eq!(info.page_count, 1);
        assert_eq!(
            engine
                .find(Path::new("demo.fig"), "card", None)
                .unwrap()
                .len(),
            1
        );
    }
}
