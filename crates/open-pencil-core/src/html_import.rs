//! HTML + CSS import: headless layout via `meari` converted into `.fig` structural ops.
//!
//! The module is split into pure conversion helpers (`snapshot_to_create_specs`,
//! `snapshot_to_import_nodes`) that never touch the file system, and the
//! `import_html_document` entry point that wires them to the `.fig` writer.
//!
//! Coordinate convention: root-level nodes use viewport coordinates, every nested node
//! uses coordinates relative to its emitted parent (the convention of `.fig` children).
//!
//! Layout hints: `layout_mode` is `HORIZONTAL` or `VERTICAL` for `display: flex` containers,
//! `item_spacing` is the gap along the main axis, and `padding` is only emitted for flex
//! containers because plain frames have no auto-layout padding in `.fig`.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use blitz_dom::{ComputedNodeSnapshot, ComputedTreeSnapshot};
use blitz_html::headless_computed_tree;

use crate::contract::{
    CoreError, CreateNodeSpec, HtmlImportOptions, HtmlImportReport, StructuralOp,
};
use crate::patch::RgbaColor;
use crate::safe_root::SafeRoot;

/// Largest accepted viewport edge in CSS pixels.
pub const MAX_VIEWPORT_DIMENSION: u32 = 4096;
/// Largest number of nodes emitted by one import.
pub const MAX_IMPORT_NODES: usize = 4096;
/// Prefix of the temporary parent references produced by `snapshot_to_create_specs`.
pub const TEMP_PARENT_PREFIX: &str = "html-import:";

const DEFAULT_PAGE_NAME: &str = "HTML Import";
const MAX_NAME_CHARS: usize = 40;
const MAX_SCALE: f32 = 8.0;
const NON_VISUAL_TAGS: &[&str] = &[
    "head", "script", "style", "title", "meta", "link", "noscript", "template", "base",
];

/// One converted node together with its position inside the emitted tree.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportNode {
    /// Structural spec; `parent_id` is `None` until the writer assigns real ids.
    pub spec: CreateNodeSpec,
    /// Index of the emitted parent inside the same vector, `None` for root-level nodes.
    pub parent: Option<usize>,
    /// Number of emitted ancestors.
    pub depth: usize,
}

/// Viewport parameters after bounding.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BoundedViewport {
    pub width: u32,
    pub height: u32,
    pub scale: f32,
}

/// Clamps the requested viewport into `1..=MAX_VIEWPORT_DIMENSION` and sanitizes the scale.
#[must_use]
pub fn bound_viewport(options: &HtmlImportOptions) -> (BoundedViewport, Vec<String>) {
    let mut warnings = Vec::new();
    let width = options.viewport_width.clamp(1, MAX_VIEWPORT_DIMENSION);
    let height = options.viewport_height.clamp(1, MAX_VIEWPORT_DIMENSION);
    if width != options.viewport_width || height != options.viewport_height {
        warnings.push(format!(
            "viewport {}x{} clamped to {width}x{height} (allowed range 1..={MAX_VIEWPORT_DIMENSION})",
            options.viewport_width, options.viewport_height
        ));
    }
    let scale = if options.scale.is_finite() && options.scale > 0.0 {
        options.scale.min(MAX_SCALE)
    } else {
        warnings.push(format!("invalid scale {} replaced by 1.0", options.scale));
        1.0
    };
    (
        BoundedViewport {
            width,
            height,
            scale,
        },
        warnings,
    )
}

/// Converts a computed snapshot into specs with temporary parent references.
///
/// Specs are in depth-first pre-order, so a parent always precedes its children.
/// `parent_id` is `Some("html-import:<index>")` where `<index>` is the position of the parent
/// spec in the returned vector, and `None` for root-level nodes.
#[must_use]
pub fn snapshot_to_create_specs(
    snapshot: &ComputedTreeSnapshot,
) -> (Vec<CreateNodeSpec>, Vec<String>) {
    snapshot_to_create_specs_with_limit(snapshot, MAX_IMPORT_NODES)
}

