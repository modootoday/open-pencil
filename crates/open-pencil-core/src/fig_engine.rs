use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use open_pencil_fig::Document;
use open_pencil_fig::expand::{Expansion, Occurrence, OccurrenceId};
use open_pencil_fig::model::NodeChange;
use open_pencil_scene_graph::Variables;
use open_pencil_scene_graph::variables::{ReadError, VariableType};
use serde::Serialize;

use crate::contract::{
    BooleanOpKind, BooleanPathResult, ComponentSummary, ComputedLayoutTree, CoreError, DiffEntry,
    DiffReport, DocumentEngine, DocumentInfo, FontSummary, HtmlImportOptions, HtmlImportReport,
    LayerBindingSummary, LayerMatch, MutationReport, NodeDescribe, NodeDetail, NodeDiffReport,
    NodeSummary, OpLogActionReport, OpLogEntry, PageSummary, PageTree, PixelDiffReport,
    ResolvedVariablesReport, SketchDocumentSummary, SpecSummary, StructuralOp,
    VariableCollectionSummary, VariableSummary, VariablesSummary,
};
use crate::oplog::{list_oplog_entries, redo_fig_oplog, undo_fig_oplog};
use crate::patch::{PatchOp, PatchReport, patch_fig_file};
use crate::safe_root::SafeRoot;
use crate::semantic::{
    diff_page_nodes, expand_page_nodes, extract_bindings, extract_components, extract_fonts,
    extract_node_ancestors, extract_node_describe, extract_node_detail, extract_page_details,
    extract_resolved_variables, extract_specs, read_design_text_file,
};
use crate::sketch::inspect_sketch_file;
use crate::writer::{create_blank_fig, mutate_fig_file};

/// Native `.fig` document engine backed by `open-pencil-fig` and `open-pencil-scene-graph`.
#[derive(Debug, Clone)]
pub struct FigDocumentEngine {
    safe_root: SafeRoot,
}

impl FigDocumentEngine {
    /// Creates an engine confined to the given workspace [`SafeRoot`].
    #[must_use]
    pub const fn new(safe_root: SafeRoot) -> Self {
        Self { safe_root }
    }

    /// Creates an engine confined to the current working directory.
    pub fn from_current_dir() -> Result<Self, CoreError> {
        let dir = std::env::current_dir()?;
        let safe_root = SafeRoot::new(&dir)?;
        Ok(Self::new(safe_root))
    }

    /// Returns the [`SafeRoot`] enforcing path containment for this engine.
    #[must_use]
    pub const fn safe_root(&self) -> &SafeRoot {
        &self.safe_root
    }

    fn open_document(&self, path: &Path) -> Result<Document, CoreError> {
        let resolved = self.safe_root.resolve(path)?;
        let bytes = std::fs::read(&resolved)?;
        Ok(Document::open(&bytes)?)
    }
}

impl DocumentEngine for FigDocumentEngine {
    fn info(&self, path: &Path) -> Result<DocumentInfo, CoreError> {
        let doc = self.open_document(path)?;
        let pages = collect_pages(&doc)?;
        let (vars, _diagnostics) = Variables::read(&doc).map_err(|err| map_read_error(&err))?;
        Ok(DocumentInfo {
            path: path.display().to_string(),
            page_count: pages.len(),
            pages,
            collection_count: vars.collections().count(),
            variable_count: vars.variables().count(),
        })
    }

    fn pages(&self, path: &Path) -> Result<Vec<PageSummary>, CoreError> {
        let doc = self.open_document(path)?;
        collect_pages(&doc)
    }

    fn tree(
        &self,
        path: &Path,
        page_index: usize,
        max_depth: Option<usize>,
    ) -> Result<PageTree, CoreError> {
        let doc = self.open_document(path)?;
        expand_page_nodes(&doc, page_index, max_depth)
    }

    fn node(
        &self,
        path: &Path,
        page_index: usize,
        node_id: &str,
    ) -> Result<NodeSummary, CoreError> {
        let doc = self.open_document(path)?;
        let tree = expand_page_nodes(&doc, page_index, None)?;
        tree.nodes
            .into_iter()
            .find(|node| node.id == node_id)
            .ok_or_else(|| CoreError::NotFound(node_id.to_owned()))
    }

    fn find(
        &self,
        path: &Path,
        query: &str,
        page_index: Option<usize>,
    ) -> Result<Vec<LayerMatch>, CoreError> {
        let doc = self.open_document(path)?;
        let page_indices = target_pages(&doc, page_index)?;
        let needle = query.to_lowercase();
        let mut matches = Vec::new();
        for idx in page_indices {
            let tree = expand_page_nodes(&doc, idx, None)?;
            for node in tree.nodes {
                if node_matches_bare(&node, &needle) {
                    matches.push(LayerMatch {
                        page_index: idx,
                        id: node.id,
                        name: node.name,
                        kind: node.kind,
                    });
                }
            }
        }
        Ok(matches)
    }

    fn query(
        &self,
        path: &Path,
        selector: &str,
        page_index: Option<usize>,
    ) -> Result<Vec<LayerMatch>, CoreError> {
        let doc = self.open_document(path)?;
        let page_indices = target_pages(&doc, page_index)?;
        let terms: Vec<&str> = selector.split_whitespace().collect();
        if terms.is_empty() {
            return Ok(Vec::new());
        }
        let mut matches = Vec::new();
        for idx in page_indices {
            let tree = expand_page_nodes(&doc, idx, None)?;
            for node in tree.nodes {
                if terms.iter().all(|term| node_matches_term(&node, term)) {
                    matches.push(LayerMatch {
                        page_index: idx,
                        id: node.id,
                        name: node.name,
                        kind: node.kind,
                    });
                }
            }
        }
        Ok(matches)
    }

