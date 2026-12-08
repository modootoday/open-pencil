//! Headless Studio tests: TSX parsing, reducer, hit testing, painting and `SafeRoot` containment.

use std::path::{Path, PathBuf};

use meari::application::Language;
use open_pencil_core::{CoreError, MockDocumentEngine};

use crate::error::CliError;

use super::canvas::{CanvasModel, render_canvas_rgba};
use super::state::{
    Effect, InputEvent, KeyInput, PointerButton, Rect, StudioAction, StudioDocument, StudioState,
    Tool, format_number,
};
use super::ui::{ChromeLayout, StudioUi, TSX_SOURCES};
use super::{
    DEFAULT_WINDOW_SIZE, launch_studio, load_document, platform_label, prepare_studio,
    render_studio_offscreen_rgba,
};

fn demo_state() -> StudioState {
    StudioState::new(StudioDocument::demo(), (800.0, 600.0))
}

fn temp_root(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("openpencil-studio-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_or_else(|_| std::env::temp_dir(), |()| dir)
}

// ---- TSX workspace -------------------------------------------------------------------------

#[test]
fn tsx_workspace_parses_as_one_meari_module_graph() {
    let ui = StudioUi::load();
    assert!(ui.is_ok(), "{ui:?}");
    let Ok(ui) = ui else { return };
    let names = ui.component_names();
    for expected in [
        "StudioApp",
        "SplitPane",
        "Toolbar",
        "ToolButton",
        "LayerPanel",
        "VirtualList",
        "LayerRow",
        "PageTab",
        "CanvasViewport",
        "Inspector",
        "InspectorField",
        "ContextMenu",
        "ContextAction",
        "StatusBar",
    ] {
        assert!(names.iter().any(|n| n == expected), "missing {expected}");
    }
}

#[test]
fn standalone_tsx_files_parse_and_roundtrip_through_meari() {
    let mut parsed = 0;
    for (name, source) in TSX_SOURCES {
        // Files with component imports need the module graph; the rest parse on their own.
        if source.contains("import { ") {
            assert!(meari::parse(source, Language::Tsx).is_err(), "{name}");
            continue;
        }
        let component = meari::parse(source, Language::Tsx);
        assert!(component.is_ok(), "{name}: {component:?}");
        let Ok(component) = component else { continue };
        for language in [Language::Tsx, Language::Rust] {
            let emitted = meari::emit(&component, language);
            assert!(emitted.is_ok(), "{name}: {emitted:?}");
            let Ok(emitted) = emitted else { continue };
            let reparsed = meari::parse(&emitted.code, language);
            assert!(
                reparsed.is_ok_and(|c| component.semantic_eq(&c)),
                "{name} roundtrip via {language:?}"
            );
        }
        parsed += 1;
    }
    assert!(
        parsed >= 8,
        "expected at least 8 standalone components, got {parsed}"
    );
}

#[test]
fn tsx_props_use_the_bounded_meari_prop_types() {
    let ui = StudioUi::load();
    assert!(ui.is_ok());
    let Ok(ui) = ui else { return };
    let props = ui.prop_names("VirtualList").unwrap_or_default();
    for expected in [
        "label",
        "rows",
        "offset",
        "totalHeight",
        "visibleCount",
        "totalCount",
    ] {
        assert!(
            props.iter().any(|p| p == expected),
            "VirtualList.{expected}"
        );
    }
    assert!(ui.prop_names("DoesNotExist").is_none());
}

#[test]
fn renderer_rejects_unknown_components_and_unbound_props() {
    let ui = StudioUi::load();
    assert!(ui.is_ok());
    let Ok(ui) = ui else { return };
    assert!(matches!(
        ui.render("Nope", &super::ui::Props::new()),
        Err(CliError::Tool(_))
    ));
    assert!(matches!(
        ui.render("StatusBar", &super::ui::Props::new()),
        Err(CliError::Tool(_))
    ));
}

#[test]
fn workspace_html_has_semantic_regions_and_escapes_text() {
    let mut state = demo_state();
    state.reduce(StudioAction::SelectNode(Some("1:2".to_owned())));
    let ui = StudioUi::load();
    assert!(ui.is_ok());
    let Ok(ui) = ui else { return };
    let layout = ChromeLayout::for_state((1280.0, 800.0), &state);
    let html = ui.render_workspace(&state, &layout, platform_label());
    assert!(html.is_ok(), "{html:?}");
    let Ok(html) = html else { return };
    for needle in [
        "role=\"toolbar\"",
        "role=\"tree\"",
        "role=\"treeitem\"",
        "role=\"separator\"",
        "role=\"contentinfo\"",
        "id=\"op-canvas\"",
        "data-action=\"tool:move\"",
        "data-action=\"zoom:fit\"",
        "data-action=\"1:2\"",
        "aria-selected=\"true\"",
        "data-total-count=\"6\"",
        "OpenPencil Studio",
        "Metrics",
        "Typography",
    ] {
        assert!(html.contains(needle), "missing {needle}");
    }
    assert!(!html.contains("onClick"));
    assert!(!html.contains("onclick"));
}

#[test]
fn workspace_html_escapes_hostile_layer_names() {
    let mut document = StudioDocument::demo();
    if let Some(page) = document.pages.first_mut()
        && let Some(node) = page.nodes.get_mut(1)
    {
        node.detail.name = "<script>alert(\"x\")</script>".to_owned();
    }
    let state = StudioState::new(document, (800.0, 600.0));
    let ui = StudioUi::load();
    assert!(ui.is_ok());
    let Ok(ui) = ui else { return };
    let layout = ChromeLayout::for_state((1280.0, 800.0), &state);
    let html = ui
        .render_workspace(&state, &layout, "test")
        .unwrap_or_default();
    assert!(!html.contains("<script>"));
    assert!(html.contains("&lt;script&gt;"));
}

// ---- reducer -------------------------------------------------------------------------------

#[test]
fn zoom_keeps_the_anchor_point_fixed_and_clamps() {
    let mut state = demo_state();
    let (ax, ay) = (200.0, 150.0);
    let before = state.screen_to_world(ax, ay);
    assert_eq!(
        state.reduce(StudioAction::Zoom {
            factor: 2.0,
            ax,
            ay
        }),
        Effect::Redraw
    );
    let after = state.screen_to_world(ax, ay);
    assert!((before.0 - after.0).abs() < 1e-9 && (before.1 - after.1).abs() < 1e-9);
    state.reduce(StudioAction::ZoomTo(1.0e9));
    assert!((state.zoom - super::state::MAX_ZOOM).abs() < f64::EPSILON);
    state.reduce(StudioAction::ZoomTo(1.0e-9));
    assert!((state.zoom - super::state::MIN_ZOOM).abs() < f64::EPSILON);
    assert_eq!(
        state.reduce(StudioAction::Zoom {
            factor: f64::NAN,
            ax,
            ay
        }),
        Effect::None
    );
}

#[test]
fn pan_wheel_and_middle_drag_translate_the_canvas() {
    let mut state = demo_state();
    let start = state.pan;
    state.reduce(StudioAction::Pan { dx: 10.0, dy: -5.0 });
    assert!((state.pan.0 - start.0 - 10.0).abs() < 1e-9);
    assert!((state.pan.1 - start.1 + 5.0).abs() < 1e-9);
    assert_eq!(
        state.reduce(StudioAction::Pan { dx: 0.0, dy: 0.0 }),
        Effect::None
    );

    let before = state.pan;
    state.reduce(StudioAction::Input(InputEvent::Wheel {
        x: 0.0,
        y: 0.0,
        dx: 0.0,
        dy: 2.0,
        lines: true,
        zoom_modifier: false,
    }));
    assert!((state.pan.1 - before.1 - 80.0).abs() < 1e-9);

    let before = state.pan;
    for event in [
        InputEvent::PointerPressed {
            x: 10.0,
            y: 10.0,
            button: PointerButton::Middle,
        },
        InputEvent::PointerMoved { x: 30.0, y: 25.0 },
        InputEvent::PointerReleased {
            x: 30.0,
            y: 25.0,
            button: PointerButton::Middle,
        },
        InputEvent::PointerMoved { x: 60.0, y: 60.0 },
    ] {
        state.reduce(StudioAction::Input(event));
    }
    assert!((state.pan.0 - before.0 - 20.0).abs() < 1e-9);
    assert!((state.pan.1 - before.1 - 15.0).abs() < 1e-9);
}

#[test]
fn ctrl_wheel_zooms_around_the_cursor() {
    let mut state = demo_state();
    let before = state.zoom;
    state.reduce(StudioAction::Input(InputEvent::Wheel {
        x: 100.0,
        y: 100.0,
        dx: 0.0,
        dy: 3.0,
        lines: true,
        zoom_modifier: true,
    }));
    assert!(state.zoom > before);
    let world = state.screen_to_world(100.0, 100.0);
    state.reduce(StudioAction::Input(InputEvent::Wheel {
        x: 100.0,
        y: 100.0,
        dx: 0.0,
        dy: -3.0,
        lines: true,
        zoom_modifier: true,
    }));
    let again = state.screen_to_world(100.0, 100.0);
    assert!((world.0 - again.0).abs() < 1e-6 && (world.1 - again.1).abs() < 1e-6);
}

#[test]
fn hit_test_picks_the_topmost_visible_node() {
    let state = demo_state();
    let at = |wx: f64, wy: f64| {
        let sx = wx * state.zoom + state.pan.0;
        let sy = wy * state.zoom + state.pan.1;
        state.hit_test(sx, sy).map(|n| n.detail.id.clone())
    };
    // Headline text sits at card (80,60) + (32,28).
    assert_eq!(at(120.0, 100.0).as_deref(), Some("1:2"));
    // Hero rectangle.
    assert_eq!(at(200.0, 200.0).as_deref(), Some("1:3"));
    // Card background where no child lives.
    assert_eq!(at(560.0, 380.0).as_deref(), Some("1:1"));
    // Badge outside the card.
    assert_eq!(at(700.0, 80.0).as_deref(), Some("2:1"));
    // Empty canvas.
    assert_eq!(at(-500.0, -500.0), None);
}

#[test]
fn hit_test_ignores_hidden_subtrees() {
    let mut document = StudioDocument::demo();
    if let Some(page) = document.pages.first_mut() {
        let details: Vec<_> = page
            .nodes
            .iter()
            .map(|node| {
                let mut detail = node.detail.clone();
                if detail.id == "1:1" {
                    detail.visible = false;
                }
                detail
            })
            .collect();
        *page = super::state::StudioPage::from_details(page.summary.clone(), details);
    }
    let state = StudioState::new(document, (800.0, 600.0));
    let sx = 200.0 * state.zoom + state.pan.0;
    let sy = 200.0 * state.zoom + state.pan.1;
    assert!(state.hit_test(sx, sy).is_none());
    let badge_x = 700.0 * state.zoom + state.pan.0;
    let badge_y = 80.0 * state.zoom + state.pan.1;
    assert!(state.hit_test(badge_x, badge_y).is_some());
}

#[test]
fn absolute_bounds_accumulate_parent_offsets() {
    let state = demo_state();
    let page = state.current_page();
    assert!(page.is_some());
    let Some(page) = page else { return };
    let headline = page
        .index_of("1:2")
        .and_then(|i| page.nodes.get(i))
        .and_then(|n| n.abs);
    assert_eq!(headline, Some(Rect::new(112.0, 88.0, 300.0, 36.0)));
    let content = page.content_bounds();
    assert_eq!(content, Some(Rect::new(80.0, 60.0, 680.0, 340.0)));
}

#[test]
fn click_selects_and_clears_and_overlay_follows_the_zoom() {
    let mut state = demo_state();
    let sx = 200.0 * state.zoom + state.pan.0;
    let sy = 200.0 * state.zoom + state.pan.1;
    state.reduce(StudioAction::Input(InputEvent::PointerPressed {
        x: sx,
        y: sy,
        button: PointerButton::Left,
    }));
    assert_eq!(state.selected.as_deref(), Some("1:3"));
    let overlay = state.selection_overlay();
    assert!(overlay.is_some());
    let Some(overlay) = overlay else { return };
    assert!((overlay.width - 456.0 * state.zoom).abs() < 1e-9);
    state.reduce(StudioAction::ZoomTo(2.0));
    let zoomed = state.selection_overlay().unwrap_or_default();
    assert!((zoomed.width - 912.0).abs() < 1e-9);
    // Clicking empty canvas clears the selection.
    state.reduce(StudioAction::HitTest {
        x: -9000.0,
        y: -9000.0,
    });
    assert!(state.selected.is_none());
    assert!(state.selection_overlay().is_none());
    assert_eq!(state.selection_summary(), "No selection");
    assert_eq!(state.inspector().node_name, "Nothing selected");
}

#[test]
fn select_node_rejects_unknown_ids_and_hover_is_idempotent() {
    let mut state = demo_state();
    assert_eq!(
        state.reduce(StudioAction::SelectNode(Some("9:9".to_owned()))),
        Effect::None
    );
    assert!(state.selected.is_none());
    assert_eq!(
        state.reduce(StudioAction::SelectNode(Some("1:4".to_owned()))),
        Effect::Redraw
    );
    assert_eq!(
        state.reduce(StudioAction::HoverNode(Some("1:3".to_owned()))),
        Effect::Redraw
    );
    assert_eq!(
        state.reduce(StudioAction::HoverNode(Some("1:3".to_owned()))),
        Effect::None
    );
    assert!(state.hover_overlay().is_some());
    let inspector = state.inspector();
    assert_eq!(inspector.node_name, "Avatar");
    assert_eq!(inspector.width, "64");
    assert_eq!(inspector.fill_hex, "#FA7359");
}

#[test]
fn page_selection_switches_pages_and_resets_selection() {
    let mut document = StudioDocument::demo();
    let mut second = document.pages.first().cloned().unwrap_or_else(empty_page);
    second.summary.index = 1;
    second.summary.name = "Second".to_owned();
    second.nodes.truncate(2);
    document.pages.push(second);
    let mut state = StudioState::new(document, (800.0, 600.0));
    state.reduce(StudioAction::SelectNode(Some("1:3".to_owned())));
    assert_eq!(state.reduce(StudioAction::SelectPage(1)), Effect::Redraw);
    assert_eq!(state.page, 1);
    assert!(state.selected.is_none());
    assert_eq!(state.reduce(StudioAction::SelectPage(1)), Effect::None);
    assert_eq!(state.reduce(StudioAction::SelectPage(7)), Effect::None);
    assert_eq!(
        state.reduce(StudioAction::Command("page:0".to_owned())),
        Effect::Redraw
    );
    assert_eq!(state.page, 0);
}

fn empty_page() -> super::state::StudioPage {
    super::state::StudioPage {
        summary: open_pencil_core::PageSummary {
            index: 0,
            name: String::new(),
            occurrence_count: 0,
        },
        nodes: Vec::new(),
    }
}

#[test]
fn panel_toggles_change_the_chrome_layout() {
    let mut state = demo_state();
    let full = ChromeLayout::for_state((1280.0, 800.0), &state).canvas_rect();
    state.reduce(StudioAction::ToggleLayerPanel);
    assert!(!state.layers_visible);
    let no_layers = ChromeLayout::for_state((1280.0, 800.0), &state).canvas_rect();
    assert!((no_layers.width - full.width - 240.0).abs() < 1e-9);
    state.reduce(StudioAction::ToggleInspector);
    let none = ChromeLayout::for_state((1280.0, 800.0), &state).canvas_rect();
    assert!((none.width - no_layers.width - 280.0).abs() < 1e-9);
    state.reduce(StudioAction::ToggleLayerPanel);
    state.reduce(StudioAction::ToggleInspector);
    assert!(state.layers_visible && state.inspector_visible);
}

#[test]
fn keyboard_commands_drive_tools_zoom_and_selection() {
    let mut state = demo_state();
    state.reduce(StudioAction::Input(InputEvent::Key {
        key: KeyInput::Char('H'),
    }));
    assert_eq!(state.tool, Tool::Hand);
    state.reduce(StudioAction::Input(InputEvent::Key {
        key: KeyInput::Char('r'),
    }));
    assert_eq!(state.tool, Tool::Rectangle);
    state.reduce(StudioAction::Input(InputEvent::Key {
        key: KeyInput::Char('1'),
    }));
    assert!((state.zoom - 1.0).abs() < 1e-9);
    state.reduce(StudioAction::Input(InputEvent::Key {
        key: KeyInput::Char('+'),
    }));
    assert!((state.zoom - 1.25).abs() < 1e-9);
    state.reduce(StudioAction::Input(InputEvent::Key {
        key: KeyInput::Char('-'),
    }));
    assert!((state.zoom - 1.0).abs() < 1e-9);
    state.reduce(StudioAction::Input(InputEvent::Key {
        key: KeyInput::Char('l'),
    }));
    assert!(!state.layers_visible);
    state.reduce(StudioAction::SelectNode(Some("1:3".to_owned())));
    state.reduce(StudioAction::Input(InputEvent::Key {
        key: KeyInput::Escape,
    }));
    assert!(state.selected.is_none());
    assert_eq!(
        state.reduce(StudioAction::Input(InputEvent::Key {
            key: KeyInput::Char('z')
        })),
        Effect::None
    );
}

#[test]
fn hand_tool_drag_pans_instead_of_selecting() {
    let mut state = demo_state();
    state.reduce(StudioAction::SetTool(Tool::Hand));
    let before = state.pan;
    state.reduce(StudioAction::Input(InputEvent::PointerPressed {
        x: 100.0,
        y: 100.0,
        button: PointerButton::Left,
    }));
    state.reduce(StudioAction::Input(InputEvent::PointerMoved {
        x: 140.0,
        y: 90.0,
    }));
    state.reduce(StudioAction::Input(InputEvent::PointerReleased {
        x: 140.0,
        y: 90.0,
        button: PointerButton::Left,
    }));
    assert!(state.selected.is_none());
    assert!((state.pan.0 - before.0 - 40.0).abs() < 1e-9);
    assert!((state.pan.1 - before.1 + 10.0).abs() < 1e-9);
}

#[test]
fn context_menu_commands_and_effects() {
    let mut state = demo_state();
    let sx = 200.0 * state.zoom + state.pan.0;
    let sy = 200.0 * state.zoom + state.pan.1;
    state.reduce(StudioAction::Input(InputEvent::PointerPressed {
        x: sx,
        y: sy,
        button: PointerButton::Right,
    }));
    assert_eq!(state.selected.as_deref(), Some("1:3"));
    assert_eq!(state.context_menu, Some((sx, sy)));
    assert_eq!(
        state.reduce(StudioAction::Command("menu:copy-id".to_owned())),
        Effect::CopyText("1:3".to_owned())
    );
    assert!(state.context_menu.is_none());
    state.reduce(StudioAction::Command("menu:zoom-selection".to_owned()));
    assert!(state.zoom > 1.0);
    assert_eq!(
        state.reduce(StudioAction::Command("menu:deselect".to_owned())),
        Effect::Redraw
    );
    assert_eq!(
        state.reduce(StudioAction::Command("menu:copy-id".to_owned())),
        Effect::None
    );
    assert_eq!(
        state.reduce(StudioAction::Command("menu:quit".to_owned())),
        Effect::Exit
    );
    // Layer row actions carry raw node ids, which may contain ':'.
    assert_eq!(
        state.reduce(StudioAction::Command("1:5".to_owned())),
        Effect::Redraw
    );
    assert_eq!(state.selected.as_deref(), Some("1:5"));
    assert_eq!(
        state.reduce(StudioAction::Command("unknown:thing".to_owned())),
        Effect::None
    );
}

#[test]
fn layer_window_virtualizes_large_pages() {
    let mut details = vec![super::state::StudioPage::from_details(
        open_pencil_core::PageSummary {
            index: 0,
            name: "Big".to_owned(),
            occurrence_count: 0,
        },
        Vec::new(),
    )];
    let demo = StudioDocument::demo();
    let template = demo
        .pages
        .first()
        .and_then(|p| p.nodes.get(3))
        .map(|n| n.detail.clone());
    assert!(template.is_some());
    let Some(template) = template else { return };
    let mut nodes = vec![
        demo.pages
            .first()
            .map(|p| p.nodes[0].detail.clone())
            .unwrap_or_else(|| template.clone()),
    ];
    for index in 0..5000 {
        let mut detail = template.clone();
        detail.id = format!("9:{index}");
        detail.depth = 1;
        nodes.push(detail);
    }
    details[0] = super::state::StudioPage::from_details(details[0].summary.clone(), nodes);
    let mut state = StudioState::new(
        StudioDocument {
            title: "Big".to_owned(),
            pages: details,
        },
        (800.0, 600.0),
    );
    let window = state.layer_window(700.0);
    assert_eq!(window.total_count, 5000);
    assert!(
        window.rows.len() < 60,
        "rendered {} rows",
        window.rows.len()
    );
    assert!((window.total_height - 5000.0 * 24.0).abs() < 1e-9);
    state.reduce(StudioAction::ScrollLayers(24.0 * 1000.0));
    let scrolled = state.layer_window(700.0);
    assert_eq!(scrolled.rows.first().map(|r| r.id.as_str()), Some("9:1000"));
    assert!((scrolled.offset - 24_000.0).abs() < 1e-9);
    state.reduce(StudioAction::ScrollLayers(1.0e12));
    let end = state.layer_window(700.0);
    assert_eq!(end.rows.last().map(|r| r.id.as_str()), Some("9:4999"));
}

#[test]
fn status_summary_and_number_formatting() {
    let state = demo_state();
    let summary = state.status_summary();
    assert!(summary.starts_with("Untitled | page Welcome | 6 layers | "));
    assert_eq!(format_number(12.0), "12");
    assert_eq!(format_number(12.5), "12.5");
    assert_eq!(format_number(0.126), "0.13");
    assert_eq!(format_number(-0.001), "0");
    assert_eq!(format_number(f64::NAN), "-");
}

#[test]
fn engine_documents_load_through_the_document_engine_contract() {
    let engine = MockDocumentEngine;
    let document = StudioDocument::from_engine(&engine, Path::new("demo.fig"), "demo");
    assert!(document.is_ok(), "{document:?}");
    let Ok(document) = document else { return };
    assert_eq!(document.pages.len(), 1);
    let page = &document.pages[0];
    assert!(page.index_of("1:2").is_some());
    let state = StudioState::new(document, (800.0, 600.0));
    assert!(state.status_summary().contains("page Page 1"));
}

// ---- canvas and offscreen rendering --------------------------------------------------------

fn distinct_colors(rgba: &[u8]) -> usize {
    let mut seen = std::collections::BTreeSet::new();
    for pixel in rgba.as_chunks::<4>().0 {
        seen.insert(*pixel);
    }
    seen.len()
}

#[test]
fn canvas_scene_rasterizes_deterministically_on_the_cpu() {
    let state = demo_state();
    let model = CanvasModel::from_state(&state);
    assert_eq!(model.nodes.len(), 6);
    let first = render_canvas_rgba(&model, 320, 240);
    let second = render_canvas_rgba(&model, 320, 240);
    assert_eq!(first.len(), 320 * 240 * 4);
    assert_eq!(first, second);
    assert!(distinct_colors(&first) > 6, "frame looks empty");
}

#[test]
fn canvas_frame_reflects_selection_zoom_and_pan() {
    let mut state = demo_state();
    let base = render_canvas_rgba(&CanvasModel::from_state(&state), 400, 300);
    state.reduce(StudioAction::SelectNode(Some("1:3".to_owned())));
    let selected = render_canvas_rgba(&CanvasModel::from_state(&state), 400, 300);
    assert!(base != selected, "selection overlay not painted");
    state.reduce(StudioAction::Pan { dx: 25.0, dy: 25.0 });
    let panned = render_canvas_rgba(&CanvasModel::from_state(&state), 400, 300);
    assert!(selected != panned, "pan not reflected");
    state.reduce(StudioAction::ZoomTo(0.5));
    let zoomed = render_canvas_rgba(&CanvasModel::from_state(&state), 400, 300);
    assert!(panned != zoomed, "zoom not reflected");
}

#[test]
fn canvas_paints_the_fill_color_at_the_node_center() {
    let mut state = demo_state();
    state.reduce(StudioAction::ZoomTo(1.0));
    state.pan = (0.0, 0.0);
    let model = CanvasModel::from_state(&state);
    let rgba = render_canvas_rgba(&model, 800, 600);
    // Hero rectangle (card 80,60 + 32,84; 456x148) filled with (0.05, 0.6, 1.0).
    let (x, y) = (80 + 32 + 228, 60 + 84 + 74);
    let offset = (y * 800 + x) * 4;
    assert_eq!(&rgba[offset..offset + 4], &[13, 153, 255, 255]);
}

#[test]
fn offscreen_workspace_frame_is_non_empty_and_deterministic() {
    let state = demo_state();
    let first = render_studio_offscreen_rgba(&state, 1280, 800);
    let second = render_studio_offscreen_rgba(&state, 1280, 800);
    assert!(first.is_ok(), "{first:?}");
    let (Ok(first), Ok(second)) = (first, second) else {
        return;
    };
    assert_eq!(first.len(), 1280 * 800 * 4);
    assert_eq!(first, second);
    assert!(distinct_colors(&first) > 12);
    // Toolbar is the dark chrome color (#2c2c2c) at the very top-right corner area.
    let top_right = (5 * 1280 + 700) * 4;
    assert_eq!(&first[top_right..top_right + 3], &[0x2c, 0x2c, 0x2c]);
    // Hero rectangle blue shows through the canvas custom paint surface.
    assert!(
        first
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] == 13 && p[1] == 153 && p[2] == 255),
        "canvas surface content missing"
    );
}

