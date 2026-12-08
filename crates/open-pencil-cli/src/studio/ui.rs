//! TSX workspace loading and static HTML rendering.
//!
//! The workspace components live in the repository `studio/` directory and are embedded at
//! build time. `meari` parses them (single files and the import graph); this module lowers the
//! parsed [`Component`] trees to an HTML string that `blitz` can lay out and paint.

use std::collections::BTreeMap;

use meari::domain::{Component, Node, NodeKind, Value, build::BuildPath, node_slots::NodeSlot};

use crate::error::CliError;

use super::state::{StudioState, Tool};

/// Embedded TSX workspace sources keyed by their file name.
pub const TSX_SOURCES: [(&str, &str); 14] = [
    ("app.tsx", include_str!("../../../../studio/app.tsx")),
    (
        "canvas-viewport.tsx",
        include_str!("../../../../studio/canvas-viewport.tsx"),
    ),
    (
        "context-action.tsx",
        include_str!("../../../../studio/context-action.tsx"),
    ),
    (
        "context-menu.tsx",
        include_str!("../../../../studio/context-menu.tsx"),
    ),
    (
        "inspector-field.tsx",
        include_str!("../../../../studio/inspector-field.tsx"),
    ),
    (
        "inspector.tsx",
        include_str!("../../../../studio/inspector.tsx"),
    ),
    (
        "layer-panel.tsx",
        include_str!("../../../../studio/layer-panel.tsx"),
    ),
    (
        "layer-row.tsx",
        include_str!("../../../../studio/layer-row.tsx"),
    ),
    (
        "page-tab.tsx",
        include_str!("../../../../studio/page-tab.tsx"),
    ),
    (
        "split-pane.tsx",
        include_str!("../../../../studio/split-pane.tsx"),
    ),
    (
        "status-bar.tsx",
        include_str!("../../../../studio/status-bar.tsx"),
    ),
    (
        "tool-button.tsx",
        include_str!("../../../../studio/tool-button.tsx"),
    ),
    (
        "toolbar.tsx",
        include_str!("../../../../studio/toolbar.tsx"),
    ),
    (
        "virtual-list.tsx",
        include_str!("../../../../studio/virtual-list.tsx"),
    ),
];

/// Embedded Studio stylesheet.
pub const STUDIO_CSS: &str = include_str!("../../../../studio/studio.css");

/// Toolbar height in logical pixels (mirrors `studio.css`).
pub const TOOLBAR_HEIGHT: f64 = 40.0;
/// Status bar height in logical pixels (mirrors `studio.css`).
pub const STATUS_HEIGHT: f64 = 24.0;
/// Layers panel width in logical pixels.
pub const LAYERS_WIDTH: f64 = 240.0;
/// Inspector panel width in logical pixels.
pub const INSPECTOR_WIDTH: f64 = 280.0;
/// Split pane divider width in logical pixels.
pub const DIVIDER_WIDTH: f64 = 1.0;
/// Maximum component nesting depth accepted by the static renderer.
const MAX_RENDER_DEPTH: usize = 48;

/// Geometry of the Studio chrome for a window size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChromeLayout {
    /// Window width in logical pixels.
    pub width: f64,
    /// Window height in logical pixels.
    pub height: f64,
    /// Layers panel visible.
    pub layers: bool,
    /// Inspector visible.
    pub inspector: bool,
}

impl ChromeLayout {
    /// Layout for `state` inside a window of `size`.
    #[must_use]
    pub fn for_state(size: (f64, f64), state: &StudioState) -> Self {
        Self {
            width: size.0,
            height: size.1,
            layers: state.layers_visible,
            inspector: state.inspector_visible,
        }
    }

