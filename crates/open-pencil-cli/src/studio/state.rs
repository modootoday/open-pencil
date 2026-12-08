//! Studio workspace state, reducer and hit testing.
//!
//! Everything in this module is pure Rust and headless-testable: no window, no GPU and no
//! display server is required.

use std::fmt::Write as _;
use std::path::Path;

use open_pencil_core::{
    ComputedLayoutTree, CoreError, DocumentEngine, NodeBounds, NodeDetail, PageSummary,
    PaintSummary, RgbaColor,
};

/// Smallest supported canvas zoom factor.
pub const MIN_ZOOM: f64 = 0.02;
/// Largest supported canvas zoom factor.
pub const MAX_ZOOM: f64 = 64.0;
/// Multiplicative step used by the zoom in/out commands.
pub const ZOOM_STEP: f64 = 1.25;
/// Height of one layer row in logical pixels.
pub const LAYER_ROW_HEIGHT: f64 = 24.0;
/// Layer panel header + page tab strip height used to size the visible row window.
pub const LAYER_PANEL_CHROME_HEIGHT: f64 = 32.0 + 31.0;
/// Upper bound of pages loaded into one Studio session.
pub const MAX_PAGES: usize = 64;
/// Upper bound of nodes loaded per page.
pub const MAX_NODES_PER_PAGE: usize = 100_000;
/// Screen margin kept around the content by zoom-to-fit.
const FIT_MARGIN: f64 = 48.0;
/// Largest zoom factor zoom-to-fit may choose.
const FIT_MAX_ZOOM: f64 = 4.0;
/// Pixel step used by arrow-style scrolling and line-based wheel deltas.
const WHEEL_LINE_PIXELS: f64 = 40.0;
/// Zoom change applied per wheel line while the zoom modifier is held.
const WHEEL_ZOOM_BASE: f64 = 1.1;

/// Axis-aligned rectangle in either world or screen space.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width (never negative for rectangles built by this module).
    pub width: f64,
    /// Height (never negative for rectangles built by this module).
    pub height: f64,
}

impl Rect {
    /// Creates a rectangle from its origin and size.
    #[must_use]
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Right edge.
    #[must_use]
    pub fn right(&self) -> f64 {
        self.x + self.width
    }

    /// Bottom edge.
    #[must_use]
    pub fn bottom(&self) -> f64 {
        self.y + self.height
    }

    /// Returns true when the point lies inside the rectangle (edges inclusive).
    #[must_use]
    pub fn contains(&self, px: f64, py: f64) -> bool {
        px >= self.x && px <= self.right() && py >= self.y && py <= self.bottom()
    }

    /// Smallest rectangle covering both rectangles.
    #[must_use]
    pub fn union(&self, other: &Self) -> Self {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let right = self.right().max(other.right());
        let bottom = self.bottom().max(other.bottom());
        Self::new(x, y, right - x, bottom - y)
    }

    fn from_bounds(bounds: NodeBounds, origin: (f64, f64)) -> Self {
        Self::new(
            bounds.x + origin.0,
            bounds.y + origin.1,
            bounds.width.max(0.0),
            bounds.height.max(0.0),
        )
    }
}

/// One layer of the current page with its absolute world-space bounds.
#[derive(Debug, Clone, PartialEq)]
pub struct StudioNode {
    /// Engine detail record (identity, fills, text, layout...).
    pub detail: NodeDetail,
    /// Absolute world-space bounds (parent offsets accumulated); `None` for boundless nodes.
    pub abs: Option<Rect>,
    /// Index of the parent node inside the page list.
    pub parent: Option<usize>,
    /// False when the node or any ancestor is hidden.
    pub effective_visible: bool,
}

impl StudioNode {
    /// Returns true for the page root (`CANVAS`) node.
    #[must_use]
    pub fn is_page_root(&self) -> bool {
        self.detail.kind == "CANVAS"
    }
}

/// One page of the document in pre-order.
#[derive(Debug, Clone, PartialEq)]
pub struct StudioPage {
    /// Page summary as reported by the engine.
    pub summary: PageSummary,
    /// Nodes in pre-order (parents before children, siblings in paint order).
    pub nodes: Vec<StudioNode>,
}

impl StudioPage {
    /// Builds a page from engine details (pre-order, parent-relative bounds).
    #[must_use]
    pub fn from_details(summary: PageSummary, details: Vec<NodeDetail>) -> Self {
        // Stack of (depth, absolute origin, index) for the current ancestor chain.
        let mut stack: Vec<(usize, (f64, f64), usize, bool)> = Vec::new();
        let mut nodes: Vec<StudioNode> = Vec::with_capacity(details.len().min(MAX_NODES_PER_PAGE));
        for detail in details.into_iter().take(MAX_NODES_PER_PAGE) {
            while stack
                .last()
                .is_some_and(|(depth, _, _, _)| *depth >= detail.depth)
            {
                stack.pop();
            }
            let (origin, parent, parent_visible) = stack
                .last()
                .map_or(((0.0, 0.0), None, true), |(_, origin, index, visible)| {
                    (*origin, Some(*index), *visible)
                });
            let abs = detail
                .bounds
                .map(|bounds| Rect::from_bounds(bounds, origin));
            let effective_visible = parent_visible && detail.visible;
            let next_origin = abs.map_or(origin, |rect| (rect.x, rect.y));
            let index = nodes.len();
            stack.push((detail.depth, next_origin, index, effective_visible));
            nodes.push(StudioNode {
                detail,
                abs,
                parent,
                effective_visible,
            });
        }
        Self { summary, nodes }
    }

