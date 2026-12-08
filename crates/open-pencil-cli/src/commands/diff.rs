use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use clap::Subcommand;
use open_pencil_core::{
    AutoLayoutSummary, CoreError, DocumentEngine, NodeBounds, NodeDiffReport, NodePropertyDiff,
    NodeSummary, PaintSummary, PatchOp, SafeRoot, TextStyleSummary,
};
use open_pencil_lua::PluginHostApi;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{Cli, CliError, format, rel_path_for_lua};

/// Subcommands under `openpencil diff`.
#[derive(Debug, Subcommand)]
pub enum DiffCommand {
    /// Create a JSON patch file from node-level diffs between two documents
    Create {
        /// Baseline document path
        #[arg(long)]
        before: PathBuf,
        /// Updated document path
        #[arg(long)]
        after: PathBuf,
        /// Output JSON patch file path
        #[arg(long)]
        output: PathBuf,
        /// Zero-based page index
        #[arg(long, default_value_t = 0)]
        page: usize,
    },
    /// Inspect the operations inside a JSON patch file
    Show {
        /// Path to the JSON patch file
        patch: PathBuf,
    },
    /// Apply a JSON patch file to a target .fig document
    Apply {
        /// Path to the JSON patch file
        patch: PathBuf,
        /// Target .fig document path
        target: PathBuf,
        /// Write patched .fig output to disk (defaults to dry-run)
        #[arg(long)]
        write: bool,
        /// Optional output path (defaults to in-place target when --write is set)
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Compare exported JSX output between two documents on a page
    Jsx {
        /// Baseline document path
        #[arg(long)]
        before: PathBuf,
        /// Updated document path
        #[arg(long)]
        after: PathBuf,
        /// Zero-based page index
        #[arg(long, default_value_t = 0)]
        page: usize,
    },
    /// Rasterize a page of two documents and compare pixels (requires `--features render`)
    #[cfg(feature = "render")]
    Pixels {
        /// Baseline document path
        before: PathBuf,
        /// Updated document path
        after: PathBuf,
        /// Zero-based page index
        #[arg(long, default_value_t = 0)]
        page: usize,
        /// Rasterization scale factor (0.1..=8.0)
        #[arg(long, default_value_t = 1.0)]
        scale: f32,
        /// Write a diff PNG to this path inside the workspace root
        #[arg(long)]
        diff_png: Option<PathBuf>,
    },
}

/// Serializable patch bundle produced by `diff create` and consumed by `diff show`/`apply`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct DiffPatchFile {
    pub(crate) version: u32,
    pub(crate) before: String,
    pub(crate) after: String,
    pub(crate) page_index: usize,
    pub(crate) ops: Vec<PatchOp>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) added: Vec<NodeSummary>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) removed: Vec<NodeSummary>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) unmapped_changes: Vec<NodePropertyDiff>,
}

/// Summary returned after writing a patch file via `diff create`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct DiffCreateReport {
    pub(crate) output_path: String,
    pub(crate) op_count: usize,
    pub(crate) patch: DiffPatchFile,
}

/// One line in a unified JSX diff report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum JsxDiffLineKind {
    Context,
    Removed,
    Added,
}

/// Single diff line entry for `diff jsx`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct JsxDiffLine {
    pub(crate) kind: JsxDiffLineKind,
    pub(crate) line: String,
}

