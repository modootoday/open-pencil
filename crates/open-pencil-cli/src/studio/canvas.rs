//! Canvas painter and deterministic offscreen CPU rasterization.
//!
//! [`paint_canvas`] draws the design surface (grid, artboards, shapes, text placeholders and
//! selection overlays) into any `anyrender::PaintScene`. It runs either as a
//! `blitz_paint::CustomPaintCallback` inside the HTML chrome, or directly into a
//! `anyrender::Scene`. Both paths rasterize through `anyrender_vello_cpu` so frames are
//! reproducible on CI without a display server.

use std::sync::Arc;

use anyrender::{ImageRenderer as _, PaintScene};
use blitz_dom::DocumentConfig;
use blitz_html::HtmlDocument;
use blitz_paint::custom_paint::{kurbo, peniko};
use blitz_paint::{
    CustomPaintCallback, CustomPaintCommand, CustomPaintRegistry,
    paint_scene_checked_with_custom_surfaces,
};
use kurbo::{Affine, Ellipse, Line, Rect as KRect, RoundedRect, Stroke};
use peniko::{Color, Fill};

use crate::error::CliError;

use super::state::{Rect, StudioState, channel_to_u8};
use super::ui::{ChromeLayout, StudioUi};

/// Element id of the canvas host element in the TSX workspace.
pub const CANVAS_ELEMENT_ID: &str = "op-canvas";
/// Custom paint surface id used for the canvas.
pub const CANVAS_SURFACE_ID: u64 = 1;

const BACKGROUND: [u8; 4] = [0x1e, 0x1e, 0x1e, 0xff];
const GRID_MINOR: [u8; 4] = [0xff, 0xff, 0xff, 0x0d];
const GRID_MAJOR: [u8; 4] = [0xff, 0xff, 0xff, 0x1a];
const ACCENT: [u8; 4] = [0x0d, 0x99, 0xff, 0xff];
const ARTBOARD_SHADOW: [u8; 4] = [0x00, 0x00, 0x00, 0x66];
const MIN_GRID_PIXELS: f64 = 12.0;
const HANDLE_SIZE: f64 = 7.0;

/// Shape class of a painted node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeKind {
    /// Frame or group-like container (rounded rectangle).
    Frame,
    /// Plain rectangle.
    Rectangle,
    /// Ellipse.
    Ellipse,
    /// Text rendered as placeholder bars.
    Text,
}

/// Immutable paint snapshot of one node.
#[derive(Debug, Clone, PartialEq)]
pub struct PaintNode {
    /// Absolute world-space bounds.
    pub bounds: Rect,
    /// Shape class.
    pub kind: ShapeKind,
    /// Corner radius in world units.
    pub radius: f64,
    /// First visible solid fill (RGBA8) with node and paint opacity applied to alpha.
    pub fill: Option<[u8; 4]>,
    /// First visible stroke (RGBA8) and weight in world units.
    pub stroke: Option<([u8; 4], f64)>,
    /// Number of characters of the text content (drives placeholder line count).
    pub text_len: usize,
    /// True for top-level artboards (frames directly under the page).
    pub artboard: bool,
    /// Length of the node name (drives the artboard title placeholder).
    pub name_len: usize,
}

/// Immutable snapshot of everything the canvas painter needs.
#[derive(Debug, Clone, PartialEq)]
pub struct CanvasModel {
    /// Paintable nodes in paint order.
    pub nodes: Vec<PaintNode>,
    /// Zoom factor.
    pub zoom: f64,
    /// Screen offset of the world origin.
    pub pan: (f64, f64),
    /// Selection overlay in screen space.
    pub selection: Option<Rect>,
    /// Hover outline in screen space.
    pub hover: Option<Rect>,
}