/// Same as `snapshot_to_create_specs` with an explicit node cap.
#[must_use]
pub fn snapshot_to_create_specs_with_limit(
    snapshot: &ComputedTreeSnapshot,
    max_nodes: usize,
) -> (Vec<CreateNodeSpec>, Vec<String>) {
    let (nodes, warnings) = snapshot_to_import_nodes(snapshot, max_nodes);
    let specs = nodes
        .into_iter()
        .map(|node| {
            let mut spec = node.spec;
            spec.parent_id = node
                .parent
                .map(|index| format!("{TEMP_PARENT_PREFIX}{index}"));
            spec
        })
        .collect();
    (specs, warnings)
}

#[derive(Default)]
struct Approximations {
    non_uniform_radius: usize,
    non_uniform_padding: usize,
    grid_containers: usize,
    mixed_text: usize,
}

struct Frame<'a> {
    node: &'a ComputedNodeSnapshot,
    parent: Option<usize>,
    parent_node: Option<&'a ComputedNodeSnapshot>,
    depth: usize,
}

/// Converts a computed snapshot into depth-ordered import nodes capped at `max_nodes`.
#[must_use]
pub fn snapshot_to_import_nodes(
    snapshot: &ComputedTreeSnapshot,
    max_nodes: usize,
) -> (Vec<ImportNode>, Vec<String>) {
    let mut warnings = Vec::new();
    let mut approx = Approximations::default();
    let mut out: Vec<ImportNode> = Vec::new();
    let mut truncated = false;

    let index: HashMap<u64, &ComputedNodeSnapshot> = snapshot
        .nodes
        .iter()
        .map(|node| (node.node_id, node))
        .collect();

    let Some(root) = index.get(&snapshot.root_node_id).copied() else {
        if !snapshot.nodes.is_empty() {
            warnings.push("snapshot root node is missing; nothing imported".to_owned());
        }
        warnings.push("no visible elements found in the HTML document".to_owned());
        return (out, warnings);
    };

    let mut visited = HashSet::new();
    let mut stack = vec![Frame {
        node: root,
        parent: None,
        parent_node: None,
        depth: 0,
    }];

    while let Some(frame) = stack.pop() {
        if !visited.insert(frame.node.node_id) {
            continue;
        }
        let node = frame.node;
        let mut emitted_index = None;
        let mut descend = true;

        if let Some(text) = node.text.as_deref() {
            descend = false;
            if let Some(content) = collapse_whitespace(text) {
                if out.len() >= max_nodes {
                    truncated = true;
                    continue;
                }
                let spec = if let Some(parent_node) = frame.parent_node {
                    let has_element_sibling = parent_node.children.iter().any(|child_id| {
                        index.get(child_id).is_some_and(|child| child.tag.is_some())
                    });
                    if has_element_sibling {
                        approx.mixed_text += 1;
                    }
                    text_spec(&content, parent_node)
                } else {
                    text_spec_without_parent(&content)
                };
                out.push(ImportNode {
                    spec,
                    parent: frame.parent,
                    depth: frame.depth,
                });
            }
        } else if let Some(tag) = node.tag.as_deref() {
            if is_non_visual(tag, node) {
                descend = false;
            } else if out.len() >= max_nodes {
                truncated = true;
                descend = false;
            } else {
                let spec = element_spec(node, frame.parent_node, &mut approx);
                emitted_index = Some(out.len());
                out.push(ImportNode {
                    spec,
                    parent: frame.parent,
                    depth: frame.depth,
                });
            }
        }
        // Nodes with neither tag nor text (document, comments) are transparent containers.

        if descend {
            let (child_parent, child_parent_node, child_depth) = match emitted_index {
                Some(position) => (Some(position), Some(node), frame.depth + 1),
                None => (frame.parent, frame.parent_node, frame.depth),
            };
            for child_id in node.children.iter().rev() {
                if let Some(child) = index.get(child_id).copied() {
                    stack.push(Frame {
                        node: child,
                        parent: child_parent,
                        parent_node: child_parent_node,
                        depth: child_depth,
                    });
                }
            }
        }
    }

    push_summary_warnings(&mut warnings, &approx, truncated, max_nodes, out.is_empty());
    (out, warnings)
}