/// Structured report returned by `diff jsx`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct JsxDiffReport {
    pub(crate) before: String,
    pub(crate) after: String,
    pub(crate) page_index: usize,
    pub(crate) identical: bool,
    pub(crate) added_lines: usize,
    pub(crate) removed_lines: usize,
    pub(crate) lines: Vec<JsxDiffLine>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_diff<D: DocumentEngine, P: PluginHostApi>(
    cli: &Cli,
    engine: &D,
    plugins: &P,
    action: Option<&DiffCommand>,
    before: Option<&Path>,
    after: Option<&Path>,
    page: usize,
    nodes: bool,
) -> Result<String, CliError> {
    let safe_root = SafeRoot::new(&cli.root)?;
    match action {
        Some(DiffCommand::Create {
            before,
            after,
            output,
            page,
        }) => execute_diff_create(cli, engine, &safe_root, before, after, output, *page),
        Some(DiffCommand::Show { patch }) => execute_diff_show(cli, &safe_root, patch),
        Some(DiffCommand::Apply {
            patch,
            target,
            write,
            output,
        }) => execute_diff_apply(
            cli,
            engine,
            &safe_root,
            patch,
            target,
            *write,
            output.as_deref(),
        ),
        Some(DiffCommand::Jsx {
            before,
            after,
            page,
        }) => execute_diff_jsx(cli, plugins, &safe_root, before, after, *page),
        #[cfg(feature = "render")]
        Some(DiffCommand::Pixels {
            before,
            after,
            page,
            scale,
            diff_png,
        }) => execute_diff_pixels(
            cli,
            engine,
            &safe_root,
            before,
            after,
            *page,
            *scale,
            diff_png.as_deref(),
        ),
        None => {
            let (Some(before), Some(after)) = (before, after) else {
                return Err(CliError::InvalidArgument(
                    "diff requires <before> and <after> paths or a subcommand (create, show, apply, jsx)"
                        .to_owned(),
                ));
            };
            let before_path = safe_root.resolve(before)?;
            let after_path = safe_root.resolve(after)?;
            if nodes {
                let report = engine.diff_nodes(&before_path, &after_path, page)?;
                format::render_output(cli.json, &report, format::format_node_diff)
            } else {
                let report = engine.diff_files(&before_path, &after_path, page)?;
                format::render_output(cli.json, &report, format::format_diff)
            }
        }
    }
}

fn execute_diff_create<D: DocumentEngine>(
    cli: &Cli,
    engine: &D,
    safe_root: &SafeRoot,
    before: &Path,
    after: &Path,
    output: &Path,
    page: usize,
) -> Result<String, CliError> {
    let before_path = safe_root.resolve(before)?;
    let after_path = safe_root.resolve(after)?;
    let output_path = safe_root.resolve(output)?;

    let report = engine.diff_nodes(&before_path, &after_path, page)?;
    let patch = build_patch_file_from_diff(safe_root, &before_path, &after_path, report);

    if let Some(parent) = output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let serialized = serde_json::to_string_pretty(&patch)?;
    std::fs::write(&output_path, serialized)?;

    let create_report = DiffCreateReport {
        output_path: output_path.display().to_string(),
        op_count: patch.ops.len(),
        patch,
    };
    format::render_output(cli.json, &create_report, format_diff_create)
}

fn execute_diff_show(cli: &Cli, safe_root: &SafeRoot, patch: &Path) -> Result<String, CliError> {
    let patch_path = safe_root.resolve(patch)?;
    let loaded = load_patch_file(&patch_path)?;
    format::render_output(cli.json, &loaded, format_diff_patch)
}

fn execute_diff_apply<D: DocumentEngine>(
    cli: &Cli,
    engine: &D,
    safe_root: &SafeRoot,
    patch: &Path,
    target: &Path,
    write: bool,
    output: Option<&Path>,
) -> Result<String, CliError> {
    let patch_path = safe_root.resolve(patch)?;
    let target_path = safe_root.resolve(target)?;
    let output_path = output.map(|out| safe_root.resolve(out)).transpose()?;

    let loaded = load_patch_file(&patch_path)?;
    if loaded.ops.is_empty() {
        return Err(CliError::Core(CoreError::InvalidPatch(format!(
            "patch file `{}` contains no applicable PatchOp operations",
            patch.display()
        ))));
    }

    let report = engine.patch_file(&target_path, output_path.as_deref(), &loaded.ops, !write)?;
    format::render_output(cli.json, &report, format::format_patch)
}