    /// Builds a page from an engine-computed layout tree (pre-order, parent-relative boxes).
    #[must_use]
    pub fn from_layout(summary: PageSummary, tree: &ComputedLayoutTree) -> Self {
        let details = tree
            .nodes
            .iter()
            .map(|node| NodeDetail {
                id: node.id.clone(),
                name: node.name.clone(),
                kind: node.kind.clone(),
                depth: node.depth,
                child_count: 0,
                visible: true,
                opacity: 1.0,
                bounds: Some(NodeBounds {
                    x: node.x,
                    y: node.y,
                    width: node.width,
                    height: node.height,
                }),
                corner_radius: None,
                fills: Vec::new(),
                strokes: Vec::new(),
                stroke_weight: None,
                effect_count: 0,
                text: None,
                layout: None,
                bound_variables: Vec::new(),
            })
            .collect();
        Self::from_details(summary, details)
    }

    /// Union of the bounds of every paintable node.
    #[must_use]
    pub fn content_bounds(&self) -> Option<Rect> {
        self.nodes
            .iter()
            .filter(|node| !node.is_page_root() && node.effective_visible)
            .filter_map(|node| node.abs)
            .reduce(|a, b| a.union(&b))
    }

    /// Topmost visible node under a world-space point.
    #[must_use]
    pub fn hit_test(&self, wx: f64, wy: f64) -> Option<usize> {
        self.nodes
            .iter()
            .enumerate()
            .rev()
            .find(|(_, node)| {
                !node.is_page_root()
                    && node.effective_visible
                    && node.abs.is_some_and(|rect| rect.contains(wx, wy))
            })
            .map(|(index, _)| index)
    }

    /// Index of a node by engine id.
    #[must_use]
    pub fn index_of(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|node| node.detail.id == id)
    }
}

/// A whole document: every page eagerly loaded.
#[derive(Debug, Clone, PartialEq)]
pub struct StudioDocument {
    /// Window/document title.
    pub title: String,
    /// Loaded pages (at most [`MAX_PAGES`]).
    pub pages: Vec<StudioPage>,
}

impl StudioDocument {
    /// Loads every page of `path` through a [`DocumentEngine`].
    pub fn from_engine(
        engine: &dyn DocumentEngine,
        path: &Path,
        title: &str,
    ) -> Result<Self, CoreError> {
        let info = engine.info(path)?;
        let mut pages = Vec::new();
        for summary in info.pages.into_iter().take(MAX_PAGES) {
            let details = engine.page_details(path, summary.index, None)?;
            pages.push(StudioPage::from_details(summary, details));
        }
        Ok(Self {
            title: title.to_owned(),
            pages,
        })
    }