    fn variables(&self, path: &Path) -> Result<VariablesSummary, CoreError> {
        let doc = self.open_document(path)?;
        let (vars, _diagnostics) = Variables::read(&doc).map_err(|err| map_read_error(&err))?;
        let mut collections: Vec<VariableCollectionSummary> = vars
            .collections()
            .map(|col| VariableCollectionSummary {
                id: col.id.clone(),
                name: col.name.clone(),
                mode_count: col.modes.len(),
            })
            .collect();
        collections.sort_by(|a, b| a.id.cmp(&b.id));

        let mut variables: Vec<VariableSummary> = vars
            .variables()
            .map(|var| VariableSummary {
                id: var.id.clone(),
                name: var.name.clone(),
                collection_id: var.collection_id.clone(),
                value_type: variable_type_name(var.ty).to_owned(),
            })
            .collect();
        variables.sort_by(|a, b| a.id.cmp(&b.id));

        Ok(VariablesSummary {
            collections,
            variables,
        })
    }

    fn diff_files(
        &self,
        before: &Path,
        after: &Path,
        page_index: usize,
    ) -> Result<DiffReport, CoreError> {
        let before_doc = self.open_document(before)?;
        let after_doc = self.open_document(after)?;
        let before_tree = expand_page_nodes(&before_doc, page_index, None)?;
        let after_tree = expand_page_nodes(&after_doc, page_index, None)?;

        let before_map: BTreeMap<String, NodeSummary> = before_tree
            .nodes
            .into_iter()
            .map(|node| (node.id.clone(), node))
            .collect();
        let after_map: BTreeMap<String, NodeSummary> = after_tree
            .nodes
            .into_iter()
            .map(|node| (node.id.clone(), node))
            .collect();

        let mut ids: BTreeSet<&str> = BTreeSet::new();
        ids.extend(before_map.keys().map(String::as_str));
        ids.extend(after_map.keys().map(String::as_str));

        let mut entries = Vec::new();
        for id in ids {
            match (before_map.get(id), after_map.get(id)) {
                (None, Some(_)) => entries.push(DiffEntry {
                    path: id.to_owned(),
                    change: "added".to_owned(),
                }),
                (Some(_), None) => entries.push(DiffEntry {
                    path: id.to_owned(),
                    change: "removed".to_owned(),
                }),
                (Some(prev), Some(next)) if prev != next => entries.push(DiffEntry {
                    path: id.to_owned(),
                    change: "modified".to_owned(),
                }),
                _ => {}
            }
        }

        Ok(DiffReport {
            before: before.display().to_string(),
            after: after.display().to_string(),
            page_index,
            entries,
        })
    }

    fn patch_file(
        &self,
        path: &Path,
        output: Option<&Path>,
        ops: &[PatchOp],
        dry_run: bool,
    ) -> Result<PatchReport, CoreError> {
        patch_fig_file(&self.safe_root, path, output, ops, dry_run)
    }

    fn node_detail(
        &self,
        path: &Path,
        page_index: usize,
        node_id: &str,
    ) -> Result<NodeDetail, CoreError> {
        let doc = self.open_document(path)?;
        extract_node_detail(&doc, page_index, node_id)
    }

    fn page_details(
        &self,
        path: &Path,
        page_index: usize,
        max_depth: Option<usize>,
    ) -> Result<Vec<NodeDetail>, CoreError> {
        let doc = self.open_document(path)?;
        extract_page_details(&doc, page_index, max_depth)
    }

    fn resolved_variables(
        &self,
        path: &Path,
        mode: Option<&str>,
    ) -> Result<ResolvedVariablesReport, CoreError> {
        let doc = self.open_document(path)?;
        extract_resolved_variables(&doc, mode)
    }

    fn components(&self, path: &Path) -> Result<Vec<ComponentSummary>, CoreError> {
        let doc = self.open_document(path)?;
        extract_components(&doc)
    }

    fn bindings(
        &self,
        path: &Path,
        page_index: Option<usize>,
    ) -> Result<Vec<LayerBindingSummary>, CoreError> {
        let doc = self.open_document(path)?;
        extract_bindings(&doc, page_index)
    }

    fn fonts(&self, path: &Path) -> Result<Vec<FontSummary>, CoreError> {
        let doc = self.open_document(path)?;
        extract_fonts(&doc)
    }

    fn specs(&self, path: &Path) -> Result<Vec<SpecSummary>, CoreError> {
        let doc = self.open_document(path)?;
        extract_specs(&doc)
    }

    fn diff_nodes(
        &self,
        before: &Path,
        after: &Path,
        page_index: usize,
    ) -> Result<NodeDiffReport, CoreError> {
        let before_doc = self.open_document(before)?;
        let after_doc = self.open_document(after)?;
        diff_page_nodes(before, after, &before_doc, &after_doc, page_index)
    }

    fn read_design_text(&self, path: &Path) -> Result<String, CoreError> {
        read_design_text_file(&self.safe_root, path)
    }

    fn ancestors(
        &self,
        path: &Path,
        page_index: usize,
        node_id: &str,
    ) -> Result<Vec<NodeSummary>, CoreError> {
        let doc = self.open_document(path)?;
        extract_node_ancestors(&doc, page_index, node_id)
    }

    fn describe(
        &self,
        path: &Path,
        page_index: usize,
        node_id: &str,
    ) -> Result<NodeDescribe, CoreError> {
        let doc = self.open_document(path)?;
        extract_node_describe(&doc, page_index, node_id)
    }

    fn sketch_inspect(&self, path: &Path) -> Result<SketchDocumentSummary, CoreError> {
        inspect_sketch_file(&self.safe_root, path)
    }

    fn create_fig(
        &self,
        path: &Path,
        page_name: Option<&str>,
    ) -> Result<MutationReport, CoreError> {
        create_blank_fig(&self.safe_root, path, page_name)
    }

    fn mutate_fig(
        &self,
        path: &Path,
        ops: &[StructuralOp],
        record_oplog: bool,
    ) -> Result<MutationReport, CoreError> {
        mutate_fig_file(&self.safe_root, path, ops, record_oplog)
    }

    fn undo_fig(&self, path: &Path) -> Result<OpLogActionReport, CoreError> {
        undo_fig_oplog(&self.safe_root, path)
    }

    fn redo_fig(&self, path: &Path) -> Result<OpLogActionReport, CoreError> {
        redo_fig_oplog(&self.safe_root, path)
    }

