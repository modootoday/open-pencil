use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use open_pencil_fig::Document;
use open_pencil_fig::expand::{Expansion, OccurrenceFlags, OccurrenceId};
use open_pencil_fig::index::{NO_GUID, RecordFlags, guid_string};
use open_pencil_fig::model::{NodeChange, NodeType, Paint, SectionStatus, StackMode};
use open_pencil_fig::properties::Properties;
use open_pencil_scene_graph::Variables;
use open_pencil_scene_graph::bindings::{BoundValue, bindings, bound_values};
use open_pencil_scene_graph::variables::{Literal, Memo, Value};
use serde::Serialize;

use crate::contract::{
    AutoLayoutSummary, ComponentSummary, CoreError, FontSummary, LayerBindingSummary, NodeBounds,
    NodeDescribe, NodeDetail, NodeDiffReport, NodePropertyDiff, NodeSummary, PageTree,
    PaintSummary, ResolvedCollectionSummary, ResolvedLiteral, ResolvedVariableEntry,
    ResolvedVariablesReport, SpecSummary, TextStyleSummary, VariableModeSummary,
};
use crate::fig_engine::{
    enum_name, get_occurrence, map_read_error, node_kind, target_pages, variable_type_name,
};
use crate::patch::RgbaColor;
use crate::safe_root::SafeRoot;

const MAX_DESIGN_TEXT_BYTES: u64 = 4 * 1024 * 1024;
const ALLOWED_DESIGN_TEXT_EXTENSIONS: &[&str] = &[
    "pen", "drawio", "dio", "mmd", "mermaid", "svg", "json", "md", "txt",
];

struct ExpandedNode {
    occ_id: OccurrenceId,
    id: String,
    depth: usize,
    child_count: usize,
}

fn collect_page_occurrences(
    doc: &Document,
    expansion: &Expansion<'_>,
    max_depth: Option<usize>,
    skip_instance_children: bool,
) -> Vec<ExpandedNode> {
    if expansion.occurrences.is_empty() {
        return Vec::new();
    }

    let mut items = Vec::new();
    let mut stack = vec![(OccurrenceId(0), 0usize)];
    while let Some((occ_id, depth)) = stack.pop() {
        let Some(occ) = get_occurrence(expansion, occ_id) else {
            continue;
        };

        let mut children = Vec::new();
        let mut child_id = occ.first_child;
        while let Some(child_occ) = get_occurrence(expansion, child_id) {
            children.push(child_id);
            child_id = child_occ.next_sibling;
        }
        let child_count = children.len();

        let descend_children =
            !(skip_instance_children && occ.flags.contains(OccurrenceFlags::INSTANCE));
        if descend_children && max_depth.is_none_or(|limit| depth < limit) {
            for child in children.into_iter().rev() {
                stack.push((child, depth + 1));
            }
        }

        if max_depth.is_none_or(|limit| depth <= limit) {
            let guid = doc
                .index
                .records
                .get(occ.record)
                .map_or(NO_GUID, |record| record.guid);
            items.push(ExpandedNode {
                occ_id,
                id: guid_string(guid),
                depth,
                child_count,
            });
        }
    }
    items
}

pub(crate) fn expand_page_nodes(
    doc: &Document,
    page_index: usize,
    max_depth: Option<usize>,
) -> Result<PageTree, CoreError> {
    let page_count = doc.index.pages.len();
    let expansion = doc.expand_page(page_index).ok_or(CoreError::InvalidPage {
        index: page_index,
        page_count,
    })?;
    let props = doc.properties(&expansion)?;
    let occurrences = collect_page_occurrences(doc, &expansion, max_depth, false);

    let mut nodes = Vec::with_capacity(occurrences.len());
    for entry in occurrences {
        let fields = props.of(entry.occ_id)?;
        nodes.push(NodeSummary {
            id: entry.id,
            name: fields.name().cloned().unwrap_or_default(),
            kind: node_kind(&fields),
            depth: entry.depth,
            child_count: entry.child_count,
        });
    }

    let page_name = nodes
        .first()
        .map(|node| node.name.clone())
        .unwrap_or_default();
    Ok(PageTree {
        page_index,
        page_name,
        nodes,
    })
}

fn locate_page_occurrence<'a>(
    doc: &'a Document,
    page_index: usize,
    node_id: &str,
) -> Result<(Expansion<'a>, ExpandedNode), CoreError> {
    let page_count = doc.index.pages.len();
    let expansion = doc.expand_page(page_index).ok_or(CoreError::InvalidPage {
        index: page_index,
        page_count,
    })?;
    let target = collect_page_occurrences(doc, &expansion, None, false)
        .into_iter()
        .find(|entry| entry.id == node_id)
        .ok_or_else(|| CoreError::NotFound(node_id.to_owned()))?;
    Ok((expansion, target))
}