    /// Deterministic built-in document shown when Studio starts without a file.
    #[must_use]
    pub fn demo() -> Self {
        let summary = PageSummary {
            index: 0,
            name: "Welcome".to_owned(),
            occurrence_count: 7,
        };
        let details = vec![
            sample_node("0:1", "Welcome", "CANVAS", 0, 1, None, None, None, None),
            sample_node(
                "1:1",
                "Card",
                "FRAME",
                1,
                4,
                Some((80.0, 60.0, 520.0, 340.0)),
                Some(16.0),
                Some([1.0, 1.0, 1.0, 1.0]),
                None,
            ),
            sample_node(
                "1:2",
                "Headline",
                "TEXT",
                2,
                0,
                Some((32.0, 28.0, 300.0, 36.0)),
                None,
                Some([0.1, 0.1, 0.1, 1.0]),
                Some("OpenPencil Studio"),
            ),
            sample_node(
                "1:3",
                "Hero",
                "RECTANGLE",
                2,
                0,
                Some((32.0, 84.0, 456.0, 148.0)),
                Some(12.0),
                Some([0.05, 0.6, 1.0, 1.0]),
                None,
            ),
            sample_node(
                "1:4",
                "Avatar",
                "ELLIPSE",
                2,
                0,
                Some((32.0, 252.0, 64.0, 64.0)),
                None,
                Some([0.98, 0.45, 0.35, 1.0]),
                None,
            ),
            sample_node(
                "1:5",
                "Caption",
                "TEXT",
                2,
                0,
                Some((112.0, 268.0, 240.0, 28.0)),
                None,
                Some([0.35, 0.35, 0.35, 1.0]),
                Some("Rust core, Lua plugins"),
            ),
            sample_node(
                "2:1",
                "Badge",
                "RECTANGLE",
                1,
                0,
                Some((640.0, 60.0, 120.0, 48.0)),
                Some(24.0),
                Some([0.4, 0.8, 0.5, 1.0]),
                None,
            ),
        ];
        Self {
            title: "Untitled".to_owned(),
            pages: vec![StudioPage::from_details(summary, details)],
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn sample_node(
    id: &str,
    name: &str,
    kind: &str,
    depth: usize,
    child_count: usize,
    rect: Option<(f64, f64, f64, f64)>,
    radius: Option<f64>,
    fill: Option<[f32; 4]>,
    text: Option<&str>,
) -> NodeDetail {
    NodeDetail {
        id: id.to_owned(),
        name: name.to_owned(),
        kind: kind.to_owned(),
        depth,
        child_count,
        visible: true,
        opacity: 1.0,
        bounds: rect.map(|(x, y, width, height)| NodeBounds {
            x,
            y,
            width,
            height,
        }),
        corner_radius: radius,
        fills: fill
            .map(|[r, g, b, a]| {
                vec![PaintSummary {
                    kind: "SOLID".to_owned(),
                    visible: true,
                    opacity: 1.0,
                    color: Some(RgbaColor { r, g, b, a }),
                }]
            })
            .unwrap_or_default(),
        strokes: Vec::new(),
        stroke_weight: None,
        effect_count: 0,
        text: text.map(|characters| open_pencil_core::TextStyleSummary {
            characters: characters.to_owned(),
            font_family: Some("Inter".to_owned()),
            font_style: Some("Regular".to_owned()),
            font_size: Some(16.0),
            line_height: Some(24.0),
            letter_spacing: Some(0.0),
        }),
        layout: None,
        bound_variables: Vec::new(),
    }
}

/// Active canvas tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tool {
    /// Select and inspect layers.
    #[default]
    Move,
    /// Drag the canvas.
    Hand,
    /// Frame placeholder tool.
    Frame,
    /// Rectangle placeholder tool.
    Rectangle,
    /// Ellipse placeholder tool.
    Ellipse,
    /// Text placeholder tool.
    Text,
}

impl Tool {
    /// Every tool in toolbar order.
    pub const ALL: [Self; 6] = [
        Self::Move,
        Self::Hand,
        Self::Frame,
        Self::Rectangle,
        Self::Ellipse,
        Self::Text,
    ];

    /// Stable identifier used in `tool:<id>` commands.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Move => "move",
            Self::Hand => "hand",
            Self::Frame => "frame",
            Self::Rectangle => "rect",
            Self::Ellipse => "ellipse",
            Self::Text => "text",
        }
    }

    /// Accessible label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Move => "Move",
            Self::Hand => "Hand",
            Self::Frame => "Frame",
            Self::Rectangle => "Rectangle",
            Self::Ellipse => "Ellipse",
            Self::Text => "Text",
        }
    }

    /// Short toolbar glyph.
    #[must_use]
    pub const fn glyph(self) -> &'static str {
        match self {
            Self::Move => "V",
            Self::Hand => "H",
            Self::Frame => "F",
            Self::Rectangle => "R",
            Self::Ellipse => "O",
            Self::Text => "T",
        }
    }

    /// Parses a tool identifier.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tool| tool.id() == id)
    }
}

/// Pointer button as seen by the reducer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerButton {
    /// Primary button.
    Left,
    /// Middle button (pans).
    Middle,
    /// Secondary button (context menu).
    Right,
}

/// Keyboard keys the reducer reacts to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyInput {
    /// A printable character.
    Char(char),
    /// Escape key.
    Escape,
}

/// Platform-neutral input event in canvas-local logical coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InputEvent {
    /// Pointer moved.
    PointerMoved {
        /// Canvas-local x.
        x: f64,
        /// Canvas-local y.
        y: f64,
    },
    /// Pointer button pressed.
    PointerPressed {
        /// Canvas-local x.
        x: f64,
        /// Canvas-local y.
        y: f64,
        /// Pressed button.
        button: PointerButton,
    },
    /// Pointer button released.
    PointerReleased {
        /// Canvas-local x.
        x: f64,
        /// Canvas-local y.
        y: f64,
        /// Released button.
        button: PointerButton,
    },
    /// Wheel or trackpad scroll (`lines` selects line vs pixel deltas).
    Wheel {
        /// Canvas-local x.
        x: f64,
        /// Canvas-local y.
        y: f64,
        /// Horizontal delta.
        dx: f64,
        /// Vertical delta.
        dy: f64,
        /// True when the deltas are in lines rather than pixels.
        lines: bool,
        /// True when the zoom modifier (Ctrl or Command) is held.
        zoom_modifier: bool,
    },
    /// Key pressed.
    Key {
        /// Key identity.
        key: KeyInput,
    },
}

