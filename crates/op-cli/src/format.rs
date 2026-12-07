use std::fmt::Write as _;

use op_core::{
    DiffReport, DocumentInfo, FormatInfo, LayerMatch, NodeSummary, PageSummary, PageTree,
    PatchReport, VariablesSummary,
};
use op_lua::{LockVerifyReport, PluginLockfile, PluginMeta};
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
    pub(crate) issues: Vec<LintIssue>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) patch: Option<PatchReport>,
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
