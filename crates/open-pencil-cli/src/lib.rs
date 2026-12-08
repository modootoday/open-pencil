mod commands;
pub mod error;
mod format;
#[cfg(feature = "studio")]
pub mod studio;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::{Parser, Subcommand};
use open_pencil_core::{
    DocumentEngine, FigDocumentEngine, MockDocumentEngine, PatchOp, ResolvedVariablesReport,
    SafeRoot, VariablesSummary,
};
use open_pencil_lua::{
    LuaPluginHost, MockPluginHost, PluginError, PluginHostApi, SandboxLimits, verify_lockfile,
    write_lockfile,
};

pub use commands::diff::DiffCommand;
#[cfg(feature = "html-import")]
pub use commands::import::ImportCommand;
pub use commands::libraries::LibrariesCommand;
pub use commands::mcp::{CliToolPolicy, McpCommand, run_mcp_with_policy};
pub use commands::tokens::TokensCommand;
pub use commands::tool::ToolCommand;
pub use error::CliError;
pub use open_pencil_mcp::McpServer;

/// Top-level command-line interface for OpenPencil.
#[derive(Debug, Parser)]
#[command(
    name = "openpencil",
    version,
    about = "Lightweight Rust + Lua 5.4 CLI and MCP server for OpenPencil"
)]
pub struct Cli {
    /// Output pretty-printed JSON instead of human-readable text
    #[arg(long, global = true)]
    pub json: bool,

    /// Workspace root directory used to enforce path containment
    #[arg(long, global = true, default_value = ".")]
    pub root: PathBuf,

    /// Directory containing Lua 5.4 plugins
    #[arg(long, global = true, default_value = "plugins")]
    pub plugins_dir: PathBuf,

    /// Subcommand to execute
    #[command(subcommand)]
    pub command: Command,
}

/// Supported CLI subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// List supported document formats
    Formats,
    /// Show summary metadata for a design document
    Info {
        /// Path to the document file
        file: PathBuf,
    },
    /// List pages in a design document
    Pages {
        /// Path to the document file
        file: PathBuf,
    },
    /// Print the layer tree for a page
    Tree {
        /// Path to the document file
        file: PathBuf,
        /// Zero-based page index
        #[arg(long, default_value_t = 0)]
        page: usize,
        /// Maximum traversal depth
        #[arg(long)]
        depth: Option<usize>,
    },
    /// Inspect a single node by ID
    Node {
        /// Path to the document file
        file: PathBuf,
        /// Target node identifier
        node_id: String,
        /// Zero-based page index
        #[arg(long, default_value_t = 0)]
        page: usize,
        /// Show detailed semantic properties (bounds, fills, strokes, text, layout, bindings)
        #[arg(long)]
        detail: bool,
    },
    /// Find layers matching a text query
    Find {
        /// Path to the document file
        file: PathBuf,
        /// Search query string
        query: String,
        /// Optional zero-based page index filter
        #[arg(long)]
        page: Option<usize>,
    },
    /// Query layers using a selector expression
    Query {
        /// Path to the document file
        file: PathBuf,
        /// Selector expression
        selector: String,
        /// Optional zero-based page index filter
        #[arg(long)]
        page: Option<usize>,
    },
    /// List variable collections and variables in a document
    Variables {
        /// Path to the document file
        file: PathBuf,
        /// Resolve variable values across modes
        #[arg(long)]
        resolve: bool,
        /// Optional mode ID or name used during resolution
        #[arg(long)]
        mode: Option<String>,
        /// Filter variables by collection ID or name
        #[arg(long)]
        collection: Option<String>,
        /// Filter variables by value type (e.g. COLOR, FLOAT, STRING, BOOLEAN)
        #[arg(long, value_name = "TYPE")]
        value_type: Option<String>,
    },
    /// List component definitions in a document
    Components {
        /// Path to the document file
        file: PathBuf,
    },
    /// List variable bindings attached to layers
    Bindings {
        /// Path to the document file
        file: PathBuf,
        /// Optional zero-based page index filter
        #[arg(long)]
        page: Option<usize>,
    },
    /// List font families and styles used in a document
    Fonts {
        /// Path to the document file
        file: PathBuf,
    },
    /// List spec/annotation nodes in a document
    Specs {
        /// Path to the document file
        file: PathBuf,
    },
    /// Compare a page across two document versions, or create/show/apply patches and JSX diffs
    #[command(subcommand_negates_reqs = true, args_conflicts_with_subcommands = true)]
    Diff {
        /// Subcommand for patch creation, inspection, application, or JSX diffing
        #[command(subcommand)]
        action: Option<DiffCommand>,
        /// Baseline document path
        #[arg(required = true)]
        before: Option<PathBuf>,
        /// Updated document path
        #[arg(required = true)]
        after: Option<PathBuf>,
        /// Zero-based page index
        #[arg(long, default_value_t = 0)]
        page: usize,
        /// Show property-level node diffs instead of summary entries
        #[arg(long)]
        nodes: bool,
    },
    /// Losslessly patch fields inside a .fig document
    Patch {
        /// Path to the .fig document
        file: PathBuf,
        /// Optional output path (defaults to in-place target when --write is set)
        #[arg(long)]
        output: Option<PathBuf>,
        /// Rename node operations (`<node_id>=<new_name>`)
        #[arg(long = "rename")]
        renames: Vec<String>,
        /// Text override operations (`<node_id>=<characters>`)
        #[arg(long = "set-text")]
        set_texts: Vec<String>,
        /// Visibility override operations (`<node_id>=<true|false>`)
        #[arg(long = "set-visible")]
        set_visibles: Vec<String>,
        /// Opacity override operations (`<node_id>=<0.0..1.0>`)
        #[arg(long = "set-opacity")]
        set_opacities: Vec<String>,
        /// Solid fill color operations (`<node_id>=<#RRGGBB|#RRGGBBAA>`)
        #[arg(long = "set-fill")]
        set_fills: Vec<String>,
        /// Bounds override operations (`<node_id>=x,y,w,h` or `x=..,y=..,w=..,h=..`)
        #[arg(long = "set-bounds")]
        set_bounds: Vec<String>,
        /// Corner radius override operations (`<node_id>=<radius>`)
        #[arg(long = "set-radius")]
        set_radii: Vec<String>,
        /// Stroke color and optional weight operations (`<node_id>=<#RRGGBB|#RRGGBBAA>[:weight]`)
        #[arg(long = "set-stroke")]
        set_strokes: Vec<String>,
        /// Auto-layout spacing/padding operations (`<node_id>=gap[,pt,pr,pb,pl]` or `k=v,...`)
        #[arg(long = "set-layout")]
        set_layouts: Vec<String>,
        /// Text style operations (`<node_id>=size[,lh,ls]` or `k=v,...`)
        #[arg(long = "set-text-style")]
        set_text_styles: Vec<String>,
        /// Boolean variable override operations (`<node_id>=<true|false>`)
        #[arg(long = "set-var-bool")]
        set_var_bools: Vec<String>,
        /// JSON array of raw PatchOp objects
        #[arg(long)]
        ops_json: Option<String>,
        /// Write patched .fig output to disk (defaults to dry-run)
        #[arg(long)]
        write: bool,
    },
    /// Run Lua lint rules on a document and optionally generate or write fixes
    Lint {
        /// Path to the .fig document (required unless --list-rules is passed)
        #[arg(required_unless_present = "list_rules")]
        file: Option<PathBuf>,
        /// Optional zero-based page index filter
        #[arg(long)]
        page: Option<usize>,
        /// Maximum allowed layer depth
        #[arg(long)]
        max_depth: Option<usize>,
        /// Optional lint preset name (e.g. recommended, strict, minimal)
        #[arg(long)]
        preset: Option<String>,
        /// Optional single lint rule ID filter
        #[arg(long)]
        rule: Option<String>,
        /// List available lint rules instead of inspecting a file
        #[arg(long)]
        list_rules: bool,
        /// Generate auto-fix rename patches for unnamed and duplicate layers
        #[arg(long)]
        fix: bool,
        /// Write fixed .fig output to disk (defaults to dry-run)
        #[arg(long)]
        write: bool,
        /// Optional output path for fixed .fig file
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Run structural or semantic analysis on a document via the analyze plugin
    Analyze {
        /// Path to the document file
        file: PathBuf,
        /// Analysis kind (summary, colors, typography, spacing, clusters, overlaps)
        #[arg(long, default_value = "summary")]
        kind: String,
        /// Optional zero-based page index filter
        #[arg(long)]
        page: Option<usize>,
    },
    /// Extract or import design tokens via the tokens plugin or DTCG planner
    #[command(subcommand_negates_reqs = true, args_conflicts_with_subcommands = true)]
    Tokens {
        /// Subcommand for importing design tokens into a .fig document
        #[command(subcommand)]
        action: Option<TokensCommand>,
        /// Path to the document file
        #[arg(required = true)]
        file: Option<PathBuf>,
        /// Output token format (dtcg, css, tailwind)
        #[arg(long, default_value = "dtcg")]
        format: String,
        /// Optional mode ID or name
        #[arg(long)]
        mode: Option<String>,
        /// Filter tokens by collection ID or name
        #[arg(long)]
        collection: Option<String>,
        /// Filter tokens by value type (e.g. COLOR, FLOAT, STRING, BOOLEAN)
        #[arg(long, value_name = "TYPE")]
        value_type: Option<String>,
    },
    /// Inspect a .sketch document summary, pages, layers, text styles, and colors
    Sketch {
        /// Path to the .sketch document
        file: PathBuf,
    },
    /// Inspect and invoke MCP tools directly from the CLI
    Tool {
        /// Tool subcommand
        #[command(subcommand)]
        action: ToolCommand,
    },
    /// Manage local .fig component library catalog JSON files
    Libraries {
        /// Libraries subcommand
        #[command(subcommand)]
        action: LibrariesCommand,
    },
    /// Create a new scratch .fig document with a single blank page
    Create {
        /// Output .fig path inside the workspace root
        file: PathBuf,
        /// Optional name of the first page
        #[arg(long)]
        page_name: Option<String>,
    },
    /// Apply structural operations (create, delete, clone, reparent, patch) to a .fig document
    Mutate {
        /// Path to the .fig document to mutate in place
        file: PathBuf,
        /// JSON array of structural operations, or a path to a JSON file containing them
        #[arg(long)]
        ops_json: String,
        /// Skip recording an undoable op-log snapshot
        #[arg(long)]
        no_oplog: bool,
    },
    /// Revert the latest op-log entry of a .fig document
    Undo {
        /// Path to the .fig document
        file: PathBuf,
    },
    /// Re-apply the latest reverted op-log entry of a .fig document
    Redo {
        /// Path to the .fig document
        file: PathBuf,
    },
    /// List op-log history entries for a .fig document
    History {
        /// Path to the .fig document
        file: PathBuf,
    },
    /// Compute auto-layout boxes for a page (requires `--features layout`)
    #[cfg(feature = "layout")]
    Layout {
        /// Path to the document file
        file: PathBuf,
        /// Zero-based page index
        #[arg(long, default_value_t = 0)]
        page: usize,
        /// Viewport width in pixels
        #[arg(long, default_value_t = 1440.0)]
        width: f32,
        /// Viewport height in pixels
        #[arg(long, default_value_t = 900.0)]
        height: f32,
    },
    /// Run a 2D boolean operation over two SVG paths (requires `--features vector`)
    #[cfg(feature = "vector")]
    Boolean {
        /// Boolean operation to apply
        #[arg(value_parser = ["union", "subtract", "intersect", "exclude"])]
        op: String,
        /// Left-hand SVG path data, or `@<file>` inside the workspace root
        lhs: String,
        /// Right-hand SVG path data, or `@<file>` inside the workspace root
        rhs: String,
    },
    /// Import external sources into a new .fig document (requires `--features html-import`)
    #[cfg(feature = "html-import")]
    Import {
        /// Import subcommand
        #[command(subcommand)]
        action: ImportCommand,
    },
    /// Export a document page via the export plugin, the PDF writer, or the pptx plugin
    Export {
        /// Path to the document file
        file: PathBuf,
        /// Output export format (markdown, spec, svg, jsx, tailwind-jsx, html, vue, react, component-map, storybook, pdf, pptx)
        #[arg(long, default_value = "markdown")]
        format: String,
        /// Zero-based page index
        #[arg(long, default_value_t = 0)]
        page: usize,
        /// Write the export to this path inside the workspace root (required to save pdf/pptx bytes)
        #[arg(long)]
        output: Option<PathBuf>,
    },
    /// Render a .fig page wireframe to PNG (requires `--features render`)
    #[cfg(feature = "render")]
    Preview {
        /// Path to the .fig document
        file: PathBuf,
        /// Zero-based page index
        #[arg(long, default_value_t = 0)]
        page: usize,
        /// Output PNG path inside workspace root
        #[arg(long)]
        output: PathBuf,
        /// Rasterization scale factor (0.1..=8.0)
        #[arg(long, default_value_t = 1.0)]
        scale: f32,
    },
    /// Manage and invoke Lua 5.4 plugins
    Plugin {
        /// Plugin subcommand
        #[command(subcommand)]
        action: PluginCommand,
    },
    /// Start the stdio (or optional --http) MCP JSON-RPC server, or print client config
    Mcp {
        /// Optional MCP subcommand (e.g. `config`)
        #[command(subcommand)]
        action: Option<McpCommand>,
        /// Disable a named MCP tool (repeatable)
        #[arg(long = "disable-tool")]
        disable_tools: Vec<String>,
        /// Disable eval-like MCP tools
        #[arg(long)]
        no_eval: bool,
        /// Serve Streamable HTTP JSON-RPC on POST /mcp (requires `--features http`)
        #[cfg(feature = "http")]
        #[arg(long)]
        http: bool,
        /// Loopback socket address for HTTP MCP transport
        #[cfg(feature = "http")]
        #[arg(long, default_value = "127.0.0.1:8787")]
        bind: String,
        /// Bearer token required on HTTP requests when specified
        #[cfg(feature = "http")]
        #[arg(long)]
        token: Option<String>,
        /// Comma-separated token scopes (mcp,rpc,files)
        #[cfg(feature = "http")]
        #[arg(long, default_value = "mcp,rpc,files")]
        scopes: String,
    },
    /// Launch the optional pure-Rust Meari native desktop Studio (requires `--features studio`)
    #[cfg(feature = "studio")]
    Studio {
        /// Optional initial .fig document to open inside Studio
        file: Option<PathBuf>,
    },
}