fn occurrence_summary(
    doc: &Document,
    expansion: &Expansion<'_>,
    props: &Properties<'_>,
    occ_id: OccurrenceId,
    depth: usize,
) -> Result<NodeSummary, CoreError> {
    let occ = get_occurrence(expansion, occ_id)
        .ok_or_else(|| CoreError::NotFound(format!("occurrence {}", occ_id.0)))?;
    let mut child_count = 0usize;
    let mut child_id = occ.first_child;
    while let Some(child_occ) = get_occurrence(expansion, child_id) {
        child_count += 1;
        child_id = child_occ.next_sibling;
    }
    let guid = doc
        .index
        .records
        .get(occ.record)
        .map_or(NO_GUID, |record| record.guid);
    let fields = props.of(occ_id)?;
    Ok(NodeSummary {
        id: guid_string(guid),
        name: fields.name().cloned().unwrap_or_default(),
        kind: node_kind(&fields),
        depth,
        child_count,
    })
}

fn collect_ancestors(
    doc: &Document,
    expansion: &Expansion<'_>,
    props: &Properties<'_>,
    target_occ: OccurrenceId,
) -> Result<Vec<NodeSummary>, CoreError> {
    let mut chain = Vec::new();
    let mut cursor = get_occurrence(expansion, target_occ).map_or(OccurrenceId::NONE, |o| o.parent);
    while let Some(parent_occ) = get_occurrence(expansion, cursor) {
        chain.push(cursor);
        cursor = parent_occ.parent;
    }
    chain.reverse();

    let mut ancestors = Vec::with_capacity(chain.len());
    for (depth, occ_id) in chain.into_iter().enumerate() {
        ancestors.push(occurrence_summary(doc, expansion, props, occ_id, depth)?);
    }
    Ok(ancestors)
}

fn collect_children(
    doc: &Document,
    expansion: &Expansion<'_>,
    props: &Properties<'_>,
    target_occ: OccurrenceId,
    target_depth: usize,
) -> Result<Vec<NodeSummary>, CoreError> {
    let Some(occ) = get_occurrence(expansion, target_occ) else {
        return Ok(Vec::new());
    };
    let mut children = Vec::new();
    let mut child_id = occ.first_child;
    while let Some(child_occ) = get_occurrence(expansion, child_id) {
        children.push(occurrence_summary(
            doc,
            expansion,
            props,
            child_id,
            target_depth + 1,
        )?);
        child_id = child_occ.next_sibling;
    }
    Ok(children)
}

pub(crate) fn extract_node_detail(
    doc: &Document,
    page_index: usize,
    node_id: &str,
) -> Result<NodeDetail, CoreError> {
    let (expansion, target) = locate_page_occurrence(doc, page_index, node_id)?;
    let props = doc.properties(&expansion)?;
    let fields = props.of(target.occ_id)?;
    Ok(build_node_detail(
        target.id,
        target.depth,
        target.child_count,
        &fields,
    ))
}

pub(crate) fn extract_node_ancestors(
    doc: &Document,
    page_index: usize,
    node_id: &str,
) -> Result<Vec<NodeSummary>, CoreError> {
    let (expansion, target) = locate_page_occurrence(doc, page_index, node_id)?;
    let props = doc.properties(&expansion)?;
    collect_ancestors(doc, &expansion, &props, target.occ_id)
}

pub(crate) fn extract_node_describe(
    doc: &Document,
    page_index: usize,
    node_id: &str,
) -> Result<NodeDescribe, CoreError> {
    let (expansion, target) = locate_page_occurrence(doc, page_index, node_id)?;
    let props = doc.properties(&expansion)?;
    let fields = props.of(target.occ_id)?;
    let node = build_node_detail(target.id, target.depth, target.child_count, &fields);
    let ancestors = collect_ancestors(doc, &expansion, &props, target.occ_id)?;
    let children = collect_children(doc, &expansion, &props, target.occ_id, target.depth)?;
    Ok(NodeDescribe {
        page_index,
        node,
        ancestors,
        children,
    })
}

pub(crate) fn extract_page_details(
    doc: &Document,
    page_index: usize,
    max_depth: Option<usize>,
) -> Result<Vec<NodeDetail>, CoreError> {
    let page_count = doc.index.pages.len();
    let expansion = doc.expand_page(page_index).ok_or(CoreError::InvalidPage {
        index: page_index,
        page_count,
    })?;
    let props = doc.properties(&expansion)?;
    let occurrences = collect_page_occurrences(doc, &expansion, max_depth, false);
    let mut details = Vec::with_capacity(occurrences.len());
    for entry in occurrences {
        let fields = props.of(entry.occ_id)?;
        details.push(build_node_detail(
            entry.id,
            entry.depth,
            entry.child_count,
            &fields,
        ));
    }
    Ok(details)
}

fn build_node_detail(
    id: String,
    depth: usize,
    child_count: usize,
    fields: &NodeChange,
) -> NodeDetail {
    let bounds = fields.size().map(|sz| {
        let (x, y) = fields.transform().map_or((0.0, 0.0), |t| (t.m02, t.m12));
        NodeBounds {
            x,
            y,
            width: sz.x,
            height: sz.y,
        }
    });

    let fills = extract_paints(fields.fill_paints());
    let strokes = extract_paints(fields.stroke_paints());
    let text = extract_text_style(fields);
    let layout = extract_auto_layout(fields);

    let mut seen_vars = BTreeSet::new();
    let mut bound_variables = Vec::new();
    for binding in bindings(fields) {
        if seen_vars.insert(binding.variable.clone()) {
            bound_variables.push(binding.variable);
        }
    }

    NodeDetail {
        id,
        name: fields.name().cloned().unwrap_or_default(),
        kind: node_kind(fields),
        depth,
        child_count,
        visible: fields.visible().unwrap_or(true),
        opacity: fields.opacity().unwrap_or(1.0),
        bounds,
        corner_radius: fields.corner_radius(),
        fills,
        strokes,
        stroke_weight: fields.stroke_weight(),
        effect_count: fields.effects().map_or(0, Vec::len),
        text,
        layout,
        bound_variables,
    }
}

