use std::path::{Path, PathBuf};

use clap::Subcommand;
use open_pencil_core::{DocumentEngine, HtmlImportOptions, SafeRoot};

use crate::commands::doc_ops::read_text_inside_root;
use crate::{Cli, CliError, format};

/// Maximum accepted size for the HTML source and CSS files.
const MAX_IMPORT_FILE_BYTES: u64 = 4 * 1024 * 1024;
/// Largest accepted viewport edge in pixels.
const MAX_VIEWPORT_EDGE: u32 = 16_384;

/// Subcommands under `openpencil import`.
#[derive(Debug, Subcommand)]
pub enum ImportCommand {
    /// Import an HTML + CSS file into a new .fig document via headless layout
    Html {
        /// HTML source file inside the workspace root
        html_file: PathBuf,
        /// Output .fig path inside the workspace root
        output_fig: PathBuf,
        /// Optional page name for the imported content
        #[arg(long)]
        page_name: Option<String>,
        /// Viewport width in pixels
        #[arg(long, default_value_t = 1440)]
        width: u32,
        /// Viewport height in pixels
        #[arg(long, default_value_t = 900)]
        height: u32,
        /// Optional base CSS file applied before the document styles
        #[arg(long)]
        css: Option<PathBuf>,
    },
}

pub(crate) fn execute_import<D: DocumentEngine>(
    cli: &Cli,
    engine: &D,
    action: &ImportCommand,
) -> Result<String, CliError> {
    match action {
        ImportCommand::Html {
            html_file,
            output_fig,
            page_name,
            width,
            height,
            css,
        } => execute_import_html(
            cli,
            engine,
            html_file,
            output_fig,
            page_name.as_deref(),
            *width,
            *height,
            css.as_deref(),
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn execute_import_html<D: DocumentEngine>(
    cli: &Cli,
    engine: &D,
    html_file: &Path,
    output_fig: &Path,
    page_name: Option<&str>,
    width: u32,
    height: u32,
    css: Option<&Path>,
) -> Result<String, CliError> {
    for (label, value) in [("--width", width), ("--height", height)] {
        if !(1..=MAX_VIEWPORT_EDGE).contains(&value) {
            return Err(CliError::InvalidArgument(format!(
                "{label} must be between 1 and {MAX_VIEWPORT_EDGE}, got {value}"
            )));
        }
    }
    if page_name.is_some_and(|name| name.trim().is_empty()) {
        return Err(CliError::InvalidArgument(
            "--page-name must not be empty".to_owned(),
        ));
    }

    let safe_root = SafeRoot::new(&cli.root)?;
    let output_path = safe_root.resolve(output_fig)?;
    let html = read_text_inside_root(&safe_root, html_file, MAX_IMPORT_FILE_BYTES)?;
    let base_css = css
        .map(|file| read_text_inside_root(&safe_root, file, MAX_IMPORT_FILE_BYTES))
        .transpose()?;

    let options = HtmlImportOptions {
        page_name: page_name.map(str::to_owned),
        viewport_width: width,
        viewport_height: height,
        scale: 1.0,
        base_css,
    };
    let report = engine.import_html_to_fig(&html, &output_path, &options)?;
    format::render_output(cli.json, &report, format::format_html_import)
}