    fn history_fig(&self, path: &Path) -> Result<Vec<OpLogEntry>, CoreError> {
        list_oplog_entries(&self.safe_root, path)
    }

    #[cfg(feature = "layout")]
    fn compute_layout(
        &self,
        path: &Path,
        page_index: usize,
        viewport_width: f32,
        viewport_height: f32,
    ) -> Result<ComputedLayoutTree, CoreError> {
        let doc = self.open_document(path)?;
        crate::layout::compute_page_layout(&doc, page_index, viewport_width, viewport_height)
    }

    #[cfg(not(feature = "layout"))]
    fn compute_layout(
        &self,
        path: &Path,
        page_index: usize,
        viewport_width: f32,
        viewport_height: f32,
    ) -> Result<ComputedLayoutTree, CoreError> {
        let _ = (path, page_index, viewport_width, viewport_height);
        Err(CoreError::NotImplemented("layout feature disabled"))
    }

    #[cfg(feature = "vector")]
    fn boolean_op(
        &self,
        op: BooleanOpKind,
        lhs_svg_path: &str,
        rhs_svg_path: &str,
    ) -> Result<BooleanPathResult, CoreError> {
        crate::vector::boolean_svg_paths(op, lhs_svg_path, rhs_svg_path)
    }

    #[cfg(not(feature = "vector"))]
    fn boolean_op(
        &self,
        op: BooleanOpKind,
        lhs_svg_path: &str,
        rhs_svg_path: &str,
    ) -> Result<BooleanPathResult, CoreError> {
        let _ = (op, lhs_svg_path, rhs_svg_path);
        Err(CoreError::NotImplemented("vector feature disabled"))
    }

    #[cfg(feature = "pdf")]
    fn export_pdf_bytes(
        &self,
        path: &Path,
        page_index: usize,
        scale: f32,
    ) -> Result<Vec<u8>, CoreError> {
        let doc = self.open_document(path)?;
        crate::pdf::export_page_pdf_bytes(&doc, page_index, scale)
    }

    #[cfg(not(feature = "pdf"))]
    fn export_pdf_bytes(
        &self,
        path: &Path,
        page_index: usize,
        scale: f32,
    ) -> Result<Vec<u8>, CoreError> {
        let _ = (path, page_index, scale);
        Err(CoreError::NotImplemented("pdf feature disabled"))
    }

    #[cfg(feature = "render")]
    fn diff_pixels(
        &self,
        before: &Path,
        after: &Path,
        page_index: usize,
        scale: f32,
        include_diff_png: bool,
    ) -> Result<PixelDiffReport, CoreError> {
        let before_doc = self.open_document(before)?;
        let after_doc = self.open_document(after)?;
        crate::pixel_diff::diff_rendered_pages(
            before,
            after,
            &before_doc,
            &after_doc,
            page_index,
            scale,
            include_diff_png,
        )
    }

    #[cfg(not(feature = "render"))]
    fn diff_pixels(
        &self,
        before: &Path,
        after: &Path,
        page_index: usize,
        scale: f32,
        include_diff_png: bool,
    ) -> Result<PixelDiffReport, CoreError> {
        let _ = (before, after, page_index, scale, include_diff_png);
        Err(CoreError::NotImplemented("render feature disabled"))
    }

    #[cfg(feature = "html-import")]
    fn import_html_to_fig(
        &self,
        html: &str,
        output_path: &Path,
        options: &HtmlImportOptions,
    ) -> Result<HtmlImportReport, CoreError> {
        crate::html_import::import_html_document(&self.safe_root, html, output_path, options)
    }

    #[cfg(not(feature = "html-import"))]
    fn import_html_to_fig(
        &self,
        html: &str,
        output_path: &Path,
        options: &HtmlImportOptions,
    ) -> Result<HtmlImportReport, CoreError> {
        let _ = (html, output_path, options);
        Err(CoreError::NotImplemented("html-import feature disabled"))
    }
}

pub(crate) fn map_read_error(err: &ReadError) -> CoreError {
    match err {
        ReadError::Fig(fig_err) => CoreError::Fig(*fig_err),
        ReadError::AmbiguousResource { .. } => CoreError::Fig(open_pencil_fig::Error::Message),
    }
}

pub(crate) fn target_pages(
    doc: &Document,
    page_index: Option<usize>,
) -> Result<std::ops::Range<usize>, CoreError> {
    let page_count = doc.index.pages.len();
    match page_index {
        Some(idx) => {
            if idx >= page_count {
                return Err(CoreError::InvalidPage {
                    index: idx,
                    page_count,
                });
            }
            Ok(idx..idx + 1)
        }
        None => Ok(0..page_count),
    }
}

fn collect_pages(doc: &Document) -> Result<Vec<PageSummary>, CoreError> {
    let page_count = doc.index.pages.len();
    let mut pages = Vec::with_capacity(page_count);
    for (index, &page_record) in doc.index.pages.iter().enumerate() {
        let expansion = doc
            .expand_page(index)
            .ok_or(CoreError::InvalidPage { index, page_count })?;
        let props = doc.properties(&expansion)?;
        let name = if expansion.occurrences.is_empty() {
            doc.record(page_record)?.name().cloned().unwrap_or_default()
        } else {
            props
                .of(OccurrenceId(0))?
                .name()
                .cloned()
                .unwrap_or_default()
        };
        pages.push(PageSummary {
            index,
            name,
            occurrence_count: expansion.occurrences.len(),
        });
    }
    Ok(pages)
}

pub(crate) fn get_occurrence<'a>(
    expansion: &'a Expansion<'_>,
    id: OccurrenceId,
) -> Option<&'a Occurrence> {
    if id == OccurrenceId::NONE {
        return None;
    }
    expansion.occurrences.get(id)
}

pub(crate) fn enum_name<T: Serialize>(value: &T) -> Option<String> {
    serde_json::to_value(value).ok().and_then(|val| match val {
        serde_json::Value::String(name) if !name.is_empty() => Some(name.to_ascii_uppercase()),
        _ => None,
    })
}

