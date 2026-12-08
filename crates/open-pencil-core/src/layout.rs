use taffy::prelude::{AvailableSpace, TaffyTree};
use taffy::style_helpers::{auto, length};
use taffy::{Display, FlexDirection, NodeId, Position, Size, Style};

use crate::contract::{
    AutoLayoutSummary, ComputedLayoutNode, ComputedLayoutTree, CoreError, NodeDetail,
};
use crate::semantic::extract_page_details;
use open_pencil_fig::Document;

/// Largest viewport edge (in layout units) accepted by [`compute_page_layout`].
const MAX_VIEWPORT_EDGE: f32 = 1.0e6;

/// Computes Flexbox auto-layout boxes for a page using pure-Rust `taffy`.
///
/// Every expanded node of the page is mapped into a `taffy` tree. Frames with an auto-layout
/// stack mode (`HORIZONTAL` / `VERTICAL`) become flex containers using their item spacing and
/// padding, and their children flow inside them. Children of any other node keep their explicit
/// `x` / `y` offsets through absolute positioning. Explicit node sizes are honored as fixed
/// sizes; auto-layout frames without explicit size hug their content. The page root fills the
/// viewport.
///
/// Returned `x` / `y` values are relative to the parent node, matching the `bounds` reported by
/// node details. Nodes are returned in the same depth-first order as the page tree.
///
/// # Errors
///
/// Returns [`CoreError::InvalidPatch`] when the viewport is not finite and positive (or is
/// larger than the supported maximum), [`CoreError::InvalidPage`] when `page_index` does not
/// exist, and [`CoreError::InvalidPatch`] when the node tree cannot be laid out.
pub fn compute_page_layout(
    doc: &Document,
    page_index: usize,
    viewport_width: f32,
    viewport_height: f32,
) -> Result<ComputedLayoutTree, CoreError> {
    validate_viewport(viewport_width, viewport_height)?;
    let details = extract_page_details(doc, page_index, None)?;
    layout_details(&details, page_index, viewport_width, viewport_height)
}

fn validate_viewport(width: f32, height: f32) -> Result<(), CoreError> {
    for (label, value) in [("width", width), ("height", height)] {
        if !value.is_finite() || value <= 0.0 || value > MAX_VIEWPORT_EDGE {
            return Err(CoreError::InvalidPatch(format!(
                "viewport {label} must be finite and within (0, {MAX_VIEWPORT_EDGE}], got {value}"
            )));
        }
    }
    Ok(())
}

fn layout_error(err: impl std::fmt::Display) -> CoreError {
    CoreError::InvalidPatch(format!("layout computation failed: {err}"))
}

/// Narrows a finite, non-negative `f64` to `f32`, treating anything else as absent.
fn sane_length(value: f64) -> Option<f32> {
    if value.is_finite() && value >= 0.0 {
        let narrowed = value as f32;
        narrowed.is_finite().then_some(narrowed)
    } else {
        None
    }
}

/// Narrows a finite `f64` offset to `f32`, falling back to zero.
fn sane_offset(value: f64) -> f32 {
    if value.is_finite() {
        let narrowed = value as f32;
        if narrowed.is_finite() { narrowed } else { 0.0 }
    } else {
        0.0
    }
}

fn flex_direction_of(layout: Option<&AutoLayoutSummary>) -> Option<FlexDirection> {
    match layout?.mode.as_str() {
        "HORIZONTAL" => Some(FlexDirection::Row),
        "VERTICAL" => Some(FlexDirection::Column),
        _ => None,
    }
}

struct Parent {
    depth: usize,
    node: NodeId,
    /// Flex direction when children flow inside this parent, `None` for absolute children.
    flow: Option<FlexDirection>,
}