/// Plugin management and execution subcommands.
#[derive(Debug, Subcommand)]
pub enum PluginCommand {
    /// List discovered plugins and their commands/tools
    List,
    /// Execute a command exported by a plugin
    Run {
        /// Plugin name
        plugin: String,
        /// Command name within the plugin
        command: String,
        /// JSON input payload passed to the command
        #[arg(long, default_value = "{}")]
        input: String,
    },
    /// Evaluate an inline Lua 5.4 script in the plugin sandbox
    Eval {
        /// Lua source code to execute
        code: String,
        /// JSON input payload bound for the script
        #[arg(long, default_value = "{}")]
        input: String,
    },
    /// Verify Lua plugin manifests against SHA-256 checksums in plugins.lock
    Verify {
        /// Path to lockfile relative to workspace root
        #[arg(long, default_value = "plugins.lock")]
        lockfile: PathBuf,
    },
    /// Write or update plugins.lock from the discovered plugins directory
    Lock {
        /// Output lockfile path relative to workspace root
        #[arg(long, default_value = "plugins.lock")]
        lockfile: PathBuf,
    },
}

/// Execute a parsed CLI invocation using the default mock backends.
pub fn execute(cli: &Cli) -> Result<String, CliError> {
    execute_with(cli, &MockDocumentEngine, &MockPluginHost)
}

/// Execute a parsed CLI invocation against injected document and plugin backends.
pub fn execute_with<D: DocumentEngine, P: PluginHostApi>(
    cli: &Cli,
    engine: &D,
    plugins: &P,
) -> Result<String, CliError> {
    match &cli.command {
        Command::Formats => {
            let formats = engine.formats();
            format::render_output(cli.json, &formats, |items| format::format_formats(items))
        }
        Command::Info { file } => {
            let path = resolve_under_root(&cli.root, file)?;
            if commands::sketch::is_sketch_path(&path) {
                let summary = engine.sketch_inspect(&path)?;
                let info = commands::sketch::sketch_to_document_info(&summary);
                format::render_output(cli.json, &info, format::format_info)
            } else {
                let info = engine.info(&path)?;
                format::render_output(cli.json, &info, format::format_info)
            }
        }
        Command::Pages { file } => {
            let path = resolve_under_root(&cli.root, file)?;
            if commands::sketch::is_sketch_path(&path) {
                let summary = engine.sketch_inspect(&path)?;
                let pages = commands::sketch::sketch_to_pages(&summary);
                format::render_output(cli.json, &pages, |items| format::format_pages(items))
            } else {
                let pages = engine.pages(&path)?;
                format::render_output(cli.json, &pages, |items| format::format_pages(items))
            }
        }
        Command::Tree { file, page, depth } => {
            let path = resolve_under_root(&cli.root, file)?;
            if commands::sketch::is_sketch_path(&path) {
                let summary = engine.sketch_inspect(&path)?;
                let tree = commands::sketch::sketch_to_page_tree(&summary, *page, *depth)?;
                format::render_output(cli.json, &tree, format::format_tree)
            } else {
                let tree = engine.tree(&path, *page, *depth)?;
                format::render_output(cli.json, &tree, format::format_tree)
            }
        }
        Command::Node {
            file,
            node_id,
            page,
            detail,
        } => {
            let path = resolve_under_root(&cli.root, file)?;
            if *detail {
                let node = engine.node_detail(&path, *page, node_id)?;
                format::render_output(cli.json, &node, format::format_node_detail)
            } else {
                let node = engine.node(&path, *page, node_id)?;
                format::render_output(cli.json, &node, format::format_node)
            }
        }
        Command::Find { file, query, page } => {
            let path = resolve_under_root(&cli.root, file)?;
            let matches = engine.find(&path, query, *page)?;
            format::render_output(cli.json, &matches, |items| {
                format::format_layer_matches(items)
            })
        }
        Command::Query {
            file,
            selector,
            page,
        } => {
            let path = resolve_under_root(&cli.root, file)?;
            let matches = engine.query(&path, selector, *page)?;
            format::render_output(cli.json, &matches, |items| {
                format::format_layer_matches(items)
            })
        }
        Command::Variables {
            file,
            resolve,
            mode,
            collection,
            value_type,
        } => {
            let path = resolve_under_root(&cli.root, file)?;
            if *resolve || mode.is_some() {
                let report = filter_resolved_variables(
                    engine.resolved_variables(&path, mode.as_deref())?,
                    collection.as_deref(),
                    value_type.as_deref(),
                );
                format::render_output(cli.json, &report, format::format_resolved_variables)
            } else {
                let summary = filter_variables_summary(
                    engine.variables(&path)?,
                    collection.as_deref(),
                    value_type.as_deref(),
                );
                format::render_output(cli.json, &summary, format::format_variables)
            }
        }
        Command::Components { file } => {
            let path = resolve_under_root(&cli.root, file)?;
            let components = engine.components(&path)?;
            format::render_output(cli.json, &components, |items| {
                format::format_components(items)
            })
        }
        Command::Bindings { file, page } => {
            let path = resolve_under_root(&cli.root, file)?;
            let bindings = engine.bindings(&path, *page)?;
            format::render_output(cli.json, &bindings, |items| format::format_bindings(items))
        }
        Command::Fonts { file } => {
            let path = resolve_under_root(&cli.root, file)?;
            let fonts = engine.fonts(&path)?;
            format::render_output(cli.json, &fonts, |items| format::format_fonts(items))
        }
        Command::Specs { file } => {
            let path = resolve_under_root(&cli.root, file)?;
            let specs = engine.specs(&path)?;
            format::render_output(cli.json, &specs, |items| format::format_specs(items))
        }
        Command::Diff {
            action,
            before,
            after,
            page,
            nodes,
        } => commands::diff::execute_diff(
            cli,
            engine,
            plugins,
            action.as_ref(),
            before.as_deref(),
            after.as_deref(),
            *page,
            *nodes,
        ),
        Command::Patch {
            file,
            output,
            renames,
            set_texts,
            set_visibles,
            set_opacities,
            set_fills,
            set_bounds,
            set_radii,
            set_strokes,
            set_layouts,
            set_text_styles,
            set_var_bools,
            ops_json,
            write,
        } => {
            let safe_root = SafeRoot::new(&cli.root)?;
            let input_path = safe_root.resolve(file)?;
            let output_path = output
                .as_ref()
                .map(|out| safe_root.resolve(out))
                .transpose()?;
            let ops =
                commands::patch_args::build_patch_ops(&commands::patch_args::PatchFlagInputs {
                    renames,
                    set_texts,
                    set_visibles,
                    set_opacities,
                    set_fills,
                    set_bounds,
                    set_radii,
                    set_strokes,
                    set_layouts,
                    set_text_styles,
                    set_var_bools,
                    ops_json: ops_json.as_deref(),
                })?;
            let report = engine.patch_file(&input_path, output_path.as_deref(), &ops, !*write)?;
            format::render_output(cli.json, &report, format::format_patch)
        }
        Command::Lint {
            file,
            page,
            max_depth,
            preset,
            rule,
            list_rules,
            fix,
            write,
            output,
        } => execute_lint(
            cli,
            engine,
            plugins,
            file.as_deref(),
            *page,
            *max_depth,
            preset.as_deref(),
            rule.as_deref(),
            *list_rules,
            *fix,
            *write,
            output.as_deref(),
        ),
        Command::Analyze { file, kind, page } => execute_analyze(cli, plugins, file, kind, *page),
        Command::Tokens {
            action,
            file,
            format,
            mode,
            collection,
            value_type,
        } => commands::tokens::execute_tokens(
            cli,
            engine,
            plugins,
            action.as_ref(),
            file.as_deref(),
            format,
            mode.as_deref(),
            collection.as_deref(),
            value_type.as_deref(),
        ),
        Command::Sketch { file } => {
            let path = resolve_under_root(&cli.root, file)?;
            let summary = engine.sketch_inspect(&path)?;
            format::render_output(cli.json, &summary, commands::sketch::format_sketch_summary)
        }
        Command::Tool { action } => commands::tool::execute_tool(cli, engine, plugins, action),
        Command::Libraries { action } => {
            commands::libraries::execute_libraries(cli, engine, action)
        }
        Command::Create { file, page_name } => {
            commands::doc_ops::execute_create(cli, engine, file, page_name.as_deref())
        }
        Command::Mutate {
            file,
            ops_json,
            no_oplog,
        } => commands::doc_ops::execute_mutate(cli, engine, file, ops_json, *no_oplog),
        Command::Undo { file } => commands::doc_ops::execute_undo(cli, engine, file),
        Command::Redo { file } => commands::doc_ops::execute_redo(cli, engine, file),
        Command::History { file } => commands::doc_ops::execute_history(cli, engine, file),
        #[cfg(feature = "layout")]
        Command::Layout {
            file,
            page,
            width,
            height,
        } => commands::doc_ops::execute_layout(cli, engine, file, *page, *width, *height),
        #[cfg(feature = "vector")]
        Command::Boolean { op, lhs, rhs } => {
            commands::doc_ops::execute_boolean(cli, engine, op, lhs, rhs)
        }
        #[cfg(feature = "html-import")]
        Command::Import { action } => commands::import::execute_import(cli, engine, action),
        Command::Export {
            file,
            format,
            page,
            output,
        } => commands::export::execute_export(
            cli,
            engine,
            plugins,
            file,
            format,
            *page,
            output.as_deref(),
        ),
        #[cfg(feature = "render")]
        Command::Preview {
            file,
            page,
            output,
            scale,
        } => {
            let safe_root = SafeRoot::new(&cli.root)?;
            let input_path = safe_root.resolve(file)?;
            let output_path = safe_root.resolve(output)?;
            let rel_for_lua = rel_path_for_lua(&safe_root, &input_path);

            let svg = if plugins
                .list_plugins()
                .iter()
                .any(|p| p.name == "export" && p.hooks.exporters.iter().any(|e| e == "svg"))
            {
                let out = plugins.run_command(
                    "export",
                    "outline",
                    serde_json::json!({
                        "file": rel_for_lua,
                        "page": *page,
                        "format": "svg",
                    }),
                )?;
                out.get("output")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
                    .unwrap_or_else(|| {
                        engine
                            .tree(&input_path, *page, None)
                            .map(|t| open_pencil_core::render::build_page_wireframe_svg(&t))
                            .unwrap_or_default()
                    })
            } else {
                let tree = engine.tree(&input_path, *page, None)?;
                open_pencil_core::render::build_page_wireframe_svg(&tree)
            };

            let png = open_pencil_core::render::render_svg_to_png(&svg, *scale)?;
            if let Some(parent) = output_path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&output_path, &png)?;
            let report = format::PreviewReport {
                input_path: input_path.display().to_string(),
                output_path: output_path.display().to_string(),
                page_index: *page,
                bytes: png.len(),
                mime_type: "image/png".to_owned(),
            };
            format::render_output(cli.json, &report, format::format_preview)
        }
        Command::Plugin { action } => execute_plugin(cli, action, plugins),
        Command::Mcp {
            action: Some(McpCommand::Config { http, bind, token }),
            disable_tools,
            no_eval,
            ..
        } => commands::mcp::execute_mcp_config(
            cli,
            *http,
            bind,
            token.as_deref(),
            disable_tools,
            *no_eval,
        ),
        Command::Mcp { action: None, .. } => Err(CliError::McpStdioRequired),
        #[cfg(feature = "studio")]
        Command::Studio { file } => {
            studio::launch_studio(file.as_deref(), &cli.root)?;
            Ok(String::new())
        }
    }
}

/// Run a parsed CLI invocation using the live `FigDocumentEngine` and `LuaPluginHost` backends.
pub fn run_live(cli: &Cli) -> Result<Option<String>, CliError> {
    let safe_root = SafeRoot::new(&cli.root)?;
    let engine = FigDocumentEngine::new(safe_root.clone());
    let plugins = load_plugins(cli, Arc::new(engine.clone()), safe_root)?;
    run_with(cli, engine, plugins)
}

fn load_plugins(
    cli: &Cli,
    engine: Arc<dyn DocumentEngine>,
    safe_root: SafeRoot,
) -> Result<LuaPluginHost, CliError> {
    let resolved_dir = if cli.plugins_dir.is_dir() {
        Some(cli.plugins_dir.clone())
    } else {
        let under_root = cli.root.join(&cli.plugins_dir);
        if under_root.is_dir() {
            Some(under_root)
        } else {
            None
        }
    };

    match resolved_dir {
        Some(dir) => Ok(LuaPluginHost::discover(
            &dir,
            engine,
            safe_root,
            SandboxLimits::default(),
        )?),
        None if cli.plugins_dir == Path::new("plugins") => Ok(LuaPluginHost::new(
            engine,
            safe_root,
            SandboxLimits::default(),
        )),
        None => Ok(LuaPluginHost::discover(
            &cli.plugins_dir,
            engine,
            safe_root,
            SandboxLimits::default(),
        )?),
    }
}