    /// Canvas rectangle in window coordinates `(x, y, width, height)`.
    #[must_use]
    pub fn canvas_rect(&self) -> super::state::Rect {
        let left = if self.layers { LAYERS_WIDTH } else { 0.0 } + DIVIDER_WIDTH;
        let right = if self.inspector { INSPECTOR_WIDTH } else { 0.0 } + DIVIDER_WIDTH;
        super::state::Rect::new(
            left,
            TOOLBAR_HEIGHT,
            (self.width - left - right).max(1.0),
            (self.height - TOOLBAR_HEIGHT - STATUS_HEIGHT).max(1.0),
        )
    }

    /// Height available to the layers panel.
    #[must_use]
    pub fn panel_height(&self) -> f64 {
        (self.height - TOOLBAR_HEIGHT - STATUS_HEIGHT).max(1.0)
    }
}

/// A bound prop value for the static renderer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Prop {
    /// Plain text (escaped on output).
    Text(String),
    /// Boolean flag.
    Flag(bool),
    /// Pre-rendered, trusted HTML (produced by this module only).
    Html(String),
}

/// Prop bag for one component invocation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Props(BTreeMap<String, Prop>);

impl Props {
    /// Creates an empty prop bag.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a text prop.
    #[must_use]
    pub fn text(mut self, name: &str, value: impl Into<String>) -> Self {
        self.0.insert(name.to_owned(), Prop::Text(value.into()));
        self
    }

    /// Adds a boolean prop.
    #[must_use]
    pub fn flag(mut self, name: &str, value: bool) -> Self {
        self.0.insert(name.to_owned(), Prop::Flag(value));
        self
    }

    /// Adds a pre-rendered HTML prop.
    #[must_use]
    pub fn html(mut self, name: &str, value: impl Into<String>) -> Self {
        self.0.insert(name.to_owned(), Prop::Html(value.into()));
        self
    }
}

/// Parsed TSX component registry plus the static renderer.
#[derive(Debug, Clone)]
pub struct StudioUi {
    components: BTreeMap<String, Component>,
}

impl StudioUi {
    /// Parses every embedded TSX module with `meari`.
    pub fn load() -> Result<Self, CliError> {
        Self::from_sources(&TSX_SOURCES)
    }

    /// Parses the given `(file name, source)` pairs as one `meari` module graph.
    pub fn from_sources(sources: &[(&str, &str)]) -> Result<Self, CliError> {
        let mut inputs: BTreeMap<BuildPath, String> = BTreeMap::new();
        for (name, source) in sources {
            let path = build_path(name)?;
            inputs.insert(path, (*source).to_owned());
        }
        let mut components = BTreeMap::new();
        for (name, _) in sources {
            let entry = build_path(name)?;
            let graph = meari::parse_module_graph(&entry, &inputs).map_err(|err| {
                CliError::Tool(format!(
                    "studio TSX {}: {} ({})",
                    name, err.diagnostic.message, err.diagnostic.code
                ))
            })?;
            for module in graph.modules.into_values() {
                components.insert(module.component.name.clone(), module.component);
            }
        }
        Ok(Self { components })
    }

    /// Names of every registered component.
    #[must_use]
    pub fn component_names(&self) -> Vec<String> {
        self.components.keys().cloned().collect()
    }

    /// Declared prop names of a component.
    #[must_use]
    pub fn prop_names(&self, name: &str) -> Option<Vec<String>> {
        self.components
            .get(name)
            .map(|component| component.props.iter().map(|p| p.name.clone()).collect())
    }

    /// Renders a registered component to HTML with the given props.
    pub fn render(&self, name: &str, props: &Props) -> Result<String, CliError> {
        let component = self
            .components
            .get(name)
            .ok_or_else(|| CliError::Tool(format!("studio component not found: {name}")))?;
        let mut out = String::new();
        self.render_node(&component.root, props, 0, &mut out)?;
        Ok(out)
    }