fn extract_paints(paints: Option<&Vec<Paint>>) -> Vec<PaintSummary> {
    paints
        .map(|list| list.iter().map(paint_summary).collect())
        .unwrap_or_default()
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "RgbaColor stores normalized f32 channel values matching PatchOp"
)]
const fn to_rgba(r: f64, g: f64, b: f64, a: f64) -> RgbaColor {
    RgbaColor {
        r: r as f32,
        g: g as f32,
        b: b as f32,
        a: a as f32,
    }
}

fn paint_summary(paint: &Paint) -> PaintSummary {
    let kind = paint
        .r#type
        .as_ref()
        .and_then(enum_name)
        .unwrap_or_else(|| "UNKNOWN".to_owned());
    PaintSummary {
        kind,
        visible: paint.visible.unwrap_or(true),
        opacity: paint.opacity.unwrap_or(1.0),
        color: paint.color.as_ref().map(|c| to_rgba(c.r, c.g, c.b, c.a)),
    }
}

fn extract_text_style(fields: &NodeChange) -> Option<TextStyleSummary> {
    let has_text = fields.text_data().is_some()
        || fields.font_name().is_some()
        || fields.font_size().is_some()
        || matches!(fields.r#type(), Some(NodeType::Text | NodeType::TextPath));
    if !has_text {
        return None;
    }
    Some(TextStyleSummary {
        characters: fields
            .text_data()
            .and_then(|td| td.characters.clone())
            .unwrap_or_default(),
        font_family: fields.font_name().map(|f| f.family.clone()),
        font_style: fields.font_name().map(|f| f.style.clone()),
        font_size: fields.font_size(),
        line_height: fields.line_height().map(|n| n.value),
        letter_spacing: fields.letter_spacing().map(|n| n.value),
    })
}

fn extract_auto_layout(fields: &NodeChange) -> Option<AutoLayoutSummary> {
    let mode = fields.stack_mode()?;
    if matches!(mode, StackMode::None) {
        return None;
    }
    let mode_name = enum_name(mode).unwrap_or_else(|| "NONE".to_owned());
    let base_pad = fields.stack_padding().unwrap_or(0.0);
    let horiz = fields.stack_horizontal_padding().unwrap_or(base_pad);
    let vert = fields.stack_vertical_padding().unwrap_or(base_pad);
    Some(AutoLayoutSummary {
        mode: mode_name,
        item_spacing: fields.stack_spacing().unwrap_or(0.0),
        padding_top: vert,
        padding_right: fields.stack_padding_right().unwrap_or(horiz),
        padding_bottom: fields.stack_padding_bottom().unwrap_or(vert),
        padding_left: horiz,
    })
}

fn resolve_collection_mode(
    vars: &Variables,
    collection_id: &str,
    requested: Option<&str>,
) -> String {
    let Some(col) = vars.collection(collection_id) else {
        return String::new();
    };
    if let Some(req) = requested {
        if let Some(mode) = col.modes.iter().find(|m| m.id == req) {
            return mode.id.clone();
        }
        if let Some(mode) = col.modes.iter().find(|m| m.name.eq_ignore_ascii_case(req)) {
            return mode.id.clone();
        }
    }
    col.default_mode_id.clone()
}

fn literal_to_resolved(literal: Literal) -> ResolvedLiteral {
    match literal {
        Literal::Color(c) => ResolvedLiteral::Color(to_rgba(c.r, c.g, c.b, c.a)),
        Literal::Number(n) => ResolvedLiteral::Number(n),
        Literal::String(s) => ResolvedLiteral::String(s),
        Literal::Boolean(b) => ResolvedLiteral::Boolean(b),
        Literal::Easing(e) => ResolvedLiteral::Unsupported(
            serde_json::to_string(&e).unwrap_or_else(|_| "EASING".to_owned()),
        ),
    }
}

pub(crate) fn extract_resolved_variables(
    doc: &Document,
    mode: Option<&str>,
) -> Result<ResolvedVariablesReport, CoreError> {
    let (vars, _diagnostics) = Variables::read(doc).map_err(|err| map_read_error(&err))?;

    let mut collections: Vec<ResolvedCollectionSummary> = vars
        .collections()
        .map(|col| ResolvedCollectionSummary {
            id: col.id.clone(),
            name: col.name.clone(),
            default_mode_id: col.default_mode_id.clone(),
            modes: col
                .modes
                .iter()
                .map(|m| VariableModeSummary {
                    id: m.id.clone(),
                    name: m.name.clone(),
                })
                .collect(),
        })
        .collect();
    collections.sort_by(|a, b| a.id.cmp(&b.id));

    let mode_for = |collection_id: &str| resolve_collection_mode(&vars, collection_id, mode);
    let mut memo = Memo::new();

    let mut var_list: Vec<_> = vars.variables().collect();
    var_list.sort_by(|a, b| a.id.cmp(&b.id));

    let mut entries = Vec::with_capacity(var_list.len());
    for var in var_list {
        let active_mode = mode_for(&var.collection_id);
        let raw_value = vars.value_in_mode(var, &active_mode);
        let alias_target = match raw_value {
            Some(Value::Alias(target)) => Some(target.clone()),
            _ => None,
        };
        let resolved = match vars.resolve_in(&var.id, &mode_for, &mut memo) {
            Some(lit) => Some(literal_to_resolved(lit)),
            None => match raw_value {
                Some(Value::Unsupported { function, .. }) => {
                    Some(ResolvedLiteral::Unsupported(function.clone()))
                }
                _ => None,
            },
        };
        entries.push(ResolvedVariableEntry {
            id: var.id.clone(),
            name: var.name.clone(),
            collection_id: var.collection_id.clone(),
            value_type: variable_type_name(var.ty).to_owned(),
            mode_id: active_mode,
            resolved,
            alias_target,
        });
    }

    Ok(ResolvedVariablesReport {
        mode: mode.map(ToOwned::to_owned),
        collections,
        variables: entries,
    })
}

pub(crate) fn extract_components(doc: &Document) -> Result<Vec<ComponentSummary>, CoreError> {
    let mut components = Vec::new();
    let mut seen_ids = BTreeSet::new();

    for page_index in 0..doc.index.pages.len() {
        let expansion = doc.expand_page(page_index).ok_or(CoreError::InvalidPage {
            index: page_index,
            page_count: doc.index.pages.len(),
        })?;
        let props = doc.properties(&expansion)?;
        let occurrences = collect_page_occurrences(doc, &expansion, None, true);

        for entry in occurrences {
            let Some(occ) = get_occurrence(&expansion, entry.occ_id) else {
                continue;
            };
            let record = &doc.index.records[occ.record];
            let fields = props.of(entry.occ_id)?;
            let is_state_group = record.flags.contains(RecordFlags::STATE_GROUP)
                || fields.is_state_group() == Some(true);
            let is_symbol = matches!(
                fields.r#type(),
                Some(NodeType::Symbol | NodeType::CodeComponent)
            );

            if !is_state_group && !is_symbol {
                continue;
            }
            if !seen_ids.insert(entry.id.clone()) {
                continue;
            }

            let variant_count = if is_state_group {
                count_direct_symbol_children(&expansion, &props, entry.occ_id)?
            } else {
                0
            };

            let kind = if is_state_group {
                "STATE_GROUP".to_owned()
            } else {
                node_kind(&fields)
            };

            components.push(ComponentSummary {
                id: entry.id,
                name: fields.name().cloned().unwrap_or_default(),
                page_index,
                kind,
                variant_count,
            });
        }
    }

    Ok(components)
}

fn count_direct_symbol_children(
    expansion: &Expansion<'_>,
    props: &Properties<'_>,
    parent_id: OccurrenceId,
) -> Result<usize, CoreError> {
    let Some(parent) = get_occurrence(expansion, parent_id) else {
        return Ok(0);
    };
    let mut count = 0usize;
    let mut child_id = parent.first_child;
    while let Some(child) = get_occurrence(expansion, child_id) {
        let child_fields = props.of(child_id)?;
        if child_fields.r#type() == Some(&NodeType::Symbol) {
            count += 1;
        }
        child_id = child.next_sibling;
    }
    Ok(count)
}