/// Reducer input.
#[derive(Debug, Clone, PartialEq)]
pub enum StudioAction {
    /// Multiply the zoom by `factor` keeping the screen point `(ax, ay)` fixed.
    Zoom {
        /// Zoom multiplier.
        factor: f64,
        /// Anchor x in canvas-local coordinates.
        ax: f64,
        /// Anchor y in canvas-local coordinates.
        ay: f64,
    },
    /// Set an absolute zoom around the viewport center.
    ZoomTo(f64),
    /// Fit the page content into the viewport.
    ZoomFit,
    /// Translate the canvas by a screen delta.
    Pan {
        /// Horizontal screen delta.
        dx: f64,
        /// Vertical screen delta.
        dy: f64,
    },
    /// Select (or clear) a node by engine id.
    SelectNode(Option<String>),
    /// Switch the visible page.
    SelectPage(usize),
    /// Hover (or clear) a node by engine id.
    HoverNode(Option<String>),
    /// Show or hide the layers panel.
    ToggleLayerPanel,
    /// Show or hide the inspector panel.
    ToggleInspector,
    /// Select the node under a canvas-local screen point.
    HitTest {
        /// Canvas-local x.
        x: f64,
        /// Canvas-local y.
        y: f64,
    },
    /// Activate a tool.
    SetTool(Tool),
    /// Resize the canvas viewport.
    Resize {
        /// New viewport width.
        width: f64,
        /// New viewport height.
        height: f64,
    },
    /// Scroll the layer list by a pixel delta.
    ScrollLayers(f64),
    /// Open the context menu at a canvas-local point.
    OpenContextMenu {
        /// Canvas-local x.
        x: f64,
        /// Canvas-local y.
        y: f64,
    },
    /// Close the context menu.
    CloseContextMenu,
    /// Raw input event.
    Input(InputEvent),
    /// Chrome command identifier carried by `data-action` attributes.
    Command(String),
}

/// Side effect requested by the reducer for the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Nothing changed.
    None,
    /// State changed; repaint.
    Redraw,
    /// State changed and the host should place this text on the clipboard.
    CopyText(String),
    /// The host should exit the event loop.
    Exit,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Drag {
    last_x: f64,
    last_y: f64,
}

/// Inspector field values formatted for display.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InspectorModel {
    /// Selected node name or a placeholder.
    pub node_name: String,
    /// Selected node kind or empty.
    pub node_kind: String,
    /// X position.
    pub x: String,
    /// Y position.
    pub y: String,
    /// Width.
    pub width: String,
    /// Height.
    pub height: String,
    /// Opacity percentage.
    pub opacity: String,
    /// Corner radius.
    pub radius: String,
    /// First fill color as hex.
    pub fill_hex: String,
    /// First fill opacity percentage.
    pub fill_opacity: String,
    /// First stroke color as hex.
    pub stroke_hex: String,
    /// Stroke weight.
    pub stroke_weight: String,
    /// Auto layout mode.
    pub layout_mode: String,
    /// Auto layout item spacing.
    pub item_spacing: String,
    /// Auto layout padding summary.
    pub padding: String,
    /// Font family.
    pub font_family: String,
    /// Font style.
    pub font_style: String,
    /// Font size.
    pub font_size: String,
    /// Line height.
    pub line_height: String,
    /// Letter spacing.
    pub letter_spacing: String,
    /// Text characters.
    pub characters: String,
}

/// One row of the windowed layer list.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerRowModel {
    /// Engine node id.
    pub id: String,
    /// Display name.
    pub label: String,
    /// Node kind.
    pub kind: String,
    /// One-letter glyph for the kind.
    pub glyph: String,
    /// Left padding in logical pixels.
    pub indent: f64,
    /// Selected flag.
    pub selected: bool,
    /// Hovered flag.
    pub hovered: bool,
    /// Hidden flag (own or inherited).
    pub hidden: bool,
}

/// Visible slice of the layer list.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerWindow {
    /// Rows to render.
    pub rows: Vec<LayerRowModel>,
    /// Top offset of the first rendered row.
    pub offset: f64,
    /// Full virtual content height.
    pub total_height: f64,
    /// Total number of layers.
    pub total_count: usize,
}

/// Mutable Studio view and selection state.
#[derive(Debug, Clone)]
pub struct StudioState {
    /// Loaded document.
    pub document: StudioDocument,
    /// Current page index.
    pub page: usize,
    /// Canvas zoom factor.
    pub zoom: f64,
    /// Screen offset of the world origin inside the canvas.
    pub pan: (f64, f64),
    /// Canvas viewport size in logical pixels.
    pub viewport: (f64, f64),
    /// Selected node id.
    pub selected: Option<String>,
    /// Hovered node id.
    pub hovered: Option<String>,
    /// Layers panel visibility.
    pub layers_visible: bool,
    /// Inspector visibility.
    pub inspector_visible: bool,
    /// Active tool.
    pub tool: Tool,
    /// Layer list scroll offset in pixels.
    pub layer_scroll: f64,
    /// Context menu anchor in canvas-local coordinates.
    pub context_menu: Option<(f64, f64)>,
    drag: Option<Drag>,
}

impl StudioState {
    /// Creates state for `document`, showing page 0 fitted into `viewport`.
    #[must_use]
    pub fn new(document: StudioDocument, viewport: (f64, f64)) -> Self {
        let mut state = Self {
            document,
            page: 0,
            zoom: 1.0,
            pan: (0.0, 0.0),
            viewport,
            selected: None,
            hovered: None,
            layers_visible: true,
            inspector_visible: true,
            tool: Tool::Move,
            layer_scroll: 0.0,
            context_menu: None,
            drag: None,
        };
        state.fit_to_content();
        state
    }