    fn render_node(
        &self,
        node: &Node,
        scope: &Props,
        depth: usize,
        out: &mut String,
    ) -> Result<(), CliError> {
        if depth > MAX_RENDER_DEPTH {
            return Err(CliError::Tool(
                "studio component nesting too deep".to_owned(),
            ));
        }
        match &node.kind {
            NodeKind::Text(value) => self.render_text(value, scope, depth, out),
            NodeKind::Element {
                tag,
                attributes,
                children,
            } => {
                if tag.chars().next().is_some_and(char::is_uppercase) {
                    let child_scope = self.bind_props(attributes, children, scope, depth)?;
                    let component = self.components.get(tag).ok_or_else(|| {
                        CliError::Tool(format!("studio component not found: {tag}"))
                    })?;
                    self.render_node(&component.root, &child_scope, depth + 1, out)
                } else {
                    self.render_element(tag, attributes, children, scope, depth, out)
                }
            }
        }
    }

    fn render_text(
        &self,
        value: &Value,
        scope: &Props,
        depth: usize,
        out: &mut String,
    ) -> Result<(), CliError> {
        match value {
            Value::String(text) => out.push_str(&escape_html(text)),
            Value::Prop(name) => match scope.0.get(name) {
                Some(Prop::Text(text)) => out.push_str(&escape_html(text)),
                Some(Prop::Html(html)) => out.push_str(html),
                Some(Prop::Flag(flag)) => out.push_str(if *flag { "true" } else { "false" }),
                None => {
                    return Err(CliError::Tool(format!("studio prop not bound: {name}")));
                }
            },
            Value::NodeSlot(NodeSlot::Content(nodes)) => {
                for node in nodes {
                    self.render_node(node, scope, depth + 1, out)?;
                }
            }
            Value::NodeSlot(_) => {}
            other => {
                return Err(CliError::Tool(format!(
                    "studio text value unsupported by the static renderer: {other:?}"
                )));
            }
        }
        Ok(())
    }

    fn bind_props(
        &self,
        attributes: &[meari::domain::Attribute],
        children: &[Node],
        scope: &Props,
        depth: usize,
    ) -> Result<Props, CliError> {
        let mut bound = Props::new();
        for attribute in attributes {
            let name = attribute.name.clone();
            match &attribute.value {
                Value::String(text) => {
                    bound.0.insert(name, Prop::Text(text.clone()));
                }
                Value::Bool(flag) => {
                    bound.0.insert(name, Prop::Flag(*flag));
                }
                Value::Prop(source) => {
                    if let Some(value) = scope.0.get(source) {
                        bound.0.insert(name, value.clone());
                    }
                }
                Value::NotProp(source) => {
                    if let Some(Prop::Flag(flag)) = scope.0.get(source) {
                        bound.0.insert(name, Prop::Flag(!flag));
                    }
                }
                Value::NodeSlot(NodeSlot::Content(nodes)) => {
                    let mut html = String::new();
                    for node in nodes {
                        self.render_node(node, scope, depth + 1, &mut html)?;
                    }
                    bound.0.insert(name, Prop::Html(html));
                }
                Value::NodeSlot(_) => {
                    bound.0.insert(name, Prop::Html(String::new()));
                }
                // Callbacks and events are resolved by the host through `data-action`.
                _ => {}
            }
        }
        if !children.is_empty() {
            let mut html = String::new();
            for node in children {
                self.render_node(node, scope, depth + 1, &mut html)?;
            }
            bound.0.insert("children".to_owned(), Prop::Html(html));
        }
        Ok(bound)
    }