#[test]
fn offscreen_frame_changes_when_panels_toggle_or_selection_changes() {
    let mut state = demo_state();
    let base = render_studio_offscreen_rgba(&state, 960, 600).unwrap_or_default();
    state.reduce(StudioAction::SelectNode(Some("1:2".to_owned())));
    let selected = render_studio_offscreen_rgba(&state, 960, 600).unwrap_or_default();
    assert!(
        base != selected,
        "selection not reflected in the workspace frame"
    );
    state.reduce(StudioAction::ToggleInspector);
    let toggled = render_studio_offscreen_rgba(&state, 960, 600).unwrap_or_default();
    assert!(selected != toggled, "inspector toggle not reflected");
    assert!(!toggled.is_empty());
}

#[test]
fn layout_engine_agrees_with_the_chrome_layout_geometry() {
    let ui = StudioUi::load();
    assert!(ui.is_ok());
    let Ok(ui) = ui else { return };
    for (layers, inspector) in [(true, true), (false, true), (true, false), (false, false)] {
        let mut state = demo_state();
        state.layers_visible = layers;
        state.inspector_visible = inspector;
        let frame = super::canvas::render_workspace_frame(&ui, &state, (1280, 800), 1.0, "test");
        assert!(frame.is_ok(), "{frame:?}");
        let Ok(frame) = frame else { return };
        let expected = ChromeLayout::for_state((1280.0, 800.0), &state).canvas_rect();
        let actual = frame.canvas_rect;
        assert!(actual.is_some(), "canvas element not laid out");
        let Some(actual) = actual else { return };
        assert!(
            (actual.x - expected.x).abs() <= 1.5
                && (actual.y - expected.y).abs() <= 1.5
                && (actual.width - expected.width).abs() <= 1.5
                && (actual.height - expected.height).abs() <= 1.5,
            "layers={layers} inspector={inspector}: layout {actual:?} vs chrome {expected:?}"
        );
    }
}