impl CanvasModel {
    /// Snapshots the paint-relevant parts of `state`.
    #[must_use]
    pub fn from_state(state: &StudioState) -> Self {
        let mut nodes = Vec::new();
        if let Some(page) = state.current_page() {
            for node in &page.nodes {
                let Some(bounds) = node.abs else { continue };
                if node.is_page_root() || !node.effective_visible {
                    continue;
                }
                let detail = &node.detail;
                let kind = match detail.kind.as_str() {
                    "ELLIPSE" => ShapeKind::Ellipse,
                    "TEXT" => ShapeKind::Text,
                    "RECTANGLE" | "ROUNDED_RECTANGLE" | "LINE" | "VECTOR" => ShapeKind::Rectangle,
                    _ => ShapeKind::Frame,
                };
                let paint_color = |paint: &open_pencil_core::PaintSummary| {
                    paint.color.map(|color| {
                        let alpha = f64::from(color.a) * paint.opacity * detail.opacity;
                        [
                            channel_to_u8(color.r),
                            channel_to_u8(color.g),
                            channel_to_u8(color.b),
                            // Alpha is clamped to 0..=1 before scaling, so the cast is exact.
                            alpha_to_u8(alpha),
                        ]
                    })
                };
                let fill = detail
                    .fills
                    .iter()
                    .find(|paint| paint.visible)
                    .and_then(paint_color);
                let stroke = detail
                    .strokes
                    .iter()
                    .find(|paint| paint.visible)
                    .and_then(paint_color)
                    .map(|color| (color, detail.stroke_weight.unwrap_or(1.0).max(0.0)));
                let artboard = detail.kind == "FRAME"
                    && node
                        .parent
                        .and_then(|index| page.nodes.get(index))
                        .is_some_and(super::state::StudioNode::is_page_root);
                nodes.push(PaintNode {
                    bounds,
                    kind,
                    radius: detail.corner_radius.unwrap_or(0.0).max(0.0),
                    fill,
                    stroke,
                    text_len: detail
                        .text
                        .as_ref()
                        .map_or(0, |t| t.characters.chars().count()),
                    artboard,
                    name_len: detail.name.chars().count(),
                });
            }
        }
        Self {
            nodes,
            zoom: state.zoom,
            pan: state.pan,
            selection: state.selection_overlay(),
            hover: state.hover_overlay(),
        }
    }

    fn screen(&self, rect: &Rect) -> KRect {
        KRect::new(
            rect.x * self.zoom + self.pan.0,
            rect.y * self.zoom + self.pan.1,
            rect.right() * self.zoom + self.pan.0,
            rect.bottom() * self.zoom + self.pan.1,
        )
    }
}

fn alpha_to_u8(alpha: f64) -> u8 {
    let scaled = (alpha.clamp(0.0, 1.0) * 255.0).round();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let value = scaled as u8;
    value
}

fn color(rgba: [u8; 4]) -> Color {
    Color::from_rgba8(rgba[0], rgba[1], rgba[2], rgba[3])
}

/// Paints the canvas into `scene` in surface-local coordinates `0..width, 0..height`.
pub fn paint_canvas<S: PaintScene>(scene: &mut S, model: &CanvasModel, width: f64, height: f64) {
    let view = KRect::new(0.0, 0.0, width, height);
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        color(BACKGROUND),
        None,
        &view,
    );
    paint_grid(scene, model, width, height);
    for node in &model.nodes {
        paint_node(scene, model, node, &view);
    }
    paint_overlays(scene, model);
}

fn paint_grid<S: PaintScene>(scene: &mut S, model: &CanvasModel, width: f64, height: f64) {
    // Pick a world step (8 * 2^k) whose on-screen spacing is at least MIN_GRID_PIXELS.
    let mut step = 8.0_f64;
    let mut guard = 0;
    while step * model.zoom < MIN_GRID_PIXELS && guard < 32 {
        step *= 2.0;
        guard += 1;
    }
    let spacing = step * model.zoom;
    if !spacing.is_finite() || spacing < 1.0 {
        return;
    }
    let first_x = (-model.pan.0 / spacing).floor();
    let first_y = (-model.pan.1 / spacing).floor();
    let stroke = Stroke::new(1.0);
    let mut index = first_x;
    while model.pan.0 + index * spacing <= width {
        let x = (model.pan.0 + index * spacing).round() + 0.5;
        let major = index.rem_euclid(8.0) == 0.0;
        scene.stroke(
            &stroke,
            Affine::IDENTITY,
            color(if major { GRID_MAJOR } else { GRID_MINOR }),
            None,
            &Line::new((x, 0.0), (x, height)),
        );
        index += 1.0;
    }
    let mut index = first_y;
    while model.pan.1 + index * spacing <= height {
        let y = (model.pan.1 + index * spacing).round() + 0.5;
        let major = index.rem_euclid(8.0) == 0.0;
        scene.stroke(
            &stroke,
            Affine::IDENTITY,
            color(if major { GRID_MAJOR } else { GRID_MINOR }),
            None,
            &Line::new((0.0, y), (width, y)),
        );
        index += 1.0;
    }
}