fn execute_diff_jsx<P: PluginHostApi>(
    cli: &Cli,
    plugins: &P,
    safe_root: &SafeRoot,
    before: &Path,
    after: &Path,
    page: usize,
) -> Result<String, CliError> {
    let before_path = safe_root.resolve(before)?;
    let after_path = safe_root.resolve(after)?;

    let before_rel = rel_path_for_lua(safe_root, &before_path);
    let after_rel = rel_path_for_lua(safe_root, &after_path);

    let before_jsx = run_export_jsx(plugins, &before_rel, page)?;
    let after_jsx = run_export_jsx(plugins, &after_rel, page)?;

    let report = compute_jsx_diff(&before_rel, &after_rel, page, &before_jsx, &after_jsx);
    format::render_output(cli.json, &report, format_jsx_diff)
}

fn run_export_jsx<P: PluginHostApi>(
    plugins: &P,
    rel_path: &str,
    page: usize,
) -> Result<String, CliError> {
    let raw = plugins.run_command(
        "export",
        "outline",
        json!({
            "file": rel_path,
            "format": "jsx",
            "page": page,
        }),
    )?;
    raw.get("output")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| {
            CliError::InvalidArgument(
                "export plugin did not return a string `output` for jsx".into(),
            )
        })
}

/// Compares rasterized pages and optionally writes the diff PNG inside the workspace root.
#[cfg(feature = "render")]
#[allow(clippy::too_many_arguments)]
fn execute_diff_pixels<D: DocumentEngine>(
    cli: &Cli,
    engine: &D,
    safe_root: &SafeRoot,
    before: &Path,
    after: &Path,
    page: usize,
    scale: f32,
    diff_png: Option<&Path>,
) -> Result<String, CliError> {
    if !scale.is_finite() || !(0.1..=8.0).contains(&scale) {
        return Err(CliError::InvalidArgument(format!(
            "--scale must be within 0.1..=8.0, got {scale}"
        )));
    }
    let before_path = safe_root.resolve(before)?;
    let after_path = safe_root.resolve(after)?;
    let png_path = diff_png.map(|out| safe_root.resolve(out)).transpose()?;

    let report = engine.diff_pixels(&before_path, &after_path, page, scale, png_path.is_some())?;

    let mut diff_png_path = None;
    let mut diff_png_bytes = None;
    if let Some(out) = png_path.as_deref() {
        let encoded = report.diff_png_base64.as_deref().ok_or_else(|| {
            CliError::Tool("pixel diff engine returned no diff PNG payload".to_owned())
        })?;
        let png = crate::commands::b64::decode(encoded)?;
        if !png.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err(CliError::Tool(
                "pixel diff payload is not a PNG image".to_owned(),
            ));
        }
        crate::commands::doc_ops::write_bytes_creating_parents(out, &png)?;
        diff_png_path = Some(out.display().to_string());
        diff_png_bytes = Some(png.len());
    }

    let summary = format::PixelDiffCliReport {
        before: report.before,
        after: report.after,
        page_index: page,
        scale,
        width: report.width,
        height: report.height,
        total_pixels: report.total_pixels,
        mismatch_pixels: report.mismatch_pixels,
        mismatch_ratio: report.mismatch_ratio,
        diff_png_path,
        diff_png_bytes,
    };
    format::render_output(cli.json, &summary, format::format_pixel_diff)
}

fn load_patch_file(path: &Path) -> Result<DiffPatchFile, CliError> {
    let raw = std::fs::read_to_string(path)?;
    if let Ok(bundle) = serde_json::from_str::<DiffPatchFile>(&raw) {
        return Ok(bundle);
    }
    let ops: Vec<PatchOp> = serde_json::from_str(&raw)?;
    Ok(DiffPatchFile {
        version: 1,
        before: String::new(),
        after: String::new(),
        page_index: 0,
        ops,
        added: Vec::new(),
        removed: Vec::new(),
        unmapped_changes: Vec::new(),
    })
}