fn push_summary_warnings(
    warnings: &mut Vec<String>,
    approx: &Approximations,
    truncated: bool,
    max_nodes: usize,
    empty: bool,
) {
    if truncated {
        warnings.push(format!(
            "node count capped at {max_nodes}; remaining nodes were not imported"
        ));
    }
    if approx.non_uniform_radius > 0 {
        warnings.push(format!(
            "{} node(s) with non-uniform border-radius approximated by the largest corner",
            approx.non_uniform_radius
        ));
    }
    if approx.non_uniform_padding > 0 {
        warnings.push(format!(
            "{} flex container(s) with non-uniform padding approximated by the largest side",
            approx.non_uniform_padding
        ));
    }
    if approx.grid_containers > 0 {
        warnings.push(format!(
            "{} grid container(s) imported without auto-layout (absolute child boxes kept)",
            approx.grid_containers
        ));
    }
    if approx.mixed_text > 0 {
        warnings.push(format!(
            "{} text run(s) share a parent with elements and use the parent content box",
            approx.mixed_text
        ));
    }
    if empty {
        warnings.push("no visible elements found in the HTML document".to_owned());
    }
}

fn is_non_visual(tag: &str, node: &ComputedNodeSnapshot) -> bool {
    NON_VISUAL_TAGS.contains(&tag.to_ascii_lowercase().as_str())
        || node
            .flex_grid
            .as_ref()
            .is_some_and(|flex| flex.display.trim() == "none")
}

fn collapse_whitespace(text: &str) -> Option<String> {
    let mut parts = text.split_whitespace();
    let first = parts.next()?;
    let mut joined = first.to_owned();
    for part in parts {
        joined.push(' ');
        joined.push_str(part);
    }
    Some(joined)
}

fn finite(value: f32) -> f64 {
    if value.is_finite() {
        f64::from(value)
    } else {
        0.0
    }
}