    /// Current page, if the document has any.
    #[must_use]
    pub fn current_page(&self) -> Option<&StudioPage> {
        self.document.pages.get(self.page)
    }

    /// Selected node, if any.
    #[must_use]
    pub fn selected_node(&self) -> Option<&StudioNode> {
        let page = self.current_page()?;
        let id = self.selected.as_deref()?;
        page.nodes.get(page.index_of(id)?)
    }

    /// Hovered node, if any.
    #[must_use]
    pub fn hovered_node(&self) -> Option<&StudioNode> {
        let page = self.current_page()?;
        let id = self.hovered.as_deref()?;
        page.nodes.get(page.index_of(id)?)
    }

    /// World point under a canvas-local screen point.
    #[must_use]
    pub fn screen_to_world(&self, sx: f64, sy: f64) -> (f64, f64) {
        ((sx - self.pan.0) / self.zoom, (sy - self.pan.1) / self.zoom)
    }

    /// Canvas-local screen rectangle of a world rectangle.
    #[must_use]
    pub fn world_to_screen(&self, rect: &Rect) -> Rect {
        Rect::new(
            rect.x * self.zoom + self.pan.0,
            rect.y * self.zoom + self.pan.1,
            rect.width * self.zoom,
            rect.height * self.zoom,
        )
    }

    /// Topmost node under a canvas-local screen point.
    #[must_use]
    pub fn hit_test(&self, sx: f64, sy: f64) -> Option<&StudioNode> {
        let page = self.current_page()?;
        let (wx, wy) = self.screen_to_world(sx, sy);
        page.hit_test(wx, wy)
            .and_then(|index| page.nodes.get(index))
    }

    /// Screen-space bounds of the selection overlay.
    #[must_use]
    pub fn selection_overlay(&self) -> Option<Rect> {
        let rect = self.selected_node()?.abs?;
        Some(self.world_to_screen(&rect))
    }

    /// Screen-space bounds of the hover outline.
    #[must_use]
    pub fn hover_overlay(&self) -> Option<Rect> {
        if self.hovered == self.selected {
            return None;
        }
        let rect = self.hovered_node()?.abs?;
        Some(self.world_to_screen(&rect))
    }

    /// One-line status summary.
    #[must_use]
    pub fn status_summary(&self) -> String {
        let page = self.current_page();
        let layers = page.map_or(0, |p| p.nodes.iter().filter(|n| !n.is_page_root()).count());
        let page_name = page.map_or("-", |p| p.summary.name.as_str());
        format!(
            "{} | page {} | {} layers | {}%",
            self.document.title,
            page_name,
            layers,
            self.zoom_percent()
        )
    }

    /// Selection description for the status bar.
    #[must_use]
    pub fn selection_summary(&self) -> String {
        self.selected_node().map_or_else(
            || "No selection".to_owned(),
            |node| {
                node.abs.map_or_else(
                    || format!("{} ({})", node.detail.name, node.detail.kind),
                    |rect| {
                        format!(
                            "{} ({}) {}x{}",
                            node.detail.name,
                            node.detail.kind,
                            format_number(rect.width),
                            format_number(rect.height)
                        )
                    },
                )
            },
        )
    }

    /// Rounded zoom percentage.
    #[must_use]
    pub fn zoom_percent(&self) -> u32 {
        let percent = (self.zoom * 100.0).round().clamp(0.0, 1_000_000.0);
        format!("{percent:.0}").parse().unwrap_or(0)
    }

    /// Formatted inspector values for the selected node (placeholders when empty).
    #[must_use]
    pub fn inspector(&self) -> InspectorModel {
        let dash = || "-".to_owned();
        let Some(node) = self.selected_node() else {
            return InspectorModel {
                node_name: "Nothing selected".to_owned(),
                node_kind: String::new(),
                x: dash(),
                y: dash(),
                width: dash(),
                height: dash(),
                opacity: dash(),
                radius: dash(),
                fill_hex: dash(),
                fill_opacity: String::new(),
                stroke_hex: dash(),
                stroke_weight: String::new(),
                layout_mode: dash(),
                item_spacing: dash(),
                padding: dash(),
                font_family: dash(),
                font_style: String::new(),
                font_size: dash(),
                line_height: dash(),
                letter_spacing: dash(),
                characters: String::new(),
            };
        };
        let detail = &node.detail;
        let rect = node.abs;
        let (fill_hex, fill_opacity) = detail.fills.iter().find(|paint| paint.visible).map_or(
            (dash(), String::new()),
            |paint| {
                (
                    paint.color.map_or_else(dash, |c| color_hex(&c)),
                    format!("{}%", format_number(paint.opacity * 100.0)),
                )
            },
        );
        let stroke_hex = detail
            .strokes
            .iter()
            .find(|paint| paint.visible)
            .and_then(|paint| paint.color)
            .map_or_else(dash, |c| color_hex(&c));
        let optional = |value: Option<f64>| value.map_or_else(dash, format_number);
        let text = detail.text.as_ref();
        let layout = detail.layout.as_ref();
        InspectorModel {
            node_name: detail.name.clone(),
            node_kind: detail.kind.clone(),
            x: rect.map_or_else(dash, |r| format_number(r.x)),
            y: rect.map_or_else(dash, |r| format_number(r.y)),
            width: rect.map_or_else(dash, |r| format_number(r.width)),
            height: rect.map_or_else(dash, |r| format_number(r.height)),
            opacity: format_number(detail.opacity * 100.0),
            radius: optional(detail.corner_radius),
            fill_hex,
            fill_opacity,
            stroke_hex,
            stroke_weight: detail
                .stroke_weight
                .map_or_else(String::new, |w| format!("{}px", format_number(w))),
            layout_mode: layout.map_or_else(dash, |l| l.mode.clone()),
            item_spacing: layout.map_or_else(dash, |l| format_number(l.item_spacing)),
            padding: layout.map_or_else(dash, |l| {
                format!(
                    "{} {} {} {}",
                    format_number(l.padding_top),
                    format_number(l.padding_right),
                    format_number(l.padding_bottom),
                    format_number(l.padding_left)
                )
            }),
            font_family: text
                .and_then(|t| t.font_family.clone())
                .unwrap_or_else(dash),
            font_style: text.and_then(|t| t.font_style.clone()).unwrap_or_default(),
            font_size: optional(text.and_then(|t| t.font_size)),
            line_height: optional(text.and_then(|t| t.line_height)),
            letter_spacing: optional(text.and_then(|t| t.letter_spacing)),
            characters: text.map(|t| t.characters.clone()).unwrap_or_default(),
        }
    }

