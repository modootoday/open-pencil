//! Interactive `winit` + `softbuffer` window loop.
//!
//! The loop is a thin adapter: all state changes go through [`StudioState::reduce`] and all
//! pixels come from [`render_workspace_frame`], so the same paths are exercised headless.

use std::cell::RefCell;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::rc::Rc;

use meari_platform::{
    ClipboardPort as _, CurrentOs, FileDialogOptions, FileDialogPort as _, FileFilter,
};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, OwnedDisplayHandle};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Window, WindowAttributes, WindowId};

use crate::error::CliError;

use super::canvas::{action_at, render_workspace_frame};
use super::state::{Effect, InputEvent, KeyInput, PointerButton, Rect, StudioAction, StudioState};
use super::ui::{ChromeLayout, StudioUi};
use super::{load_document, platform_label};

const INITIAL_WIDTH: f64 = 1280.0;
const INITIAL_HEIGHT: f64 = 800.0;

type StudioSurface = softbuffer::Surface<OwnedDisplayHandle, Box<dyn Window>>;

/// Resolves the chrome `data-action` under a window-space point by laying out the workspace.
pub fn chrome_action_at(
    ui: &StudioUi,
    state: &StudioState,
    size: (u32, u32),
    scale: f32,
    point: (f64, f64),
) -> Result<Option<String>, CliError> {
    use blitz_dom::DocumentConfig;
    use blitz_html::HtmlDocument;

    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let logical = (
        f64::from(size.0) / f64::from(scale),
        f64::from(size.1) / f64::from(scale),
    );
    let layout = ChromeLayout::for_state(logical, state);
    let html = ui.render_workspace(state, &layout, platform_label())?;
    let mut doc = HtmlDocument::from_html(&html, DocumentConfig::default());
    let _snapshot = doc.resolve_and_snapshot(size.0.max(1), size.1.max(1), scale);
    #[allow(clippy::cast_possible_truncation)]
    let action = action_at(&doc, point.0 as f32, point.1 as f32);
    Ok(action)
}

struct StudioWindowApp {
    state: StudioState,
    ui: StudioUi,
    root: PathBuf,
    surface: Option<StudioSurface>,
    cursor: (f64, f64),
    modifiers: ModifiersState,
    failure: Rc<RefCell<Option<CliError>>>,
}

impl StudioWindowApp {
    fn fail(&mut self, err: CliError) {
        *self.failure.borrow_mut() = Some(err);
    }

    fn failed(&self) -> bool {
        self.failure.borrow().is_some()
    }

    fn scale(&self) -> f64 {
        self.surface
            .as_ref()
            .map_or(1.0, |surface| surface.window().scale_factor())
    }

    fn logical_size(&self) -> (f64, f64) {
        self.surface
            .as_ref()
            .map_or((INITIAL_WIDTH, INITIAL_HEIGHT), |s| {
                let size = s.window().surface_size();
                let scale = s.window().scale_factor();
                (
                    f64::from(size.width) / scale,
                    f64::from(size.height) / scale,
                )
            })
    }

    fn canvas_rect(&self) -> Rect {
        ChromeLayout::for_state(self.logical_size(), &self.state).canvas_rect()
    }

    fn sync_viewport(&mut self) {
        let rect = self.canvas_rect();
        self.state.reduce(StudioAction::Resize {
            width: rect.width,
            height: rect.height,
        });
    }

    fn apply(&mut self, event_loop: &dyn ActiveEventLoop, action: StudioAction) {
        let effect = self.state.reduce(action);
        self.handle_effect(event_loop, effect);
    }

    fn handle_effect(&mut self, event_loop: &dyn ActiveEventLoop, effect: Effect) {
        match effect {
            Effect::None => {}
            Effect::Redraw => self.request_redraw(),
            Effect::CopyText(text) => {
                // Clipboard access is best effort; a missing clipboard must not stop Studio.
                let _ = CurrentOs.write_text(&text);
                self.request_redraw();
            }
            Effect::Exit => event_loop.exit(),
        }
    }

    fn request_redraw(&self) {
        if let Some(surface) = &self.surface {
            surface.window().request_redraw();
        }
    }