#[test]
fn chrome_clicks_resolve_data_actions_through_the_layout_tree() {
    let ui = StudioUi::load();
    assert!(ui.is_ok());
    let Ok(ui) = ui else { return };
    let state = demo_state();
    // First layer row (Card) sits below header (32) + toolbar (40) + page tabs.
    let row =
        super::window::chrome_action_at(&ui, &state, (1280, 800), 1.0, (120.0, 40.0 + 63.0 + 12.0));
    assert_eq!(row.ok().flatten().as_deref(), Some("1:1"));
    // Move tool is the first button after the brand block; scan the toolbar for tool actions.
    let mut found = Vec::new();
    for x in (0..1280).step_by(4) {
        if let Ok(Some(action)) =
            super::window::chrome_action_at(&ui, &state, (1280, 800), 1.0, (f64::from(x), 20.0))
            && !found.contains(&action)
        {
            found.push(action);
        }
    }
    for expected in [
        "tool:move",
        "tool:hand",
        "zoom:in",
        "zoom:fit",
        "toggle:inspector",
    ] {
        assert!(
            found.iter().any(|a| a == expected),
            "missing {expected} in {found:?}"
        );
    }
}

// ---- host, SafeRoot ------------------------------------------------------------------------

#[test]
fn platform_adapter_reports_a_known_family() {
    assert!(["windows", "macos", "unix"].contains(&platform_label()));
}