    fn render_element(
        &self,
        tag: &str,
        attributes: &[meari::domain::Attribute],
        children: &[Node],
        scope: &Props,
        depth: usize,
        out: &mut String,
    ) -> Result<(), CliError> {
        out.push('<');
        out.push_str(tag);
        let mut style = String::new();
        for attribute in attributes {
            let name = attribute.name.as_str();
            if name.len() > 2 && name.starts_with("on") && name[2..].starts_with(char::is_uppercase)
            {
                continue;
            }
            let resolved = match &attribute.value {
                Value::String(text) => Some(Prop::Text(text.clone())),
                Value::Bool(flag) => Some(Prop::Flag(*flag)),
                Value::Prop(source) => scope.0.get(source).cloned(),
                Value::NotProp(source) => match scope.0.get(source) {
                    Some(Prop::Flag(flag)) => Some(Prop::Flag(!flag)),
                    _ => None,
                },
                Value::Callback(_)
                | Value::CallbackReference(_)
                | Value::BoundCallback(_)
                | Value::Event(_)
                | Value::Input(_) => None,
                other => {
                    return Err(CliError::Tool(format!(
                        "studio attribute {name} unsupported by the static renderer: {other:?}"
                    )));
                }
            };
            let Some(resolved) = resolved else { continue };
            if let Some(property) = name.strip_prefix("data-css-") {
                if let Prop::Text(value) = &resolved
                    && !value.is_empty()
                {
                    style.push_str(property);
                    style.push(':');
                    style.push_str(&escape_attr(value));
                    style.push(';');
                }
                continue;
            }
            let html_name = match name {
                "className" => "class",
                "htmlFor" => "for",
                other => other,
            };
            match resolved {
                Prop::Text(value) => {
                    out.push(' ');
                    out.push_str(html_name);
                    out.push_str("=\"");
                    out.push_str(&escape_attr(&value));
                    out.push('"');
                }
                Prop::Flag(flag) => {
                    if matches!(html_name, "hidden" | "disabled") {
                        if flag {
                            out.push(' ');
                            out.push_str(html_name);
                        }
                    } else {
                        out.push(' ');
                        out.push_str(html_name);
                        out.push_str("=\"");
                        out.push_str(if flag { "true" } else { "false" });
                        out.push('"');
                    }
                }
                Prop::Html(_) => {}
            }
        }
        if !style.is_empty() {
            out.push_str(" style=\"");
            out.push_str(&style);
            out.push('"');
        }
        out.push('>');
        for child in children {
            self.render_node(child, scope, depth + 1, out)?;
        }
        out.push_str("</");
        out.push_str(tag);
        out.push('>');
        Ok(())
    }