fn bound_value_to_resolved(val: &BoundValue) -> ResolvedLiteral {
    match val {
        BoundValue::Boolean(b) => ResolvedLiteral::Boolean(*b),
        BoundValue::Number(n) | BoundValue::Length { value: n, .. } => ResolvedLiteral::Number(*n),
        BoundValue::Text(s) => ResolvedLiteral::String(s.clone()),
        BoundValue::Paint { color, opacity } => {
            ResolvedLiteral::Color(to_rgba(color.r, color.g, color.b, *opacity))
        }
        BoundValue::Color(c) => ResolvedLiteral::Color(to_rgba(c.r, c.g, c.b, c.a)),
    }
}

pub(crate) fn extract_bindings(
    doc: &Document,
    page_index: Option<usize>,
) -> Result<Vec<LayerBindingSummary>, CoreError> {
    let (vars, _diagnostics) = Variables::read(doc).map_err(|err| map_read_error(&err))?;
    let default_mode_for = |collection_id: &str| vars.default_mode(collection_id).to_owned();
    let mut memo = Memo::new();

    let mut summaries = Vec::new();
    for idx in target_pages(doc, page_index)? {
        let expansion = doc.expand_page(idx).ok_or(CoreError::InvalidPage {
            index: idx,
            page_count: doc.index.pages.len(),
        })?;
        let props = doc.properties(&expansion)?;
        let resolved_layers = bound_values(doc, &expansion, &props, &vars)?;

        let mut bound_lookup = HashMap::new();
        for layer in resolved_layers {
            for (target, value) in layer.values {
                bound_lookup.insert((layer.occurrence, target), value);
            }
        }

        let occurrences = collect_page_occurrences(doc, &expansion, None, false);
        for entry in occurrences {
            let fields = props.of(entry.occ_id)?;
            let node_name = fields.name().cloned().unwrap_or_default();
            for binding in bindings(&fields) {
                let variable_name = vars.variable(&binding.variable).map(|v| v.name.clone());
                let resolved = bound_lookup
                    .get(&(entry.occ_id, binding.target))
                    .map(bound_value_to_resolved)
                    .or_else(|| {
                        vars.resolve_in(&binding.variable, &default_mode_for, &mut memo)
                            .map(literal_to_resolved)
                    });
                summaries.push(LayerBindingSummary {
                    page_index: idx,
                    node_id: entry.id.clone(),
                    node_name: node_name.clone(),
                    field: binding.target.key(),
                    variable_id: binding.variable,
                    variable_name,
                    resolved,
                });
            }
        }
    }

    Ok(summaries)
}