fn convert_color(color: &blitz_dom::RgbaColor) -> RgbaColor {
    let channel = |value: f32| {
        if value.is_finite() {
            value.clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    RgbaColor {
        r: channel(color.r),
        g: channel(color.g),
        b: channel(color.b),
        a: channel(color.a),
    }
}

fn element_name(node: &ComputedNodeSnapshot) -> String {
    let mut name = node.tag.clone().unwrap_or_else(|| "node".to_owned());
    if let Some(id) = node.id_attr.as_deref().filter(|id| !id.is_empty()) {
        name.push('#');
        name.push_str(id);
    }
    if let Some(class) = node.classes.first() {
        name.push('.');
        name.push_str(class);
    }
    name
}

/// Returns the largest finite value and whether all four values are equal.
fn uniform_or_max(values: [f32; 4]) -> (f64, bool) {
    let max = values
        .iter()
        .copied()
        .filter(|value| value.is_finite())
        .fold(0.0_f32, f32::max);
    let uniform = values
        .iter()
        .all(|value| (value - values[0]).abs() <= f32::EPSILON);
    (f64::from(max), uniform)
}

fn element_spec(
    node: &ComputedNodeSnapshot,
    parent: Option<&ComputedNodeSnapshot>,
    approx: &mut Approximations,
) -> CreateNodeSpec {
    let (origin_x, origin_y) = parent.map_or((0.0, 0.0), |p| (p.bounds.x, p.bounds.y));
    let mut spec = CreateNodeSpec {
        kind: "FRAME".to_owned(),
        name: element_name(node),
        x: Some(finite(node.bounds.x - origin_x)),
        y: Some(finite(node.bounds.y - origin_y)),
        width: Some(finite(node.bounds.width).max(0.0)),
        height: Some(finite(node.bounds.height).max(0.0)),
        ..CreateNodeSpec::default()
    };

    let radii = node.border_radius;
    let (radius, uniform) = uniform_or_max([
        radii.top_left,
        radii.top_right,
        radii.bottom_right,
        radii.bottom_left,
    ]);
    if radius > 0.0 {
        spec.corner_radius = Some(radius);
        if !uniform {
            approx.non_uniform_radius += 1;
        }
    }

    spec.fill = node
        .background_color
        .as_ref()
        .map(convert_color)
        .filter(|color| color.a > 0.0);

    if let Some(flex) = node.flex_grid.as_ref() {
        let display = flex.display.trim();
        if display.contains("flex") {
            let direction = flex.flex_direction.as_deref().unwrap_or("row").trim();
            let vertical = direction.starts_with("column");
            spec.layout_mode = Some(if vertical { "VERTICAL" } else { "HORIZONTAL" }.to_owned());
            let gap = if vertical {
                flex.row_gap
            } else {
                flex.column_gap
            };
            spec.item_spacing = gap.map(finite).filter(|gap| *gap > 0.0);
            let pad = node.padding;
            let (padding, uniform) = uniform_or_max([pad.top, pad.right, pad.bottom, pad.left]);
            if padding > 0.0 {
                spec.padding = Some(padding);
                if !uniform {
                    approx.non_uniform_padding += 1;
                }
            }
        } else if display.contains("grid") {
            approx.grid_containers += 1;
        }
    }
    spec
}

fn text_spec_without_parent(content: &str) -> CreateNodeSpec {
    CreateNodeSpec {
        kind: "TEXT".to_owned(),
        name: content.chars().take(MAX_NAME_CHARS).collect(),
        text: Some(content.to_owned()),
        ..CreateNodeSpec::default()
    }
}

fn text_spec(content: &str, parent: &ComputedNodeSnapshot) -> CreateNodeSpec {
    let content_box = if parent.content_box.width > 0.0 && parent.content_box.height > 0.0 {
        parent.content_box
    } else {
        parent.bounds
    };
    let mut spec = text_spec_without_parent(content);
    spec.x = Some(finite(content_box.x - parent.bounds.x));
    spec.y = Some(finite(content_box.y - parent.bounds.y));
    spec.width = Some(finite(content_box.width).max(0.0));
    spec.height = Some(finite(content_box.height).max(0.0));
    if let Some(typography) = parent.typography.as_ref() {
        if typography.font_size.is_finite() && typography.font_size > 0.0 {
            spec.font_size = Some(f64::from(typography.font_size));
        }
        spec.fill = typography.color.as_ref().map(convert_color);
    }
    spec
}

/// Computes headless layout from HTML+CSS via `meari` and writes a `.fig` document.
///
/// The output path is validated by `SafeRoot` before any layout work. Nodes are created in
/// one writer call per tree depth so that each batch can reference the real node ids returned
/// for the previous depth as `parent_id`.
pub fn import_html_document(
    safe_root: &SafeRoot,
    html: &str,
    output_path: &Path,
    options: &HtmlImportOptions,
) -> Result<HtmlImportReport, CoreError> {
    let resolved = safe_root.resolve(output_path)?;
    let (viewport, mut warnings) = bound_viewport(options);
    let snapshot = headless_computed_tree(
        html,
        options.base_css.as_deref(),
        viewport.width,
        viewport.height,
        viewport.scale,
    );
    let (nodes, conversion_warnings) = snapshot_to_import_nodes(&snapshot, MAX_IMPORT_NODES);
    warnings.extend(conversion_warnings);

    let page_name = options
        .page_name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_PAGE_NAME.to_owned());
    crate::writer::create_blank_fig(safe_root, output_path, Some(&page_name))?;

    let created_nodes = write_nodes(safe_root, output_path, &nodes)?;
    Ok(HtmlImportReport {
        output_path: resolved.display().to_string(),
        page_name,
        created_nodes,
        warnings,
    })
}

fn write_nodes(
    safe_root: &SafeRoot,
    output_path: &Path,
    nodes: &[ImportNode],
) -> Result<usize, CoreError> {
    let mut real_ids: Vec<Option<String>> = vec![None; nodes.len()];
    let max_depth = nodes.iter().map(|node| node.depth).max().unwrap_or(0);
    let mut created = 0;

    for depth in 0..=max_depth {
        let batch: Vec<usize> = nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.depth == depth)
            .map(|(position, _)| position)
            .collect();
        if batch.is_empty() {
            continue;
        }
        let ops: Vec<StructuralOp> = batch
            .iter()
            .filter_map(|position| nodes.get(*position))
            .map(|node| {
                let mut spec = node.spec.clone();
                spec.parent_id = node
                    .parent
                    .and_then(|parent| real_ids.get(parent).cloned().flatten());
                StructuralOp::CreateNode { spec }
            })
            .collect();
        let report = crate::writer::mutate_fig_file(safe_root, output_path, &ops, false)?;
        if report.created_node_ids.len() != ops.len() {
            return Err(CoreError::InvalidPatch(format!(
                "writer returned {} created ids for {} create ops at depth {depth}",
                report.created_node_ids.len(),
                ops.len()
            )));
        }
        for (position, id) in batch.iter().zip(report.created_node_ids) {
            if let Some(slot) = real_ids.get_mut(*position) {
                *slot = Some(id);
            }
        }
        created += ops.len();
    }
    Ok(created)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn specs_for(html: &str) -> (Vec<CreateNodeSpec>, Vec<String>) {
        let snapshot = headless_computed_tree(html, None, 400, 300, 1.0);
        snapshot_to_create_specs(&snapshot)
    }

    fn find<'a>(specs: &'a [CreateNodeSpec], name: &str) -> Option<&'a CreateNodeSpec> {
        specs.iter().find(|spec| spec.name == name)
    }

    const CARD: &str = r#"<html><body style="margin:0">
        <div id="card" style="display:flex;flex-direction:column;gap:12px;padding:8px;
            background-color:#ff0000;border-radius:6px;width:200px;height:100px">
          <p id="title" style="font-size:20px;margin:0;color:rgb(0,0,255)">Hello   world</p>
        </div></body></html>"#;

    #[test]
    fn converts_flex_background_radius_and_text() {
        let (specs, _warnings) = specs_for(CARD);
        let card = find(&specs, "div#card");
        assert!(card.is_some(), "card frame missing: {specs:?}");
        let Some(card) = card else { return };
        assert_eq!(card.kind, "FRAME");
        // Default content-box sizing: 200px content + 2 * 8px padding.
        assert_eq!(card.width, Some(216.0));
        assert_eq!(card.height, Some(116.0));
        assert_eq!(card.corner_radius, Some(6.0));
        assert_eq!(card.layout_mode.as_deref(), Some("VERTICAL"));
        assert_eq!(card.item_spacing, Some(12.0));
        assert_eq!(card.padding, Some(8.0));
        assert!(
            card.fill
                .is_some_and(|c| (c.r - 1.0).abs() < 1e-3 && c.g < 1e-3 && c.b < 1e-3)
        );

        let text = specs.iter().find(|spec| spec.kind == "TEXT");
        assert!(text.is_some(), "text node missing: {specs:?}");
        let Some(text) = text else { return };
        assert_eq!(text.text.as_deref(), Some("Hello world"));
        assert_eq!(text.font_size, Some(20.0));
        assert!(text.fill.is_some_and(|c| c.b > 0.99 && c.r < 1e-3));
    }

    #[test]
    fn preserves_hierarchy_with_relative_coordinates() {
        let (specs, _warnings) = specs_for(CARD);
        for (position, spec) in specs.iter().enumerate() {
            if let Some(parent) = &spec.parent_id {
                let index = parent
                    .strip_prefix(TEMP_PARENT_PREFIX)
                    .and_then(|raw| raw.parse::<usize>().ok());
                assert!(index.is_some_and(|parent_index| parent_index < position));
            }
        }
        let card_index = specs.iter().position(|spec| spec.name == "div#card");
        let title = find(&specs, "p#title");
        assert!(card_index.is_some() && title.is_some());
        let Some(title) = title else { return };
        assert_eq!(
            title.parent_id,
            card_index.map(|index| format!("{TEMP_PARENT_PREFIX}{index}"))
        );
        // Padding of 8px offsets the paragraph inside the card.
        assert_eq!(title.x, Some(8.0));
        assert_eq!(title.y, Some(8.0));
    }

    #[test]
    fn row_flex_uses_column_gap_and_horizontal_mode() {
        let (specs, _warnings) = specs_for(
            r#"<body style="margin:0"><div id="r" style="display:flex;gap:5px"><div style="width:10px;height:10px"></div></div></body>"#,
        );
        let row = find(&specs, "div#r");
        assert_eq!(
            row.and_then(|spec| spec.layout_mode.as_deref()),
            Some("HORIZONTAL")
        );
        assert_eq!(row.and_then(|spec| spec.item_spacing), Some(5.0));
    }

    #[test]
    fn skips_non_visual_elements() {
        let (specs, _warnings) = specs_for(
            "<html><head><title>t</title><style>p{color:red}</style></head><body><p>hi</p></body></html>",
        );
        assert!(specs.iter().all(|spec| spec.name != "head"));
        assert!(specs.iter().all(|spec| spec.name != "title"));
        assert!(specs.iter().all(|spec| spec.name != "style"));
        assert!(specs.iter().any(|spec| spec.text.as_deref() == Some("hi")));
    }

    #[test]
    fn display_none_subtree_is_skipped() {
        let (specs, _warnings) =
            specs_for(r#"<body><div id="gone" style="display:none"><p>secret</p></div></body>"#);
        assert!(find(&specs, "div#gone").is_none());
        assert!(
            specs
                .iter()
                .all(|spec| spec.text.as_deref() != Some("secret"))
        );
    }

    #[test]
    fn empty_input_yields_warning_not_panic() {
        let (specs, _warnings) = specs_for("");
        assert!(specs.iter().all(|spec| spec.kind != "TEXT"));
        let (empty, warnings) = snapshot_to_create_specs(&ComputedTreeSnapshot::default());
        assert!(empty.is_empty());
        assert!(warnings.iter().any(|w| w.contains("no visible elements")));
    }

    #[test]
    fn node_cap_truncates_with_warning() {
        let body = "<div style=\"height:5px\"></div>".repeat(20);
        let html = format!("<body style=\"margin:0\">{body}</body>");
        let snapshot = headless_computed_tree(&html, None, 200, 200, 1.0);
        let (specs, warnings) = snapshot_to_create_specs_with_limit(&snapshot, 5);
        assert_eq!(specs.len(), 5);
        assert!(warnings.iter().any(|w| w.contains("capped at 5")));
        let (all, all_warnings) = snapshot_to_create_specs(&snapshot);
        assert!(all.len() > 20);
        assert!(all_warnings.iter().all(|w| !w.contains("capped")));
    }

    #[test]
    fn viewport_is_bounded() {
        let options = HtmlImportOptions {
            viewport_width: 100_000,
            viewport_height: 0,
            scale: f32::NAN,
            ..HtmlImportOptions::default()
        };
        let (viewport, warnings) = bound_viewport(&options);
        assert_eq!(viewport.width, MAX_VIEWPORT_DIMENSION);
        assert_eq!(viewport.height, 1);
        assert!((viewport.scale - 1.0).abs() < f32::EPSILON);
        assert_eq!(warnings.len(), 2);
        let (default_viewport, default_warnings) = bound_viewport(&HtmlImportOptions::default());
        assert_eq!(default_viewport.width, 1440);
        assert!(default_warnings.is_empty());
    }

    #[test]
    fn non_uniform_radius_and_padding_warn() {
        let (specs, warnings) = specs_for(
            r#"<body style="margin:0"><div id="n" style="display:flex;padding:1px 6px;border-radius:2px 8px;width:50px;height:50px"><i>x</i></div></body>"#,
        );
        let node = find(&specs, "div#n");
        assert_eq!(node.and_then(|spec| spec.corner_radius), Some(8.0));
        assert_eq!(node.and_then(|spec| spec.padding), Some(6.0));
        assert!(warnings.iter().any(|w| w.contains("border-radius")));
        assert!(warnings.iter().any(|w| w.contains("padding")));
    }

    #[test]
    fn transparent_background_has_no_fill() {
        let (specs, _warnings) = specs_for(
            r#"<body style="margin:0"><div id="t" style="width:10px;height:10px;background-color:rgba(10,20,30,0)"></div><div id="h" style="width:10px;height:10px;background-color:rgba(255,255,255,0.5)"></div></body>"#,
        );
        assert!(find(&specs, "div#t").is_some_and(|spec| spec.fill.is_none()));
        assert!(
            find(&specs, "div#h")
                .and_then(|spec| spec.fill)
                .is_some_and(|c| (c.a - 0.5).abs() < 0.01)
        );
    }

    #[test]
    fn rejects_path_traversal_before_layout() {
        let dir = std::env::temp_dir().join(format!("op-html-import-{}", std::process::id()));
        assert!(std::fs::create_dir_all(&dir).is_ok());
        let root = SafeRoot::new(&dir);
        assert!(root.is_ok());
        let Ok(root) = root else { return };
        let result = import_html_document(
            &root,
            "<p>x</p>",
            Path::new("../../../../../../../escape.fig"),
            &HtmlImportOptions::default(),
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert!(matches!(result, Err(CoreError::PathOutsideRoot(_))));
    }
}