    /// Visible window of the layer list for a panel of `panel_height` pixels.
    #[must_use]
    pub fn layer_window(&self, panel_height: f64) -> LayerWindow {
        let rows: Vec<&StudioNode> = self
            .current_page()
            .map(|page| page.nodes.iter().filter(|n| !n.is_page_root()).collect())
            .unwrap_or_default();
        let total_count = rows.len();
        let total_height = to_f64(total_count) * LAYER_ROW_HEIGHT;
        let list_height = (panel_height - LAYER_PANEL_CHROME_HEIGHT).max(LAYER_ROW_HEIGHT);
        let max_scroll = (total_height - list_height).max(0.0);
        let scroll = self.layer_scroll.clamp(0.0, max_scroll);
        let first = to_usize((scroll / LAYER_ROW_HEIGHT).floor());
        let visible = to_usize((list_height / LAYER_ROW_HEIGHT).ceil()) + 1;
        let window: Vec<LayerRowModel> = rows
            .iter()
            .skip(first)
            .take(visible)
            .map(|node| {
                let detail = &node.detail;
                LayerRowModel {
                    id: detail.id.clone(),
                    label: detail.name.clone(),
                    kind: detail.kind.clone(),
                    glyph: kind_glyph(&detail.kind).to_owned(),
                    indent: 8.0 + to_f64(detail.depth.saturating_sub(1)) * 12.0,
                    selected: self.selected.as_deref() == Some(detail.id.as_str()),
                    hovered: self.hovered.as_deref() == Some(detail.id.as_str()),
                    hidden: !node.effective_visible,
                }
            })
            .collect();
        LayerWindow {
            rows: window,
            offset: to_f64(first) * LAYER_ROW_HEIGHT,
            total_height,
            total_count,
        }
    }

    /// Applies an action and reports the requested side effect.
    pub fn reduce(&mut self, action: StudioAction) -> Effect {
        match action {
            StudioAction::Zoom { factor, ax, ay } => self.zoom_about(factor, ax, ay),
            StudioAction::ZoomTo(zoom) => {
                let factor = clamp_zoom(zoom) / self.zoom;
                self.zoom_about(factor, self.viewport.0 / 2.0, self.viewport.1 / 2.0)
            }
            StudioAction::ZoomFit => {
                self.fit_to_content();
                Effect::Redraw
            }
            StudioAction::Pan { dx, dy } => self.pan_by(dx, dy),
            StudioAction::SelectNode(id) => self.select(id),
            StudioAction::SelectPage(index) => self.select_page(index),
            StudioAction::HoverNode(id) => {
                if self.hovered == id {
                    Effect::None
                } else {
                    self.hovered = id;
                    Effect::Redraw
                }
            }
            StudioAction::ToggleLayerPanel => {
                self.layers_visible = !self.layers_visible;
                Effect::Redraw
            }
            StudioAction::ToggleInspector => {
                self.inspector_visible = !self.inspector_visible;
                Effect::Redraw
            }
            StudioAction::HitTest { x, y } => {
                let id = self.hit_test(x, y).map(|node| node.detail.id.clone());
                self.select(id)
            }
            StudioAction::SetTool(tool) => {
                if self.tool == tool {
                    Effect::None
                } else {
                    self.tool = tool;
                    Effect::Redraw
                }
            }
            StudioAction::Resize { width, height } => {
                self.viewport = (width.max(1.0), height.max(1.0));
                Effect::Redraw
            }
            StudioAction::ScrollLayers(delta) => {
                self.layer_scroll = (self.layer_scroll + delta).max(0.0);
                Effect::Redraw
            }
            StudioAction::OpenContextMenu { x, y } => {
                self.context_menu = Some((x, y));
                Effect::Redraw
            }
            StudioAction::CloseContextMenu => {
                if self.context_menu.take().is_some() {
                    Effect::Redraw
                } else {
                    Effect::None
                }
            }
            StudioAction::Input(event) => self.reduce_input(event),
            StudioAction::Command(command) => self.reduce_command(&command),
        }
    }