pub(crate) fn extract_fonts(doc: &Document) -> Result<Vec<FontSummary>, CoreError> {
    let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();

    for page_index in 0..doc.index.pages.len() {
        let expansion = doc.expand_page(page_index).ok_or(CoreError::InvalidPage {
            index: page_index,
            page_count: doc.index.pages.len(),
        })?;
        let props = doc.properties(&expansion)?;
        for occ_id in expansion.occurrences.keys() {
            let fields = props.of(occ_id)?;
            if let Some(font) = fields.font_name() {
                *counts
                    .entry((font.family.clone(), font.style.clone()))
                    .or_insert(0) += 1;
            }
        }
    }

    let mut fonts: Vec<FontSummary> = counts
        .into_iter()
        .map(|((family, style), usage_count)| FontSummary {
            family,
            style,
            usage_count,
        })
        .collect();
    fonts.sort_by(|a, b| {
        b.usage_count
            .cmp(&a.usage_count)
            .then_with(|| a.family.cmp(&b.family))
            .then_with(|| a.style.cmp(&b.style))
    });
    Ok(fonts)
}

pub(crate) fn extract_specs(doc: &Document) -> Result<Vec<SpecSummary>, CoreError> {
    let mut specs = Vec::new();

    for page_index in 0..doc.index.pages.len() {
        let expansion = doc.expand_page(page_index).ok_or(CoreError::InvalidPage {
            index: page_index,
            page_count: doc.index.pages.len(),
        })?;
        let props = doc.properties(&expansion)?;
        let occurrences = collect_page_occurrences(doc, &expansion, None, false);

        for entry in occurrences {
            let fields = props.of(entry.occ_id)?;
            if let Some(spec) = extract_node_spec(page_index, entry.id, &fields) {
                specs.push(spec);
            }
        }
    }

    Ok(specs)
}

fn extract_node_spec(
    page_index: usize,
    node_id: String,
    fields: &NodeChange,
) -> Option<SpecSummary> {
    let is_spec_block = fields.r#type() == Some(&NodeType::SpecBlock);

    let section_status = fields
        .section_status_info()
        .and_then(|info| info.status.as_ref())
        .or_else(|| fields.section_status())
        .filter(|status| !matches!(status, SectionStatus::None))
        .and_then(enum_name);

    let page_status = fields.page_status().filter(|s| !s.is_empty()).cloned();
    let status = section_status.or(page_status);

    let annotations_text = fields
        .annotations()
        .map(|list| {
            list.iter()
                .filter_map(|ann| ann.label_v2.as_deref().or(ann.label.as_deref()))
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("; ")
        })
        .filter(|s| !s.is_empty());

    let spec_content = fields
        .spec_block_content()
        .and_then(|c| {
            c.resolved_discovery_pipeline_text
                .as_ref()
                .or(c.snapshot_text.as_ref())
        })
        .filter(|s| !s.is_empty())
        .cloned();

    let status_desc = fields
        .section_status_info()
        .and_then(|info| info.description.as_ref())
        .filter(|s| !s.is_empty())
        .cloned();

    let fallback_text = if is_spec_block {
        fields
            .text_data()
            .and_then(|td| td.characters.as_ref())
            .or_else(|| fields.description())
            .filter(|s| !s.is_empty())
            .cloned()
    } else {
        None
    };

    let text_preview = spec_content
        .or(annotations_text)
        .or(status_desc)
        .or(fallback_text);

    if !is_spec_block && status.is_none() && text_preview.is_none() {
        return None;
    }

    Some(SpecSummary {
        page_index,
        node_id,
        name: fields.name().cloned().unwrap_or_default(),
        kind: node_kind(fields),
        status,
        text_preview,
    })
}

fn push_diff_if_changed<T: PartialEq + Serialize>(
    changed: &mut Vec<NodePropertyDiff>,
    node_id: &str,
    node_name: &str,
    field: &str,
    prev: &T,
    next: &T,
) {
    if prev != next {
        changed.push(NodePropertyDiff {
            node_id: node_id.to_owned(),
            node_name: node_name.to_owned(),
            field: field.to_owned(),
            before: serde_json::to_value(prev).unwrap_or(serde_json::Value::Null),
            after: serde_json::to_value(next).unwrap_or(serde_json::Value::Null),
        });
    }
}

