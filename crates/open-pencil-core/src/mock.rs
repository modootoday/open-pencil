use std::path::Path;

use crate::contract::{
    AutoLayoutSummary, BooleanOpKind, BooleanPathResult, ComponentSummary, ComputedLayoutNode,
    ComputedLayoutTree, CoreError, CreateNodeSpec, DiffEntry, DiffReport, DocumentEngine,
    DocumentInfo, FontSummary, HtmlImportOptions, HtmlImportReport, LayerBindingSummary,
    LayerMatch, MutationReport, NodeBounds, NodeDescribe, NodeDetail, NodeDiffReport, NodeSummary,
    OpLogActionReport, OpLogEntry, PageSummary, PageTree, PaintSummary, PixelDiffReport,
    ResolvedCollectionSummary, ResolvedLiteral, ResolvedVariableEntry, ResolvedVariablesReport,
    SketchDocumentSummary, SketchLayerSummary, SketchPageSummary, SpecSummary, StructuralOp,
    TextStyleSummary, VariableCollectionSummary, VariableModeSummary, VariableSummary,
    VariablesSummary,
};
use crate::patch::{PatchOp, PatchRecordChange, PatchReport, RgbaColor};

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
                    PatchOp::SetBounds { .. } => "size/transform".to_owned(),
                    PatchOp::SetCornerRadius { .. } => "cornerRadius".to_owned(),
                    PatchOp::SetStroke { .. } => "strokePaints[0]".to_owned(),
                    PatchOp::SetAutoLayout { .. } => "stackSpacing/stackPadding".to_owned(),
                    PatchOp::SetTextStyle { .. } => "textData.style".to_owned(),
                    PatchOp::SetVariableBoolean { .. } => "variableDataValues.boolValue".to_owned(),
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

    fn node_detail(
        &self,
        _path: &Path,
        page_index: usize,
        node_id: &str,
    ) -> Result<NodeDetail, CoreError> {
        if page_index > 0 {
            return Err(CoreError::InvalidPage {
                index: page_index,
                page_count: 1,
            });
        }
        if node_id == "1:2" {
            return Ok(mock_card_detail());
        }
        Err(CoreError::NotFound(node_id.to_owned()))
    }

    fn page_details(
        &self,
        _path: &Path,
        page_index: usize,
        max_depth: Option<usize>,
    ) -> Result<Vec<NodeDetail>, CoreError> {
        if page_index > 0 {
            return Err(CoreError::InvalidPage {
                index: page_index,
                page_count: 1,
            });
        }
        let mut nodes = vec![NodeDetail {
            id: "0:1".to_owned(),
            name: "Page 1".to_owned(),
            kind: "CANVAS".to_owned(),
            depth: 0,
            child_count: 1,
            visible: true,
            opacity: 1.0,
            bounds: None,
            corner_radius: None,
            fills: Vec::new(),
            strokes: Vec::new(),
            stroke_weight: None,
            effect_count: 0,
            text: None,
            layout: None,
            bound_variables: Vec::new(),
        }];
        if max_depth.is_none_or(|d| d >= 1) {
            nodes.push(mock_card_detail());
        }
        Ok(nodes)
    }

    fn resolved_variables(
        &self,
        _path: &Path,
        mode: Option<&str>,
    ) -> Result<ResolvedVariablesReport, CoreError> {
        Ok(ResolvedVariablesReport {
            mode: mode.map(ToOwned::to_owned),
            collections: vec![ResolvedCollectionSummary {
                id: "col:1".to_owned(),
                name: "Tokens".to_owned(),
                default_mode_id: "mode:1".to_owned(),
                modes: vec![VariableModeSummary {
                    id: "mode:1".to_owned(),
                    name: "Default".to_owned(),
                }],
            }],
            variables: vec![ResolvedVariableEntry {
                id: "var:1".to_owned(),
                name: "surface/primary".to_owned(),
                collection_id: "col:1".to_owned(),
                value_type: "COLOR".to_owned(),
                mode_id: mode.unwrap_or("mode:1").to_owned(),
                resolved: Some(ResolvedLiteral::Color(RgbaColor {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                })),
                alias_target: None,
            }],
        })
    }

    fn components(&self, _path: &Path) -> Result<Vec<ComponentSummary>, CoreError> {
        Ok(vec![ComponentSummary {
            id: "1:2".to_owned(),
            name: "Card".to_owned(),
            page_index: 0,
            kind: "FRAME".to_owned(),
            variant_count: 0,
        }])
    }

    fn bindings(
        &self,
        _path: &Path,
        page_index: Option<usize>,
    ) -> Result<Vec<LayerBindingSummary>, CoreError> {
        if matches!(page_index, Some(idx) if idx > 0) {
            return Err(CoreError::InvalidPage {
                index: page_index.unwrap_or_default(),
                page_count: 1,
            });
        }
        Ok(vec![LayerBindingSummary {
            page_index: 0,
            node_id: "1:2".to_owned(),
            node_name: "Card".to_owned(),
            field: "fills[0].color".to_owned(),
            variable_id: "var:1".to_owned(),
            variable_name: Some("surface/primary".to_owned()),
            resolved: Some(ResolvedLiteral::Color(RgbaColor {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            })),
        }])
    }

    fn fonts(&self, _path: &Path) -> Result<Vec<FontSummary>, CoreError> {
        Ok(vec![FontSummary {
            family: "Inter".to_owned(),
            style: "Regular".to_owned(),
            usage_count: 1,
        }])
    }

    fn specs(&self, _path: &Path) -> Result<Vec<SpecSummary>, CoreError> {
        Ok(Vec::new())
    }

    fn diff_nodes(
        &self,
        before: &Path,
        after: &Path,
        page_index: usize,
    ) -> Result<NodeDiffReport, CoreError> {
        Ok(NodeDiffReport {
            before: before.display().to_string(),
            after: after.display().to_string(),
            page_index,
            added: Vec::new(),
            removed: Vec::new(),
            changed: Vec::new(),
        })
    }

    fn read_design_text(&self, path: &Path) -> Result<String, CoreError> {
        Ok(format!(r#"{{"path":"{}"}}"#, path.display()))
    }

    fn ancestors(
        &self,
        _path: &Path,
        page_index: usize,
        node_id: &str,
    ) -> Result<Vec<NodeSummary>, CoreError> {
        if page_index != 0 {
            return Err(CoreError::InvalidPage {
                index: page_index,
                page_count: 1,
            });
        }
        if node_id != "1:2" {
            return Err(CoreError::NotFound(node_id.to_owned()));
        }
        Ok(vec![NodeSummary {
            id: "0:1".to_owned(),
            name: "Page 1".to_owned(),
            kind: "CANVAS".to_owned(),
            depth: 0,
            child_count: 1,
        }])
    }

    fn describe(
        &self,
        path: &Path,
        page_index: usize,
        node_id: &str,
    ) -> Result<NodeDescribe, CoreError> {
        Ok(NodeDescribe {
            page_index,
            node: self.node_detail(path, page_index, node_id)?,
            ancestors: self.ancestors(path, page_index, node_id)?,
            children: Vec::new(),
        })
    }

    fn sketch_inspect(&self, path: &Path) -> Result<SketchDocumentSummary, CoreError> {
        Ok(SketchDocumentSummary {
            path: path.display().to_string(),
            app_version: Some("99.0".to_owned()),
            page_count: 1,
            symbol_count: 0,
            pages: vec![SketchPageSummary {
                id: "page-1".to_owned(),
                name: "Page 1".to_owned(),
                layer_count: 1,
                layers: vec![SketchLayerSummary {
                    id: "layer-1".to_owned(),
                    name: "Card".to_owned(),
                    kind: "artboard".to_owned(),
                    depth: 0,
                    bounds: Some(NodeBounds {
                        x: 0.0,
                        y: 0.0,
                        width: 320.0,
                        height: 200.0,
                    }),
                    is_symbol_master: false,
                }],
            }],
            text_styles: Vec::new(),
            colors: Vec::new(),
        })
    }

    fn create_fig(
        &self,
        path: &Path,
        _page_name: Option<&str>,
    ) -> Result<MutationReport, CoreError> {
        Ok(MutationReport {
            path: path.display().to_string(),
            applied_count: 1,
            created_node_ids: vec!["0:1".to_owned()],
            deleted_node_ids: Vec::new(),
            op_id: Some("op:mock-create".to_owned()),
            output_bytes: 128,
        })
    }

    fn mutate_fig(
        &self,
        path: &Path,
        ops: &[StructuralOp],
        _record_oplog: bool,
    ) -> Result<MutationReport, CoreError> {
        let _hint: Option<CreateNodeSpec> = None;
        Ok(MutationReport {
            path: path.display().to_string(),
            applied_count: ops.len(),
            created_node_ids: vec!["1:3".to_owned()],
            deleted_node_ids: Vec::new(),
            op_id: Some("op:mock-mutate".to_owned()),
            output_bytes: 256,
        })
    }

    fn undo_fig(&self, path: &Path) -> Result<OpLogActionReport, CoreError> {
        Ok(OpLogActionReport {
            action: "undo".to_owned(),
            entry_id: "op:mock-mutate".to_owned(),
            target_path: path.display().to_string(),
            restored_bytes: 128,
        })
    }

    fn redo_fig(&self, path: &Path) -> Result<OpLogActionReport, CoreError> {
        Ok(OpLogActionReport {
            action: "redo".to_owned(),
            entry_id: "op:mock-mutate".to_owned(),
            target_path: path.display().to_string(),
            restored_bytes: 256,
        })
    }

    fn history_fig(&self, _path: &Path) -> Result<Vec<OpLogEntry>, CoreError> {
        Ok(vec![OpLogEntry {
            id: "op:mock-mutate".to_owned(),
            timestamp_unix: 0,
            action: "mutate".to_owned(),
            summary: "1 operation".to_owned(),
            snapshot_sha256: "0000000000000000".to_owned(),
            reverted: false,
        }])
    }

    fn compute_layout(
        &self,
        _path: &Path,
        page_index: usize,
        viewport_width: f32,
        viewport_height: f32,
    ) -> Result<ComputedLayoutTree, CoreError> {
        Ok(ComputedLayoutTree {
            page_index,
            viewport_width: f64::from(viewport_width),
            viewport_height: f64::from(viewport_height),
            nodes: vec![ComputedLayoutNode {
                id: "1:2".to_owned(),
                name: "Card".to_owned(),
                kind: "FRAME".to_owned(),
                depth: 1,
                x: 0.0,
                y: 0.0,
                width: 320.0,
                height: 200.0,
            }],
        })
    }

    fn boolean_op(
        &self,
        op: BooleanOpKind,
        lhs_svg_path: &str,
        _rhs_svg_path: &str,
    ) -> Result<BooleanPathResult, CoreError> {
        Ok(BooleanPathResult {
            operation: op,
            svg_path: lhs_svg_path.to_owned(),
            subpath_count: 1,
            bounds: None,
        })
    }

    fn export_pdf_bytes(
        &self,
        _path: &Path,
        _page_index: usize,
        _scale: f32,
    ) -> Result<Vec<u8>, CoreError> {
        Ok(b"%PDF-1.4\n%%EOF\n".to_vec())
    }

    fn diff_pixels(
        &self,
        before: &Path,
        after: &Path,
        _page_index: usize,
        _scale: f32,
        _include_diff_png: bool,
    ) -> Result<PixelDiffReport, CoreError> {
        Ok(PixelDiffReport {
            before: before.display().to_string(),
            after: after.display().to_string(),
            width: 320,
            height: 200,
            total_pixels: 64_000,
            mismatch_pixels: 0,
            mismatch_ratio: 0.0,
            diff_png_base64: None,
        })
    }

    fn import_html_to_fig(
        &self,
        _html: &str,
        output_path: &Path,
        options: &HtmlImportOptions,
    ) -> Result<HtmlImportReport, CoreError> {
        Ok(HtmlImportReport {
            output_path: output_path.display().to_string(),
            page_name: options
                .page_name
                .clone()
                .unwrap_or_else(|| "Imported".to_owned()),
            created_nodes: 1,
            warnings: Vec::new(),
        })
    }
}

fn mock_card_detail() -> NodeDetail {
    NodeDetail {
        id: "1:2".to_owned(),
        name: "Card".to_owned(),
        kind: "FRAME".to_owned(),
        depth: 1,
        child_count: 0,
        visible: true,
        opacity: 1.0,
        bounds: Some(NodeBounds {
            x: 0.0,
            y: 0.0,
            width: 320.0,
            height: 200.0,
        }),
        corner_radius: Some(8.0),
        fills: vec![PaintSummary {
            kind: "SOLID".to_owned(),
            visible: true,
            opacity: 1.0,
            color: Some(RgbaColor {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            }),
        }],
        strokes: Vec::new(),
        stroke_weight: None,
        effect_count: 0,
        text: Some(TextStyleSummary {
            characters: "Hello".to_owned(),
            font_family: Some("Inter".to_owned()),
            font_style: Some("Regular".to_owned()),
            font_size: Some(14.0),
            line_height: Some(20.0),
            letter_spacing: Some(0.0),
        }),
        layout: Some(AutoLayoutSummary {
            mode: "VERTICAL".to_owned(),
            item_spacing: 12.0,
            padding_top: 16.0,
            padding_right: 16.0,
            padding_bottom: 16.0,
            padding_left: 16.0,
        }),
        bound_variables: vec!["var:1".to_owned()],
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