pub(crate) fn node_kind(fields: &NodeChange) -> String {
    fields
        .r#type()
        .and_then(enum_name)
        .unwrap_or_else(|| "UNKNOWN".to_owned())
}

pub(crate) const fn variable_type_name(ty: VariableType) -> &'static str {
    match ty {
        VariableType::Color => "COLOR",
        VariableType::Float => "FLOAT",
        VariableType::String => "STRING",
        VariableType::Boolean => "BOOLEAN",
        VariableType::Easing => "EASING",
        VariableType::Timing => "TIMING",
    }
}

fn node_matches_bare(node: &NodeSummary, needle_lower: &str) -> bool {
    node.name.to_lowercase().contains(needle_lower)
        || node.id.to_lowercase().contains(needle_lower)
        || node.kind.to_lowercase().contains(needle_lower)
}

fn node_matches_term(node: &NodeSummary, term: &str) -> bool {
    if term == "*" {
        return true;
    }
    if let Some(id) = term.strip_prefix('#') {
        return !id.is_empty() && node.id == id;
    }
    if let Some((key, value)) = term.split_once(':') {
        match key.to_ascii_lowercase().as_str() {
            "kind" | "type" => {
                return !value.is_empty()
                    && (value == "*" || node.kind.eq_ignore_ascii_case(value));
            }
            "name" => {
                return !value.is_empty()
                    && node.name.to_lowercase().contains(&value.to_lowercase());
            }
            "id" => return !value.is_empty() && node.id == value,
            _ => {}
        }
    }
    node_matches_bare(node, &term.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct KiwiBuilder {
        buf: Vec<u8>,
    }

    impl KiwiBuilder {
        fn new() -> Self {
            Self { buf: Vec::new() }
        }

        fn byte(&mut self, value: u8) {
            self.buf.push(value);
        }

        fn bool(&mut self, value: bool) {
            self.byte(u8::from(value));
        }

        fn varuint(&mut self, mut value: u32) {
            loop {
                let mut byte = (value & 0x7f) as u8;
                value >>= 7;
                if value != 0 {
                    byte |= 0x80;
                }
                self.buf.push(byte);
                if value == 0 {
                    break;
                }
            }
        }

        fn varint(&mut self, value: i32) {
            let encoded = if value >= 0 {
                (value as u32) << 1
            } else {
                (!(value as u32) << 1) | 1
            };
            self.varuint(encoded);
        }

        fn string(&mut self, value: &str) {
            self.buf.extend_from_slice(value.as_bytes());
            self.buf.push(0);
        }

        fn guid(&mut self, session_id: u32, local_id: u32) {
            self.varuint(session_id);
            self.varuint(local_id);
        }

        fn float(&mut self, value: f32) {
            if value == 0.0 {
                self.byte(0);
                return;
            }
            let bits = value.to_bits();
            let rotated = bits.rotate_left(9);
            let mut bytes = rotated.to_le_bytes();
            bytes[0] = (bits >> 23) as u8;
            // Re-encode with Kiwi's exact byte order: [exp, mantissa_mid_high, mantissa_low, sign_and_top]
            let sign = (bits >> 31) & 1;
            let exp = (bits >> 23) & 0xff;
            let mant = bits & 0x7f_ffff;
            let swapped = (exp << 24) | (mant << 1) | sign;
            let le = swapped.to_be_bytes();
            // Kiwi stores: byte0 = exp, then remaining 24 bits in little-endian? Let's encode 0.0 or 1.0 cleanly:
            let _ = (bytes, le);
            self.buf.extend_from_slice(&[exp as u8, 0, 0, 0]);
        }
    }

    fn deflate_stored(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let chunks: Vec<&[u8]> = if data.is_empty() {
            vec![&[]]
        } else {
            data.chunks(65_535).collect()
        };
        for (idx, chunk) in chunks.iter().enumerate() {
            let is_last = idx + 1 == chunks.len();
            out.push(u8::from(is_last));
            let len = chunk.len() as u16;
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&(!len).to_le_bytes());
            out.extend_from_slice(chunk);
        }
        out
    }

    fn encode_minimal_schema() -> Vec<u8> {
        // Primitive type constants from open_pencil_fig::kiwi
        const BOOL: i32 = -1;
        const UINT: i32 = -4;
        const FLOAT: i32 = -5;
        const STRING: i32 = -6;

        // Definition indices in the exact order appended below:
        const DEF_NODE_TYPE: i32 = 0;
        const DEF_NODE_PHASE: i32 = 1;
        const DEF_VAR_DATA_TYPE: i32 = 2;
        const DEF_VAR_RESOLVED_TYPE: i32 = 3;
        const DEF_VAR_FIELD: i32 = 4;
        const DEF_GUID: i32 = 5;
        const DEF_PARENT_INDEX: i32 = 6;
        const DEF_SYMBOL_ID: i32 = 7;
        const DEF_SLOT_ID: i32 = 8;
        const DEF_PROP_REF: i32 = 9;
        const DEF_TEXT_DATA: i32 = 10;
        const DEF_GUID_PATH: i32 = 11;
        const DEF_COMP_PROP_VAL: i32 = 12;
        const DEF_VAR_ANY_VAL: i32 = 13;
        const DEF_VAR_DATA: i32 = 14;
        const DEF_COMP_PROP_ASSIGN: i32 = 15;
        const DEF_COMP_PROP_DEF: i32 = 16;
        const DEF_VAR_MAP_ENTRY: i32 = 17;
        const DEF_VAR_MAP: i32 = 18;
        const DEF_VAR_SET_MODE: i32 = 19;
        const DEF_VAR_DATA_VAL_ENTRY: i32 = 20;
        const DEF_VAR_DATA_VAL_MAP: i32 = 21;
        const DEF_VAR_SET_ID: i32 = 22;
        const DEF_COLOR: i32 = 23;
        const DEF_SYMBOL_DATA: i32 = 24;
        const DEF_NODE_CHANGE: i32 = 25;

        let mut b = KiwiBuilder::new();
        b.varuint(27);

        let write_enum = |b: &mut KiwiBuilder, name: &str, members: &[(&str, u32)]| {
            b.string(name);
            b.byte(0);
            b.varuint(members.len() as u32);
            for &(m_name, val) in members {
                b.string(m_name);
                b.varint(0);
                b.bool(false);
                b.varuint(val);
            }
        };
        let write_fields =
            |b: &mut KiwiBuilder, name: &str, kind: u8, fields: &[(&str, i32, bool, u32)]| {
                b.string(name);
                b.byte(kind);
                b.varuint(fields.len() as u32);
                for &(f_name, ty, is_array, id) in fields {
                    b.string(f_name);
                    b.varint(ty);
                    b.bool(is_array);
                    b.varuint(id);
                }
            };

        // 0: NodeType
        write_enum(
            &mut b,
            "NodeType",
            &[
                ("NONE", 0),
                ("DOCUMENT", 1),
                ("CANVAS", 2),
                ("FRAME", 4),
                ("RECTANGLE", 10),
                ("TEXT", 13),
                ("SYMBOL", 15),
                ("INSTANCE", 16),
                ("VARIABLE", 28),
                ("VARIABLE_SET", 31),
            ],
        );
        // 1: NodePhase
        write_enum(&mut b, "NodePhase", &[("CREATED", 0), ("REMOVED", 1)]);
        // 2: VariableDataType
        write_enum(
            &mut b,
            "VariableDataType",
            &[
                ("BOOLEAN", 0),
                ("FLOAT", 1),
                ("STRING", 2),
                ("COLOR", 3),
                ("PROP_REF", 8),
            ],
        );
        // 3: VariableResolvedDataType
        write_enum(
            &mut b,
            "VariableResolvedDataType",
            &[("BOOLEAN", 0), ("FLOAT", 1), ("STRING", 2), ("COLOR", 3)],
        );
        // 4: VariableField
        write_enum(
            &mut b,
            "VariableField",
            &[
                ("OVERRIDDEN_SYMBOL_ID", 1),
                ("SLOT_CONTENT_ID", 2),
                ("VISIBLE", 3),
                ("TEXT_DATA", 4),
            ],
        );
        // 5: GUID (struct)
        write_fields(
            &mut b,
            "GUID",
            1,
            &[("sessionID", UINT, false, 1), ("localID", UINT, false, 2)],
        );
        // 6: ParentIndex (struct)
        write_fields(
            &mut b,
            "ParentIndex",
            1,
            &[("guid", DEF_GUID, false, 1), ("position", STRING, false, 2)],
        );
        // 7: SymbolId (message)
        write_fields(&mut b, "SymbolId", 2, &[("guid", DEF_GUID, false, 1)]);
        // 8: SlotContentId (message)
        write_fields(&mut b, "SlotContentId", 2, &[("guid", DEF_GUID, false, 1)]);
        // 9: PropRefValue (message)
        write_fields(&mut b, "PropRefValue", 2, &[("defId", DEF_GUID, false, 1)]);
        // 10: TextData (message)
        write_fields(&mut b, "TextData", 2, &[("characters", STRING, false, 1)]);
        // 11: GUIDPath (message)
        write_fields(&mut b, "GUIDPath", 2, &[("guids", DEF_GUID, true, 1)]);
        // 12: ComponentPropValue (message)
        write_fields(
            &mut b,
            "ComponentPropValue",
            2,
            &[
                ("boolValue", BOOL, false, 1),
                ("textValue", DEF_TEXT_DATA, false, 2),
                ("guidValue", DEF_GUID, false, 3),
            ],
        );
        // 13: VariableAnyValue (message)
        write_fields(
            &mut b,
            "VariableAnyValue",
            2,
            &[
                ("boolValue", BOOL, false, 1),
                ("textValue", STRING, false, 2),
                ("floatValue", FLOAT, false, 3),
                ("colorValue", DEF_COLOR, false, 4),
                ("textDataValue", DEF_TEXT_DATA, false, 5),
                ("symbolIdValue", DEF_SYMBOL_ID, false, 6),
                ("slotContentIdValue", DEF_SLOT_ID, false, 7),
                ("propRefValue", DEF_PROP_REF, false, 8),
            ],
        );
        // 14: VariableData (message)
        write_fields(
            &mut b,
            "VariableData",
            2,
            &[
                ("value", DEF_VAR_ANY_VAL, false, 1),
                ("dataType", DEF_VAR_DATA_TYPE, false, 2),
                ("resolvedDataType", DEF_VAR_RESOLVED_TYPE, false, 3),
            ],
        );
        // 15: ComponentPropAssignment (message)
        write_fields(
            &mut b,
            "ComponentPropAssignment",
            2,
            &[
                ("defID", DEF_GUID, false, 1),
                ("value", DEF_COMP_PROP_VAL, false, 2),
                ("varValue", DEF_VAR_DATA, false, 3),
            ],
        );
        // 16: ComponentPropDef (message)
        write_fields(
            &mut b,
            "ComponentPropDef",
            2,
            &[
                ("id", DEF_GUID, false, 1),
                ("initialValue", DEF_COMP_PROP_VAL, false, 2),
                ("parentPropDefId", DEF_GUID, false, 3),
                ("varValue", DEF_VAR_DATA, false, 4),
            ],
        );
        // 17: VariableDataMapEntry (message)
        write_fields(
            &mut b,
            "VariableDataMapEntry",
            2,
            &[
                ("variableData", DEF_VAR_DATA, false, 1),
                ("variableField", DEF_VAR_FIELD, false, 2),
            ],
        );
        // 18: VariableDataMap (message)
        write_fields(
            &mut b,
            "VariableDataMap",
            2,
            &[("entries", DEF_VAR_MAP_ENTRY, true, 1)],
        );
        // 19: VariableSetMode (message)
        write_fields(
            &mut b,
            "VariableSetMode",
            2,
            &[
                ("id", DEF_GUID, false, 1),
                ("name", STRING, false, 2),
                ("sortPosition", STRING, false, 3),
            ],
        );
        // 20: VariableDataValuesEntry (message)
        write_fields(
            &mut b,
            "VariableDataValuesEntry",
            2,
            &[
                ("modeID", DEF_GUID, false, 1),
                ("variableData", DEF_VAR_DATA, false, 2),
            ],
        );
        // 21: VariableDataValues (message)
        write_fields(
            &mut b,
            "VariableDataValues",
            2,
            &[("entries", DEF_VAR_DATA_VAL_ENTRY, true, 1)],
        );
        // 22: VariableSetID (message)
        write_fields(&mut b, "VariableSetID", 2, &[("guid", DEF_GUID, false, 1)]);
        // 23: Color (struct)
        write_fields(
            &mut b,
            "Color",
            1,
            &[
                ("r", FLOAT, false, 1),
                ("g", FLOAT, false, 2),
                ("b", FLOAT, false, 3),
                ("a", FLOAT, false, 4),
            ],
        );
        // 24: SymbolData (message)
        write_fields(
            &mut b,
            "SymbolData",
            2,
            &[
                ("symbolID", DEF_GUID, false, 1),
                ("symbolOverrides", DEF_NODE_CHANGE, true, 2),
                ("uniformScaleFactor", FLOAT, false, 3),
            ],
        );
        // 25: NodeChange (message)
        write_fields(
            &mut b,
            "NodeChange",
            2,
            &[
                ("guid", DEF_GUID, false, 1),
                ("parentIndex", DEF_PARENT_INDEX, false, 2),
                ("type", DEF_NODE_TYPE, false, 3),
                ("phase", DEF_NODE_PHASE, false, 4),
                ("name", STRING, false, 5),
                ("overrideKey", DEF_GUID, false, 6),
                ("symbolData", DEF_SYMBOL_DATA, false, 7),
                ("componentPropAssignments", DEF_COMP_PROP_ASSIGN, true, 8),
                ("componentPropDefs", DEF_COMP_PROP_DEF, true, 9),
                ("parameterConsumptionMap", DEF_VAR_MAP, false, 10),
                ("derivedSymbolData", DEF_NODE_CHANGE, true, 11),
                ("guidPath", DEF_GUID_PATH, false, 12),
                ("overriddenSymbolID", DEF_GUID, false, 13),
                ("isSlotContent", BOOL, false, 14),
                ("isStateGroup", BOOL, false, 15),
                ("key", STRING, false, 16),
                ("version", STRING, false, 17),
                ("styleType", UINT, false, 18),
                ("isSoftDeleted", BOOL, false, 19),
                ("variableSetModes", DEF_VAR_SET_MODE, true, 20),
                ("variableDataValues", DEF_VAR_DATA_VAL_MAP, false, 21),
                ("variableResolvedType", DEF_VAR_RESOLVED_TYPE, false, 22),
                ("variableSetID", DEF_VAR_SET_ID, false, 23),
            ],
        );
        // 26: Message (message)
        write_fields(
            &mut b,
            "Message",
            2,
            &[("nodeChanges", DEF_NODE_CHANGE, true, 1)],
        );

        b.buf
    }

    struct TestNode {
        session: u32,
        local: u32,
        parent: Option<(u32, u32, &'static str)>,
        node_type: u32,
        name: &'static str,
    }

    struct TestVariable {
        session: u32,
        local: u32,
        collection: (u32, u32),
        mode: (u32, u32),
        name: &'static str,
        resolved_type: u32,
    }

    fn build_test_fig(
        nodes: &[TestNode],
        collections: &[(u32, u32, &'static str, u32, u32, &'static str)],
        variables: &[TestVariable],
    ) -> Vec<u8> {
        let mut msg = KiwiBuilder::new();
        // Message.nodeChanges (field id 1)
        msg.varuint(1);
        let total = nodes.len() + collections.len() + variables.len();
        msg.varuint(total as u32);

        for node in nodes {
            // 1: guid
            msg.varuint(1);
            msg.guid(node.session, node.local);
            // 2: parentIndex
            if let Some((ps, pl, pos)) = node.parent {
                msg.varuint(2);
                msg.guid(ps, pl);
                msg.string(pos);
            }
            // 3: type
            msg.varuint(3);
            msg.varuint(node.node_type);
            // 5: name
            msg.varuint(5);
            msg.string(node.name);
            msg.varuint(0);
        }

        for &(cs, cl, c_name, ms, ml, m_name) in collections {
            msg.varuint(1);
            msg.guid(cs, cl);
            msg.varuint(3);
            msg.varuint(31); // VARIABLE_SET
            msg.varuint(5);
            msg.string(c_name);
            // 20: variableSetModes
            msg.varuint(20);
            msg.varuint(1);
            msg.varuint(1);
            msg.guid(ms, ml);
            msg.varuint(2);
            msg.string(m_name);
            msg.varuint(0);
            msg.varuint(0);
        }

        for var in variables {
            msg.varuint(1);
            msg.guid(var.session, var.local);
            msg.varuint(3);
            msg.varuint(28); // VARIABLE
            msg.varuint(5);
            msg.string(var.name);
            // 21: variableDataValues
            msg.varuint(21);
            msg.varuint(1); // entries
            msg.varuint(1); // count = 1
            msg.varuint(1); // modeID
            msg.guid(var.mode.0, var.mode.1);
            msg.varuint(2); // variableData
            msg.varuint(1); // value
            if var.resolved_type == 3 {
                msg.varuint(4); // colorValue
                msg.float(0.0);
                msg.float(0.0);
                msg.float(0.0);
                msg.float(0.0);
            } else {
                msg.varuint(3); // floatValue
                msg.float(0.0);
            }
            msg.varuint(0); // end VariableAnyValue
            msg.varuint(2); // dataType
            msg.varuint(var.resolved_type);
            msg.varuint(3); // resolvedDataType
            msg.varuint(var.resolved_type);
            msg.varuint(0); // end VariableData
            msg.varuint(0); // end VariableDataValuesEntry
            msg.varuint(0); // end VariableDataValues
            // 22: variableResolvedType
            msg.varuint(22);
            msg.varuint(var.resolved_type);
            // 23: variableSetID
            msg.varuint(23);
            msg.varuint(1);
            msg.guid(var.collection.0, var.collection.1);
            msg.varuint(0);
            msg.varuint(0);
        }

        msg.varuint(0); // end Message

        let schema_chunk = deflate_stored(&encode_minimal_schema());
        let message_chunk = deflate_stored(&msg.buf);

        let mut fig = Vec::new();
        fig.extend_from_slice(b"fig-kiwi");
        fig.extend_from_slice(&1u32.to_le_bytes());
        fig.extend_from_slice(&(schema_chunk.len() as u32).to_le_bytes());
        fig.extend_from_slice(&schema_chunk);
        fig.extend_from_slice(&(message_chunk.len() as u32).to_le_bytes());
        fig.extend_from_slice(&message_chunk);
        fig
    }

    struct TempWorkspace {
        base: PathBuf,
        root: PathBuf,
        outside: PathBuf,
    }

    impl TempWorkspace {
        fn new(label: &str) -> Self {
            let base = std::env::temp_dir().join(format!("open-pencil-core-fig-engine-{label}"));
            let _ = std::fs::remove_dir_all(&base);
            let root = base.join("workspace");
            let outside = base.join("outside");
            std::fs::create_dir_all(&root).unwrap();
            std::fs::create_dir_all(&outside).unwrap();
            Self {
                base,
                root,
                outside,
            }
        }
    }

    impl Drop for TempWorkspace {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    fn sample_fig_bytes() -> Vec<u8> {
        let nodes = [
            TestNode {
                session: 0,
                local: 0,
                parent: None,
                node_type: 1, // DOCUMENT
                name: "Document",
            },
            TestNode {
                session: 0,
                local: 1,
                parent: Some((0, 0, "!")),
                node_type: 2, // CANVAS
                name: "Page 1",
            },
            TestNode {
                session: 1,
                local: 2,
                parent: Some((0, 1, "!")),
                node_type: 4, // FRAME
                name: "Card",
            },
            TestNode {
                session: 1,
                local: 3,
                parent: Some((1, 2, "!")),
                node_type: 13, // TEXT
                name: "Title Label",
            },
            TestNode {
                session: 1,
                local: 4,
                parent: Some((1, 2, "\"")),
                node_type: 10, // RECTANGLE
                name: "Background",
            },
            TestNode {
                session: 0,
                local: 5,
                parent: Some((0, 0, "\"")),
                node_type: 2, // CANVAS
                name: "Page 2",
            },
            TestNode {
                session: 2,
                local: 6,
                parent: Some((0, 5, "!")),
                node_type: 13, // TEXT
                name: "Footer Note",
            },
        ];
        let collections = [(10, 1, "Tokens", 10, 100, "Light")];
        let variables = [
            TestVariable {
                session: 10,
                local: 20,
                collection: (10, 1),
                mode: (10, 100),
                name: "spacing/md",
                resolved_type: 1, // FLOAT
            },
            TestVariable {
                session: 10,
                local: 10,
                collection: (10, 1),
                mode: (10, 100),
                name: "surface/primary",
                resolved_type: 3, // COLOR
            },
        ];
        build_test_fig(&nodes, &collections, &variables)
    }

    #[test]
    fn rejects_safe_root_escapes_and_invalid_fig() {
        let ws = TempWorkspace::new("escape-and-invalid");
        let outside_file = ws.outside.join("secret.fig");
        std::fs::write(&outside_file, sample_fig_bytes()).unwrap();
        let bad_file = ws.root.join("broken.fig");
        std::fs::write(&bad_file, b"not-a-fig-archive").unwrap();
        let good_file = ws.root.join("good.fig");
        std::fs::write(&good_file, sample_fig_bytes()).unwrap();

        let safe = SafeRoot::new(&ws.root).unwrap();
        let engine = FigDocumentEngine::new(safe);
        assert!(engine.safe_root().root().ends_with("workspace"));

        let escape_path = Path::new("../outside/secret.fig");
        assert!(matches!(
            engine.info(escape_path),
            Err(CoreError::PathOutsideRoot(_))
        ));
        assert!(matches!(
            engine.pages(escape_path),
            Err(CoreError::PathOutsideRoot(_))
        ));
        assert!(matches!(
            engine.tree(escape_path, 0, None),
            Err(CoreError::PathOutsideRoot(_))
        ));
        assert!(matches!(
            engine.node(escape_path, 0, "0:1"),
            Err(CoreError::PathOutsideRoot(_))
        ));
        assert!(matches!(
            engine.find(escape_path, "card", None),
            Err(CoreError::PathOutsideRoot(_))
        ));
        assert!(matches!(
            engine.query(escape_path, "*", None),
            Err(CoreError::PathOutsideRoot(_))
        ));
        assert!(matches!(
            engine.variables(escape_path),
            Err(CoreError::PathOutsideRoot(_))
        ));
        assert!(matches!(
            engine.diff_files(Path::new("good.fig"), escape_path, 0),
            Err(CoreError::PathOutsideRoot(_))
        ));

        let fig_err = engine.info(Path::new("broken.fig")).unwrap_err();
        assert!(matches!(fig_err, CoreError::Fig(_)));

        let io_err = engine.info(Path::new("missing.fig")).unwrap_err();
        assert!(matches!(io_err, CoreError::Io(_)));
    }

    #[test]
    fn inspects_pages_tree_node_find_query_and_variables() {
        let ws = TempWorkspace::new("inspect");
        let fig_path = ws.root.join("sample.fig");
        std::fs::write(&fig_path, sample_fig_bytes()).unwrap();

        let engine = FigDocumentEngine::new(SafeRoot::new(&ws.root).unwrap());
        let rel = Path::new("sample.fig");

        let info = engine.info(rel).unwrap();
        assert_eq!(info.path, "sample.fig");
        assert_eq!(info.page_count, 2);
        assert_eq!(info.collection_count, 1);
        assert_eq!(info.variable_count, 2);
        assert_eq!(info.pages[0].name, "Page 1");
        assert_eq!(info.pages[0].occurrence_count, 4);
        assert_eq!(info.pages[1].name, "Page 2");
        assert_eq!(info.pages[1].occurrence_count, 2);

        let full_tree = engine.tree(rel, 0, None).unwrap();
        assert_eq!(full_tree.page_index, 0);
        assert_eq!(full_tree.page_name, "Page 1");
        assert_eq!(full_tree.nodes.len(), 4);
        assert_eq!(full_tree.nodes[0].id, "0:1");
        assert_eq!(full_tree.nodes[0].kind, "CANVAS");
        assert_eq!(full_tree.nodes[0].depth, 0);
        assert_eq!(full_tree.nodes[0].child_count, 1);
        assert_eq!(full_tree.nodes[1].id, "1:2");
        assert_eq!(full_tree.nodes[1].kind, "FRAME");
        assert_eq!(full_tree.nodes[1].depth, 1);
        assert_eq!(full_tree.nodes[1].child_count, 2);
        assert_eq!(full_tree.nodes[2].id, "1:3");
        assert_eq!(full_tree.nodes[2].depth, 2);
        assert_eq!(full_tree.nodes[3].id, "1:4");
        assert_eq!(full_tree.nodes[3].depth, 2);

        let shallow = engine.tree(rel, 0, Some(1)).unwrap();
        assert_eq!(shallow.nodes.len(), 2);
        assert_eq!(shallow.nodes[1].child_count, 2);

        let invalid_page = engine.tree(rel, 2, None).unwrap_err();
        assert!(matches!(
            invalid_page,
            CoreError::InvalidPage {
                index: 2,
                page_count: 2
            }
        ));

        let node = engine.node(rel, 0, "1:3").unwrap();
        assert_eq!(node.name, "Title Label");
        assert_eq!(node.kind, "TEXT");
        assert!(matches!(
            engine.node(rel, 0, "99:99"),
            Err(CoreError::NotFound(_))
        ));

        let found_all = engine.find(rel, "text", None).unwrap();
        assert_eq!(found_all.len(), 2);
        assert_eq!(found_all[0].page_index, 0);
        assert_eq!(found_all[1].page_index, 1);

        let found_p1 = engine.find(rel, "title", Some(0)).unwrap();
        assert_eq!(found_p1.len(), 1);
        assert_eq!(found_p1[0].id, "1:3");

        assert_eq!(engine.query(rel, "*", Some(1)).unwrap().len(), 2);
        assert_eq!(engine.query(rel, "kind:TEXT", None).unwrap().len(), 2);
        assert_eq!(engine.query(rel, "type:frame", None).unwrap().len(), 1);
        assert_eq!(
            engine.query(rel, "kind:TEXT name:footer", None).unwrap()[0].id,
            "2:6"
        );
        assert_eq!(
            engine.query(rel, "#1:4", Some(0)).unwrap()[0].name,
            "Background"
        );
        assert_eq!(
            engine.query(rel, "id:1:2", Some(0)).unwrap()[0].name,
            "Card"
        );
        assert_eq!(engine.query(rel, "card", None).unwrap()[0].id, "1:2");
        assert_eq!(
            engine.query(rel, "1:3", Some(0)).unwrap()[0].name,
            "Title Label"
        );
        assert!(engine.query(rel, "   ", None).unwrap().is_empty());

        let vars = engine.variables(rel).unwrap();
        assert_eq!(vars.collections.len(), 1);
        assert_eq!(vars.collections[0].id, "10:1");
        assert_eq!(vars.collections[0].mode_count, 1);
        assert_eq!(vars.variables.len(), 2);
        assert_eq!(vars.variables[0].id, "10:10");
        assert_eq!(vars.variables[0].value_type, "COLOR");
        assert_eq!(vars.variables[1].id, "10:20");
        assert_eq!(vars.variables[1].value_type, "FLOAT");
    }

    #[test]
    fn diffs_pages_deterministically() {
        let ws = TempWorkspace::new("diff");
        let before_path = ws.root.join("before.fig");
        let after_path = ws.root.join("after.fig");

        let before_nodes = [
            TestNode {
                session: 0,
                local: 0,
                parent: None,
                node_type: 1,
                name: "Document",
            },
            TestNode {
                session: 0,
                local: 1,
                parent: Some((0, 0, "!")),
                node_type: 2,
                name: "Page 1",
            },
            TestNode {
                session: 1,
                local: 2,
                parent: Some((0, 1, "!")),
                node_type: 4,
                name: "Card",
            },
            TestNode {
                session: 1,
                local: 3,
                parent: Some((1, 2, "!")),
                node_type: 13,
                name: "Old Label",
            },
        ];
        let after_nodes = [
            TestNode {
                session: 0,
                local: 0,
                parent: None,
                node_type: 1,
                name: "Document",
            },
            TestNode {
                session: 0,
                local: 1,
                parent: Some((0, 0, "!")),
                node_type: 2,
                name: "Page 1",
            },
            TestNode {
                session: 1,
                local: 2,
                parent: Some((0, 1, "!")),
                node_type: 4,
                name: "Card Renamed",
            },
            TestNode {
                session: 1,
                local: 4,
                parent: Some((1, 2, "!")),
                node_type: 10,
                name: "Badge",
            },
        ];

        std::fs::write(&before_path, build_test_fig(&before_nodes, &[], &[])).unwrap();
        std::fs::write(&after_path, build_test_fig(&after_nodes, &[], &[])).unwrap();

        let engine = FigDocumentEngine::new(SafeRoot::new(&ws.root).unwrap());
        let report = engine
            .diff_files(Path::new("before.fig"), Path::new("after.fig"), 0)
            .unwrap();
        assert_eq!(report.before, "before.fig");
        assert_eq!(report.after, "after.fig");
        assert_eq!(report.page_index, 0);
        assert_eq!(
            report.entries,
            vec![
                DiffEntry {
                    path: "1:2".to_owned(),
                    change: "modified".to_owned(),
                },
                DiffEntry {
                    path: "1:3".to_owned(),
                    change: "removed".to_owned(),
                },
                DiffEntry {
                    path: "1:4".to_owned(),
                    change: "added".to_owned(),
                },
            ]
        );
    }

    #[test]
    fn from_current_dir_uses_existing_cwd() {
        let engine = FigDocumentEngine::from_current_dir().unwrap();
        assert!(engine.safe_root().root().exists());
    }
}