pub(crate) fn diff_page_nodes(
    before_path: &Path,
    after_path: &Path,
    before_doc: &Document,
    after_doc: &Document,
    page_index: usize,
) -> Result<NodeDiffReport, CoreError> {
    let before_details = extract_page_details(before_doc, page_index, None)?;
    let after_details = extract_page_details(after_doc, page_index, None)?;

    let before_map: BTreeMap<String, NodeDetail> = before_details
        .into_iter()
        .map(|node| (node.id.clone(), node))
        .collect();
    let after_map: BTreeMap<String, NodeDetail> = after_details
        .into_iter()
        .map(|node| (node.id.clone(), node))
        .collect();

    let mut ids: BTreeSet<&str> = BTreeSet::new();
    ids.extend(before_map.keys().map(String::as_str));
    ids.extend(after_map.keys().map(String::as_str));

    let mut added = Vec::new();
    let mut removed = Vec::new();
    let mut changed = Vec::new();

    for id in ids {
        match (before_map.get(id), after_map.get(id)) {
            (None, Some(next)) => added.push(detail_to_summary(next)),
            (Some(prev), None) => removed.push(detail_to_summary(prev)),
            (Some(prev), Some(next)) => {
                let name = &next.name;
                push_diff_if_changed(&mut changed, id, name, "name", &prev.name, &next.name);
                push_diff_if_changed(&mut changed, id, name, "kind", &prev.kind, &next.kind);
                push_diff_if_changed(
                    &mut changed,
                    id,
                    name,
                    "visible",
                    &prev.visible,
                    &next.visible,
                );
                push_diff_if_changed(
                    &mut changed,
                    id,
                    name,
                    "opacity",
                    &prev.opacity,
                    &next.opacity,
                );
                push_diff_if_changed(&mut changed, id, name, "bounds", &prev.bounds, &next.bounds);
                push_diff_if_changed(
                    &mut changed,
                    id,
                    name,
                    "corner_radius",
                    &prev.corner_radius,
                    &next.corner_radius,
                );
                push_diff_if_changed(&mut changed, id, name, "fills", &prev.fills, &next.fills);
                push_diff_if_changed(
                    &mut changed,
                    id,
                    name,
                    "strokes",
                    &prev.strokes,
                    &next.strokes,
                );
                push_diff_if_changed(&mut changed, id, name, "text", &prev.text, &next.text);
                push_diff_if_changed(&mut changed, id, name, "layout", &prev.layout, &next.layout);
            }
            (None, None) => {}
        }
    }

    Ok(NodeDiffReport {
        before: before_path.display().to_string(),
        after: after_path.display().to_string(),
        page_index,
        added,
        removed,
        changed,
    })
}

fn detail_to_summary(detail: &NodeDetail) -> NodeSummary {
    NodeSummary {
        id: detail.id.clone(),
        name: detail.name.clone(),
        kind: detail.kind.clone(),
        depth: detail.depth,
        child_count: detail.child_count,
    }
}

