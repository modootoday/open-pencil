use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use clap::Subcommand;
use open_pencil_core::{ComponentSummary, DocumentEngine, SafeRoot};
use serde::{Deserialize, Serialize};

use crate::{Cli, CliError, format, rel_path_for_lua};

/// Subcommands under `openpencil libraries`.
#[derive(Debug, Subcommand)]
pub enum LibrariesCommand {
    /// List component library catalog JSON files inside a workspace directory
    List {
        /// Directory containing library catalog JSON files
        #[arg(default_value = ".")]
        dir: PathBuf,
    },
    /// Build and write a component library catalog JSON file from a .fig document
    Publish {
        /// Path to the source .fig document
        file: PathBuf,
        /// Optional output catalog JSON path (defaults to `<stem>.library.json`)
        #[arg(long)]
        output: Option<PathBuf>,
    },
}

/// Persisted JSON catalog describing components exported by a `.fig` library document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LibraryCatalog {
    pub(crate) schema_version: u32,
    pub(crate) name: String,
    pub(crate) source_path: String,
    pub(crate) page_count: usize,
    pub(crate) component_count: usize,
    pub(crate) components: Vec<ComponentSummary>,
}

/// Catalog entry returned by `libraries list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LibraryCatalogEntry {
    pub(crate) catalog_path: String,
    pub(crate) catalog: LibraryCatalog,
}

/// Report returned by `libraries publish`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LibraryPublishReport {
    pub(crate) output_path: String,
    pub(crate) catalog: LibraryCatalog,
}

pub(crate) fn execute_libraries<D: DocumentEngine>(
    cli: &Cli,
    engine: &D,
    action: &LibrariesCommand,
) -> Result<String, CliError> {
    let safe_root = SafeRoot::new(&cli.root)?;
    match action {
        LibrariesCommand::List { dir } => execute_libraries_list(cli, &safe_root, dir),
        LibrariesCommand::Publish { file, output } => {
            execute_libraries_publish(cli, engine, &safe_root, file, output.as_deref())
        }
    }
}

fn execute_libraries_list(cli: &Cli, safe_root: &SafeRoot, dir: &Path) -> Result<String, CliError> {
    let target_dir = safe_root.resolve(dir)?;
    if !target_dir.is_dir() {
        return Err(CliError::InvalidArgument(format!(
            "library directory does not exist: {}",
            dir.display()
        )));
    }

    let mut entries = Vec::new();
    for entry_res in std::fs::read_dir(&target_dir)? {
        let entry = entry_res?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(resolved) = safe_root.resolve(&path) else {
            continue;
        };
        if !resolved.is_file() {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&resolved) else {
            continue;
        };
        let Ok(catalog) = serde_json::from_str::<LibraryCatalog>(&raw) else {
            continue;
        };
        if catalog.schema_version == 0 {
            continue;
        }
        entries.push(LibraryCatalogEntry {
            catalog_path: rel_path_for_lua(safe_root, &resolved),
            catalog,
        });
    }
    entries.sort_by(|a, b| a.catalog_path.cmp(&b.catalog_path));

    format::render_output(cli.json, &entries, |items| format_libraries_list(items))
}

fn execute_libraries_publish<D: DocumentEngine>(
    cli: &Cli,
    engine: &D,
    safe_root: &SafeRoot,
    file: &Path,
    output: Option<&Path>,
) -> Result<String, CliError> {
    let input_path = safe_root.resolve(file)?;
    let default_output = file.with_extension("library.json");
    let output_path = match output {
        Some(out) => safe_root.resolve(out)?,
        None => safe_root.resolve(&default_output)?,
    };

    let info = engine.info(&input_path)?;
    let components = engine.components(&input_path)?;
    let name = file
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("library")
        .to_owned();

    let catalog = LibraryCatalog {
        schema_version: 1,
        name,
        source_path: rel_path_for_lua(safe_root, &input_path),
        page_count: info.page_count,
        component_count: components.len(),
        components,
    };

    if let Some(parent) = output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let json_text = serde_json::to_string_pretty(&catalog)?;
    std::fs::write(&output_path, json_text)?;

    let report = LibraryPublishReport {
        output_path: rel_path_for_lua(safe_root, &output_path),
        catalog,
    };
    format::render_output(cli.json, &report, format_library_publish)
}

fn format_libraries_list(entries: &[LibraryCatalogEntry]) -> String {
    if entries.is_empty() {
        return "(no component libraries)".to_owned();
    }
    entries
        .iter()
        .map(|entry| {
            format!(
                "{} ({}) - {} component(s), {} page(s) [source: {}]",
                entry.catalog.name,
                entry.catalog_path,
                entry.catalog.component_count,
                entry.catalog.page_count,
                entry.catalog.source_path
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn format_library_publish(report: &LibraryPublishReport) -> String {
    let mut out = format!(
        "Published library `{}` -> {} ({} component(s), {} page(s))",
        report.catalog.name,
        report.output_path,
        report.catalog.component_count,
        report.catalog.page_count
    );
    for comp in &report.catalog.components {
        let _ = write!(
            out,
            "\n  [page {}] {} [{}] {} (variants: {})",
            comp.page_index, comp.id, comp.kind, comp.name, comp.variant_count
        );
    }
    out
}