    /// Renders the complete workspace for `state` into a standalone HTML document.
    pub fn render_workspace(
        &self,
        state: &StudioState,
        layout: &ChromeLayout,
        platform: &str,
    ) -> Result<String, CliError> {
        let px = |value: f64| format!("{value}px");
        let mut tools = String::new();
        for tool in Tool::ALL {
            tools.push_str(
                &self.render(
                    "ToolButton",
                    &Props::new()
                        .text("action", format!("tool:{}", tool.id()))
                        .text("label", tool.label())
                        .text("glyph", tool.glyph())
                        .flag("active", state.tool == tool),
                )?,
            );
        }
        let page_name = state
            .current_page()
            .map_or_else(String::new, |page| page.summary.name.clone());
        let toolbar = self.render(
            "Toolbar",
            &Props::new()
                .text("documentName", state.document.title.clone())
                .text("pageName", page_name.clone())
                .text("zoomLabel", format!("{}%", state.zoom_percent()))
                .text("activeTool", state.tool.id())
                .html("tools", tools),
        )?;

        let mut pages = String::new();
        for (index, page) in state.document.pages.iter().enumerate() {
            pages.push_str(
                &self.render(
                    "PageTab",
                    &Props::new()
                        .text("action", format!("page:{index}"))
                        .text("label", page.summary.name.clone())
                        .flag("selected", index == state.page),
                )?,
            );
        }
        let window = state.layer_window(layout.panel_height());
        let mut rows = String::new();
        for row in &window.rows {
            rows.push_str(
                &self.render(
                    "LayerRow",
                    &Props::new()
                        .text("nodeId", row.id.clone())
                        .text("label", row.label.clone())
                        .text("kind", row.kind.clone())
                        .text("glyph", row.glyph.clone())
                        .text("indent", px(row.indent))
                        .flag("selected", row.selected)
                        .flag("hovered", row.hovered)
                        .flag("hidden", row.hidden),
                )?,
            );
        }
        let layers = self.render(
            "LayerPanel",
            &Props::new()
                .text("pageName", page_name)
                .html("pages", pages)
                .html("rows", rows)
                .text("offset", px(window.offset))
                .text("totalHeight", px(window.total_height))
                .text("visibleCount", window.rows.len().to_string())
                .text("totalCount", window.total_count.to_string()),
        )?;

        let has_selection = state.selected.is_some();
        let mut items = String::new();
        for (action, label, shortcut, disabled) in [
            ("menu:copy-id", "Copy layer id", "", !has_selection),
            (
                "menu:zoom-selection",
                "Zoom to selection",
                "",
                !has_selection,
            ),
            ("menu:deselect", "Deselect", "Esc", !has_selection),
            ("toggle:layers", "Toggle layers", "L", false),
            ("toggle:inspector", "Toggle inspector", "I", false),
        ] {
            items.push_str(
                &self.render(
                    "ContextAction",
                    &Props::new()
                        .text("action", action)
                        .text("label", label)
                        .text("shortcut", shortcut)
                        .flag("disabled", disabled),
                )?,
            );
        }
        let (menu_x, menu_y) = state.context_menu.unwrap_or((0.0, 0.0));
        let menu = self.render(
            "ContextMenu",
            &Props::new()
                .text("title", "Layer actions")
                .text("left", px(menu_x))
                .text("top", px(menu_y))
                .flag("hidden", state.context_menu.is_none())
                .html("items", items),
        )?;
        let canvas = self.render(
            "CanvasViewport",
            &Props::new()
                .text("hud", state.status_summary())
                .html("menu", menu),
        )?;

        let model = state.inspector();
        let inspector = self.render(
            "Inspector",
            &Props::new()
                .text("nodeName", model.node_name)
                .text("nodeKind", model.node_kind)
                .text("x", model.x)
                .text("y", model.y)
                .text("width", model.width)
                .text("height", model.height)
                .text("opacity", model.opacity)
                .text("radius", model.radius)
                .text("fillHex", model.fill_hex)
                .text("fillOpacity", model.fill_opacity)
                .text("strokeHex", model.stroke_hex)
                .text("strokeWeight", model.stroke_weight)
                .text("layoutMode", model.layout_mode)
                .text("itemSpacing", model.item_spacing)
                .text("padding", model.padding)
                .text("fontFamily", model.font_family)
                .text("fontStyle", model.font_style)
                .text("fontSize", model.font_size)
                .text("lineHeight", model.line_height)
                .text("letterSpacing", model.letter_spacing)
                .text("characters", model.characters),
        )?;
        let status = self.render(
            "StatusBar",
            &Props::new()
                .text("summary", state.status_summary())
                .text("selection", state.selection_summary())
                .text("platform", platform),
        )?;
        let app = self.render(
            "StudioApp",
            &Props::new()
                .html("toolbar", toolbar)
                .html("layers", layers)
                .html("canvas", canvas)
                .html("inspector", inspector)
                .html("status", status)
                .text("layersSize", px(LAYERS_WIDTH))
                .text("inspectorSize", px(INSPECTOR_WIDTH))
                .flag("layersHidden", !layout.layers)
                .flag("inspectorHidden", !layout.inspector),
        )?;
        Ok(format!(
            "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><style>{STUDIO_CSS}</style></head><body>{app}</body></html>"
        ))
    }
}

fn build_path(name: &str) -> Result<BuildPath, CliError> {
    BuildPath::try_from(name.to_owned())
        .map_err(|err| CliError::Tool(format!("invalid studio module path {name}: {err:?}")))
}

/// Escapes text for HTML element content.
#[must_use]
pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            other => out.push(other),
        }
    }
    out
}

/// Escapes text for a double-quoted HTML attribute value.
#[must_use]
pub fn escape_attr(text: &str) -> String {
    escape_html(text).replace('"', "&quot;")
}