    fn open_with_dialog(&mut self) {
        let options = FileDialogOptions {
            title: Some("Open .fig document".to_owned()),
            default_directory: Some(self.root.clone()),
            default_file_name: None,
            filters: vec![FileFilter {
                name: "Figma design".to_owned(),
                extensions: vec!["fig".to_owned()],
            }],
        };
        let Ok(path) = CurrentOs.open_file(&options) else {
            return;
        };
        match load_document(Some(&path), &self.root) {
            Ok(document) => {
                let viewport = self.canvas_rect();
                self.state = StudioState::new(document, (viewport.width, viewport.height));
                self.request_redraw();
            }
            Err(err) => self.fail(err),
        }
    }

    fn redraw(&mut self) {
        let Some(surface) = self.surface.as_mut() else {
            return;
        };
        let size = surface.window().surface_size();
        let scale = surface.window().scale_factor();
        let (Some(width), Some(height)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            return;
        };
        #[allow(clippy::cast_possible_truncation)]
        let frame = render_workspace_frame(
            &self.ui,
            &self.state,
            (size.width, size.height),
            scale as f32,
            platform_label(),
        );
        let frame = match frame {
            Ok(frame) => frame,
            Err(err) => {
                self.fail(err);
                return;
            }
        };
        if surface.resize(width, height).is_err() {
            return;
        }
        surface.window().pre_present_notify();
        let Ok(mut buffer) = surface.buffer_mut() else {
            return;
        };
        let (pixels, _) = frame.rgba.as_chunks::<4>();
        for (pixel, rgba) in buffer.iter_mut().zip(pixels) {
            *pixel = u32::from(rgba[0]) << 16 | u32::from(rgba[1]) << 8 | u32::from(rgba[2]);
        }
        let _ = buffer.present();
    }

    fn local(&self, rect: &Rect) -> (f64, f64) {
        (self.cursor.0 - rect.x, self.cursor.1 - rect.y)
    }
}