    fn reduce_command(&mut self, command: &str) -> Effect {
        let context_open = self.context_menu.take().is_some();
        let effect = match command.split_once(':') {
            Some(("tool", id)) => Tool::from_id(id).map_or(Effect::None, |tool| {
                self.reduce(StudioAction::SetTool(tool))
            }),
            Some(("zoom", "in")) => self.zoom_center(ZOOM_STEP),
            Some(("zoom", "out")) => self.zoom_center(1.0 / ZOOM_STEP),
            Some(("zoom", "fit")) => self.reduce(StudioAction::ZoomFit),
            Some(("zoom", "100")) => self.reduce(StudioAction::ZoomTo(1.0)),
            Some(("toggle", "layers")) => self.reduce(StudioAction::ToggleLayerPanel),
            Some(("toggle", "inspector")) => self.reduce(StudioAction::ToggleInspector),
            Some(("page", index)) => index
                .parse::<usize>()
                .map_or(Effect::None, |index| self.select_page(index)),
            Some(("menu", "copy-id")) => {
                self.selected.clone().map_or(Effect::None, Effect::CopyText)
            }
            Some(("menu", "zoom-selection")) => self.zoom_to_selection(),
            Some(("menu", "deselect")) => self.select(None),
            Some(("menu", "quit")) => Effect::Exit,
            _ => {
                // Anything else is a layer row action carrying an engine node id.
                let known = self
                    .current_page()
                    .is_some_and(|page| page.index_of(command).is_some());
                if known {
                    self.select(Some(command.to_owned()))
                } else {
                    Effect::None
                }
            }
        };
        if context_open && effect == Effect::None {
            Effect::Redraw
        } else {
            effect
        }
    }

    fn reduce_input(&mut self, event: InputEvent) -> Effect {
        match event {
            InputEvent::PointerMoved { x, y } => {
                if let Some(drag) = self.drag {
                    let (dx, dy) = (x - drag.last_x, y - drag.last_y);
                    self.drag = Some(Drag {
                        last_x: x,
                        last_y: y,
                    });
                    return self.pan_by(dx, dy);
                }
                let id = self.hit_test(x, y).map(|node| node.detail.id.clone());
                self.reduce(StudioAction::HoverNode(id))
            }
            InputEvent::PointerPressed { x, y, button } => match button {
                PointerButton::Middle => {
                    self.drag = Some(Drag {
                        last_x: x,
                        last_y: y,
                    });
                    Effect::None
                }
                PointerButton::Left => {
                    self.context_menu = None;
                    if self.tool == Tool::Hand {
                        self.drag = Some(Drag {
                            last_x: x,
                            last_y: y,
                        });
                        Effect::Redraw
                    } else {
                        self.reduce(StudioAction::HitTest { x, y });
                        Effect::Redraw
                    }
                }
                PointerButton::Right => {
                    self.reduce(StudioAction::HitTest { x, y });
                    self.context_menu = Some((x, y));
                    Effect::Redraw
                }
            },
            InputEvent::PointerReleased { .. } => {
                self.drag = None;
                Effect::None
            }
            InputEvent::Wheel {
                x,
                y,
                dx,
                dy,
                lines,
                zoom_modifier,
            } => {
                let scale = if lines { WHEEL_LINE_PIXELS } else { 1.0 };
                if zoom_modifier {
                    let steps = if lines { dy } else { dy / WHEEL_LINE_PIXELS };
                    let factor = WHEEL_ZOOM_BASE.powf(steps);
                    self.zoom_about(factor, x, y)
                } else {
                    self.pan_by(dx * scale, dy * scale)
                }
            }
            InputEvent::Key { key } => match key {
                KeyInput::Escape => {
                    if self.context_menu.take().is_some() {
                        Effect::Redraw
                    } else {
                        self.select(None)
                    }
                }
                KeyInput::Char(ch) => self.reduce_char(ch),
            },
        }
    }

    fn reduce_char(&mut self, ch: char) -> Effect {
        match ch.to_ascii_lowercase() {
            '+' | '=' => self.zoom_center(ZOOM_STEP),
            '-' | '_' => self.zoom_center(1.0 / ZOOM_STEP),
            '0' => self.reduce(StudioAction::ZoomFit),
            '1' => self.reduce(StudioAction::ZoomTo(1.0)),
            'v' => self.reduce(StudioAction::SetTool(Tool::Move)),
            'h' => self.reduce(StudioAction::SetTool(Tool::Hand)),
            'f' => self.reduce(StudioAction::SetTool(Tool::Frame)),
            'r' => self.reduce(StudioAction::SetTool(Tool::Rectangle)),
            'o' => self.reduce(StudioAction::SetTool(Tool::Ellipse)),
            't' => self.reduce(StudioAction::SetTool(Tool::Text)),
            'l' => self.reduce(StudioAction::ToggleLayerPanel),
            'i' => self.reduce(StudioAction::ToggleInspector),
            _ => Effect::None,
        }
    }