fn paint_node<S: PaintScene>(scene: &mut S, model: &CanvasModel, node: &PaintNode, view: &KRect) {
    let rect = model.screen(&node.bounds);
    if rect.x1 < view.x0 || rect.x0 > view.x1 || rect.y1 < view.y0 || rect.y0 > view.y1 {
        return;
    }
    let radius = (node.radius * model.zoom).min(rect.width().min(rect.height()) / 2.0);
    match node.kind {
        ShapeKind::Frame | ShapeKind::Rectangle => {
            let shape = RoundedRect::from_rect(rect, radius.max(0.0));
            if node.artboard {
                let shadow =
                    RoundedRect::from_rect(rect + kurbo::Vec2::new(0.0, 4.0), radius.max(0.0));
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    color(ARTBOARD_SHADOW),
                    None,
                    &shadow,
                );
                paint_artboard_title(scene, model, node, &rect);
            }
            if let Some(fill) = node.fill {
                scene.fill(Fill::NonZero, Affine::IDENTITY, color(fill), None, &shape);
            }
            paint_stroke(scene, node, model.zoom, &shape);
        }
        ShapeKind::Ellipse => {
            let shape = Ellipse::from_rect(rect);
            if let Some(fill) = node.fill {
                scene.fill(Fill::NonZero, Affine::IDENTITY, color(fill), None, &shape);
            }
            paint_stroke(scene, node, model.zoom, &shape);
        }
        ShapeKind::Text => paint_text_placeholder(scene, node, &rect, model.zoom),
    }
}

fn paint_stroke<S: PaintScene>(
    scene: &mut S,
    node: &PaintNode,
    zoom: f64,
    shape: &impl kurbo::Shape,
) {
    if let Some((stroke, weight)) = node.stroke {
        scene.stroke(
            &Stroke::new((weight * zoom).max(0.5)),
            Affine::IDENTITY,
            color(stroke),
            None,
            shape,
        );
    }
}

fn paint_text_placeholder<S: PaintScene>(scene: &mut S, node: &PaintNode, rect: &KRect, zoom: f64) {
    let Some(fill) = node.fill else { return };
    let ink = [fill[0], fill[1], fill[2], fill[3] / 2];
    let line_height = (16.0 * zoom).clamp(3.0, rect.height().max(3.0));
    let bar = (line_height * 0.55).max(2.0);
    // Approximate 8 world units per character to size the placeholder lines.
    let full = (to_f64(node.text_len) * 8.0 * zoom).max(bar * 2.0);
    let mut remaining = full;
    let mut y = rect.y0 + (line_height - bar) / 2.0;
    let mut lines = 0;
    while remaining > 0.0 && y + bar <= rect.y1 + bar && lines < 64 {
        let width = remaining.min(rect.width()).max(bar);
        let shape = RoundedRect::new(rect.x0, y, rect.x0 + width, y + bar, bar / 2.0);
        scene.fill(Fill::NonZero, Affine::IDENTITY, color(ink), None, &shape);
        remaining -= rect.width().max(1.0);
        y += line_height;
        lines += 1;
    }
}

fn paint_artboard_title<S: PaintScene>(
    scene: &mut S,
    model: &CanvasModel,
    node: &PaintNode,
    rect: &KRect,
) {
    let height = (10.0 * model.zoom.sqrt()).clamp(4.0, 12.0);
    let width = (to_f64(node.name_len) * height * 0.6)
        .min(rect.width())
        .max(height);
    let top = rect.y0 - height - 6.0;
    let shape = RoundedRect::new(rect.x0, top, rect.x0 + width, top + height, height / 2.0);
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        color([0x8c, 0x8c, 0x8c, 0xff]),
        None,
        &shape,
    );
}

fn paint_overlays<S: PaintScene>(scene: &mut S, model: &CanvasModel) {
    if let Some(hover) = model.hover {
        scene.stroke(
            &Stroke::new(1.0),
            Affine::IDENTITY,
            color([ACCENT[0], ACCENT[1], ACCENT[2], 0x99]),
            None,
            &KRect::new(hover.x, hover.y, hover.right(), hover.bottom()),
        );
    }
    if let Some(selection) = model.selection {
        let frame = KRect::new(
            selection.x,
            selection.y,
            selection.right(),
            selection.bottom(),
        );
        scene.stroke(
            &Stroke::new(1.5),
            Affine::IDENTITY,
            color(ACCENT),
            None,
            &frame,
        );
        let half = HANDLE_SIZE / 2.0;
        let xs = [frame.x0, (frame.x0 + frame.x1) / 2.0, frame.x1];
        let ys = [frame.y0, (frame.y0 + frame.y1) / 2.0, frame.y1];
        for (ix, x) in xs.iter().enumerate() {
            for (iy, y) in ys.iter().enumerate() {
                if ix == 1 && iy == 1 {
                    continue;
                }
                let handle = KRect::new(x - half, y - half, x + half, y + half);
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    color([0xff, 0xff, 0xff, 0xff]),
                    None,
                    &handle,
                );
                scene.stroke(
                    &Stroke::new(1.0),
                    Affine::IDENTITY,
                    color(ACCENT),
                    None,
                    &handle,
                );
            }
        }
    }
}