impl ApplicationHandler for StudioWindowApp {
    fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        let attributes = WindowAttributes::default()
            .with_title(format!("OpenPencil Studio - {}", self.state.document.title))
            .with_surface_size(winit::dpi::LogicalSize::new(INITIAL_WIDTH, INITIAL_HEIGHT));
        let window = match event_loop.create_window(attributes) {
            Ok(window) => window,
            Err(err) => {
                self.fail(CliError::Tool(format!("studio window: {err}")));
                event_loop.exit();
                return;
            }
        };
        let context = match softbuffer::Context::new(event_loop.owned_display_handle()) {
            Ok(context) => context,
            Err(err) => {
                self.fail(CliError::Tool(format!("studio display: {err}")));
                event_loop.exit();
                return;
            }
        };
        match softbuffer::Surface::new(&context, window) {
            Ok(surface) => self.surface = Some(surface),
            Err(err) => {
                self.fail(CliError::Tool(format!("studio surface: {err}")));
                event_loop.exit();
                return;
            }
        }
        self.sync_viewport();
        self.state.reduce(StudioAction::ZoomFit);
        self.request_redraw();
    }

    fn window_event(&mut self, event_loop: &dyn ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::SurfaceResized(_) => {
                self.sync_viewport();
                self.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                self.redraw();
                if self.failed() {
                    event_loop.exit();
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
            }
            WindowEvent::PointerMoved { position, .. } => {
                let scale = self.scale();
                self.cursor = (position.x / scale, position.y / scale);
                let rect = self.canvas_rect();
                if rect.contains(self.cursor.0, self.cursor.1) {
                    let (x, y) = self.local(&rect);
                    self.apply(
                        event_loop,
                        StudioAction::Input(InputEvent::PointerMoved { x, y }),
                    );
                }
            }
            WindowEvent::PointerButton {
                state,
                position,
                button,
                ..
            } => {
                let scale = self.scale();
                self.cursor = (position.x / scale, position.y / scale);
                let Some(button) = button.mouse_button().and_then(map_button) else {
                    return;
                };
                let rect = self.canvas_rect();
                let inside = rect.contains(self.cursor.0, self.cursor.1);
                let (x, y) = self.local(&rect);
                match (state, inside) {
                    (ElementState::Pressed, true) => self.apply(
                        event_loop,
                        StudioAction::Input(InputEvent::PointerPressed { x, y, button }),
                    ),
                    (ElementState::Released, _) => self.apply(
                        event_loop,
                        StudioAction::Input(InputEvent::PointerReleased { x, y, button }),
                    ),
                    (ElementState::Pressed, false) => {
                        if button == PointerButton::Left {
                            self.chrome_click(event_loop);
                        }
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy, lines) = match delta {
                    MouseScrollDelta::LineDelta(dx, dy) => (f64::from(dx), f64::from(dy), true),
                    MouseScrollDelta::PixelDelta(pos) => (pos.x, pos.y, false),
                    _ => return,
                };
                let rect = self.canvas_rect();
                if rect.contains(self.cursor.0, self.cursor.1) {
                    let (x, y) = self.local(&rect);
                    let zoom_modifier = self.modifiers.control_key() || self.modifiers.meta_key();
                    // Positive wheel deltas scroll content up; invert so wheel-up zooms in.
                    self.apply(
                        event_loop,
                        StudioAction::Input(InputEvent::Wheel {
                            x,
                            y,
                            dx,
                            dy: if zoom_modifier { dy } else { -dy },
                            lines,
                            zoom_modifier,
                        }),
                    );
                } else if self.cursor.0 < rect.x {
                    let scale = if lines { 40.0 } else { 1.0 };
                    self.apply(event_loop, StudioAction::ScrollLayers(-dy * scale));
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                let open_chord = (self.modifiers.control_key() || self.modifiers.meta_key())
                    && matches!(&event.logical_key, Key::Character(text) if text.eq_ignore_ascii_case("o"));
                if open_chord {
                    self.open_with_dialog();
                    return;
                }
                let key = match &event.logical_key {
                    Key::Named(NamedKey::Escape) => Some(KeyInput::Escape),
                    Key::Character(text) => {
                        let mut chars = text.chars();
                        match (chars.next(), chars.next()) {
                            (Some(ch), None) => Some(KeyInput::Char(ch)),
                            _ => None,
                        }
                    }
                    _ => None,
                };
                if let Some(key) = key
                    && !(self.modifiers.control_key() || self.modifiers.meta_key())
                {
                    self.apply(event_loop, StudioAction::Input(InputEvent::Key { key }));
                }
            }
            _ => {}
        }
        if self.failed() {
            event_loop.exit();
        }
    }
}

impl StudioWindowApp {
    fn chrome_click(&mut self, event_loop: &dyn ActiveEventLoop) {
        let Some(surface) = self.surface.as_ref() else {
            return;
        };
        let size = surface.window().surface_size();
        let scale = surface.window().scale_factor();
        #[allow(clippy::cast_possible_truncation)]
        let action = chrome_action_at(
            &self.ui,
            &self.state,
            (size.width, size.height),
            scale as f32,
            self.cursor,
        );
        match action {
            Ok(Some(action)) => {
                self.apply(event_loop, StudioAction::Command(action));
                self.sync_viewport();
            }
            Ok(None) => self.apply(event_loop, StudioAction::CloseContextMenu),
            Err(err) => self.fail(err),
        }
    }
}

const fn map_button(button: winit::event::MouseButton) -> Option<PointerButton> {
    match button {
        winit::event::MouseButton::Left => Some(PointerButton::Left),
        winit::event::MouseButton::Middle => Some(PointerButton::Middle),
        winit::event::MouseButton::Right => Some(PointerButton::Right),
        _ => None,
    }
}

/// Runs the interactive Studio window until it is closed.
pub fn run_window(state: StudioState, ui: StudioUi, root: PathBuf) -> Result<(), CliError> {
    let event_loop = EventLoop::new()
        .map_err(|err| CliError::Tool(format!("studio event loop unavailable: {err}")))?;
    // `run_app` consumes the handler, so failures are reported through a shared slot.
    let failure: Rc<RefCell<Option<CliError>>> = Rc::new(RefCell::new(None));
    let app = StudioWindowApp {
        state,
        ui,
        root,
        surface: None,
        cursor: (0.0, 0.0),
        modifiers: ModifiersState::default(),
        failure: Rc::clone(&failure),
    };
    event_loop
        .run_app(app)
        .map_err(|err| CliError::Tool(format!("studio event loop failed: {err}")))?;
    let taken = failure.borrow_mut().take();
    taken.map_or(Ok(()), Err)
}