#[test]
fn demo_launch_state_builds_without_a_window() {
    let root = temp_root("demo");
    let prepared = prepare_studio(None, &root);
    assert!(prepared.is_ok(), "{:?}", prepared.as_ref().err());
    let Ok((state, _ui)) = prepared else { return };
    assert_eq!(state.document.title, "Untitled");
    let canvas = ChromeLayout {
        width: f64::from(DEFAULT_WINDOW_SIZE.0),
        height: f64::from(DEFAULT_WINDOW_SIZE.1),
        layers: true,
        inspector: true,
    }
    .canvas_rect();
    assert!((state.viewport.0 - canvas.width).abs() < 1e-9);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn safe_root_rejects_traversal_before_any_window_opens() {
    let root = temp_root("traversal");
    for candidate in ["../outside.fig", "nested/../../outside.fig"] {
        let loaded = load_document(Some(Path::new(candidate)), &root);
        assert!(
            matches!(loaded, Err(CliError::Core(CoreError::PathOutsideRoot(_)))),
            "{candidate}: {loaded:?}"
        );
        let launched = launch_studio(Some(Path::new(candidate)), &root);
        assert!(
            matches!(launched, Err(CliError::Core(CoreError::PathOutsideRoot(_)))),
            "{candidate}: {launched:?}"
        );
    }
    let outside = std::env::temp_dir().join("openpencil-studio-outside.fig");
    let absolute = launch_studio(Some(&outside), &root);
    assert!(
        matches!(absolute, Err(CliError::Core(CoreError::PathOutsideRoot(_)))),
        "{absolute:?}"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn missing_files_inside_the_root_surface_io_errors() {
    let root = temp_root("missing");
    let loaded = load_document(Some(Path::new("absent.fig")), &root);
    assert!(
        matches!(loaded, Err(CliError::Core(CoreError::Io(_)))),
        "{loaded:?}"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn real_fig_documents_load_select_and_render_end_to_end() {
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../verify/fixtures/circle-text.fig");
    if !fixture.exists() {
        // Sparse worktrees may omit `verify/`; the loader is still covered by the engine tests.
        return;
    }
    let root = temp_root("fig");
    let copied = std::fs::copy(&fixture, root.join("design.fig"));
    assert!(copied.is_ok(), "{copied:?}");

    let document = load_document(Some(Path::new("design.fig")), &root);
    assert!(document.is_ok(), "{document:?}");
    let Ok(document) = document else { return };
    assert_eq!(document.title, "design");
    assert!(!document.pages.is_empty());
    let mut state = StudioState::new(document, (800.0, 600.0));
    let first_node = state
        .current_page()
        .and_then(|page| {
            page.nodes
                .iter()
                .find(|n| !n.is_page_root() && n.abs.is_some())
        })
        .map(|n| (n.detail.id.clone(), n.abs));
    assert!(
        first_node.is_some(),
        "fixture should contain a paintable layer"
    );
    let Some((id, Some(abs))) = first_node else {
        return;
    };
    // Selecting through a click at the layer center must pick that layer or one above it.
    let (sx, sy) = (
        (abs.x + abs.width / 2.0) * state.zoom + state.pan.0,
        (abs.y + abs.height / 2.0) * state.zoom + state.pan.1,
    );
    state.reduce(StudioAction::HitTest { x: sx, y: sy });
    assert!(state.selected.is_some());
    state.reduce(StudioAction::SelectNode(Some(id.clone())));
    assert_eq!(state.selected.as_deref(), Some(id.as_str()));
    assert!(state.selection_overlay().is_some());
    let frame = render_studio_offscreen_rgba(&state, 960, 600);
    assert!(frame.is_ok_and(|rgba| rgba.len() == 960 * 600 * 4));
    let _ = std::fs::remove_dir_all(root);
}