/// Run a parsed CLI invocation, starting the stdio MCP server when `Command::Mcp` is selected.
pub fn run_with<D: DocumentEngine + 'static, P: PluginHostApi + 'static>(
    cli: &Cli,
    engine: D,
    plugins: P,
) -> Result<Option<String>, CliError> {
    if let Command::Mcp {
        action: None,
        disable_tools,
        no_eval,
        #[cfg(feature = "http")]
        http,
        #[cfg(feature = "http")]
        bind,
        #[cfg(feature = "http")]
        token,
        #[cfg(feature = "http")]
        scopes,
    } = &cli.command
    {
        let safe_root = SafeRoot::new(&cli.root)?;
        let policy = CliToolPolicy::from_flags(disable_tools, *no_eval);
        let server = commands::mcp::build_mcp_server(engine, plugins, safe_root, &policy);

        #[cfg(feature = "http")]
        if *http {
            let bind_addr = bind
                .parse()
                .map_err(|err| CliError::Http(format!("invalid --bind `{bind}`: {err}")))?;
            let mut parsed_scopes = Vec::new();
            for item in scopes.split(',').filter(|s| !s.trim().is_empty()) {
                parsed_scopes
                    .push(open_pencil_mcp::http::TokenScope::parse(item).map_err(CliError::Http)?);
            }
            let tokens = token
                .as_ref()
                .filter(|t| !t.is_empty())
                .map(|tok| {
                    vec![open_pencil_mcp::http::ScopedToken {
                        token: tok.clone(),
                        scopes: parsed_scopes,
                    }]
                })
                .unwrap_or_default();
            let cfg = open_pencil_mcp::http::HttpServerConfig {
                bind_addr,
                allow_non_loopback: false,
                tokens,
            };
            open_pencil_mcp::http::serve_http_blocking(Arc::new(server), cfg)
                .map_err(|err| CliError::Http(err.to_string()))?;
            return Ok(None);
        }

        let stdin = std::io::stdin();
        let stdout = std::io::stdout();
        run_mcp_with_policy(&server, &policy, stdin.lock(), stdout.lock())?;
        return Ok(None);
    }
    execute_with(cli, &engine, &plugins).map(Some)
}

/// Serve line-delimited JSON-RPC MCP requests from `reader` and write responses to `writer`.
pub fn run_mcp_with<D, P, R, W>(
    server: &McpServer<D, P>,
    reader: R,
    mut writer: W,
) -> Result<(), CliError>
where
    D: DocumentEngine,
    P: PluginHostApi,
    R: BufRead,
    W: Write,
{
    for line in reader.lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(response) = server.handle_line(trimmed) {
            writeln!(writer, "{response}")?;
            writer.flush()?;
        }
    }
    Ok(())
}

/// Serve MCP JSON-RPC requests over standard input and output.
pub fn run_mcp_stdio<D: DocumentEngine, P: PluginHostApi>(
    server: &McpServer<D, P>,
) -> Result<(), CliError> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    run_mcp_with(server, stdin.lock(), stdout.lock())
}

fn resolve_under_root(root: &Path, candidate: &Path) -> Result<PathBuf, CliError> {
    let safe_root = SafeRoot::new(root)?;
    Ok(safe_root.resolve(candidate)?)
}

pub(crate) fn rel_path_for_lua(safe_root: &SafeRoot, resolved: &Path) -> String {
    resolved
        .strip_prefix(safe_root.root())
        .unwrap_or(resolved)
        .to_string_lossy()
        .replace('\\', "/")
}

fn matches_value_type(actual: &str, filter: &str) -> bool {
    if actual.eq_ignore_ascii_case(filter) {
        return true;
    }
    let is_numeric = |s: &str| s.eq_ignore_ascii_case("FLOAT") || s.eq_ignore_ascii_case("NUMBER");
    is_numeric(actual) && is_numeric(filter)
}

fn filter_variables_summary(
    mut summary: VariablesSummary,
    collection: Option<&str>,
    value_type: Option<&str>,
) -> VariablesSummary {
    if let Some(col_filter) = collection {
        let matched_ids: BTreeSet<String> = summary
            .collections
            .iter()
            .filter(|c| {
                c.id.eq_ignore_ascii_case(col_filter) || c.name.eq_ignore_ascii_case(col_filter)
            })
            .map(|c| c.id.clone())
            .collect();
        summary.collections.retain(|c| matched_ids.contains(&c.id));
        summary.variables.retain(|v| {
            v.collection_id.eq_ignore_ascii_case(col_filter)
                || matched_ids.contains(&v.collection_id)
        });
    }
    if let Some(vt_filter) = value_type {
        summary
            .variables
            .retain(|v| matches_value_type(&v.value_type, vt_filter));
    }
    summary
}

fn filter_resolved_variables(
    mut report: ResolvedVariablesReport,
    collection: Option<&str>,
    value_type: Option<&str>,
) -> ResolvedVariablesReport {
    if let Some(col_filter) = collection {
        let matched_ids: BTreeSet<String> = report
            .collections
            .iter()
            .filter(|c| {
                c.id.eq_ignore_ascii_case(col_filter) || c.name.eq_ignore_ascii_case(col_filter)
            })
            .map(|c| c.id.clone())
            .collect();
        report.collections.retain(|c| matched_ids.contains(&c.id));
        report.variables.retain(|v| {
            v.collection_id.eq_ignore_ascii_case(col_filter)
                || matched_ids.contains(&v.collection_id)
        });
    }
    if let Some(vt_filter) = value_type {
        report
            .variables
            .retain(|v| matches_value_type(&v.value_type, vt_filter));
    }
    report
}

#[allow(clippy::too_many_arguments)]
fn execute_lint<D: DocumentEngine, P: PluginHostApi>(
    cli: &Cli,
    engine: &D,
    plugins: &P,
    file: Option<&Path>,
    page: Option<usize>,
    max_depth: Option<usize>,
    preset: Option<&str>,
    rule: Option<&str>,
    list_rules: bool,
    fix: bool,
    write: bool,
    output: Option<&Path>,
) -> Result<String, CliError> {
    let safe_root = SafeRoot::new(&cli.root)?;
    let mut lint_input = serde_json::Map::new();
    if let Some(p) = preset {
        lint_input.insert("preset".to_owned(), serde_json::json!(p));
    }
    if let Some(r) = rule {
        lint_input.insert("rule".to_owned(), serde_json::json!(r));
    }

    if list_rules {
        if fix || write {
            return Err(CliError::InvalidArgument(
                "--fix and --write cannot be used with --list-rules".to_owned(),
            ));
        }
        if let Some(f) = file {
            let input_path = safe_root.resolve(f)?;
            lint_input.insert(
                "file".to_owned(),
                serde_json::Value::String(rel_path_for_lua(&safe_root, &input_path)),
            );
        }
        lint_input.insert("list_rules".to_owned(), serde_json::Value::Bool(true));
        let raw = plugins.run_command("lint", "check", serde_json::Value::Object(lint_input))?;
        return if cli.json {
            format::format_json_value(&raw)
        } else {
            format::format_lint_rules(&raw)
        };
    }

    let Some(file) = file else {
        return Err(CliError::InvalidArgument(
            "missing required file argument (pass --list-rules to list available rules)".to_owned(),
        ));
    };
    let input_path = safe_root.resolve(file)?;
    let output_path = output.map(|out| safe_root.resolve(out)).transpose()?;
    lint_input.insert(
        "file".to_owned(),
        serde_json::Value::String(rel_path_for_lua(&safe_root, &input_path)),
    );
    if let Some(p) = page {
        lint_input.insert("page".to_owned(), serde_json::json!(p));
    }
    if let Some(d) = max_depth {
        lint_input.insert("max_depth".to_owned(), serde_json::json!(d));
    }

    let raw = plugins.run_command("lint", "check", serde_json::Value::Object(lint_input))?;
    let lua_fix_ops: Vec<PatchOp> = raw
        .get("fix_ops")
        .filter(|v| v.as_array().is_some_and(|arr| !arr.is_empty()))
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let mut report: format::LintCommandReport = serde_json::from_value(raw)?;

    if fix {
        let fix_ops = if !lua_fix_ops.is_empty() {
            lua_fix_ops
        } else {
            build_lint_fix_ops(engine, &input_path, &report.issues)?
        };
        if !fix_ops.is_empty() {
            let patch_report =
                engine.patch_file(&input_path, output_path.as_deref(), &fix_ops, !write)?;
            report.patch = Some(patch_report);
        }
    }
    format::render_output(cli.json, &report, format::format_lint)
}

fn execute_analyze<P: PluginHostApi>(
    cli: &Cli,
    plugins: &P,
    file: &Path,
    kind: &str,
    page: Option<usize>,
) -> Result<String, CliError> {
    let safe_root = SafeRoot::new(&cli.root)?;
    let input_path = safe_root.resolve(file)?;
    let mut payload = serde_json::Map::new();
    payload.insert(
        "file".to_owned(),
        serde_json::Value::String(rel_path_for_lua(&safe_root, &input_path)),
    );
    if let Some(p) = page {
        payload.insert("page".to_owned(), serde_json::json!(p));
    }

    let raw = match plugins.run_command("analyze", kind, serde_json::Value::Object(payload.clone()))
    {
        Ok(value) => value,
        Err(PluginError::CommandNotFound { .. })
            if matches!(
                kind,
                "colors" | "typography" | "spacing" | "clusters" | "overlaps"
            ) =>
        {
            payload.insert("kind".to_owned(), serde_json::json!(kind));
            plugins.run_command("analyze", "summary", serde_json::Value::Object(payload))?
        }
        Err(err) => return Err(CliError::Plugin(err)),
    };

    if cli.json {
        format::format_json_value(&raw)
    } else {
        format::format_analyze(kind, &raw)
    }
}

fn build_lint_fix_ops<D: DocumentEngine>(
    engine: &D,
    input_path: &Path,
    issues: &[format::LintIssue],
) -> Result<Vec<PatchOp>, CliError> {
    let mut node_kinds: BTreeMap<(usize, String), String> = BTreeMap::new();
    let mut visited_pages = BTreeSet::new();
    for issue in issues {
        if (issue.rule == "unnamed-layer" || issue.rule == "duplicate-sibling-name")
            && visited_pages.insert(issue.page_index)
        {
            let tree = engine.tree(input_path, issue.page_index, None)?;
            for node in tree.nodes {
                node_kinds.insert((issue.page_index, node.id), node.kind);
            }
        }
    }

    let mut ops = Vec::new();
    let mut seen_node_ids = BTreeSet::new();
    let mut duplicate_counters: BTreeMap<String, usize> = BTreeMap::new();

    for issue in issues {
        let Some(node_id) = issue.node_id.as_ref() else {
            continue;
        };
        if !seen_node_ids.insert(node_id.clone()) {
            continue;
        }
        match issue.rule.as_str() {
            "unnamed-layer" => {
                let kind = node_kinds
                    .get(&(issue.page_index, node_id.clone()))
                    .map_or("LAYER", String::as_str);
                ops.push(PatchOp::RenameNode {
                    node_id: node_id.clone(),
                    name: format!("{kind}-{node_id}"),
                });
            }
            "duplicate-sibling-name" => {
                let key = format!("{}:{}", issue.page_index, issue.node_name);
                let count = duplicate_counters.entry(key).or_insert(1);
                *count += 1;
                ops.push(PatchOp::RenameNode {
                    node_id: node_id.clone(),
                    name: format!("{} ({})", issue.node_name, *count),
                });
            }
            _ => {}
        }
    }

    Ok(ops)
}

fn resolve_plugins_dir(cli: &Cli, safe_root: &SafeRoot) -> Result<PathBuf, CliError> {
    Ok(safe_root.resolve(&cli.plugins_dir)?)
}

