use std::path::Path;

use crate::contract::{
    CoreError, DiffEntry, DiffReport, DocumentEngine, DocumentInfo, LayerMatch, NodeSummary,
    PageSummary, PageTree, VariableCollectionSummary, VariableSummary, VariablesSummary,
};
use crate::patch::{PatchOp, PatchRecordChange, PatchReport};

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

    fn patch_file(
        &self,
        path: &Path,
        output: Option<&Path>,
        ops: &[PatchOp],
        dry_run: bool,
    ) -> Result<PatchReport, CoreError> {
        let out_path = output.unwrap_or(path);
        let changes = ops
            .iter()
            .map(|op| PatchRecordChange {
                node_id: op.node_id().to_owned(),
                field: match op {
                    PatchOp::RenameNode { .. } => "name".to_owned(),
                    PatchOp::SetText { .. } => "textData.characters".to_owned(),
                    PatchOp::SetVisible { .. } => "visible".to_owned(),
                    PatchOp::SetOpacity { .. } => "opacity".to_owned(),
                    PatchOp::SetSolidFill { .. } => "fillPaints[0].color".to_owned(),
                    PatchOp::SetVariableString { .. } => "variableDataValues.textValue".to_owned(),
                    PatchOp::SetVariableFloat { .. } => "variableDataValues.floatValue".to_owned(),
                    PatchOp::SetVariableColor { .. } => "variableDataValues.colorValue".to_owned(),
                },
            })
            .collect::<Vec<_>>();
        Ok(PatchReport {
            input_path: path.display().to_string(),
            output_path: out_path.display().to_string(),
            dry_run,
            wrote: !dry_run,
            input_bytes: 0,
            output_bytes: 0,
            changed_count: changes.len(),
            changes,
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