fn node_style(detail: &NodeDetail, flow_parent: Option<Option<FlexDirection>>) -> Style {
    let mut style = Style::DEFAULT;
    style.flex_grow = 0.0;
    style.flex_shrink = 0.0;
    style.display = if detail.visible {
        Display::Flex
    } else {
        Display::None
    };

    if let Some(bounds) = &detail.bounds {
        if let Some(width) = sane_length(bounds.width) {
            style.size.width = length(width);
        }
        if let Some(height) = sane_length(bounds.height) {
            style.size.height = length(height);
        }
    }

    if let Some(summary) = &detail.layout
        && let Some(direction) = flex_direction_of(Some(summary))
    {
        style.flex_direction = direction;
        let gap = sane_length(summary.item_spacing).unwrap_or(0.0);
        style.gap = Size {
            width: length(gap),
            height: length(gap),
        };
        style.padding.top = length(sane_length(summary.padding_top).unwrap_or(0.0));
        style.padding.right = length(sane_length(summary.padding_right).unwrap_or(0.0));
        style.padding.bottom = length(sane_length(summary.padding_bottom).unwrap_or(0.0));
        style.padding.left = length(sane_length(summary.padding_left).unwrap_or(0.0));
    }

    match flow_parent {
        Some(Some(_)) => style.position = Position::Relative,
        Some(None) => {
            style.position = Position::Absolute;
            let (x, y) = detail
                .bounds
                .as_ref()
                .map_or((0.0, 0.0), |b| (sane_offset(b.x), sane_offset(b.y)));
            style.inset.left = length(x);
            style.inset.top = length(y);
            style.inset.right = auto();
            style.inset.bottom = auto();
        }
        None => {}
    }
    style
}

