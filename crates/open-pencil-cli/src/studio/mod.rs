//! Optional native desktop Studio (`openpencil studio [file.fig]`, `--features studio`).
//!
//! Layout of this module:
//! - [`state`]: workspace state, reducer, hit testing (pure, headless-testable)
//! - [`ui`]: `meari`-parsed TSX workspace lowered to HTML for `blitz`
//! - [`canvas`]: `anyrender` canvas painter and deterministic CPU rasterization
//! - [`window`]: `winit` + `softbuffer` event loop (interactive only)

use std::path::Path;

use meari_platform::{OsFamily, PlatformHost as _};
use open_pencil_core::{FigDocumentEngine, SafeRoot};

use crate::error::CliError;

pub mod canvas;
pub mod state;
pub mod ui;
pub mod window;

#[cfg(test)]
mod tests;

use state::{StudioDocument, StudioState};
use ui::{ChromeLayout, StudioUi};

/// Default window size used for the initial layout and offscreen frames.
pub const DEFAULT_WINDOW_SIZE: (u32, u32) = (1280, 800);

/// Short label of the host OS family reported by the `meari_platform` adapter.
#[must_use]
pub fn platform_label() -> &'static str {
    match meari_platform::CurrentOs.os_family() {
        OsFamily::Windows => "windows",
        OsFamily::MacOs => "macos",
        OsFamily::Unix => "unix",
    }
}

/// Loads a `.fig` document through [`SafeRoot`] (or the built-in demo when `path` is `None`).
///
/// Paths that escape `root` are rejected before any file is read.
pub fn load_document(path: Option<&Path>, root: &Path) -> Result<StudioDocument, CliError> {
    let Some(path) = path else {
        return Ok(StudioDocument::demo());
    };
    let safe_root = SafeRoot::new(root)?;
    let resolved = safe_root.resolve(path)?;
    let title = resolved.file_stem().map_or_else(
        || "Untitled".to_owned(),
        |stem| stem.to_string_lossy().into_owned(),
    );
    let engine = FigDocumentEngine::new(safe_root);
    Ok(StudioDocument::from_engine(&engine, &resolved, &title)?)
}

/// Builds the initial state and parsed TSX workspace without opening a window.
pub fn prepare_studio(
    path: Option<&Path>,
    root: &Path,
) -> Result<(StudioState, StudioUi), CliError> {
    let document = load_document(path, root)?;
    let ui = StudioUi::load()?;
    let logical = (
        f64::from(DEFAULT_WINDOW_SIZE.0),
        f64::from(DEFAULT_WINDOW_SIZE.1),
    );
    let canvas = ChromeLayout {
        width: logical.0,
        height: logical.1,
        layers: true,
        inspector: true,
    }
    .canvas_rect();
    let state = StudioState::new(document, (canvas.width, canvas.height));
    Ok((state, ui))
}

/// Launches the optional `meari` native desktop Studio for inspecting a `.fig` file.
pub fn launch_studio(path: Option<&Path>, root: &Path) -> Result<(), CliError> {
    let (state, ui) = prepare_studio(path, root)?;
    window::run_window(state, ui, root.to_path_buf())
}

/// Renders the full Studio workspace (HTML chrome plus canvas surface) to RGBA8 on the CPU.
///
/// Needs no display server, so it is safe to call from CI. The returned buffer holds
/// `width * height * 4` bytes and is deterministic for identical inputs.
pub fn render_studio_offscreen_rgba(
    state: &StudioState,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, CliError> {
    let ui = StudioUi::load()?;
    let frame = canvas::render_workspace_frame(&ui, state, (width, height), 1.0, platform_label())?;
    Ok(frame.rgba)
}