    fn zoom_center(&mut self, factor: f64) -> Effect {
        self.zoom_about(factor, self.viewport.0 / 2.0, self.viewport.1 / 2.0)
    }

    fn zoom_about(&mut self, factor: f64, ax: f64, ay: f64) -> Effect {
        if !factor.is_finite() || factor <= 0.0 {
            return Effect::None;
        }
        let next = clamp_zoom(self.zoom * factor);
        if (next - self.zoom).abs() < f64::EPSILON {
            return Effect::None;
        }
        let ratio = next / self.zoom;
        self.pan = (
            ax - (ax - self.pan.0) * ratio,
            ay - (ay - self.pan.1) * ratio,
        );
        self.zoom = next;
        Effect::Redraw
    }

    fn pan_by(&mut self, dx: f64, dy: f64) -> Effect {
        if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
            return Effect::None;
        }
        self.pan = (self.pan.0 + dx, self.pan.1 + dy);
        Effect::Redraw
    }

    fn select(&mut self, id: Option<String>) -> Effect {
        let valid = id.filter(|candidate| {
            self.current_page()
                .is_some_and(|page| page.index_of(candidate).is_some())
        });
        if self.selected == valid {
            Effect::None
        } else {
            self.selected = valid;
            Effect::Redraw
        }
    }

    fn select_page(&mut self, index: usize) -> Effect {
        if index >= self.document.pages.len() || index == self.page {
            return Effect::None;
        }
        self.page = index;
        self.selected = None;
        self.hovered = None;
        self.layer_scroll = 0.0;
        self.fit_to_content();
        Effect::Redraw
    }

    fn zoom_to_selection(&mut self) -> Effect {
        let Some(rect) = self.selected_node().and_then(|node| node.abs) else {
            return Effect::None;
        };
        self.fit_rect(&rect);
        Effect::Redraw
    }

    fn fit_to_content(&mut self) {
        match self.current_page().and_then(StudioPage::content_bounds) {
            Some(rect) => self.fit_rect(&rect),
            None => {
                self.zoom = 1.0;
                self.pan = (0.0, 0.0);
            }
        }
    }

    fn fit_rect(&mut self, rect: &Rect) {
        let avail_w = (self.viewport.0 - 2.0 * FIT_MARGIN).max(1.0);
        let avail_h = (self.viewport.1 - 2.0 * FIT_MARGIN).max(1.0);
        let fit = if rect.width > 0.0 && rect.height > 0.0 {
            (avail_w / rect.width).min(avail_h / rect.height)
        } else {
            1.0
        };
        self.zoom = clamp_zoom(fit.min(FIT_MAX_ZOOM));
        let cx = rect.x + rect.width / 2.0;
        let cy = rect.y + rect.height / 2.0;
        self.pan = (
            self.viewport.0 / 2.0 - cx * self.zoom,
            self.viewport.1 / 2.0 - cy * self.zoom,
        );
    }
}

fn clamp_zoom(zoom: f64) -> f64 {
    if zoom.is_finite() {
        zoom.clamp(MIN_ZOOM, MAX_ZOOM)
    } else {
        1.0
    }
}

#[allow(clippy::cast_precision_loss)]
fn to_f64(value: usize) -> f64 {
    value as f64
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn to_usize(value: f64) -> usize {
    if value.is_finite() && value > 0.0 {
        value as usize
    } else {
        0
    }
}

/// Formats a number with at most two decimals and no trailing zeros.
#[must_use]
pub fn format_number(value: f64) -> String {
    if !value.is_finite() {
        return "-".to_owned();
    }
    let mut text = format!("{value:.2}");
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text == "-0" {
        text = "0".to_owned();
    }
    text
}

/// Formats a normalized RGBA color as `#RRGGBB`.
#[must_use]
pub fn color_hex(color: &RgbaColor) -> String {
    let mut out = String::with_capacity(7);
    out.push('#');
    for channel in [color.r, color.g, color.b] {
        let _ = write!(out, "{:02X}", channel_to_u8(channel));
    }
    out
}

/// Converts a normalized channel to an 8-bit value.
#[must_use]
pub fn channel_to_u8(channel: f32) -> u8 {
    let scaled = (channel.clamp(0.0, 1.0) * 255.0).round();
    // The clamp above guarantees 0.0..=255.0, so the truncating cast is exact.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let value = scaled as u8;
    value
}

/// One-letter glyph for a node kind.
#[must_use]
pub fn kind_glyph(kind: &str) -> &'static str {
    match kind {
        "FRAME" | "SECTION" => "#",
        "TEXT" => "T",
        "RECTANGLE" | "ROUNDED_RECTANGLE" => "R",
        "ELLIPSE" => "O",
        "GROUP" => "G",
        "COMPONENT" | "COMPONENT_SET" | "INSTANCE" => "C",
        "VECTOR" | "LINE" | "STAR" | "REGULAR_POLYGON" | "BOOLEAN_OPERATION" => "V",
        _ => "-",
    }
}