#[allow(clippy::cast_precision_loss)]
fn to_f64(value: usize) -> f64 {
    value as f64
}

/// `CustomPaintCallback` that paints a [`CanvasModel`] inside the HTML canvas element.
#[derive(Debug, Clone)]
pub struct CanvasPainter {
    model: Arc<CanvasModel>,
}

impl CanvasPainter {
    /// Creates a painter for an immutable model snapshot.
    #[must_use]
    pub const fn new(model: Arc<CanvasModel>) -> Self {
        Self { model }
    }
}

impl CustomPaintCallback for CanvasPainter {
    fn paint(&self, scene: &mut impl PaintScene, command: &CustomPaintCommand) {
        paint_canvas(
            scene,
            &self.model,
            command.content_rect.width(),
            command.content_rect.height(),
        );
    }
}

/// Rasterizes the canvas alone (no HTML chrome) into an RGBA8 buffer using the CPU renderer.
#[must_use]
pub fn render_canvas_rgba(model: &CanvasModel, width: u32, height: u32) -> Vec<u8> {
    let mut renderer = anyrender_vello_cpu::VelloCpuImageRenderer::new(width, height);
    let mut buffer = Vec::new();
    renderer.render_to_vec(
        |scene| paint_canvas(scene, model, f64::from(width), f64::from(height)),
        &mut buffer,
    );
    buffer
}

/// Result of laying out and painting the full workspace.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceFrame {
    /// RGBA8 pixels, `width * height * 4` bytes.
    pub rgba: Vec<u8>,
    /// Frame width in physical pixels.
    pub width: u32,
    /// Frame height in physical pixels.
    pub height: u32,
    /// Canvas element rectangle reported by the layout engine (logical pixels).
    pub canvas_rect: Option<Rect>,
}

/// Lays out the HTML workspace and paints it, compositing the canvas as a custom surface.
pub fn render_workspace_frame(
    ui: &StudioUi,
    state: &StudioState,
    size: (u32, u32),
    scale: f32,
    platform: &str,
) -> Result<WorkspaceFrame, CliError> {
    let (width, height) = (size.0.max(1), size.1.max(1));
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let logical = (
        f64::from(width) / f64::from(scale),
        f64::from(height) / f64::from(scale),
    );
    let layout = ChromeLayout::for_state(logical, state);
    let html = ui.render_workspace(state, &layout, platform)?;
    let mut doc = HtmlDocument::from_html(&html, DocumentConfig::default());
    let _snapshot = doc.resolve_and_snapshot(width, height, scale);
    let canvas_rect = element_rect(&doc, CANVAS_ELEMENT_ID);

    let model = Arc::new(CanvasModel::from_state(state));
    let mut registry = CustomPaintRegistry::new();
    registry.register_for_element(
        CANVAS_SURFACE_ID,
        CANVAS_ELEMENT_ID,
        CanvasPainter::new(model),
    );

    let mut renderer = anyrender_vello_cpu::VelloCpuImageRenderer::new(width, height);
    let mut rgba = Vec::new();
    let mut status = Ok(());
    renderer.render_to_vec(
        |scene| {
            status = paint_scene_checked_with_custom_surfaces(
                scene,
                &mut doc,
                f64::from(scale),
                width,
                height,
                0,
                0,
                &registry,
            );
        },
        &mut rgba,
    );
    status.map_err(|reason| CliError::Tool(format!("studio paint failed: {reason}")))?;
    Ok(WorkspaceFrame {
        rgba,
        width,
        height,
        canvas_rect,
    })
}

/// Document-relative rectangle of an element by id (logical pixels).
#[must_use]
pub fn element_rect(doc: &HtmlDocument, id: &str) -> Option<Rect> {
    let node_id = doc.get_element_by_id(id)?;
    let node = doc.get_node(node_id)?;
    let origin = node.absolute_position(0.0, 0.0);
    let size = node.final_layout().size;
    Some(Rect::new(
        f64::from(origin.x),
        f64::from(origin.y),
        f64::from(size.width),
        f64::from(size.height),
    ))
}

/// Resolves the `data-action` of the element under a window point (walking up ancestors).
#[must_use]
pub fn action_at(doc: &HtmlDocument, x: f32, y: f32) -> Option<String> {
    let mut current = doc.element_from_point(x, y);
    while let Some(node_id) = current {
        let node = doc.get_node(node_id)?;
        if let Some(action) = node
            .element_data()
            .and_then(|element| element.attr(blitz_dom::LocalName::from("data-action")))
        {
            return Some(action.to_owned());
        }
        current = node.parent;
    }
    None
}