fn execute_plugin<P: PluginHostApi>(
    cli: &Cli,
    action: &PluginCommand,
    plugins: &P,
) -> Result<String, CliError> {
    match action {
        PluginCommand::List => {
            let list = plugins.list_plugins();
            format::render_output(cli.json, &list, |items| format::format_plugins(items))
        }
        PluginCommand::Run {
            plugin,
            command,
            input,
        } => {
            let input_json: serde_json::Value = serde_json::from_str(input)?;
            let output = plugins.run_command(plugin, command, input_json)?;
            format::format_json_value(&output)
        }
        PluginCommand::Eval { code, input } => {
            let input_json: serde_json::Value = serde_json::from_str(input)?;
            let output = plugins.eval_script(code, input_json)?;
            format::format_json_value(&output)
        }
        PluginCommand::Verify { lockfile } => {
            let safe_root = SafeRoot::new(&cli.root)?;
            let plugins_dir = resolve_plugins_dir(cli, &safe_root)?;
            let lock_path = safe_root.resolve(lockfile)?;
            let report = verify_lockfile(&plugins_dir, &lock_path)?;
            format::render_output(cli.json, &report, format::format_lock_verify)
        }
        PluginCommand::Lock { lockfile } => {
            let safe_root = SafeRoot::new(&cli.root)?;
            let plugins_dir = resolve_plugins_dir(cli, &safe_root)?;
            let lock_path = safe_root.resolve(lockfile)?;
            let report = write_lockfile(&plugins_dir, &lock_path)?;
            format::render_output(cli.json, &report, format::format_lock_write)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use open_pencil_core::CoreError;
    use open_pencil_lua::{PluginError, PluginMeta, PluginToolSpec};
    use serde_json::json;

    use super::*;

    struct EvalStubPluginHost;

    impl PluginHostApi for EvalStubPluginHost {
        fn list_plugins(&self) -> Vec<PluginMeta> {
            MockPluginHost.list_plugins()
        }

        fn list_mcp_tools(&self) -> Vec<PluginToolSpec> {
            MockPluginHost.list_mcp_tools()
        }

        fn run_command(
            &self,
            plugin: &str,
            command: &str,
            input: serde_json::Value,
        ) -> Result<serde_json::Value, PluginError> {
            MockPluginHost.run_command(plugin, command, input)
        }

        fn call_mcp_tool(
            &self,
            full_name: &str,
            args: serde_json::Value,
        ) -> Result<serde_json::Value, PluginError> {
            MockPluginHost.call_mcp_tool(full_name, args)
        }

        fn eval_script(
            &self,
            code: &str,
            input: serde_json::Value,
        ) -> Result<serde_json::Value, PluginError> {
            Ok(json!({
                "code": code,
                "input": input,
            }))
        }
    }

    fn parse(args: &[&str]) -> Cli {
        Cli::try_parse_from(args).unwrap()
    }

    #[test]
    fn parses_global_options_and_all_subcommands() {
        let cli = parse(&[
            "openpencil",
            "--json",
            "--root",
            "workspace",
            "--plugins-dir",
            "custom-plugins",
            "formats",
        ]);
        assert!(cli.json);
        assert_eq!(cli.root, PathBuf::from("workspace"));
        assert_eq!(cli.plugins_dir, PathBuf::from("custom-plugins"));
        assert!(matches!(cli.command, Command::Formats));

        let cli_after = parse(&["openpencil", "formats", "--json"]);
        assert!(cli_after.json);
        assert_eq!(cli_after.root, PathBuf::from("."));
        assert_eq!(cli_after.plugins_dir, PathBuf::from("plugins"));

        assert!(matches!(
            parse(&["openpencil", "info", "demo.fig"]).command,
            Command::Info { ref file } if file == Path::new("demo.fig")
        ));
        assert!(matches!(
            parse(&["openpencil", "pages", "demo.fig"]).command,
            Command::Pages { ref file } if file == Path::new("demo.fig")
        ));
        assert!(matches!(
            parse(&[
                "openpencil",
                "tree",
                "demo.fig",
                "--page",
                "2",
                "--depth",
                "3"
            ])
            .command,
            Command::Tree {
                page: 2,
                depth: Some(3),
                ..
            }
        ));
        assert!(matches!(
            parse(&["openpencil", "node", "demo.fig", "1:2", "--page", "1"]).command,
            Command::Node { ref node_id, page: 1, .. } if node_id == "1:2"
        ));
        assert!(matches!(
            parse(&["openpencil", "find", "demo.fig", "Card", "--page", "0"]).command,
            Command::Find { ref query, page: Some(0), .. } if query == "Card"
        ));
        assert!(matches!(
            parse(&["openpencil", "query", "demo.fig", "FRAME"]).command,
            Command::Query { ref selector, page: None, .. } if selector == "FRAME"
        ));
        assert!(matches!(
            parse(&["openpencil", "variables", "demo.fig"]).command,
            Command::Variables { .. }
        ));
        assert!(matches!(
            parse(&["openpencil", "diff", "a.fig", "b.fig", "--page", "4"]).command,
            Command::Diff {
                action: None,
                before: Some(ref before),
                after: Some(ref after),
                page: 4,
                nodes: false,
            } if before == Path::new("a.fig") && after == Path::new("b.fig")
        ));
        assert!(matches!(
            parse(&["openpencil", "plugin", "list"]).command,
            Command::Plugin {
                action: PluginCommand::List
            }
        ));
        assert!(matches!(
            parse(&["openpencil", "plugin", "run", "hello", "summary"]).command,
            Command::Plugin {
                action: PluginCommand::Run { ref plugin, ref command, ref input }
            } if plugin == "hello" && command == "summary" && input == "{}"
        ));
        assert!(matches!(
            parse(&[
                "openpencil",
                "plugin",
                "eval",
                "return 1",
                "--input",
                r#"{"a":1}"#,
            ])
            .command,
            Command::Plugin {
                action: PluginCommand::Eval { ref code, ref input }
            } if code == "return 1" && input == r#"{"a":1}"#
        ));
        assert!(matches!(
            parse(&["openpencil", "mcp"]).command,
            Command::Mcp { .. }
        ));
        #[cfg(feature = "http")]
        assert!(matches!(
            parse(&[
                "openpencil",
                "mcp",
                "--http",
                "--bind",
                "127.0.0.1:8787",
                "--token",
                "tok"
            ])
            .command,
            Command::Mcp {
                http: true,
                ref bind,
                token: Some(ref tok),
                ..
            } if bind == "127.0.0.1:8787" && tok == "tok"
        ));
    }

    #[test]
    fn formats_human_and_json() {
        let human = execute_with(
            &parse(&["openpencil", "formats"]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert!(human.contains("fig (.fig, .jam, .deck)"));
        assert!(human.contains("[read=true, write=true]"));

        let raw_json = execute_with(
            &parse(&["openpencil", "formats", "--json"]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw_json).unwrap();
        assert_eq!(parsed[0]["id"], "fig");
    }

    #[test]
    fn info_human_and_json() {
        let human = execute_with(
            &parse(&["openpencil", "info", "demo.fig"]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert!(human.contains("demo.fig"));
        assert!(human.contains("Pages: 1"));
        assert!(human.contains("[0] Page 1 (2 nodes)"));
        assert!(human.contains("Collections: 1"));
        assert!(human.contains("Variables: 1"));

        let raw_json = execute_with(
            &parse(&["openpencil", "--json", "info", "demo.fig"]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw_json).unwrap();
        assert_eq!(parsed["page_count"], 1);
        assert_eq!(parsed["pages"][0]["name"], "Page 1");
    }

    #[test]
    fn pages_human_and_json() {
        let human = execute_with(
            &parse(&["openpencil", "pages", "demo.fig"]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert_eq!(human, "[0] Page 1 (2 nodes)");

        let raw_json = execute_with(
            &parse(&["openpencil", "pages", "demo.fig", "--json"]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw_json).unwrap();
        assert_eq!(parsed[0]["index"], 0);
        assert_eq!(parsed[0]["occurrence_count"], 2);
    }

    #[test]
    fn tree_human_and_json() {
        let human = execute_with(
            &parse(&[
                "openpencil",
                "tree",
                "demo.fig",
                "--page",
                "0",
                "--depth",
                "2",
            ]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert!(human.contains("Page [0] Page 1"));
        assert!(human.contains("0:1 [CANVAS] Page 1 (children: 1)"));
        assert!(human.contains("  1:2 [FRAME] Card (children: 0)"));

        let raw_json = execute_with(
            &parse(&["openpencil", "--json", "tree", "demo.fig"]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw_json).unwrap();
        assert_eq!(parsed["page_index"], 0);
        assert_eq!(parsed["nodes"][1]["id"], "1:2");
    }

    #[test]
    fn node_human_and_json() {
        let human = execute_with(
            &parse(&["openpencil", "node", "demo.fig", "1:2"]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert_eq!(human, "1:2 [FRAME] Card (depth: 1, children: 0)");

        let raw_json = execute_with(
            &parse(&[
                "openpencil",
                "--json",
                "node",
                "demo.fig",
                "1:2",
                "--page",
                "0",
            ]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw_json).unwrap();
        assert_eq!(parsed["name"], "Card");
        assert_eq!(parsed["kind"], "FRAME");
    }

    #[test]
    fn find_and_query_human_and_json() {
        for sub in ["find", "query"] {
            let human = execute_with(
                &parse(&["openpencil", sub, "demo.fig", "card"]),
                &MockDocumentEngine,
                &MockPluginHost,
            )
            .unwrap();
            assert_eq!(human, "[page 0] 1:2 [FRAME] Card");

            let empty_human = execute_with(
                &parse(&["openpencil", sub, "demo.fig", "missing"]),
                &MockDocumentEngine,
                &MockPluginHost,
            )
            .unwrap();
            assert_eq!(empty_human, "(no matches)");

            let raw_json = execute_with(
                &parse(&[
                    "openpencil",
                    "--json",
                    sub,
                    "demo.fig",
                    "card",
                    "--page",
                    "0",
                ]),
                &MockDocumentEngine,
                &MockPluginHost,
            )
            .unwrap();
            let parsed: serde_json::Value = serde_json::from_str(&raw_json).unwrap();
            assert_eq!(parsed[0]["id"], "1:2");
        }
    }

    #[test]
    fn variables_human_and_json() {
        let human = execute_with(
            &parse(&["openpencil", "variables", "demo.fig"]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert!(human.contains("Collections (1):"));
        assert!(human.contains("col:1 Tokens (1 modes)"));
        assert!(human.contains("Variables (1):"));
        assert!(human.contains("var:1 surface/primary [COLOR] (collection: col:1)"));

        let raw_json = execute_with(
            &parse(&["openpencil", "--json", "variables", "demo.fig"]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw_json).unwrap();
        assert_eq!(parsed["collections"][0]["name"], "Tokens");
        assert_eq!(parsed["variables"][0]["name"], "surface/primary");
    }

    #[test]
    fn diff_human_and_json() {
        let human = execute_with(
            &parse(&[
                "openpencil",
                "diff",
                "before.fig",
                "after.fig",
                "--page",
                "0",
            ]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert!(human.contains("Diff page 0:"));
        assert!(human.contains("1:2: unchanged"));

        let raw_json = execute_with(
            &parse(&["openpencil", "--json", "diff", "before.fig", "after.fig"]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw_json).unwrap();
        assert_eq!(parsed["page_index"], 0);
        assert_eq!(parsed["entries"][0]["change"], "unchanged");
    }

    #[test]
    fn plugin_list_run_and_eval_human_and_json() {
        let list_human = execute_with(
            &parse(&["openpencil", "plugin", "list"]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert!(list_human.contains("hello v0.1.0"));
        assert!(list_human.contains("command: summary"));
        assert!(list_human.contains("tool: plugin:hello:summary"));

        let list_json = execute_with(
            &parse(&["openpencil", "--json", "plugin", "list"]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        let parsed_list: serde_json::Value = serde_json::from_str(&list_json).unwrap();
        assert_eq!(parsed_list[0]["name"], "hello");

        let run_human = execute_with(
            &parse(&[
                "openpencil",
                "plugin",
                "run",
                "hello",
                "summary",
                "--input",
                r#"{"note":"cli"}"#,
            ]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        let run_json = execute_with(
            &parse(&[
                "openpencil",
                "--json",
                "plugin",
                "run",
                "hello",
                "summary",
                "--input",
                r#"{"note":"cli"}"#,
            ]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        for output in [run_human, run_json] {
            let parsed: serde_json::Value = serde_json::from_str(&output).unwrap();
            assert_eq!(parsed["plugin"], "hello");
            assert_eq!(parsed["input"]["note"], "cli");
        }

        let eval_human = execute_with(
            &parse(&[
                "openpencil",
                "plugin",
                "eval",
                "return input.x",
                "--input",
                r#"{"x":42}"#,
            ]),
            &MockDocumentEngine,
            &EvalStubPluginHost,
        )
        .unwrap();
        let eval_json = execute_with(
            &parse(&[
                "openpencil",
                "--json",
                "plugin",
                "eval",
                "return input.x",
                "--input",
                r#"{"x":42}"#,
            ]),
            &MockDocumentEngine,
            &EvalStubPluginHost,
        )
        .unwrap();
        for output in [eval_human, eval_json] {
            let parsed: serde_json::Value = serde_json::from_str(&output).unwrap();
            assert_eq!(parsed["code"], "return input.x");
            assert_eq!(parsed["input"]["x"], 42);
        }
    }

    #[test]
    fn mcp_execute_with_returns_informative_error_and_stdio_loop_handles_requests() {
        for args in [
            vec!["openpencil", "mcp"],
            vec!["openpencil", "--json", "mcp"],
        ] {
            let err = execute(&parse(&args)).unwrap_err();
            assert!(matches!(err, CliError::McpStdioRequired));
            assert!(err.to_string().contains("stdio"));
        }

        let server = McpServer::new(MockDocumentEngine, MockPluginHost);
        let input = concat!(
            "\n",
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":2,"method":"initialize"}"#,
            "\n",
            "not-json\n"
        );
        let mut out = Vec::new();
        run_mcp_with(&server, Cursor::new(input.as_bytes()), &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3);

        let ping: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
        assert_eq!(ping["id"], 1);
        assert_eq!(ping["result"], json!({}));

        let init: serde_json::Value = serde_json::from_str(lines[1]).unwrap();
        assert_eq!(init["id"], 2);
        assert_eq!(init["result"]["serverInfo"]["name"], "open-pencil-mcp");

        let parse_err: serde_json::Value = serde_json::from_str(lines[2]).unwrap();
        assert_eq!(parse_err["error"]["code"], -32700);
    }

    #[test]
    fn propagates_core_plugin_json_and_path_errors() {
        let escaped = execute(&parse(&["openpencil", "info", "../outside.fig"])).unwrap_err();
        assert!(matches!(
            escaped,
            CliError::Core(CoreError::PathOutsideRoot(_))
        ));

        let bad_page =
            execute(&parse(&["openpencil", "tree", "demo.fig", "--page", "9"])).unwrap_err();
        assert!(matches!(
            bad_page,
            CliError::Core(CoreError::InvalidPage { index: 9, .. })
        ));

        let missing_node =
            execute(&parse(&["openpencil", "node", "demo.fig", "99:99"])).unwrap_err();
        assert!(matches!(
            missing_node,
            CliError::Core(CoreError::NotFound(_))
        ));

        let bad_json = execute(&parse(&[
            "openpencil",
            "plugin",
            "run",
            "hello",
            "summary",
            "--input",
            "{invalid",
        ]))
        .unwrap_err();
        assert!(matches!(bad_json, CliError::Json(_)));

        let missing_plugin = execute(&parse(&[
            "openpencil",
            "plugin",
            "run",
            "unknown",
            "summary",
        ]))
        .unwrap_err();
        assert!(matches!(
            missing_plugin,
            CliError::Plugin(PluginError::PluginNotFound(_))
        ));

        let eval_unimpl =
            execute(&parse(&["openpencil", "plugin", "eval", "return 1"])).unwrap_err();
        assert!(matches!(
            eval_unimpl,
            CliError::Plugin(PluginError::NotImplemented(_))
        ));
    }

    struct StubSemanticPluginHost;

    impl PluginHostApi for StubSemanticPluginHost {
        fn list_plugins(&self) -> Vec<PluginMeta> {
            Vec::new()
        }

        fn list_mcp_tools(&self) -> Vec<PluginToolSpec> {
            Vec::new()
        }

        fn run_command(
            &self,
            plugin: &str,
            command: &str,
            input: serde_json::Value,
        ) -> Result<serde_json::Value, PluginError> {
            match (plugin, command) {
                ("lint", "check") => {
                    if input.get("list_rules").and_then(serde_json::Value::as_bool) == Some(true) {
                        return Ok(json!({
                            "preset": input.get("preset").cloned().unwrap_or_else(|| json!("recommended")),
                            "rules": [
                                {
                                    "id": "unnamed-layer",
                                    "severity": "warning",
                                    "description": "Layer has an empty or whitespace-only name"
                                },
                                {
                                    "id": "zero-opacity-visible",
                                    "severity": "info",
                                    "description": "Visible layer has zero opacity"
                                }
                            ]
                        }));
                    }
                    Ok(json!({
                        "file": input.get("file").and_then(serde_json::Value::as_str).unwrap_or("demo.fig"),
                        "max_depth": input.get("max_depth").and_then(serde_json::Value::as_u64).unwrap_or(8),
                        "pages_checked": 1,
                        "issue_count": 1,
                        "issues": [
                            {
                                "rule": input.get("rule").and_then(serde_json::Value::as_str).unwrap_or("unnamed-layer"),
                                "severity": "warning",
                                "page_index": 0,
                                "page_name": "Page 1",
                                "node_id": "1:2",
                                "node_name": "",
                                "message": "Layer has an empty name",
                                "preset": input.get("preset")
                            }
                        ],
                        "forwarded_preset": input.get("preset"),
                        "forwarded_rule": input.get("rule"),
                    }))
                }
                ("analyze", "summary") => Ok(json!({
                    "file": input.get("file"),
                    "page": input.get("page"),
                    "requested_kind": input.get("kind"),
                    "node_count": 4,
                    "max_depth": 2,
                    "kind_counts": { "CANVAS": 1, "FRAME": 2, "TEXT": 1 }
                })),
                ("analyze", "colors") => Ok(json!({
                    "file": input.get("file"),
                    "kind": "colors",
                    "palette": [{ "hex": "#FFFFFF", "count": 2 }]
                })),
                ("analyze", other) => Err(PluginError::CommandNotFound {
                    plugin: "analyze".to_owned(),
                    command: other.to_owned(),
                }),
                ("tokens", "extract") => {
                    let format = input
                        .get("format")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("dtcg");
                    let output = if format == "css" {
                        json!(":root {\n  --tokens-surface-primary: #ffffff;\n}")
                    } else {
                        json!({
                            "tokens": {
                                "surface": {
                                    "primary": { "$type": "color", "$value": "#ffffff" }
                                }
                            }
                        })
                    };
                    Ok(json!({
                        "file": input.get("file"),
                        "format": format,
                        "mode": input.get("mode"),
                        "collection": input.get("collection"),
                        "value_type": input.get("value_type"),
                        "output": output
                    }))
                }
                ("export", "outline") => {
                    let format = input
                        .get("format")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("markdown");
                    let output = match format {
                        "svg" => json!("<svg xmlns=\"http://www.w3.org/2000/svg\"></svg>"),
                        _ => json!("# Page 1\n- [FRAME] **Card**"),
                    };
                    Ok(json!({
                        "file": input.get("file"),
                        "format": format,
                        "page_index": input.get("page").unwrap_or(&json!(0)),
                        "output": output
                    }))
                }
                _ => Err(PluginError::PluginNotFound(plugin.to_owned())),
            }
        }

        fn call_mcp_tool(
            &self,
            full_name: &str,
            _args: serde_json::Value,
        ) -> Result<serde_json::Value, PluginError> {
            Err(PluginError::ToolNotFound(full_name.to_owned()))
        }

        fn eval_script(
            &self,
            _code: &str,
            _input: serde_json::Value,
        ) -> Result<serde_json::Value, PluginError> {
            Err(PluginError::NotImplemented("not used"))
        }
    }

    struct RichDiffAndSpecsEngine;

    impl DocumentEngine for RichDiffAndSpecsEngine {
        fn info(&self, path: &Path) -> Result<open_pencil_core::DocumentInfo, CoreError> {
            MockDocumentEngine.info(path)
        }
        fn pages(&self, path: &Path) -> Result<Vec<open_pencil_core::PageSummary>, CoreError> {
            MockDocumentEngine.pages(path)
        }
        fn tree(
            &self,
            path: &Path,
            page_index: usize,
            max_depth: Option<usize>,
        ) -> Result<open_pencil_core::PageTree, CoreError> {
            MockDocumentEngine.tree(path, page_index, max_depth)
        }
        fn node(
            &self,
            path: &Path,
            page_index: usize,
            node_id: &str,
        ) -> Result<open_pencil_core::NodeSummary, CoreError> {
            MockDocumentEngine.node(path, page_index, node_id)
        }
        fn find(
            &self,
            path: &Path,
            query: &str,
            page_index: Option<usize>,
        ) -> Result<Vec<open_pencil_core::LayerMatch>, CoreError> {
            MockDocumentEngine.find(path, query, page_index)
        }
        fn query(
            &self,
            path: &Path,
            selector: &str,
            page_index: Option<usize>,
        ) -> Result<Vec<open_pencil_core::LayerMatch>, CoreError> {
            MockDocumentEngine.query(path, selector, page_index)
        }
        fn variables(&self, path: &Path) -> Result<VariablesSummary, CoreError> {
            MockDocumentEngine.variables(path)
        }
        fn diff_files(
            &self,
            before: &Path,
            after: &Path,
            page_index: usize,
        ) -> Result<open_pencil_core::DiffReport, CoreError> {
            MockDocumentEngine.diff_files(before, after, page_index)
        }
        fn specs(&self, _path: &Path) -> Result<Vec<open_pencil_core::SpecSummary>, CoreError> {
            Ok(vec![open_pencil_core::SpecSummary {
                page_index: 0,
                node_id: "2:1".to_owned(),
                name: "Button Spec".to_owned(),
                kind: "SPEC_BLOCK".to_owned(),
                status: Some("ready".to_owned()),
                text_preview: Some("Primary CTA dimensions".to_owned()),
            }])
        }
        fn diff_nodes(
            &self,
            before: &Path,
            after: &Path,
            page_index: usize,
        ) -> Result<open_pencil_core::NodeDiffReport, CoreError> {
            Ok(open_pencil_core::NodeDiffReport {
                before: before.display().to_string(),
                after: after.display().to_string(),
                page_index,
                added: vec![open_pencil_core::NodeSummary {
                    id: "1:9".to_owned(),
                    name: "Badge".to_owned(),
                    kind: "FRAME".to_owned(),
                    depth: 1,
                    child_count: 0,
                }],
                removed: vec![open_pencil_core::NodeSummary {
                    id: "1:3".to_owned(),
                    name: "OldLabel".to_owned(),
                    kind: "TEXT".to_owned(),
                    depth: 2,
                    child_count: 0,
                }],
                changed: vec![open_pencil_core::NodePropertyDiff {
                    node_id: "1:2".to_owned(),
                    node_name: "Card".to_owned(),
                    field: "opacity".to_owned(),
                    before: json!(1.0),
                    after: json!(0.5),
                }],
            })
        }
    }

    #[test]
    fn parses_new_semantic_commands_and_flags() {
        assert!(matches!(
            parse(&["openpencil", "node", "demo.fig", "1:2", "--page", "1", "--detail"]).command,
            Command::Node { ref node_id, page: 1, detail: true, .. } if node_id == "1:2"
        ));
        assert!(matches!(
            parse(&[
                "openpencil",
                "variables",
                "demo.fig",
                "--resolve",
                "--mode",
                "dark",
                "--collection",
                "Tokens",
                "--value-type",
                "COLOR",
            ])
            .command,
            Command::Variables {
                resolve: true,
                mode: Some(ref mode),
                collection: Some(ref collection),
                value_type: Some(ref value_type),
                ..
            } if mode == "dark" && collection == "Tokens" && value_type == "COLOR"
        ));
        assert!(matches!(
            parse(&["openpencil", "components", "demo.fig"]).command,
            Command::Components { ref file } if file == Path::new("demo.fig")
        ));
        assert!(matches!(
            parse(&["openpencil", "bindings", "demo.fig", "--page", "2"]).command,
            Command::Bindings { ref file, page: Some(2) } if file == Path::new("demo.fig")
        ));
        assert!(matches!(
            parse(&["openpencil", "fonts", "demo.fig"]).command,
            Command::Fonts { ref file } if file == Path::new("demo.fig")
        ));
        assert!(matches!(
            parse(&["openpencil", "specs", "demo.fig"]).command,
            Command::Specs { ref file } if file == Path::new("demo.fig")
        ));
        assert!(matches!(
            parse(&[
                "openpencil",
                "diff",
                "a.fig",
                "b.fig",
                "--page",
                "1",
                "--nodes"
            ])
            .command,
            Command::Diff {
                page: 1,
                nodes: true,
                ..
            }
        ));
        assert!(matches!(
            parse(&[
                "openpencil",
                "lint",
                "demo.fig",
                "--preset",
                "strict",
                "--rule",
                "unnamed-layer",
            ])
            .command,
            Command::Lint {
                file: Some(ref f),
                preset: Some(ref p),
                rule: Some(ref r),
                list_rules: false,
                ..
            } if f == Path::new("demo.fig") && p == "strict" && r == "unnamed-layer"
        ));
        assert!(matches!(
            parse(&["openpencil", "lint", "--list-rules"]).command,
            Command::Lint {
                file: None,
                list_rules: true,
                ..
            }
        ));
        assert!(Cli::try_parse_from(["openpencil", "lint"]).is_err());
        assert!(matches!(
            parse(&["openpencil", "analyze", "demo.fig", "--kind", "colors", "--page", "0"]).command,
            Command::Analyze { ref kind, page: Some(0), .. } if kind == "colors"
        ));
        assert!(matches!(
            parse(&[
                "openpencil",
                "tokens",
                "demo.fig",
                "--format",
                "css",
                "--mode",
                "dark",
                "--collection",
                "Tokens",
                "--value-type",
                "COLOR",
            ])
            .command,
            Command::Tokens {
                ref format,
                mode: Some(ref mode),
                collection: Some(ref collection),
                value_type: Some(ref value_type),
                ..
            } if format == "css" && mode == "dark" && collection == "Tokens" && value_type == "COLOR"
        ));
        assert!(matches!(
            parse(&["openpencil", "export", "demo.fig", "--format", "jsx", "--page", "3"]).command,
            Command::Export { ref format, page: 3, .. } if format == "jsx"
        ));
    }

    #[test]
    fn node_detail_human_and_json() {
        let human = execute_with(
            &parse(&["openpencil", "node", "demo.fig", "1:2", "--detail"]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert!(human.contains("1:2 [FRAME] Card"));
        assert!(human.contains("Bounds: x=0 y=0 w=320 h=200"));
        assert!(human.contains("Corner radius: 8"));
        assert!(human.contains("#FFFFFF"));
        assert!(human.contains("Text: \"Hello\""));
        assert!(human.contains("Layout: VERTICAL"));
        assert!(human.contains("Bound variables: var:1"));

        let raw_json = execute_with(
            &parse(&[
                "openpencil",
                "--json",
                "node",
                "demo.fig",
                "1:2",
                "--detail",
            ]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw_json).unwrap();
        assert_eq!(parsed["id"], "1:2");
        assert_eq!(parsed["bounds"]["width"], 320.0);
        assert_eq!(parsed["bound_variables"][0], "var:1");
    }

    #[test]
    fn variables_resolve_and_filters_human_and_json() {
        let human = execute_with(
            &parse(&[
                "openpencil",
                "variables",
                "demo.fig",
                "--resolve",
                "--mode",
                "dark",
                "--collection",
                "Tokens",
                "--value-type",
                "COLOR",
            ]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert!(human.contains("Mode: dark"));
        assert!(human.contains("col:1 Tokens"));
        assert!(human.contains("var:1 surface/primary [COLOR]"));
        assert!(human.contains("#FFFFFF"));

        let raw_json = execute_with(
            &parse(&[
                "openpencil",
                "--json",
                "variables",
                "demo.fig",
                "--mode",
                "dark",
            ]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw_json).unwrap();
        assert_eq!(parsed["mode"], "dark");
        assert_eq!(parsed["variables"][0]["mode_id"], "dark");
        assert_eq!(parsed["variables"][0]["resolved"]["type"], "color");

        let filtered_empty = execute_with(
            &parse(&[
                "openpencil",
                "variables",
                "demo.fig",
                "--resolve",
                "--value-type",
                "FLOAT",
            ]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert!(filtered_empty.contains("Variables (0):\n  (none)"));

        let summary_filtered = execute_with(
            &parse(&[
                "openpencil",
                "--json",
                "variables",
                "demo.fig",
                "--collection",
                "missing",
            ]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        let parsed_empty: serde_json::Value = serde_json::from_str(&summary_filtered).unwrap();
        assert_eq!(parsed_empty["collections"].as_array().unwrap().len(), 0);
        assert_eq!(parsed_empty["variables"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn components_bindings_fonts_and_specs_human_and_json() {
        let comp_human = execute_with(
            &parse(&["openpencil", "components", "demo.fig"]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert_eq!(comp_human, "[page 0] 1:2 [FRAME] Card (variants: 0)");
        let comp_json: serde_json::Value = serde_json::from_str(
            &execute_with(
                &parse(&["openpencil", "--json", "components", "demo.fig"]),
                &MockDocumentEngine,
                &MockPluginHost,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(comp_json[0]["id"], "1:2");

        let bind_human = execute_with(
            &parse(&["openpencil", "bindings", "demo.fig", "--page", "0"]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert_eq!(
            bind_human,
            "[page 0] 1:2 (Card) fills[0].color -> var:1 (surface/primary) = #FFFFFF"
        );
        let bind_json: serde_json::Value = serde_json::from_str(
            &execute_with(
                &parse(&["openpencil", "--json", "bindings", "demo.fig"]),
                &MockDocumentEngine,
                &MockPluginHost,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(bind_json[0]["variable_id"], "var:1");

        let fonts_human = execute_with(
            &parse(&["openpencil", "fonts", "demo.fig"]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert_eq!(fonts_human, "Inter Regular (1 usage(s))");
        let fonts_json: serde_json::Value = serde_json::from_str(
            &execute_with(
                &parse(&["openpencil", "--json", "fonts", "demo.fig"]),
                &MockDocumentEngine,
                &MockPluginHost,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(fonts_json[0]["family"], "Inter");

        let empty_specs = execute_with(
            &parse(&["openpencil", "specs", "demo.fig"]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert_eq!(empty_specs, "(no specs)");

        let specs_human = execute_with(
            &parse(&["openpencil", "specs", "demo.fig"]),
            &RichDiffAndSpecsEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert_eq!(
            specs_human,
            "[page 0] 2:1 [SPEC_BLOCK] Button Spec status=ready - Primary CTA dimensions"
        );
        let specs_json: serde_json::Value = serde_json::from_str(
            &execute_with(
                &parse(&["openpencil", "--json", "specs", "demo.fig"]),
                &RichDiffAndSpecsEngine,
                &MockPluginHost,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(specs_json[0]["node_id"], "2:1");
    }

    #[test]
    fn diff_nodes_human_and_json() {
        let empty_human = execute_with(
            &parse(&["openpencil", "diff", "a.fig", "b.fig", "--nodes"]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert!(empty_human.contains("(no node changes)"));

        let rich_human = execute_with(
            &parse(&[
                "openpencil",
                "diff",
                "a.fig",
                "b.fig",
                "--page",
                "0",
                "--nodes",
            ]),
            &RichDiffAndSpecsEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert!(rich_human.contains("added: 1, removed: 1, changed: 1"));
        assert!(rich_human.contains("+ 1:9 [FRAME] Badge"));
        assert!(rich_human.contains("- 1:3 [TEXT] OldLabel"));
        assert!(rich_human.contains("~ 1:2 (Card) opacity: 1.0 -> 0.5"));

        let rich_json: serde_json::Value = serde_json::from_str(
            &execute_with(
                &parse(&["openpencil", "--json", "diff", "a.fig", "b.fig", "--nodes"]),
                &RichDiffAndSpecsEngine,
                &MockPluginHost,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(rich_json["added"][0]["id"], "1:9");
        assert_eq!(rich_json["removed"][0]["id"], "1:3");
        assert_eq!(rich_json["changed"][0]["field"], "opacity");
    }

    #[test]
    fn lint_preset_rule_and_list_rules_human_and_json() {
        let rules_human = execute_with(
            &parse(&["openpencil", "lint", "--list-rules", "--preset", "strict"]),
            &MockDocumentEngine,
            &StubSemanticPluginHost,
        )
        .unwrap();
        assert!(rules_human.contains("Lint rules (2):"));
        assert!(rules_human.contains("unnamed-layer [warning]"));
        assert!(rules_human.contains("zero-opacity-visible [info]"));

        let rules_json: serde_json::Value = serde_json::from_str(
            &execute_with(
                &parse(&[
                    "openpencil",
                    "--json",
                    "lint",
                    "--list-rules",
                    "--preset",
                    "strict",
                ]),
                &MockDocumentEngine,
                &StubSemanticPluginHost,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(rules_json["preset"], "strict");
        assert_eq!(rules_json["rules"].as_array().unwrap().len(), 2);

        let lint_human = execute_with(
            &parse(&[
                "openpencil",
                "lint",
                "demo.fig",
                "--preset",
                "recommended",
                "--rule",
                "unnamed-layer",
            ]),
            &MockDocumentEngine,
            &StubSemanticPluginHost,
        )
        .unwrap();
        assert!(lint_human.contains("Lint demo.fig (1 page(s), 1 issue(s), max_depth=8)"));
        assert!(lint_human.contains("[warning] unnamed-layer"));

        let list_fix_err = execute_with(
            &parse(&["openpencil", "lint", "demo.fig", "--list-rules", "--fix"]),
            &MockDocumentEngine,
            &StubSemanticPluginHost,
        )
        .unwrap_err();
        assert!(matches!(list_fix_err, CliError::InvalidArgument(_)));
    }

    #[test]
    fn analyze_tokens_and_export_aliases_human_and_json() {
        let analyze_summary = execute_with(
            &parse(&["openpencil", "analyze", "demo.fig", "--page", "0"]),
            &MockDocumentEngine,
            &StubSemanticPluginHost,
        )
        .unwrap();
        assert!(analyze_summary.contains("Analyze (summary) demo.fig: 4 node(s), max_depth=2"));

        let analyze_colors: serde_json::Value = serde_json::from_str(
            &execute_with(
                &parse(&[
                    "openpencil",
                    "--json",
                    "analyze",
                    "demo.fig",
                    "--kind",
                    "colors",
                ]),
                &MockDocumentEngine,
                &StubSemanticPluginHost,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(analyze_colors["kind"], "colors");
        assert_eq!(analyze_colors["palette"][0]["hex"], "#FFFFFF");

        let analyze_fallback: serde_json::Value = serde_json::from_str(
            &execute_with(
                &parse(&[
                    "openpencil",
                    "--json",
                    "analyze",
                    "demo.fig",
                    "--kind",
                    "overlaps",
                ]),
                &MockDocumentEngine,
                &StubSemanticPluginHost,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(analyze_fallback["requested_kind"], "overlaps");
        assert_eq!(analyze_fallback["node_count"], 4);

        let analyze_unknown = execute_with(
            &parse(&["openpencil", "analyze", "demo.fig", "--kind", "bogus"]),
            &MockDocumentEngine,
            &StubSemanticPluginHost,
        )
        .unwrap_err();
        assert!(matches!(
            analyze_unknown,
            CliError::Plugin(PluginError::CommandNotFound { .. })
        ));

        let tokens_css = execute_with(
            &parse(&[
                "openpencil",
                "tokens",
                "demo.fig",
                "--format",
                "css",
                "--mode",
                "dark",
                "--collection",
                "Tokens",
                "--value-type",
                "COLOR",
            ]),
            &MockDocumentEngine,
            &StubSemanticPluginHost,
        )
        .unwrap();
        assert!(tokens_css.contains(":root {"));
        assert!(tokens_css.contains("--tokens-surface-primary"));

        let tokens_json: serde_json::Value = serde_json::from_str(
            &execute_with(
                &parse(&[
                    "openpencil",
                    "--json",
                    "tokens",
                    "demo.fig",
                    "--mode",
                    "dark",
                ]),
                &MockDocumentEngine,
                &StubSemanticPluginHost,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(tokens_json["format"], "dtcg");
        assert_eq!(tokens_json["mode"], "dark");

        let export_md = execute_with(
            &parse(&["openpencil", "export", "demo.fig"]),
            &MockDocumentEngine,
            &StubSemanticPluginHost,
        )
        .unwrap();
        assert_eq!(export_md, "# Page 1\n- [FRAME] **Card**");

        let export_svg_json: serde_json::Value = serde_json::from_str(
            &execute_with(
                &parse(&[
                    "openpencil",
                    "--json",
                    "export",
                    "demo.fig",
                    "--format",
                    "svg",
                    "--page",
                    "1",
                ]),
                &MockDocumentEngine,
                &StubSemanticPluginHost,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(export_svg_json["format"], "svg");
        assert_eq!(export_svg_json["page_index"], 1);
    }

    #[test]
    fn new_commands_enforce_safe_root() {
        for args in [
            vec!["openpencil", "components", "../outside.fig"],
            vec!["openpencil", "bindings", "../outside.fig"],
            vec!["openpencil", "fonts", "../outside.fig"],
            vec!["openpencil", "specs", "../outside.fig"],
            vec![
                "openpencil",
                "diff",
                "../outside.fig",
                "after.fig",
                "--nodes",
            ],
            vec!["openpencil", "analyze", "../outside.fig"],
            vec!["openpencil", "tokens", "../outside.fig"],
            vec!["openpencil", "export", "../outside.fig"],
        ] {
            let err = execute_with(&parse(&args), &MockDocumentEngine, &StubSemanticPluginHost)
                .unwrap_err();
            assert!(
                matches!(err, CliError::Core(CoreError::PathOutsideRoot(_))),
                "expected PathOutsideRoot for {args:?}, got {err:?}"
            );
        }
    }

    struct ScopedTempRoot {
        path: PathBuf,
    }

    impl ScopedTempRoot {
        fn new(label: &str) -> Self {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let path = std::env::temp_dir().join(format!(
                "open-pencil-cli-test-{label}-{}-{nanos}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self { path }
        }

        fn root_str(&self) -> String {
            self.path.to_string_lossy().into_owned()
        }
    }

    impl Drop for ScopedTempRoot {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    struct Wave7TestEngine;

    impl DocumentEngine for Wave7TestEngine {
        fn info(&self, path: &Path) -> Result<open_pencil_core::DocumentInfo, CoreError> {
            MockDocumentEngine.info(path)
        }
        fn pages(&self, path: &Path) -> Result<Vec<open_pencil_core::PageSummary>, CoreError> {
            MockDocumentEngine.pages(path)
        }
        fn tree(
            &self,
            path: &Path,
            page_index: usize,
            max_depth: Option<usize>,
        ) -> Result<open_pencil_core::PageTree, CoreError> {
            MockDocumentEngine.tree(path, page_index, max_depth)
        }
        fn node(
            &self,
            path: &Path,
            page_index: usize,
            node_id: &str,
        ) -> Result<open_pencil_core::NodeSummary, CoreError> {
            MockDocumentEngine.node(path, page_index, node_id)
        }
        fn find(
            &self,
            path: &Path,
            query: &str,
            page_index: Option<usize>,
        ) -> Result<Vec<open_pencil_core::LayerMatch>, CoreError> {
            MockDocumentEngine.find(path, query, page_index)
        }
        fn query(
            &self,
            path: &Path,
            selector: &str,
            page_index: Option<usize>,
        ) -> Result<Vec<open_pencil_core::LayerMatch>, CoreError> {
            MockDocumentEngine.query(path, selector, page_index)
        }
        fn variables(&self, path: &Path) -> Result<VariablesSummary, CoreError> {
            MockDocumentEngine.variables(path)
        }
        fn diff_files(
            &self,
            before: &Path,
            after: &Path,
            page_index: usize,
        ) -> Result<open_pencil_core::DiffReport, CoreError> {
            MockDocumentEngine.diff_files(before, after, page_index)
        }
        fn patch_file(
            &self,
            path: &Path,
            output: Option<&Path>,
            ops: &[PatchOp],
            dry_run: bool,
        ) -> Result<open_pencil_core::PatchReport, CoreError> {
            MockDocumentEngine.patch_file(path, output, ops, dry_run)
        }
        fn components(
            &self,
            path: &Path,
        ) -> Result<Vec<open_pencil_core::ComponentSummary>, CoreError> {
            MockDocumentEngine.components(path)
        }
        fn resolved_variables(
            &self,
            _path: &Path,
            mode: Option<&str>,
        ) -> Result<ResolvedVariablesReport, CoreError> {
            Ok(ResolvedVariablesReport {
                mode: mode.map(ToOwned::to_owned),
                collections: vec![open_pencil_core::ResolvedCollectionSummary {
                    id: "col:1".to_owned(),
                    name: "Tokens".to_owned(),
                    default_mode_id: "mode:1".to_owned(),
                    modes: vec![open_pencil_core::VariableModeSummary {
                        id: "mode:1".to_owned(),
                        name: "Default".to_owned(),
                    }],
                }],
                variables: vec![
                    open_pencil_core::ResolvedVariableEntry {
                        id: "var:color".to_owned(),
                        name: "surface/primary".to_owned(),
                        collection_id: "col:1".to_owned(),
                        value_type: "COLOR".to_owned(),
                        mode_id: "mode:1".to_owned(),
                        resolved: Some(open_pencil_core::ResolvedLiteral::Color(
                            open_pencil_core::RgbaColor {
                                r: 1.0,
                                g: 1.0,
                                b: 1.0,
                                a: 1.0,
                            },
                        )),
                        alias_target: None,
                    },
                    open_pencil_core::ResolvedVariableEntry {
                        id: "var:float".to_owned(),
                        name: "spacing/md".to_owned(),
                        collection_id: "col:1".to_owned(),
                        value_type: "FLOAT".to_owned(),
                        mode_id: "mode:1".to_owned(),
                        resolved: Some(open_pencil_core::ResolvedLiteral::Number(16.0)),
                        alias_target: None,
                    },
                    open_pencil_core::ResolvedVariableEntry {
                        id: "var:str".to_owned(),
                        name: "label/cta".to_owned(),
                        collection_id: "col:1".to_owned(),
                        value_type: "STRING".to_owned(),
                        mode_id: "mode:1".to_owned(),
                        resolved: Some(open_pencil_core::ResolvedLiteral::String(
                            "Submit".to_owned(),
                        )),
                        alias_target: None,
                    },
                    open_pencil_core::ResolvedVariableEntry {
                        id: "var:bool".to_owned(),
                        name: "feature/enabled".to_owned(),
                        collection_id: "col:1".to_owned(),
                        value_type: "BOOLEAN".to_owned(),
                        mode_id: "mode:1".to_owned(),
                        resolved: Some(open_pencil_core::ResolvedLiteral::Boolean(true)),
                        alias_target: None,
                    },
                ],
            })
        }
        fn diff_nodes(
            &self,
            before: &Path,
            after: &Path,
            page_index: usize,
        ) -> Result<open_pencil_core::NodeDiffReport, CoreError> {
            Ok(open_pencil_core::NodeDiffReport {
                before: before.display().to_string(),
                after: after.display().to_string(),
                page_index,
                added: Vec::new(),
                removed: Vec::new(),
                changed: vec![
                    open_pencil_core::NodePropertyDiff {
                        node_id: "1:2".to_owned(),
                        node_name: "Card".to_owned(),
                        field: "name".to_owned(),
                        before: json!("OldCard"),
                        after: json!("NewCard"),
                    },
                    open_pencil_core::NodePropertyDiff {
                        node_id: "1:2".to_owned(),
                        node_name: "NewCard".to_owned(),
                        field: "bounds".to_owned(),
                        before: json!({"x": 0.0, "y": 0.0, "width": 100.0, "height": 50.0}),
                        after: json!({"x": 12.0, "y": 24.0, "width": 320.0, "height": 200.0}),
                    },
                    open_pencil_core::NodePropertyDiff {
                        node_id: "1:2".to_owned(),
                        node_name: "NewCard".to_owned(),
                        field: "corner_radius".to_owned(),
                        before: json!(4.0),
                        after: json!(12.0),
                    },
                ],
            })
        }
        fn sketch_inspect(
            &self,
            path: &Path,
        ) -> Result<open_pencil_core::SketchDocumentSummary, CoreError> {
            Ok(open_pencil_core::SketchDocumentSummary {
                path: path.display().to_string(),
                app_version: Some("100.1".to_owned()),
                page_count: 1,
                symbol_count: 1,
                pages: vec![open_pencil_core::SketchPageSummary {
                    id: "page-1".to_owned(),
                    name: "Symbols".to_owned(),
                    layer_count: 2,
                    layers: vec![
                        open_pencil_core::SketchLayerSummary {
                            id: "art-1".to_owned(),
                            name: "Button/Primary".to_owned(),
                            kind: "symbolMaster".to_owned(),
                            depth: 0,
                            bounds: Some(open_pencil_core::NodeBounds {
                                x: 0.0,
                                y: 0.0,
                                width: 120.0,
                                height: 40.0,
                            }),
                            is_symbol_master: true,
                        },
                        open_pencil_core::SketchLayerSummary {
                            id: "txt-1".to_owned(),
                            name: "Label".to_owned(),
                            kind: "text".to_owned(),
                            depth: 1,
                            bounds: None,
                            is_symbol_master: false,
                        },
                    ],
                }],
                text_styles: vec![open_pencil_core::SketchTextStyleSummary {
                    id: "ts-1".to_owned(),
                    name: "Body".to_owned(),
                    font_family: Some("Inter".to_owned()),
                    font_size: Some(14.0),
                }],
                colors: vec![open_pencil_core::SketchColorSummary {
                    name: "Brand".to_owned(),
                    color: open_pencil_core::RgbaColor {
                        r: 0.0,
                        g: 0.5,
                        b: 1.0,
                        a: 1.0,
                    },
                }],
            })
        }
    }

    struct Wave7JsxPluginHost;

    impl PluginHostApi for Wave7JsxPluginHost {
        fn list_plugins(&self) -> Vec<PluginMeta> {
            vec![PluginMeta {
                name: "demo".to_owned(),
                version: "0.1.0".to_owned(),
                description: "Demo plugin".to_owned(),
                capabilities: Vec::new(),
                hooks: Default::default(),
                commands: Vec::new(),
                tools: vec![
                    PluginToolSpec {
                        plugin: "demo".to_owned(),
                        tool: "eval".to_owned(),
                        full_name: "plugin:demo:eval".to_owned(),
                        description: "Eval tool".to_owned(),
                        input_schema: json!({"type": "object"}),
                    },
                    PluginToolSpec {
                        plugin: "demo".to_owned(),
                        tool: "info".to_owned(),
                        full_name: "plugin:demo:info".to_owned(),
                        description: "Info tool".to_owned(),
                        input_schema: json!({"type": "object"}),
                    },
                ],
                prompts: Vec::new(),
            }]
        }

        fn list_mcp_tools(&self) -> Vec<PluginToolSpec> {
            self.list_plugins()
                .into_iter()
                .flat_map(|p| p.tools)
                .collect()
        }

        fn run_command(
            &self,
            plugin: &str,
            command: &str,
            input: serde_json::Value,
        ) -> Result<serde_json::Value, PluginError> {
            if plugin == "export" && command == "outline" {
                let file = input["file"].as_str().unwrap_or("");
                let output = if file.contains("after") {
                    "<Frame name=\"Card\">\n  <Text>After</Text>\n</Frame>"
                } else {
                    "<Frame name=\"Card\">\n  <Text>Before</Text>\n</Frame>"
                };
                return Ok(json!({ "output": output }));
            }
            StubSemanticPluginHost.run_command(plugin, command, input)
        }

        fn call_mcp_tool(
            &self,
            full_name: &str,
            args: serde_json::Value,
        ) -> Result<serde_json::Value, PluginError> {
            if full_name == "plugin:demo:eval" || full_name == "plugin:demo:info" {
                return Ok(json!({ "tool": full_name, "args": args }));
            }
            Err(PluginError::ToolNotFound(full_name.to_owned()))
        }

        fn eval_script(
            &self,
            _code: &str,
            _input: serde_json::Value,
        ) -> Result<serde_json::Value, PluginError> {
            Err(PluginError::NotImplemented("unused"))
        }
    }

    #[test]
    fn wave7_diff_subcommands_and_backwards_compat() {
        assert!(matches!(
            parse(&["openpencil", "diff", "a.fig", "b.fig", "--nodes"]).command,
            Command::Diff {
                action: None,
                before: Some(ref a),
                after: Some(ref b),
                page: 0,
                nodes: true,
            } if a == Path::new("a.fig") && b == Path::new("b.fig")
        ));
        assert!(matches!(
            parse(&["openpencil", "diff", "--nodes", "a.fig", "b.fig"]).command,
            Command::Diff {
                action: None,
                before: Some(ref a),
                after: Some(ref b),
                nodes: true,
                ..
            } if a == Path::new("a.fig") && b == Path::new("b.fig")
        ));
        assert!(Cli::try_parse_from(["openpencil", "diff"]).is_err());
        assert!(Cli::try_parse_from(["openpencil", "diff", "only-one.fig"]).is_err());

        let temp = ScopedTempRoot::new("diff");
        let root_str = temp.root_str();

        let created_json = execute_with(
            &parse(&[
                "openpencil",
                "--root",
                &root_str,
                "--json",
                "diff",
                "create",
                "--before",
                "before.fig",
                "--after",
                "after.fig",
                "--output",
                "patches/ui.patch.json",
                "--page",
                "0",
            ]),
            &Wave7TestEngine,
            &Wave7JsxPluginHost,
        )
        .unwrap();
        let created: serde_json::Value = serde_json::from_str(&created_json).unwrap();
        assert_eq!(created["op_count"], 3);
        assert!(temp.path.join("patches/ui.patch.json").is_file());

        let show_human = execute_with(
            &parse(&[
                "openpencil",
                "--root",
                &root_str,
                "diff",
                "show",
                "patches/ui.patch.json",
            ]),
            &Wave7TestEngine,
            &Wave7JsxPluginHost,
        )
        .unwrap();
        assert!(show_human.contains("Patch v1 (page 0)"));
        assert!(show_human.contains("3 op(s)"));
        assert!(show_human.contains("set_bounds"));

        let apply_dry_json = execute_with(
            &parse(&[
                "openpencil",
                "--root",
                &root_str,
                "--json",
                "diff",
                "apply",
                "patches/ui.patch.json",
                "target.fig",
            ]),
            &Wave7TestEngine,
            &Wave7JsxPluginHost,
        )
        .unwrap();
        let apply_dry: serde_json::Value = serde_json::from_str(&apply_dry_json).unwrap();
        assert_eq!(apply_dry["dry_run"], true);
        assert_eq!(apply_dry["wrote"], false);
        assert_eq!(apply_dry["changed_count"], 3);

        let apply_write_json = execute_with(
            &parse(&[
                "openpencil",
                "--root",
                &root_str,
                "--json",
                "diff",
                "apply",
                "patches/ui.patch.json",
                "target.fig",
                "--write",
                "--output",
                "out.fig",
            ]),
            &Wave7TestEngine,
            &Wave7JsxPluginHost,
        )
        .unwrap();
        let apply_write: serde_json::Value = serde_json::from_str(&apply_write_json).unwrap();
        assert_eq!(apply_write["dry_run"], false);
        assert_eq!(apply_write["wrote"], true);

        let jsx_human = execute_with(
            &parse(&[
                "openpencil",
                "--root",
                &root_str,
                "diff",
                "jsx",
                "--before",
                "before.fig",
                "--after",
                "after.fig",
                "--page",
                "0",
            ]),
            &Wave7TestEngine,
            &Wave7JsxPluginHost,
        )
        .unwrap();
        assert!(jsx_human.contains("JSX diff page 0:"));
        assert!(jsx_human.contains("-   <Text>Before</Text>"));
        assert!(jsx_human.contains("+   <Text>After</Text>"));

        let jsx_same_json = execute_with(
            &parse(&[
                "openpencil",
                "--root",
                &root_str,
                "--json",
                "diff",
                "jsx",
                "--before",
                "before.fig",
                "--after",
                "before2.fig",
            ]),
            &Wave7TestEngine,
            &Wave7JsxPluginHost,
        )
        .unwrap();
        let jsx_same: serde_json::Value = serde_json::from_str(&jsx_same_json).unwrap();
        assert_eq!(jsx_same["identical"], true);

        let escape = execute_with(
            &parse(&[
                "openpencil",
                "--root",
                &root_str,
                "diff",
                "show",
                "../outside.json",
            ]),
            &Wave7TestEngine,
            &Wave7JsxPluginHost,
        )
        .unwrap_err();
        assert!(matches!(
            escape,
            CliError::Core(CoreError::PathOutsideRoot(_))
        ));
    }

    #[test]
    fn wave7_tool_list_describe_and_call() {
        let list_human = execute_with(
            &parse(&["openpencil", "tool", "list"]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert!(list_human.contains("fig_info [read-only]"));
        assert!(list_human.contains("plugin:hello:summary"));

        let desc_json = execute_with(
            &parse(&["openpencil", "--json", "tool", "describe", "fig_info"]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        let desc: serde_json::Value = serde_json::from_str(&desc_json).unwrap();
        assert_eq!(desc["name"], "fig_info");
        assert_eq!(desc["annotations"]["readOnlyHint"], true);

        let unknown = execute_with(
            &parse(&["openpencil", "tool", "describe", "no_such_tool"]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap_err();
        assert!(matches!(unknown, CliError::Tool(_)));

        let call_human = execute_with(
            &parse(&[
                "openpencil",
                "tool",
                "call",
                "fig_info",
                "--args",
                r#"{"path":"demo.fig"}"#,
            ]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert!(call_human.contains("\"page_count\": 1"));

        let call_json = execute_with(
            &parse(&[
                "openpencil",
                "--json",
                "tool",
                "call",
                "plugin:hello:summary",
                "--args",
                r#"{"note":"cli-tool"}"#,
            ]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&call_json).unwrap();
        assert_eq!(parsed["isError"], false);

        let escape = execute_with(
            &parse(&[
                "openpencil",
                "tool",
                "call",
                "fig_info",
                "--args",
                r#"{"path":"../outside.fig"}"#,
            ]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap_err();
        assert!(matches!(escape, CliError::Tool(msg) if msg.contains("escapes workspace root")));
    }

    #[test]
    fn wave7_libraries_publish_and_list() {
        let temp = ScopedTempRoot::new("libraries");
        let root_str = temp.root_str();
        std::fs::write(temp.path.join("unrelated.json"), r#"{"hello":"world"}"#).unwrap();

        let pub_human = execute_with(
            &parse(&[
                "openpencil",
                "--root",
                &root_str,
                "libraries",
                "publish",
                "ui-kit.fig",
            ]),
            &Wave7TestEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert!(pub_human.contains("Published library `ui-kit` -> ui-kit.library.json"));
        assert!(temp.path.join("ui-kit.library.json").is_file());

        let pub_custom = execute_with(
            &parse(&[
                "openpencil",
                "--root",
                &root_str,
                "--json",
                "libraries",
                "publish",
                "icons.fig",
                "--output",
                "catalogs/icons.json",
            ]),
            &Wave7TestEngine,
            &MockPluginHost,
        )
        .unwrap();
        let custom_val: serde_json::Value = serde_json::from_str(&pub_custom).unwrap();
        assert_eq!(custom_val["output_path"], "catalogs/icons.json");
        assert_eq!(custom_val["catalog"]["component_count"], 1);

        let list_human = execute_with(
            &parse(&["openpencil", "--root", &root_str, "libraries", "list"]),
            &Wave7TestEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert!(list_human.contains("ui-kit (ui-kit.library.json) - 1 component(s)"));

        let list_json = execute_with(
            &parse(&[
                "openpencil",
                "--root",
                &root_str,
                "--json",
                "libraries",
                "list",
                "catalogs",
            ]),
            &Wave7TestEngine,
            &MockPluginHost,
        )
        .unwrap();
        let catalogs: serde_json::Value = serde_json::from_str(&list_json).unwrap();
        assert_eq!(catalogs.as_array().unwrap().len(), 1);
        assert_eq!(catalogs[0]["catalog"]["name"], "icons");

        let escape = execute_with(
            &parse(&[
                "openpencil",
                "--root",
                &root_str,
                "libraries",
                "list",
                "../outside",
            ]),
            &Wave7TestEngine,
            &MockPluginHost,
        )
        .unwrap_err();
        assert!(matches!(
            escape,
            CliError::Core(CoreError::PathOutsideRoot(_))
        ));
    }

    #[test]
    fn wave7_tokens_import_and_backwards_compat() {
        let legacy = execute_with(
            &parse(&["openpencil", "tokens", "demo.fig", "--format", "dtcg"]),
            &MockDocumentEngine,
            &StubSemanticPluginHost,
        )
        .unwrap();
        assert!(legacy.contains("\"$value\": \"#ffffff\""));

        let temp = ScopedTempRoot::new("tokens-import");
        let root_str = temp.root_str();
        let dtcg = json!({
            "tokens": {
                "surface": {
                    "primary": { "$type": "color", "$value": "#112233" }
                },
                "spacing": {
                    "md": { "$type": "number", "$value": 24 }
                },
                "label": {
                    "cta": { "$type": "string", "$value": "Continue" }
                },
                "feature": {
                    "enabled": { "$type": "boolean", "$value": false }
                }
            },
            "unknown": {
                "missing": { "$type": "string", "$value": "nope" }
            }
        });
        std::fs::write(
            temp.path.join("tokens.json"),
            serde_json::to_string_pretty(&dtcg).unwrap(),
        )
        .unwrap();

        let dry_json = execute_with(
            &parse(&[
                "openpencil",
                "--root",
                &root_str,
                "--json",
                "tokens",
                "import",
                "tokens.json",
                "design.fig",
            ]),
            &Wave7TestEngine,
            &MockPluginHost,
        )
        .unwrap();
        let dry_report: serde_json::Value = serde_json::from_str(&dry_json).unwrap();
        assert_eq!(dry_report["op_count"], 4);
        assert_eq!(dry_report["unmatched"].as_array().unwrap().len(), 1);
        assert_eq!(dry_report["patch"]["dry_run"], true);
        assert_eq!(dry_report["patch"]["changed_count"], 4);

        let write_human = execute_with(
            &parse(&[
                "openpencil",
                "--root",
                &root_str,
                "tokens",
                "import",
                "tokens.json",
                "design.fig",
                "--write",
                "--output",
                "updated.fig",
            ]),
            &Wave7TestEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert!(write_human.contains("4 op(s), 1 unmatched, 0 skipped"));
        assert!(write_human.contains("Patch (wrote):"));

        let escape = execute_with(
            &parse(&[
                "openpencil",
                "--root",
                &root_str,
                "tokens",
                "import",
                "../tokens.json",
                "design.fig",
            ]),
            &Wave7TestEngine,
            &MockPluginHost,
        )
        .unwrap_err();
        assert!(matches!(
            escape,
            CliError::Core(CoreError::PathOutsideRoot(_))
        ));
    }

    #[test]
    fn wave7_patch_six_new_flags_and_validation() {
        let report_json = execute_with(
            &parse(&[
                "openpencil",
                "--json",
                "patch",
                "demo.fig",
                "--set-bounds",
                "1:2=10,20,300,200",
                "--set-bounds",
                "1:3=x=5,w=120",
                "--set-radius",
                "1:2=12",
                "--set-stroke",
                "1:2=#112233:2.5",
                "--set-stroke",
                "1:3=#445566",
                "--set-layout",
                "1:2=16,8,12,8,12",
                "--set-layout",
                "1:3=gap=8,pt=4",
                "--set-text-style",
                "1:4=18,26,-0.25",
                "--set-text-style",
                "1:5=lh=24",
                "--set-var-bool",
                "var:bool=false",
            ]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        let report: serde_json::Value = serde_json::from_str(&report_json).unwrap();
        assert_eq!(report["changed_count"], 10);
        assert_eq!(report["changes"][0]["field"], "size/transform");
        assert_eq!(report["changes"][2]["field"], "cornerRadius");
        assert_eq!(report["changes"][3]["field"], "strokePaints[0]");
        assert_eq!(report["changes"][5]["field"], "stackSpacing/stackPadding");
        assert_eq!(report["changes"][7]["field"], "textData.style");
        assert_eq!(
            report["changes"][9]["field"],
            "variableDataValues.boolValue"
        );

        for bad_args in [
            vec!["openpencil", "patch", "demo.fig", "--set-bounds", "1:2=z=1"],
            vec!["openpencil", "patch", "demo.fig", "--set-bounds", "1:2=,,,"],
            vec!["openpencil", "patch", "demo.fig", "--set-radius", "1:2=NaN"],
            vec![
                "openpencil",
                "patch",
                "demo.fig",
                "--set-stroke",
                "1:2=#112233:",
            ],
            vec![
                "openpencil",
                "patch",
                "demo.fig",
                "--set-layout",
                "1:2=bad=1",
            ],
            vec![
                "openpencil",
                "patch",
                "demo.fig",
                "--set-text-style",
                "1:2=font_size=NaN",
            ],
            vec![
                "openpencil",
                "patch",
                "demo.fig",
                "--set-var-bool",
                "var:1=yes",
            ],
        ] {
            let err =
                execute_with(&parse(&bad_args), &MockDocumentEngine, &MockPluginHost).unwrap_err();
            assert!(
                matches!(err, CliError::Core(CoreError::InvalidPatch(_))),
                "expected InvalidPatch for {bad_args:?}, got {err:?}"
            );
        }
    }

    #[test]
    fn wave7_mcp_config_and_tool_policy() {
        let stdio_cfg_raw = execute_with(
            &parse(&[
                "openpencil",
                "mcp",
                "--disable-tool",
                "fig_patch",
                "--no-eval",
                "config",
            ]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        let stdio_cfg: serde_json::Value = serde_json::from_str(&stdio_cfg_raw).unwrap();
        assert_eq!(
            stdio_cfg["mcpServers"]["openpencil"]["command"],
            "openpencil"
        );
        let args = stdio_cfg["mcpServers"]["openpencil"]["args"]
            .as_array()
            .unwrap();
        assert!(args.iter().any(|v| v == "fig_patch"));
        assert!(args.iter().any(|v| v == "--no-eval"));

        let http_cfg_raw = execute_with(
            &parse(&[
                "openpencil",
                "mcp",
                "config",
                "--http",
                "--bind",
                "127.0.0.1:8787",
                "--token",
                "secret",
            ]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap();
        let http_cfg: serde_json::Value = serde_json::from_str(&http_cfg_raw).unwrap();
        assert_eq!(http_cfg["mcpServers"]["openpencil"]["type"], "http");
        assert_eq!(
            http_cfg["mcpServers"]["openpencil"]["url"],
            "http://127.0.0.1:8787/mcp"
        );
        assert_eq!(
            http_cfg["mcpServers"]["openpencil"]["headers"]["Authorization"],
            "Bearer secret"
        );

        let policy_err = execute_with(
            &parse(&[
                "openpencil",
                "mcp",
                "--disable-tool",
                "fig_patch",
                "--no-eval",
            ]),
            &MockDocumentEngine,
            &MockPluginHost,
        )
        .unwrap_err();
        assert!(matches!(policy_err, CliError::McpStdioRequired));

        let server = McpServer::new(MockDocumentEngine, Wave7JsxPluginHost);
        let policy = CliToolPolicy::from_flags(&["fig_patch".to_owned()], true);
        assert!(!policy.tool_allowed("fig_patch"));
        assert!(!policy.tool_allowed("plugin:demo:eval"));
        assert!(policy.tool_allowed("fig_info"));

        let input = concat!(
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"fig_patch","arguments":{}}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"plugin:demo:eval","arguments":{}}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"plugin:demo:info","arguments":{"ok":true}}}"#,
            "\n"
        );
        let mut out = Vec::new();
        run_mcp_with_policy(&server, &policy, Cursor::new(input.as_bytes()), &mut out).unwrap();
        let lines: Vec<serde_json::Value> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 4);

        let listed_names: Vec<&str> = lines[0]["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert!(!listed_names.contains(&"fig_patch"));
        assert!(!listed_names.contains(&"plugin:demo:eval"));
        assert!(listed_names.contains(&"plugin:demo:info"));

        assert_eq!(lines[1]["error"]["code"], -32601);
        assert_eq!(lines[2]["error"]["code"], -32601);
        assert_eq!(lines[3]["result"]["isError"], false);
    }

    #[test]
    fn wave7_sketch_inspection_and_extension_routing() {
        let sketch_human = execute_with(
            &parse(&["openpencil", "sketch", "demo.sketch"]),
            &Wave7TestEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert!(sketch_human.contains("App version: 100.1"));
        assert!(sketch_human.contains("Button/Primary [symbol]"));
        assert!(sketch_human.contains("Symbols: 1"));

        let sketch_json = execute_with(
            &parse(&["openpencil", "--json", "sketch", "demo.sketch"]),
            &Wave7TestEngine,
            &MockPluginHost,
        )
        .unwrap();
        let sketch_val: serde_json::Value = serde_json::from_str(&sketch_json).unwrap();
        assert_eq!(sketch_val["symbol_count"], 1);
        assert_eq!(sketch_val["text_styles"][0]["name"], "Body");

        let info_sketch = execute_with(
            &parse(&["openpencil", "--json", "info", "demo.sketch"]),
            &Wave7TestEngine,
            &MockPluginHost,
        )
        .unwrap();
        let info_val: serde_json::Value = serde_json::from_str(&info_sketch).unwrap();
        assert_eq!(info_val["page_count"], 1);
        assert_eq!(info_val["pages"][0]["name"], "Symbols");
        assert_eq!(info_val["pages"][0]["occurrence_count"], 2);

        let pages_sketch = execute_with(
            &parse(&["openpencil", "pages", "demo.sketch"]),
            &Wave7TestEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert_eq!(pages_sketch, "[0] Symbols (2 nodes)");

        let tree_sketch = execute_with(
            &parse(&[
                "openpencil",
                "tree",
                "demo.sketch",
                "--page",
                "0",
                "--depth",
                "0",
            ]),
            &Wave7TestEngine,
            &MockPluginHost,
        )
        .unwrap();
        assert!(tree_sketch.contains("art-1 [symbolMaster] Button/Primary (children: 1)"));
        assert!(!tree_sketch.contains("txt-1"));

        let bad_page = execute_with(
            &parse(&["openpencil", "tree", "demo.sketch", "--page", "3"]),
            &Wave7TestEngine,
            &MockPluginHost,
        )
        .unwrap_err();
        assert!(matches!(
            bad_page,
            CliError::Core(CoreError::InvalidPage { index: 3, .. })
        ));

        let escape = execute_with(
            &parse(&["openpencil", "sketch", "../outside.sketch"]),
            &Wave7TestEngine,
            &MockPluginHost,
        )
        .unwrap_err();
        assert!(matches!(
            escape,
            CliError::Core(CoreError::PathOutsideRoot(_))
        ));
    }

    #[test]
    fn wave7_lint_accepts_empty_lua_table_for_issues() {
        struct EmptyLintPluginHost;

        impl PluginHostApi for EmptyLintPluginHost {
            fn list_plugins(&self) -> Vec<PluginMeta> {
                Vec::new()
            }
            fn list_mcp_tools(&self) -> Vec<PluginToolSpec> {
                Vec::new()
            }
            fn run_command(
                &self,
                _plugin: &str,
                _command: &str,
                _input: serde_json::Value,
            ) -> Result<serde_json::Value, PluginError> {
                Ok(json!({
                    "file": "clean.fig",
                    "max_depth": 8,
                    "pages_checked": 1,
                    "issue_count": 0,
                    "issues": {}
                }))
            }
            fn call_mcp_tool(
                &self,
                full_name: &str,
                _args: serde_json::Value,
            ) -> Result<serde_json::Value, PluginError> {
                Err(PluginError::ToolNotFound(full_name.to_owned()))
            }
            fn eval_script(
                &self,
                _code: &str,
                _input: serde_json::Value,
            ) -> Result<serde_json::Value, PluginError> {
                Err(PluginError::NotImplemented("unused"))
            }
        }

        let human = execute_with(
            &parse(&["openpencil", "lint", "clean.fig"]),
            &MockDocumentEngine,
            &EmptyLintPluginHost,
        )
        .unwrap();
        assert!(human.contains("(no issues)"));

        let raw_json = execute_with(
            &parse(&["openpencil", "--json", "lint", "clean.fig"]),
            &MockDocumentEngine,
            &EmptyLintPluginHost,
        )
        .unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&raw_json).unwrap();
        assert_eq!(parsed["issues"], json!([]));
    }
}
