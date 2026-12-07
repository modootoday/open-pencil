use std::fmt::Write as _;

use open_pencil_core::{
    AutoLayoutSummary, ComponentSummary, DiffReport, DocumentInfo, FontSummary, FormatInfo,
    LayerBindingSummary, LayerMatch, NodeDetail, NodeDiffReport, NodeSummary, PageSummary,
    PageTree, PaintSummary, PatchReport, ResolvedLiteral, ResolvedVariablesReport, RgbaColor,
    SpecSummary, TextStyleSummary, VariablesSummary,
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
