use std::fmt::Write as _;

#[cfg(feature = "vector")]
use open_pencil_core::BooleanPathResult;
#[cfg(feature = "layout")]
use open_pencil_core::ComputedLayoutTree;
#[cfg(feature = "html-import")]
use open_pencil_core::HtmlImportReport;
use open_pencil_core::{
    AutoLayoutSummary, ComponentSummary, DiffReport, DocumentInfo, FontSummary, FormatInfo,
    LayerBindingSummary, LayerMatch, MutationReport, NodeDetail, NodeDiffReport, NodeSummary,
    OpLogActionReport, OpLogEntry, PageSummary, PageTree, PaintSummary, PatchReport,
    ResolvedLiteral, ResolvedVariablesReport, RgbaColor, SpecSummary, TextStyleSummary,
    VariablesSummary,
};
use open_pencil_lua::{LockVerifyReport, PluginLockfile, PluginMeta};
use serde::{Deserialize, Serialize};

use crate::error::CliError;

pub(crate) fn render_output<T: Serialize>(
    json: bool,
    value: &T,
    human: impl FnOnce(&T) -> String,
) -> Result<String, CliError> {
    if json {
        Ok(serde_json::to_string_pretty(value)?)
    } else {
        Ok(human(value))
    }
}

pub(crate) fn format_formats(formats: &[FormatInfo]) -> String {
    if formats.is_empty() {
        return "(no formats)".to_owned();
    }
    formats
        .iter()
        .map(|fmt| {
            format!(
                "{} ({}) [read={}, write={}] - {}",
                fmt.id,
                fmt.extensions.join(", "),
                fmt.readable,
                fmt.writable,
                fmt.notes
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn format_info(info: &DocumentInfo) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Path: {}", info.path);
    let _ = writeln!(out, "Pages: {}", info.page_count);
    for page in &info.pages {
        let _ = writeln!(
            out,
            "  [{}] {} ({} nodes)",
            page.index, page.name, page.occurrence_count
        );
    }
    let _ = writeln!(out, "Collections: {}", info.collection_count);
    let _ = write!(out, "Variables: {}", info.variable_count);
    out
}

pub(crate) fn format_pages(pages: &[PageSummary]) -> String {
    if pages.is_empty() {
        return "(no pages)".to_owned();
    }
    pages
        .iter()
        .map(|page| {
            format!(
                "[{}] {} ({} nodes)",
                page.index, page.name, page.occurrence_count
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn format_tree(tree: &PageTree) -> String {
    let mut out = format!("Page [{}] {}", tree.page_index, tree.page_name);
    for node in &tree.nodes {
        let indent = "  ".repeat(node.depth);
        let _ = write!(
            out,
            "\n{indent}{} [{}] {} (children: {})",
            node.id, node.kind, node.name, node.child_count
        );
    }
    out
}

pub(crate) fn format_node(node: &NodeSummary) -> String {
    format!(
        "{} [{}] {} (depth: {}, children: {})",
        node.id, node.kind, node.name, node.depth, node.child_count
    )
}

pub(crate) fn format_layer_matches(matches: &[LayerMatch]) -> String {
    if matches.is_empty() {
        return "(no matches)".to_owned();
    }
    matches
        .iter()
        .map(|item| {
            format!(
                "[page {}] {} [{}] {}",
                item.page_index, item.id, item.kind, item.name
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn format_variables(summary: &VariablesSummary) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Collections ({}):", summary.collections.len());
    if summary.collections.is_empty() {
        let _ = writeln!(out, "  (none)");
    } else {
        for col in &summary.collections {
            let _ = writeln!(out, "  {} {} ({} modes)", col.id, col.name, col.mode_count);
        }
    }
    let _ = write!(out, "Variables ({}):", summary.variables.len());
    if summary.variables.is_empty() {
        let _ = write!(out, "\n  (none)");
    } else {
        for var in &summary.variables {
            let _ = write!(
                out,
                "\n  {} {} [{}] (collection: {})",
                var.id, var.name, var.value_type, var.collection_id
            );
        }
    }
    out
}

pub(crate) fn format_diff(report: &DiffReport) -> String {
    let mut out = format!(
        "Diff page {}: {} -> {}",
        report.page_index, report.before, report.after
    );
    if report.entries.is_empty() {
        let _ = write!(out, "\n  (no changes)");
    } else {
        for entry in &report.entries {
            let _ = write!(out, "\n  {}: {}", entry.path, entry.change);
        }
    }
    out
}

pub(crate) fn format_plugins(plugins: &[PluginMeta]) -> String {
    if plugins.is_empty() {
        return "(no plugins)".to_owned();
    }
    let mut blocks = Vec::with_capacity(plugins.len());
    for plugin in plugins {
        let mut block = format!(
            "{} v{} - {}",
            plugin.name, plugin.version, plugin.description
        );
        for cmd in &plugin.commands {
            let _ = write!(block, "\n  command: {} - {}", cmd.name, cmd.description);
        }
        for tool in &plugin.tools {
            let _ = write!(block, "\n  tool: {} - {}", tool.full_name, tool.description);
        }
        blocks.push(block);
    }
    blocks.join("\n")
}

pub(crate) fn format_json_value(value: &serde_json::Value) -> Result<String, CliError> {
    Ok(serde_json::to_string_pretty(value)?)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LintIssue {
    pub(crate) rule: String,
    pub(crate) severity: String,
    pub(crate) page_index: usize,
    pub(crate) page_name: String,
    pub(crate) node_id: Option<String>,
    pub(crate) node_name: String,
    pub(crate) message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LintCommandReport {
    pub(crate) file: String,
    pub(crate) max_depth: usize,
    pub(crate) pages_checked: usize,
    pub(crate) issue_count: usize,
    #[serde(default, deserialize_with = "deserialize_empty_map_or_vec")]
    pub(crate) issues: Vec<LintIssue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) patch: Option<PatchReport>,
}

fn deserialize_empty_map_or_vec<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct EmptyMapOrVec<T>(std::marker::PhantomData<T>);

    impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for EmptyMapOrVec<T> {
        type Value = Vec<T>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a sequence or an empty map")
        }

        fn visit_seq<A: serde::de::SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> Result<Self::Value, A::Error> {
            let mut items = Vec::new();
            while let Some(item) = seq.next_element()? {
                items.push(item);
            }
            Ok(items)
        }

        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut map: A,
        ) -> Result<Self::Value, A::Error> {
            if map.next_key::<serde::de::IgnoredAny>()?.is_some() {
                return Err(serde::de::Error::invalid_type(
                    serde::de::Unexpected::Map,
                    &"a sequence or an empty map",
                ));
            }
            Ok(Vec::new())
        }
    }

    deserializer.deserialize_any(EmptyMapOrVec(std::marker::PhantomData))
}

pub(crate) fn format_patch(report: &PatchReport) -> String {
    let mode = if report.wrote {
        "wrote"
    } else if report.dry_run {
        "dry-run"
    } else {
        "noop"
    };
    let mut out = format!(
        "Patch ({mode}): {} -> {} ({} change(s), {} -> {} bytes)",
        report.input_path,
        report.output_path,
        report.changed_count,
        report.input_bytes,
        report.output_bytes
    );
    for change in &report.changes {
        let _ = write!(out, "\n  {} [{}]", change.node_id, change.field);
    }
    out
}

#[cfg(feature = "render")]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct PreviewReport {
    pub(crate) input_path: String,
    pub(crate) output_path: String,
    pub(crate) page_index: usize,
    pub(crate) bytes: usize,
    pub(crate) mime_type: String,
}

#[cfg(feature = "render")]
pub(crate) fn format_preview(report: &PreviewReport) -> String {
    format!(
        "Preview written: {} -> {} (page {}, {} bytes, {})",
        report.input_path, report.output_path, report.page_index, report.bytes, report.mime_type
    )
}

pub(crate) fn format_lock_verify(report: &LockVerifyReport) -> String {
    format!(
        "Verified {} plugin(s) against {}",
        report.verified_count, report.lockfile_path
    )
}

pub(crate) fn format_lock_write(lockfile: &PluginLockfile) -> String {
    let mut out = format!(
        "Wrote plugins.lock (version {}, {} plugin(s))",
        lockfile.version,
        lockfile.plugins.len()
    );
    for entry in &lockfile.plugins {
        let _ = write!(out, "\n  {} ({}): {}", entry.name, entry.path, entry.sha256);
    }
    out
}

pub(crate) fn format_lint(report: &LintCommandReport) -> String {
    let mut out = format!(
        "Lint {} ({} page(s), {} issue(s), max_depth={})",
        report.file, report.pages_checked, report.issue_count, report.max_depth
    );
    if report.issues.is_empty() {
        let _ = write!(out, "\n  (no issues)");
    } else {
        for issue in &report.issues {
            let node = issue.node_id.as_deref().unwrap_or("-");
            let _ = write!(
                out,
                "\n  [{}] {} ({}) page={} node={}: {}",
                issue.severity, issue.rule, issue.node_name, issue.page_index, node, issue.message
            );
        }
    }
    if let Some(patch) = &report.patch {
        let _ = write!(out, "\n{}", format_patch(patch));
    }
    out
}

fn channel_to_u8(value: f32) -> u8 {
    let clamped = (value * 255.0).round().clamp(0.0, 255.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    {
        clamped as u8
    }
}

fn format_rgba(color: &RgbaColor) -> String {
    let r = channel_to_u8(color.r);
    let g = channel_to_u8(color.g);
    let b = channel_to_u8(color.b);
    let a = channel_to_u8(color.a);
    if a == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

fn format_resolved_literal(literal: &ResolvedLiteral) -> String {
    match literal {
        ResolvedLiteral::Color(color) => format_rgba(color),
        ResolvedLiteral::Number(num) => format!("{num}"),
        ResolvedLiteral::String(text) => format!("{text:?}"),
        ResolvedLiteral::Boolean(flag) => format!("{flag}"),
        ResolvedLiteral::Unsupported(desc) => format!("unsupported({desc})"),
    }
}

fn format_paints(out: &mut String, label: &str, paints: &[PaintSummary]) {
    let _ = write!(out, "\n  {label} ({}):", paints.len());
    for paint in paints {
        let color = paint
            .color
            .as_ref()
            .map_or_else(|| "-".to_owned(), format_rgba);
        let _ = write!(
            out,
            "\n    {} visible={} opacity={:.2} color={}",
            paint.kind, paint.visible, paint.opacity, color
        );
    }
}

fn format_text_style(out: &mut String, text: &TextStyleSummary) {
    let family = text.font_family.as_deref().unwrap_or("-");
    let style = text.font_style.as_deref().unwrap_or("-");
    let size = text
        .font_size
        .map_or_else(|| "-".to_owned(), |v| format!("{v}"));
    let line_height = text
        .line_height
        .map_or_else(|| "-".to_owned(), |v| format!("{v}"));
    let letter_spacing = text
        .letter_spacing
        .map_or_else(|| "-".to_owned(), |v| format!("{v}"));
    let _ = write!(
        out,
        "\n  Text: {:?} (font: {} {}, size: {}, line_height: {}, letter_spacing: {})",
        text.characters, family, style, size, line_height, letter_spacing
    );
}

fn format_layout(out: &mut String, layout: &AutoLayoutSummary) {
    let _ = write!(
        out,
        "\n  Layout: {} (spacing: {}, padding: {}/{}/{}/{})",
        layout.mode,
        layout.item_spacing,
        layout.padding_top,
        layout.padding_right,
        layout.padding_bottom,
        layout.padding_left
    );
}

pub(crate) fn format_node_detail(detail: &NodeDetail) -> String {
    let mut out = format!(
        "{} [{}] {} (depth: {}, children: {}, visible: {}, opacity: {:.2})",
        detail.id,
        detail.kind,
        detail.name,
        detail.depth,
        detail.child_count,
        detail.visible,
        detail.opacity
    );
    if let Some(bounds) = detail.bounds {
        let _ = write!(
            out,
            "\n  Bounds: x={} y={} w={} h={}",
            bounds.x, bounds.y, bounds.width, bounds.height
        );
    }
    if let Some(radius) = detail.corner_radius {
        let _ = write!(out, "\n  Corner radius: {radius}");
    }
    format_paints(&mut out, "Fills", &detail.fills);
    format_paints(&mut out, "Strokes", &detail.strokes);
    if let Some(weight) = detail.stroke_weight {
        let _ = write!(out, "\n  Stroke weight: {weight}");
    }
    let _ = write!(out, "\n  Effects: {}", detail.effect_count);
    if let Some(text) = &detail.text {
        format_text_style(&mut out, text);
    }
    if let Some(layout) = &detail.layout {
        format_layout(&mut out, layout);
    }
    if !detail.bound_variables.is_empty() {
        let _ = write!(
            out,
            "\n  Bound variables: {}",
            detail.bound_variables.join(", ")
        );
    }
    out
}

pub(crate) fn format_resolved_variables(report: &ResolvedVariablesReport) -> String {
    let mut out = String::new();
    let mode_label = report.mode.as_deref().unwrap_or("(default)");
    let _ = writeln!(out, "Mode: {mode_label}");
    let _ = writeln!(out, "Collections ({}):", report.collections.len());
    if report.collections.is_empty() {
        let _ = writeln!(out, "  (none)");
    } else {
        for col in &report.collections {
            let modes = col
                .modes
                .iter()
                .map(|m| format!("{}:{}", m.id, m.name))
                .collect::<Vec<_>>()
                .join(", ");
            let _ = writeln!(
                out,
                "  {} {} (default: {}, modes: [{}])",
                col.id, col.name, col.default_mode_id, modes
            );
        }
    }
    let _ = write!(out, "Variables ({}):", report.variables.len());
    if report.variables.is_empty() {
        let _ = write!(out, "\n  (none)");
    } else {
        for var in &report.variables {
            let val = var
                .resolved
                .as_ref()
                .map_or_else(|| "(unresolved)".to_owned(), format_resolved_literal);
            let alias = var
                .alias_target
                .as_deref()
                .map_or_else(String::new, |t| format!(" (alias -> {t})"));
            let _ = write!(
                out,
                "\n  {} {} [{}] (collection: {}, mode: {}) = {}{}",
                var.id, var.name, var.value_type, var.collection_id, var.mode_id, val, alias
            );
        }
    }
    out
}

pub(crate) fn format_components(components: &[ComponentSummary]) -> String {
    if components.is_empty() {
        return "(no components)".to_owned();
    }
    components
        .iter()
        .map(|item| {
            format!(
                "[page {}] {} [{}] {} (variants: {})",
                item.page_index, item.id, item.kind, item.name, item.variant_count
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn format_bindings(bindings: &[LayerBindingSummary]) -> String {
    if bindings.is_empty() {
        return "(no variable bindings)".to_owned();
    }
    bindings
        .iter()
        .map(|item| {
            let var_name = item.variable_name.as_deref().unwrap_or("-");
            let val = item.resolved.as_ref().map_or_else(String::new, |lit| {
                format!(" = {}", format_resolved_literal(lit))
            });
            format!(
                "[page {}] {} ({}) {} -> {} ({}){}",
                item.page_index,
                item.node_id,
                item.node_name,
                item.field,
                item.variable_id,
                var_name,
                val
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn format_fonts(fonts: &[FontSummary]) -> String {
    if fonts.is_empty() {
        return "(no fonts)".to_owned();
    }
    fonts
        .iter()
        .map(|item| {
            format!(
                "{} {} ({} usage(s))",
                item.family, item.style, item.usage_count
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn format_specs(specs: &[SpecSummary]) -> String {
    if specs.is_empty() {
        return "(no specs)".to_owned();
    }
    specs
        .iter()
        .map(|item| {
            let status = item
                .status
                .as_deref()
                .map_or_else(String::new, |s| format!(" status={s}"));
            let preview = item
                .text_preview
                .as_deref()
                .map_or_else(String::new, |t| format!(" - {t}"));
            format!(
                "[page {}] {} [{}] {}{}{}",
                item.page_index, item.node_id, item.kind, item.name, status, preview
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn format_node_diff(report: &NodeDiffReport) -> String {
    let mut out = format!(
        "Node diff page {}: {} -> {} (added: {}, removed: {}, changed: {})",
        report.page_index,
        report.before,
        report.after,
        report.added.len(),
        report.removed.len(),
        report.changed.len()
    );
    if report.added.is_empty() && report.removed.is_empty() && report.changed.is_empty() {
        let _ = write!(out, "\n  (no node changes)");
        return out;
    }
    for node in &report.added {
        let _ = write!(out, "\n  + {} [{}] {}", node.id, node.kind, node.name);
    }
    for node in &report.removed {
        let _ = write!(out, "\n  - {} [{}] {}", node.id, node.kind, node.name);
    }
    for diff in &report.changed {
        let _ = write!(
            out,
            "\n  ~ {} ({}) {}: {} -> {}",
            diff.node_id, diff.node_name, diff.field, diff.before, diff.after
        );
    }
    out
}

pub(crate) fn format_lint_rules(value: &serde_json::Value) -> Result<String, CliError> {
    if let Some(rules) = value.get("rules").and_then(serde_json::Value::as_array) {
        if rules.is_empty() {
            return Ok("(no lint rules)".to_owned());
        }
        let mut lines = vec![format!("Lint rules ({}):", rules.len())];
        for rule in rules {
            let id = rule
                .get("id")
                .or_else(|| rule.get("name"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("(unknown)");
            let severity = rule
                .get("severity")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("warning");
            let desc = rule
                .get("description")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            if desc.is_empty() {
                lines.push(format!("  {id} [{severity}]"));
            } else {
                lines.push(format!("  {id} [{severity}] - {desc}"));
            }
        }
        return Ok(lines.join("\n"));
    }
    format_json_value(value)
}

pub(crate) fn format_analyze(kind: &str, value: &serde_json::Value) -> Result<String, CliError> {
    if let Some(node_count) = value.get("node_count").and_then(serde_json::Value::as_u64) {
        let file = value
            .get("file")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("-");
        let max_depth = value
            .get("max_depth")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        let mut out =
            format!("Analyze ({kind}) {file}: {node_count} node(s), max_depth={max_depth}");
        if let Some(kinds) = value
            .get("kind_counts")
            .and_then(serde_json::Value::as_object)
            && !kinds.is_empty()
        {
            let parts = kinds
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join(", ");
            let _ = write!(out, "\n  Kinds: {parts}");
        }
        return Ok(out);
    }
    format_json_value(value)
}

pub(crate) fn format_plugin_output(value: &serde_json::Value) -> Result<String, CliError> {
    match value.get("output") {
        Some(serde_json::Value::String(text)) => Ok(text.clone()),
        Some(other) => format_json_value(other),
        None => format_json_value(value),
    }
}

/// Human and JSON report for `create` and `mutate`.
pub(crate) fn format_mutation(report: &MutationReport) -> String {
    let mut out = format!(
        "Applied {} operation(s) to {} ({} bytes)",
        report.applied_count, report.path, report.output_bytes
    );
    if !report.created_node_ids.is_empty() {
        let _ = write!(out, "\n  created: {}", report.created_node_ids.join(", "));
    }
    if !report.deleted_node_ids.is_empty() {
        let _ = write!(out, "\n  deleted: {}", report.deleted_node_ids.join(", "));
    }
    match &report.op_id {
        Some(op_id) => {
            let _ = write!(out, "\n  op-log entry: {op_id}");
        }
        None => out.push_str("\n  op-log entry: (none recorded)"),
    }
    out
}

/// Human report for `undo` and `redo`.
pub(crate) fn format_oplog_action(report: &OpLogActionReport) -> String {
    format!(
        "{}: restored {} from op-log entry {} ({} bytes)",
        report.action, report.target_path, report.entry_id, report.restored_bytes
    )
}

/// Human report for `history`.
pub(crate) fn format_history(entries: &[OpLogEntry]) -> String {
    if entries.is_empty() {
        return "(no history)".to_owned();
    }
    entries
        .iter()
        .map(|entry| {
            let state = if entry.reverted { "reverted" } else { "active" };
            let digest: String = entry.snapshot_sha256.chars().take(12).collect();
            format!(
                "{} [{}] {} @{} sha256:{} ({})",
                entry.id, entry.action, state, entry.timestamp_unix, digest, entry.summary
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Human report for `layout`.
#[cfg(feature = "layout")]
pub(crate) fn format_computed_layout(tree: &ComputedLayoutTree) -> String {
    let mut out = format!(
        "Layout for page {} at {}x{} ({} node(s))",
        tree.page_index,
        tree.viewport_width,
        tree.viewport_height,
        tree.nodes.len()
    );
    for node in &tree.nodes {
        let indent = "  ".repeat(node.depth + 1);
        let _ = write!(
            out,
            "\n{indent}{} \"{}\" [{}] x={} y={} w={} h={}",
            node.id, node.name, node.kind, node.x, node.y, node.width, node.height
        );
    }
    out
}

/// Human report for `boolean`.
#[cfg(feature = "vector")]
pub(crate) fn format_boolean(result: &BooleanPathResult) -> String {
    let mut out = format!(
        "Boolean {:?}: {} subpath(s)\n{}",
        result.operation, result.subpath_count, result.svg_path
    );
    if let Some(bounds) = result.bounds {
        let _ = write!(
            out,
            "\nbounds: x={} y={} w={} h={}",
            bounds.x, bounds.y, bounds.width, bounds.height
        );
    }
    out
}

/// Summary of a binary or text export artifact (`export --format pdf|pptx` or `--output`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ExportArtifactReport {
    pub(crate) format: String,
    pub(crate) input_path: String,
    pub(crate) output_path: Option<String>,
    pub(crate) page_index: usize,
    pub(crate) bytes: usize,
    pub(crate) mime_type: String,
    pub(crate) written: bool,
}

pub(crate) fn format_export_artifact(report: &ExportArtifactReport) -> String {
    match &report.output_path {
        Some(output) if report.written => format!(
            "Exported {} page {}: {} -> {} ({} bytes, {})",
            report.format,
            report.page_index,
            report.input_path,
            output,
            report.bytes,
            report.mime_type
        ),
        _ => format!(
            "Exported {} page {}: {} ({} bytes, {}; pass --output <path> to write it)",
            report.format, report.page_index, report.input_path, report.bytes, report.mime_type
        ),
    }
}

/// Pixel diff summary that omits the inline PNG payload in favor of a written file path.
#[cfg(feature = "render")]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct PixelDiffCliReport {
    pub(crate) before: String,
    pub(crate) after: String,
    pub(crate) page_index: usize,
    pub(crate) scale: f32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) total_pixels: u64,
    pub(crate) mismatch_pixels: u64,
    pub(crate) mismatch_ratio: f64,
    pub(crate) diff_png_path: Option<String>,
    pub(crate) diff_png_bytes: Option<usize>,
}

#[cfg(feature = "render")]
pub(crate) fn format_pixel_diff(report: &PixelDiffCliReport) -> String {
    let verdict = if report.mismatch_pixels == 0 {
        "identical"
    } else {
        "different"
    };
    let mut out = format!(
        "Pixel diff ({verdict}): {} vs {} (page {}, {}x{} @{}x)\n  mismatch: {} / {} px ({:.4}%)",
        report.before,
        report.after,
        report.page_index,
        report.width,
        report.height,
        report.scale,
        report.mismatch_pixels,
        report.total_pixels,
        report.mismatch_ratio * 100.0
    );
    if let (Some(path), Some(bytes)) = (&report.diff_png_path, report.diff_png_bytes) {
        let _ = write!(out, "\n  diff PNG: {path} ({bytes} bytes)");
    }
    out
}

/// Human report for `import html`.
#[cfg(feature = "html-import")]
pub(crate) fn format_html_import(report: &HtmlImportReport) -> String {
    let mut out = format!(
        "Imported HTML into {} (page \"{}\", {} node(s))",
        report.output_path, report.page_name, report.created_nodes
    );
    for warning in &report.warnings {
        let _ = write!(out, "\n  warning: {warning}");
    }
    out
}

#[cfg(test)]
mod wave9_tests {
    use super::*;

    #[test]
    fn mutation_report_lists_created_deleted_and_oplog_entry() {
        let mut report = MutationReport {
            path: "demo.fig".to_owned(),
            applied_count: 2,
            created_node_ids: vec!["1:3".to_owned(), "1:4".to_owned()],
            deleted_node_ids: vec!["1:2".to_owned()],
            op_id: Some("op:1".to_owned()),
            output_bytes: 256,
        };
        let human = format_mutation(&report);
        assert!(human.contains("Applied 2 operation(s) to demo.fig (256 bytes)"));
        assert!(human.contains("created: 1:3, 1:4"));
        assert!(human.contains("deleted: 1:2"));
        assert!(human.contains("op-log entry: op:1"));

        report.op_id = None;
        report.created_node_ids.clear();
        report.deleted_node_ids.clear();
        let bare = format_mutation(&report);
        assert!(!bare.contains("created:"));
        assert!(bare.contains("(none recorded)"));
    }

    #[test]
    fn oplog_action_and_history_formatting() {
        let action = OpLogActionReport {
            action: "undo".to_owned(),
            entry_id: "op:1".to_owned(),
            target_path: "demo.fig".to_owned(),
            restored_bytes: 128,
        };
        assert_eq!(
            format_oplog_action(&action),
            "undo: restored demo.fig from op-log entry op:1 (128 bytes)"
        );

        assert_eq!(format_history(&[]), "(no history)");
        let entries = vec![
            OpLogEntry {
                id: "op:1".to_owned(),
                timestamp_unix: 10,
                action: "mutate".to_owned(),
                summary: "1 operation".to_owned(),
                snapshot_sha256: "abcdef0123456789".to_owned(),
                reverted: false,
            },
            OpLogEntry {
                id: "op:2".to_owned(),
                timestamp_unix: 11,
                action: "mutate".to_owned(),
                summary: "2 operations".to_owned(),
                snapshot_sha256: "ff".to_owned(),
                reverted: true,
            },
        ];
        let human = format_history(&entries);
        let lines: Vec<&str> = human.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("op:1 [mutate] active @10 sha256:abcdef012345"));
        assert!(lines[1].contains("reverted"));
    }

    #[test]
    fn export_artifact_reports_written_and_unwritten_states() {
        let mut report = ExportArtifactReport {
            format: "pdf".to_owned(),
            input_path: "demo.fig".to_owned(),
            output_path: Some("out.pdf".to_owned()),
            page_index: 0,
            bytes: 42,
            mime_type: "application/pdf".to_owned(),
            written: true,
        };
        assert!(format_export_artifact(&report).contains("demo.fig -> out.pdf (42 bytes"));
        report.output_path = None;
        report.written = false;
        assert!(format_export_artifact(&report).contains("pass --output"));
    }

    #[cfg(feature = "layout")]
    #[test]
    fn computed_layout_is_indented_by_depth() {
        let tree = ComputedLayoutTree {
            page_index: 0,
            viewport_width: 1440.0,
            viewport_height: 900.0,
            nodes: vec![open_pencil_core::ComputedLayoutNode {
                id: "1:2".to_owned(),
                name: "Card".to_owned(),
                kind: "FRAME".to_owned(),
                depth: 1,
                x: 0.0,
                y: 8.0,
                width: 320.0,
                height: 200.0,
            }],
        };
        let human = format_computed_layout(&tree);
        assert!(human.starts_with("Layout for page 0 at 1440x900 (1 node(s))"));
        assert!(human.contains("    1:2 \"Card\" [FRAME] x=0 y=8 w=320 h=200"));
    }

    #[cfg(feature = "vector")]
    #[test]
    fn boolean_result_lists_path_and_bounds() {
        let result = BooleanPathResult {
            operation: open_pencil_core::BooleanOpKind::Union,
            svg_path: "M0 0 L1 1 Z".to_owned(),
            subpath_count: 1,
            bounds: Some(open_pencil_core::NodeBounds {
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 1.0,
            }),
        };
        let human = format_boolean(&result);
        assert!(human.contains("Boolean Union: 1 subpath(s)"));
        assert!(human.contains("M0 0 L1 1 Z"));
        assert!(human.contains("bounds: x=0 y=0 w=1 h=1"));
    }

    #[cfg(feature = "render")]
    #[test]
    fn pixel_diff_report_summarizes_mismatch() {
        let mut report = PixelDiffCliReport {
            before: "a.fig".to_owned(),
            after: "b.fig".to_owned(),
            page_index: 0,
            scale: 1.0,
            width: 10,
            height: 10,
            total_pixels: 100,
            mismatch_pixels: 0,
            mismatch_ratio: 0.0,
            diff_png_path: None,
            diff_png_bytes: None,
        };
        assert!(format_pixel_diff(&report).contains("(identical)"));
        report.mismatch_pixels = 25;
        report.mismatch_ratio = 0.25;
        report.diff_png_path = Some("d.png".to_owned());
        report.diff_png_bytes = Some(99);
        let human = format_pixel_diff(&report);
        assert!(human.contains("(different)"));
        assert!(human.contains("25 / 100 px (25.0000%)"));
        assert!(human.contains("diff PNG: d.png (99 bytes)"));
    }

    #[cfg(feature = "html-import")]
    #[test]
    fn html_import_report_lists_warnings() {
        let report = HtmlImportReport {
            output_path: "out.fig".to_owned(),
            page_name: "Landing".to_owned(),
            created_nodes: 4,
            warnings: vec!["unsupported css".to_owned()],
        };
        let human = format_html_import(&report);
        assert!(human.contains("Imported HTML into out.fig (page \"Landing\", 4 node(s))"));
        assert!(human.contains("warning: unsupported css"));
    }
}