fn build_patch_file_from_diff(
    safe_root: &SafeRoot,
    before_path: &Path,
    after_path: &Path,
    report: NodeDiffReport,
) -> DiffPatchFile {
    let mut ops = Vec::new();
    let mut unmapped_changes = Vec::new();

    for change in report.changed {
        let converted = convert_diff_to_ops(&change);
        if converted.is_empty() {
            unmapped_changes.push(change);
        } else {
            ops.extend(converted);
        }
    }

    DiffPatchFile {
        version: 1,
        before: rel_path_for_lua(safe_root, before_path),
        after: rel_path_for_lua(safe_root, after_path),
        page_index: report.page_index,
        ops,
        added: report.added,
        removed: report.removed,
        unmapped_changes,
    }
}

#[allow(clippy::cast_possible_truncation)]
fn convert_diff_to_ops(diff: &NodePropertyDiff) -> Vec<PatchOp> {
    let node_id = diff.node_id.clone();
    match diff.field.as_str() {
        "name" => diff
            .after
            .as_str()
            .map(|name| {
                vec![PatchOp::RenameNode {
                    node_id,
                    name: name.to_owned(),
                }]
            })
            .unwrap_or_default(),
        "visible" => diff
            .after
            .as_bool()
            .map(|visible| vec![PatchOp::SetVisible { node_id, visible }])
            .unwrap_or_default(),
        "opacity" => diff
            .after
            .as_f64()
            .map(|opacity| {
                vec![PatchOp::SetOpacity {
                    node_id,
                    opacity: opacity as f32,
                }]
            })
            .unwrap_or_default(),
        "bounds" => serde_json::from_value::<Option<NodeBounds>>(diff.after.clone())
            .ok()
            .flatten()
            .map(|bounds| {
                vec![PatchOp::SetBounds {
                    node_id,
                    x: Some(bounds.x as f32),
                    y: Some(bounds.y as f32),
                    width: Some(bounds.width as f32),
                    height: Some(bounds.height as f32),
                }]
            })
            .unwrap_or_default(),
        "corner_radius" => serde_json::from_value::<Option<f64>>(diff.after.clone())
            .ok()
            .flatten()
            .map(|radius| {
                vec![PatchOp::SetCornerRadius {
                    node_id,
                    radius: radius as f32,
                }]
            })
            .unwrap_or_default(),
        "fills" => serde_json::from_value::<Vec<PaintSummary>>(diff.after.clone())
            .ok()
            .and_then(|paints| paints.into_iter().find_map(|p| p.color))
            .map(|color| vec![PatchOp::SetSolidFill { node_id, color }])
            .unwrap_or_default(),
        "strokes" => serde_json::from_value::<Vec<PaintSummary>>(diff.after.clone())
            .ok()
            .and_then(|paints| paints.into_iter().find_map(|p| p.color))
            .map(|color| {
                vec![PatchOp::SetStroke {
                    node_id,
                    color,
                    weight: None,
                }]
            })
            .unwrap_or_default(),
        "text" => {
            let Ok(Some(after_text)) =
                serde_json::from_value::<Option<TextStyleSummary>>(diff.after.clone())
            else {
                return Vec::new();
            };
            let before_text =
                serde_json::from_value::<Option<TextStyleSummary>>(diff.before.clone())
                    .ok()
                    .flatten();
            let mut out = Vec::new();
            if before_text
                .as_ref()
                .is_none_or(|prev| prev.characters != after_text.characters)
            {
                out.push(PatchOp::SetText {
                    node_id: node_id.clone(),
                    characters: after_text.characters,
                });
            }
            let style_changed = before_text.as_ref().is_none_or(|prev| {
                prev.font_size != after_text.font_size
                    || prev.line_height != after_text.line_height
                    || prev.letter_spacing != after_text.letter_spacing
            });
            if style_changed
                && (after_text.font_size.is_some()
                    || after_text.line_height.is_some()
                    || after_text.letter_spacing.is_some())
            {
                out.push(PatchOp::SetTextStyle {
                    node_id,
                    font_size: after_text.font_size.map(|v| v as f32),
                    line_height: after_text.line_height.map(|v| v as f32),
                    letter_spacing: after_text.letter_spacing.map(|v| v as f32),
                });
            }
            out
        }
        "layout" => serde_json::from_value::<Option<AutoLayoutSummary>>(diff.after.clone())
            .ok()
            .flatten()
            .map(|layout| {
                vec![PatchOp::SetAutoLayout {
                    node_id,
                    item_spacing: Some(layout.item_spacing as f32),
                    padding_top: Some(layout.padding_top as f32),
                    padding_right: Some(layout.padding_right as f32),
                    padding_bottom: Some(layout.padding_bottom as f32),
                    padding_left: Some(layout.padding_left as f32),
                }]
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn compute_jsx_diff(
    before: &str,
    after: &str,
    page_index: usize,
    before_jsx: &str,
    after_jsx: &str,
) -> JsxDiffReport {
    let a: Vec<&str> = before_jsx.lines().collect();
    let b: Vec<&str> = after_jsx.lines().collect();
    let n = a.len();
    let m = b.len();

    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if a[i] == b[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }

    let mut lines = Vec::new();
    let mut added_lines = 0usize;
    let mut removed_lines = 0usize;
    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if a[i] == b[j] {
            lines.push(JsxDiffLine {
                kind: JsxDiffLineKind::Context,
                line: a[i].to_owned(),
            });
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            lines.push(JsxDiffLine {
                kind: JsxDiffLineKind::Removed,
                line: a[i].to_owned(),
            });
            removed_lines += 1;
            i += 1;
        } else {
            lines.push(JsxDiffLine {
                kind: JsxDiffLineKind::Added,
                line: b[j].to_owned(),
            });
            added_lines += 1;
            j += 1;
        }
    }
    while i < n {
        lines.push(JsxDiffLine {
            kind: JsxDiffLineKind::Removed,
            line: a[i].to_owned(),
        });
        removed_lines += 1;
        i += 1;
    }
    while j < m {
        lines.push(JsxDiffLine {
            kind: JsxDiffLineKind::Added,
            line: b[j].to_owned(),
        });
        added_lines += 1;
        j += 1;
    }

    JsxDiffReport {
        before: before.to_owned(),
        after: after.to_owned(),
        page_index,
        identical: added_lines == 0 && removed_lines == 0,
        added_lines,
        removed_lines,
        lines,
    }
}

fn format_diff_create(report: &DiffCreateReport) -> String {
    format!(
        "Created patch {} ({} op(s), page {}, {} -> {})",
        report.output_path,
        report.op_count,
        report.patch.page_index,
        report.patch.before,
        report.patch.after
    )
}

fn format_diff_patch(patch: &DiffPatchFile) -> String {
    let mut out = format!(
        "Patch v{} (page {}): {} -> {} ({} op(s), added: {}, removed: {}, unmapped: {})",
        patch.version,
        patch.page_index,
        if patch.before.is_empty() {
            "-"
        } else {
            &patch.before
        },
        if patch.after.is_empty() {
            "-"
        } else {
            &patch.after
        },
        patch.ops.len(),
        patch.added.len(),
        patch.removed.len(),
        patch.unmapped_changes.len()
    );
    for (idx, op) in patch.ops.iter().enumerate() {
        let summary = serde_json::to_string(op).unwrap_or_else(|_| "<op>".to_owned());
        let _ = write!(out, "\n  [{idx}] {summary}");
    }
    out
}

fn format_jsx_diff(report: &JsxDiffReport) -> String {
    let mut out = format!(
        "JSX diff page {}: {} -> {} (+{}, -{})",
        report.page_index, report.before, report.after, report.added_lines, report.removed_lines
    );
    if report.identical {
        let _ = write!(out, "\n  (no JSX differences)");
        return out;
    }
    for entry in &report.lines {
        let prefix = match entry.kind {
            JsxDiffLineKind::Context => "  ",
            JsxDiffLineKind::Removed => "- ",
            JsxDiffLineKind::Added => "+ ",
        };
        let _ = write!(out, "\n{prefix}{}", entry.line);
    }
    out
}