fn layout_details(
    details: &[NodeDetail],
    page_index: usize,
    viewport_width: f32,
    viewport_height: f32,
) -> Result<ComputedLayoutTree, CoreError> {
    let mut nodes = Vec::new();
    if details.is_empty() {
        return Ok(ComputedLayoutTree {
            page_index,
            viewport_width: f64::from(viewport_width),
            viewport_height: f64::from(viewport_height),
            nodes,
        });
    }

    let mut tree: TaffyTree<()> = TaffyTree::new();
    let mut ids: Vec<NodeId> = Vec::with_capacity(details.len());
    let mut stack: Vec<Parent> = Vec::new();

    for (idx, detail) in details.iter().enumerate() {
        while stack.last().is_some_and(|top| top.depth >= detail.depth) {
            stack.pop();
        }
        let flow_parent = stack.last().map(|parent| parent.flow);
        let node = if idx == 0 {
            let mut style = node_style(detail, None);
            style.size = Size {
                width: length(viewport_width),
                height: length(viewport_height),
            };
            style.display = Display::Flex;
            tree.new_leaf(style).map_err(layout_error)?
        } else {
            let Some(parent) = stack.last() else {
                return Err(CoreError::InvalidPatch(format!(
                    "malformed page tree: node {} at depth {} has no parent",
                    detail.id, detail.depth
                )));
            };
            let node = tree
                .new_leaf(node_style(detail, flow_parent))
                .map_err(layout_error)?;
            tree.add_child(parent.node, node).map_err(layout_error)?;
            node
        };
        ids.push(node);
        stack.push(Parent {
            depth: detail.depth,
            node,
            flow: flex_direction_of(detail.layout.as_ref()),
        });
    }

    let root = ids[0];
    tree.compute_layout(
        root,
        Size {
            width: AvailableSpace::Definite(viewport_width),
            height: AvailableSpace::Definite(viewport_height),
        },
    )
    .map_err(layout_error)?;

    nodes.reserve(details.len());
    for (detail, node) in details.iter().zip(&ids) {
        let computed = tree.layout(*node).map_err(layout_error)?;
        nodes.push(ComputedLayoutNode {
            id: detail.id.clone(),
            name: detail.name.clone(),
            kind: detail.kind.clone(),
            depth: detail.depth,
            x: f64::from(computed.location.x),
            y: f64::from(computed.location.y),
            width: f64::from(computed.size.width),
            height: f64::from(computed.size.height),
        });
    }

    Ok(ComputedLayoutTree {
        page_index,
        viewport_width: f64::from(viewport_width),
        viewport_height: f64::from(viewport_height),
        nodes,
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::contract::NodeBounds;

    use super::*;

    fn detail(
        id: &str,
        depth: usize,
        bounds: Option<(f64, f64, f64, f64)>,
        layout: Option<AutoLayoutSummary>,
    ) -> NodeDetail {
        NodeDetail {
            id: id.to_owned(),
            name: format!("node-{id}"),
            kind: if depth == 0 { "CANVAS" } else { "FRAME" }.to_owned(),
            depth,
            child_count: 0,
            visible: true,
            opacity: 1.0,
            bounds: bounds.map(|(x, y, width, height)| NodeBounds {
                x,
                y,
                width,
                height,
            }),
            corner_radius: None,
            fills: Vec::new(),
            strokes: Vec::new(),
            stroke_weight: None,
            effect_count: 0,
            text: None,
            layout,
            bound_variables: Vec::new(),
        }
    }

    fn stack(
        mode: &str,
        spacing: f64,
        top: f64,
        right: f64,
        bottom: f64,
        left: f64,
    ) -> AutoLayoutSummary {
        AutoLayoutSummary {
            mode: mode.to_owned(),
            item_spacing: spacing,
            padding_top: top,
            padding_right: right,
            padding_bottom: bottom,
            padding_left: left,
        }
    }

    fn run(details: &[NodeDetail]) -> ComputedLayoutTree {
        match layout_details(details, 0, 800.0, 600.0) {
            Ok(tree) => tree,
            Err(err) => panic!("layout failed: {err:?}"),
        }
    }

    fn assert_box(node: &ComputedLayoutNode, x: f64, y: f64, w: f64, h: f64) {
        for (label, actual, expected) in [
            ("x", node.x, x),
            ("y", node.y, y),
            ("width", node.width, w),
            ("height", node.height, h),
        ] {
            assert!(
                (actual - expected).abs() < 1.0e-3,
                "node {} {label}: expected {expected}, got {actual}",
                node.id
            );
        }
    }

    #[test]
    fn horizontal_stack_flows_children_with_spacing_and_padding() {
        let tree = run(&[
            detail("0:1", 0, None, None),
            detail(
                "1:1",
                1,
                Some((10.0, 20.0, 200.0, 100.0)),
                Some(stack("HORIZONTAL", 10.0, 7.0, 3.0, 5.0, 5.0)),
            ),
            detail("1:2", 2, Some((99.0, 99.0, 20.0, 30.0)), None),
            detail("1:3", 2, Some((99.0, 99.0, 40.0, 10.0)), None),
        ]);
        assert_eq!(tree.nodes.len(), 4);
        assert_box(&tree.nodes[0], 0.0, 0.0, 800.0, 600.0);
        assert_box(&tree.nodes[1], 10.0, 20.0, 200.0, 100.0);
        assert_box(&tree.nodes[2], 5.0, 7.0, 20.0, 30.0);
        assert_box(&tree.nodes[3], 35.0, 7.0, 40.0, 10.0);
        assert_eq!(tree.nodes[3].depth, 2);
        assert_eq!(tree.viewport_width, 800.0);
        assert_eq!(tree.viewport_height, 600.0);
    }

    #[test]
    fn vertical_stack_flows_children_downward() {
        let tree = run(&[
            detail("0:1", 0, None, None),
            detail(
                "1:1",
                1,
                Some((0.0, 0.0, 120.0, 200.0)),
                Some(stack("VERTICAL", 8.0, 4.0, 4.0, 4.0, 4.0)),
            ),
            detail("1:2", 2, Some((0.0, 0.0, 50.0, 20.0)), None),
            detail("1:3", 2, Some((0.0, 0.0, 60.0, 30.0)), None),
        ]);
        assert_box(&tree.nodes[2], 4.0, 4.0, 50.0, 20.0);
        assert_box(&tree.nodes[3], 4.0, 32.0, 60.0, 30.0);
    }

    #[test]
    fn auto_layout_frame_without_bounds_hugs_content() {
        let tree = run(&[
            detail("0:1", 0, None, None),
            detail(
                "1:1",
                1,
                Some((0.0, 0.0, f64::NAN, f64::NAN)),
                Some(stack("HORIZONTAL", 10.0, 5.0, 5.0, 5.0, 5.0)),
            ),
            detail("1:2", 2, Some((0.0, 0.0, 20.0, 30.0)), None),
            detail("1:3", 2, Some((0.0, 0.0, 40.0, 10.0)), None),
        ]);
        assert_box(&tree.nodes[1], 0.0, 0.0, 80.0, 40.0);
    }

    #[test]
    fn plain_frames_keep_absolute_offsets_and_nest() {
        let tree = run(&[
            detail("0:1", 0, None, None),
            detail("1:1", 1, Some((15.0, 25.0, 300.0, 200.0)), None),
            detail("1:2", 2, Some((12.0, 14.0, 50.0, 40.0)), None),
            detail(
                "1:3",
                1,
                Some((400.0, 30.0, 100.0, 100.0)),
                Some(stack("NONE", 5.0, 1.0, 1.0, 1.0, 1.0)),
            ),
            detail("1:4", 2, Some((7.0, 9.0, 10.0, 10.0)), None),
        ]);
        assert_box(&tree.nodes[1], 15.0, 25.0, 300.0, 200.0);
        assert_box(&tree.nodes[2], 12.0, 14.0, 50.0, 40.0);
        assert_box(&tree.nodes[3], 400.0, 30.0, 100.0, 100.0);
        assert_box(&tree.nodes[4], 7.0, 9.0, 10.0, 10.0);
    }

    #[test]
    fn hidden_nodes_do_not_take_space_in_stacks() {
        let mut hidden = detail("1:2", 2, Some((0.0, 0.0, 30.0, 30.0)), None);
        hidden.visible = false;
        let tree = run(&[
            detail("0:1", 0, None, None),
            detail(
                "1:1",
                1,
                Some((0.0, 0.0, 200.0, 100.0)),
                Some(stack("HORIZONTAL", 10.0, 0.0, 0.0, 0.0, 0.0)),
            ),
            hidden,
            detail("1:3", 2, Some((0.0, 0.0, 40.0, 10.0)), None),
        ]);
        assert_box(&tree.nodes[2], 0.0, 0.0, 0.0, 0.0);
        assert_box(&tree.nodes[3], 0.0, 0.0, 40.0, 10.0);
    }

    #[test]
    fn empty_page_yields_empty_tree() {
        let tree = run(&[]);
        assert!(tree.nodes.is_empty());
    }

    #[test]
    fn orphan_node_is_rejected() {
        let result = layout_details(
            &[detail("0:1", 0, None, None), detail("0:2", 0, None, None)],
            0,
            100.0,
            100.0,
        );
        assert!(matches!(result, Err(CoreError::InvalidPatch(_))));
    }

    #[test]
    fn rejects_invalid_viewports() {
        for (w, h) in [
            (0.0, 100.0),
            (100.0, 0.0),
            (-1.0, 100.0),
            (100.0, -5.0),
            (f32::NAN, 100.0),
            (100.0, f32::INFINITY),
            (f32::INFINITY, f32::INFINITY),
            (MAX_VIEWPORT_EDGE * 2.0, 100.0),
        ] {
            assert!(
                matches!(validate_viewport(w, h), Err(CoreError::InvalidPatch(_))),
                "viewport {w}x{h} must be rejected"
            );
        }
        assert!(validate_viewport(1.0, 1.0).is_ok());
    }

    fn fixture_doc(name: &str) -> Document {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../verify/fixtures")
            .join(name);
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(err) => panic!("read fixture {}: {err}", path.display()),
        };
        match Document::open(&bytes) {
            Ok(doc) => doc,
            Err(err) => panic!("open fixture {}: {err:?}", path.display()),
        }
    }

    #[test]
    fn computes_layout_for_real_fixture_page() {
        let doc = fixture_doc("slots.fig");
        let tree = match compute_page_layout(&doc, 0, 1280.0, 720.0) {
            Ok(tree) => tree,
            Err(err) => panic!("layout failed: {err:?}"),
        };
        let details = match extract_page_details(&doc, 0, None) {
            Ok(details) => details,
            Err(err) => panic!("details failed: {err:?}"),
        };
        assert!(!tree.nodes.is_empty());
        assert_eq!(tree.nodes.len(), details.len());
        assert_eq!(tree.page_index, 0);
        assert_eq!(tree.nodes[0].depth, 0);
        assert_box(&tree.nodes[0], 0.0, 0.0, 1280.0, 720.0);
        assert!(
            tree.nodes
                .iter()
                .all(|n| n.x.is_finite() && n.y.is_finite() && n.width >= 0.0 && n.height >= 0.0)
        );
    }

    #[test]
    fn rejects_unknown_page_and_bad_viewport_on_real_fixture() {
        let doc = fixture_doc("slots.fig");
        assert!(matches!(
            compute_page_layout(&doc, 9999, 100.0, 100.0),
            Err(CoreError::InvalidPage { index: 9999, .. })
        ));
        assert!(matches!(
            compute_page_layout(&doc, 0, f32::NAN, 100.0),
            Err(CoreError::InvalidPatch(_))
        ));
    }
}