pub(crate) fn read_design_text_file(
    safe_root: &SafeRoot,
    path: &Path,
) -> Result<String, CoreError> {
    let resolved = safe_root.resolve(path)?;
    let ext = resolved
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or("");
    if !ALLOWED_DESIGN_TEXT_EXTENSIONS
        .iter()
        .any(|allowed| ext.eq_ignore_ascii_case(allowed))
    {
        return Err(CoreError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("unsupported design text extension for `{}`", path.display()),
        )));
    }

    let meta = std::fs::metadata(&resolved)?;
    if !meta.is_file() {
        return Err(CoreError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("not a regular file: {}", path.display()),
        )));
    }
    if meta.len() > MAX_DESIGN_TEXT_BYTES {
        return Err(CoreError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "design text file exceeds 4 MiB limit ({} bytes): {}",
                meta.len(),
                path.display()
            ),
        )));
    }

    let content = std::fs::read_to_string(&resolved)?;
    if content.len() as u64 > MAX_DESIGN_TEXT_BYTES {
        return Err(CoreError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "design text file exceeds 4 MiB limit ({} bytes): {}",
                content.len(),
                path.display()
            ),
        )));
    }
    Ok(content)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::contract::DocumentEngine;
    use crate::fig_engine::FigDocumentEngine;
    use crate::patch::{PatchOp, RgbaColor};

    fn must<T, E: std::fmt::Debug>(res: Result<T, E>) -> T {
        match res {
            Ok(val) => val,
            Err(err) => panic!("unexpected error: {err:?}"),
        }
    }

    fn workspace_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    struct TempDirGuard {
        path: PathBuf,
    }

    impl TempDirGuard {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!("open-pencil-core-semantic-{label}"));
            let _ = std::fs::remove_dir_all(&path);
            must(std::fs::create_dir_all(&path));
            Self { path }
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn extracts_details_components_fonts_and_specs_from_real_fixtures() {
        let engine = FigDocumentEngine::new(must(SafeRoot::new(&workspace_root())));

        let slots = Path::new("verify/fixtures/slots.fig");
        let full_details = must(engine.page_details(slots, 0, None));
        assert!(!full_details.is_empty());

        let shallow_details = must(engine.page_details(slots, 0, Some(1)));
        assert!(!shallow_details.is_empty());
        assert!(shallow_details.len() <= full_details.len());
        assert!(shallow_details.iter().all(|node| node.depth <= 1));

        let first = &full_details[0];
        let single = must(engine.node_detail(slots, 0, &first.id));
        assert_eq!(&single, first);
        assert!(matches!(
            engine.node_detail(slots, 0, "9999:9999"),
            Err(CoreError::NotFound(_))
        ));

        let comps = must(engine.components(slots));
        assert!(!comps.is_empty());
        assert!(
            comps.iter().all(|c| c.kind == "SYMBOL"
                || c.kind == "STATE_GROUP"
                || c.kind == "CODE_COMPONENT")
        );

        let _specs = must(engine.specs(slots));

        let circle = Path::new("verify/fixtures/circle-text.fig");
        let circle_details = must(engine.page_details(circle, 0, None));
        assert!(
            circle_details
                .iter()
                .any(|node| node.text.as_ref().is_some_and(|t| !t.characters.is_empty()))
        );
        let fonts = must(engine.fonts(circle));
        assert!(!fonts.is_empty());
        assert!(
            fonts
                .iter()
                .all(|f| f.usage_count > 0 && !f.family.is_empty())
        );
        for pair in fonts.windows(2) {
            assert!(
                pair[0].usage_count > pair[1].usage_count
                    || (pair[0].usage_count == pair[1].usage_count
                        && (pair[0].family.as_str(), pair[0].style.as_str())
                            <= (pair[1].family.as_str(), pair[1].style.as_str()))
            );
        }
    }

    #[test]
    fn resolves_variables_and_bindings_on_override_fixture() {
        let engine = FigDocumentEngine::new(must(SafeRoot::new(&workspace_root())));
        let fixture = Path::new("verify/fixtures/variable-override-precedence.fig");

        let default_report = must(engine.resolved_variables(fixture, None));
        assert!(!default_report.collections.is_empty());
        assert!(!default_report.variables.is_empty());
        assert!(
            default_report
                .variables
                .iter()
                .any(|v| v.resolved.is_some())
        );

        if let Some(multi) = default_report
            .collections
            .iter()
            .find(|c| c.modes.len() > 1)
        {
            let alt_mode = &multi.modes[1];
            let by_name = must(engine.resolved_variables(fixture, Some(&alt_mode.name)));
            let by_id = must(engine.resolved_variables(fixture, Some(&alt_mode.id)));
            assert_eq!(by_name.variables, by_id.variables);
            assert!(
                by_id
                    .variables
                    .iter()
                    .filter(|v| v.collection_id == multi.id)
                    .all(|v| v.mode_id == alt_mode.id)
            );
        }

        let page0_bindings = must(engine.bindings(fixture, Some(0)));
        let all_bindings = must(engine.bindings(fixture, None));
        assert!(!all_bindings.is_empty());
        assert!(all_bindings.len() >= page0_bindings.len());
        assert!(
            all_bindings
                .iter()
                .all(|b| !b.field.is_empty() && !b.variable_id.is_empty())
        );
    }

    #[test]
    fn diffs_nodes_deterministically_and_enforces_safe_root() {
        let temp = TempDirGuard::new("diff-nodes");
        let root_dir = temp.path.join("ws");
        let outside_dir = temp.path.join("outside");
        must(std::fs::create_dir_all(&root_dir));
        must(std::fs::create_dir_all(&outside_dir));

        let src_fixture = workspace_root().join("verify/fixtures/slots.fig");
        let before_path = root_dir.join("before.fig");
        let after_path = root_dir.join("after.fig");
        must(std::fs::copy(&src_fixture, &before_path));
        must(std::fs::copy(&src_fixture, outside_dir.join("secret.fig")));

        let engine = FigDocumentEngine::new(must(SafeRoot::new(&root_dir)));
        let details = must(engine.page_details(Path::new("before.fig"), 0, None));
        let target = details
            .iter()
            .find(|n| n.depth >= 1 && !n.fills.is_empty())
            .or_else(|| details.iter().find(|n| n.depth >= 1))
            .unwrap_or(&details[0]);

        let ops = [
            PatchOp::RenameNode {
                node_id: target.id.clone(),
                name: "Updated Layer Name".to_owned(),
            },
            PatchOp::SetVisible {
                node_id: target.id.clone(),
                visible: !target.visible,
            },
            PatchOp::SetOpacity {
                node_id: target.id.clone(),
                opacity: 0.42,
            },
            PatchOp::SetSolidFill {
                node_id: target.id.clone(),
                color: RgbaColor {
                    r: 0.1,
                    g: 0.2,
                    b: 0.3,
                    a: 1.0,
                },
            },
        ];
        must(engine.patch_file(
            Path::new("before.fig"),
            Some(Path::new("after.fig")),
            &ops,
            false,
        ));
        assert!(after_path.exists());

        let diff = must(engine.diff_nodes(Path::new("before.fig"), Path::new("after.fig"), 0));
        assert!(diff.added.is_empty());
        assert!(diff.removed.is_empty());
        assert!(
            diff.changed
                .iter()
                .any(|d| d.node_id == target.id && d.field == "name")
        );
        assert!(
            diff.changed
                .iter()
                .any(|d| d.node_id == target.id && d.field == "visible")
        );
        assert!(
            diff.changed
                .iter()
                .any(|d| d.node_id == target.id && d.field == "opacity")
        );

        assert!(matches!(
            engine.diff_nodes(
                Path::new("before.fig"),
                Path::new("../outside/secret.fig"),
                0
            ),
            Err(CoreError::PathOutsideRoot(_))
        ));
    }

    #[test]
    fn read_design_text_enforces_allowlist_size_and_safe_root() {
        let temp = TempDirGuard::new("read-text");
        let root_dir = temp.path.join("ws");
        let outside_dir = temp.path.join("outside");
        must(std::fs::create_dir_all(&root_dir));
        must(std::fs::create_dir_all(&outside_dir));

        must(std::fs::write(outside_dir.join("leak.txt"), "secret"));
        for ext in [
            "pen", "drawio", "dio", "mmd", "mermaid", "svg", "json", "md", "txt",
        ] {
            let file_name = format!("sample.{ext}");
            must(std::fs::write(
                root_dir.join(&file_name),
                format!("content-{ext}"),
            ));
        }
        must(std::fs::write(root_dir.join("upper.SVG"), "content-SVG"));
        for bad_ext in ["rs", "toml", "lua", "lock", "fig"] {
            let file_name = format!("blocked.{bad_ext}");
            must(std::fs::write(root_dir.join(&file_name), "forbidden"));
        }
        must(std::fs::write(root_dir.join("noext"), "forbidden"));

        let oversized = vec![b'a'; (MAX_DESIGN_TEXT_BYTES as usize) + 1];
        must(std::fs::write(root_dir.join("huge.txt"), oversized));

        let engine = FigDocumentEngine::new(must(SafeRoot::new(&root_dir)));
        for ext in [
            "pen", "drawio", "dio", "mmd", "mermaid", "svg", "json", "md", "txt",
        ] {
            let text = must(engine.read_design_text(Path::new(&format!("sample.{ext}"))));
            assert_eq!(text, format!("content-{ext}"));
        }
        assert_eq!(
            must(engine.read_design_text(Path::new("upper.SVG"))),
            "content-SVG"
        );

        for bad_ext in ["rs", "toml", "lua", "lock", "fig"] {
            assert!(
                engine
                    .read_design_text(Path::new(&format!("blocked.{bad_ext}")))
                    .is_err()
            );
        }
        assert!(engine.read_design_text(Path::new("noext")).is_err());
        assert!(engine.read_design_text(Path::new("huge.txt")).is_err());
        assert!(matches!(
            engine.read_design_text(Path::new("../outside/leak.txt")),
            Err(CoreError::PathOutsideRoot(_))
        ));
    }

    #[test]
    fn resolves_node_ancestors_and_describe_with_safe_root() {
        let engine = FigDocumentEngine::new(must(SafeRoot::new(&workspace_root())));
        let slots = Path::new("verify/fixtures/slots.fig");
        let tree = must(engine.tree(slots, 0, None));

        // Root page node has no ancestors and its children match depth 1 nodes.
        let root_node = &tree.nodes[0];
        assert!(must(engine.ancestors(slots, 0, &root_node.id)).is_empty());
        let root_desc = must(engine.describe(slots, 0, &root_node.id));
        assert_eq!(root_desc.page_index, 0);
        assert_eq!(root_desc.node.id, root_node.id);
        assert!(root_desc.ancestors.is_empty());
        assert_eq!(root_desc.children.len(), root_node.child_count);

        // A deep node (depth >= 2) has ordered root-to-parent ancestors.
        let deep = tree
            .nodes
            .iter()
            .find(|n| n.depth >= 2)
            .expect("slots.fig has depth >= 2 node");
        let ancestors = must(engine.ancestors(slots, 0, &deep.id));
        assert_eq!(ancestors.len(), deep.depth);
        for (expected_depth, anc) in ancestors.iter().enumerate() {
            assert_eq!(anc.depth, expected_depth);
        }
        assert_eq!(ancestors[0].id, root_node.id);

        let desc = must(engine.describe(slots, 0, &deep.id));
        assert_eq!(desc.node.id, deep.id);
        assert_eq!(desc.ancestors, ancestors);
        assert_eq!(desc.children.len(), deep.child_count);
        assert!(
            desc.children
                .iter()
                .all(|child| child.depth == deep.depth + 1)
        );

        assert!(matches!(
            engine.ancestors(slots, 0, "9999:9999"),
            Err(CoreError::NotFound(_))
        ));
        assert!(matches!(
            engine.describe(slots, 999, &deep.id),
            Err(CoreError::InvalidPage { .. })
        ));
        assert!(matches!(
            engine.ancestors(Path::new("../../outside.fig"), 0, &deep.id),
            Err(CoreError::PathOutsideRoot(_))
        ));
        assert!(matches!(
            engine.describe(Path::new("../../outside.fig"), 0, &deep.id),
            Err(CoreError::PathOutsideRoot(_))
        ));
    }
}
