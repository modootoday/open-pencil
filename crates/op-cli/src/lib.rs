pub mod error;
mod format;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::{Parser, Subcommand};
use op_core::{
    CoreError, DocumentEngine, FigDocumentEngine, MockDocumentEngine, PatchOp, RgbaColor, SafeRoot,
};
use op_lua::{
    LuaPluginHost, MockPluginHost, PluginHostApi, SandboxLimits, verify_lockfile, write_lockfile,
};

pub use error::CliError;
pub use op_mcp::McpServer;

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
    },
    /// Compare a page across two document versions
    Diff {
        /// Baseline document path
        before: PathBuf,
        /// Updated document path
        after: PathBuf,
        /// Zero-based page index
        #[arg(long, default_value_t = 0)]
        page: usize,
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
        /// JSON array of raw PatchOp objects
        #[arg(long)]
        ops_json: Option<String>,
        /// Write patched .fig output to disk (defaults to dry-run)
        #[arg(long)]
        write: bool,
    },
    /// Run Lua lint rules on a document and optionally generate or write fixes
    Lint {
        /// Path to the .fig document
        file: PathBuf,
        /// Optional zero-based page index filter
        #[arg(long)]
        page: Option<usize>,
        /// Maximum allowed layer depth
        #[arg(long)]
        max_depth: Option<usize>,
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
    /// Start the stdio (or optional --http) MCP JSON-RPC server
    Mcp {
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
            let info = engine.info(&path)?;
            format::render_output(cli.json, &info, format::format_info)
        }
        Command::Pages { file } => {
            let path = resolve_under_root(&cli.root, file)?;
            let pages = engine.pages(&path)?;
            format::render_output(cli.json, &pages, |items| format::format_pages(items))
        }
        Command::Tree { file, page, depth } => {
            let path = resolve_under_root(&cli.root, file)?;
            let tree = engine.tree(&path, *page, *depth)?;
            format::render_output(cli.json, &tree, format::format_tree)
        }
        Command::Node {
            file,
            node_id,
            page,
        } => {
            let path = resolve_under_root(&cli.root, file)?;
            let node = engine.node(&path, *page, node_id)?;
            format::render_output(cli.json, &node, format::format_node)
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
        Command::Variables { file } => {
            let path = resolve_under_root(&cli.root, file)?;
            let summary = engine.variables(&path)?;
            format::render_output(cli.json, &summary, format::format_variables)
        }
        Command::Diff {
            before,
            after,
            page,
        } => {
            let safe_root = SafeRoot::new(&cli.root)?;
            let before_path = safe_root.resolve(before)?;
            let after_path = safe_root.resolve(after)?;
            let report = engine.diff_files(&before_path, &after_path, *page)?;
            format::render_output(cli.json, &report, format::format_diff)
        }
        Command::Patch {
            file,
            output,
            renames,
            set_texts,
            set_visibles,
            set_opacities,
            set_fills,
            ops_json,
            write,
        } => {
            let safe_root = SafeRoot::new(&cli.root)?;
            let input_path = safe_root.resolve(file)?;
            let output_path = output
                .as_ref()
                .map(|out| safe_root.resolve(out))
                .transpose()?;
            let ops = build_patch_ops(
                renames,
                set_texts,
                set_visibles,
                set_opacities,
                set_fills,
                ops_json.as_deref(),
            )?;
            let report = engine.patch_file(&input_path, output_path.as_deref(), &ops, !*write)?;
            format::render_output(cli.json, &report, format::format_patch)
        }
        Command::Lint {
            file,
            page,
            max_depth,
            fix,
            write,
            output,
        } => {
            let safe_root = SafeRoot::new(&cli.root)?;
            let input_path = safe_root.resolve(file)?;
            let output_path = output
                .as_ref()
                .map(|out| safe_root.resolve(out))
                .transpose()?;
            let rel_for_lua = input_path
                .strip_prefix(safe_root.root())
                .unwrap_or(&input_path)
                .to_string_lossy()
                .replace('\\', "/");

            let mut lint_input = serde_json::Map::new();
            lint_input.insert("file".to_owned(), serde_json::Value::String(rel_for_lua));
            if let Some(p) = page {
                lint_input.insert("page".to_owned(), serde_json::json!(*p));
            }
            if let Some(d) = max_depth {
                lint_input.insert("max_depth".to_owned(), serde_json::json!(*d));
            }
            let raw =
                plugins.run_command("lint", "check", serde_json::Value::Object(lint_input))?;
            let mut report: format::LintCommandReport = serde_json::from_value(raw)?;

            if *fix {
                let fix_ops = build_lint_fix_ops(engine, &input_path, &report.issues)?;
                if !fix_ops.is_empty() {
                    let patch_report = engine.patch_file(
                        &input_path,
                        output_path.as_deref(),
                        &fix_ops,
                        !*write,
                    )?;
                    report.patch = Some(patch_report);
                }
            }
            format::render_output(cli.json, &report, format::format_lint)
        }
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
            let rel_for_lua = input_path
                .strip_prefix(safe_root.root())
                .unwrap_or(&input_path)
                .to_string_lossy()
                .replace('\\', "/");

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
                            .map(|t| op_core::render::build_page_wireframe_svg(&t))
                            .unwrap_or_default()
                    })
            } else {
                let tree = engine.tree(&input_path, *page, None)?;
                op_core::render::build_page_wireframe_svg(&tree)
            };

            let png = op_core::render::render_svg_to_png(&svg, *scale)?;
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
        Command::Mcp { .. } => Err(CliError::McpStdioRequired),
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
        let server = McpServer::new(engine, plugins).with_safe_root(safe_root);

        #[cfg(feature = "http")]
        if *http {
            let bind_addr = bind
                .parse()
                .map_err(|err| CliError::Http(format!("invalid --bind `{bind}`: {err}")))?;
            let mut parsed_scopes = Vec::new();
            for item in scopes.split(',').filter(|s| !s.trim().is_empty()) {
                parsed_scopes.push(op_mcp::http::TokenScope::parse(item).map_err(CliError::Http)?);
            }
            let tokens = token
                .as_ref()
                .filter(|t| !t.is_empty())
                .map(|tok| {
                    vec![op_mcp::http::ScopedToken {
                        token: tok.clone(),
                        scopes: parsed_scopes,
                    }]
                })
                .unwrap_or_default();
            let cfg = op_mcp::http::HttpServerConfig {
                bind_addr,
                allow_non_loopback: false,
                tokens,
            };
            op_mcp::http::serve_http_blocking(Arc::new(server), cfg)
                .map_err(|err| CliError::Http(err.to_string()))?;
            return Ok(None);
        }

        run_mcp_stdio(&server)?;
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

fn split_kv_arg(raw: &str, flag: &str) -> Result<(String, String), CliError> {
    let Some((id, value)) = raw.split_once('=') else {
        return Err(CliError::Core(CoreError::InvalidPatch(format!(
            "invalid {flag} value `{raw}` (expected NODE_ID=VALUE)"
        ))));
    };
    if id.trim().is_empty() {
        return Err(CliError::Core(CoreError::InvalidPatch(format!(
            "empty node id in {flag} `{raw}`"
        ))));
    }
    Ok((id.trim().to_owned(), value.to_owned()))
}

fn build_patch_ops(
    renames: &[String],
    set_texts: &[String],
    set_visibles: &[String],
    set_opacities: &[String],
    set_fills: &[String],
    ops_json: Option<&str>,
) -> Result<Vec<PatchOp>, CliError> {
    let mut ops = Vec::new();
    for raw in renames {
        let (node_id, name) = split_kv_arg(raw, "--rename")?;
        ops.push(PatchOp::RenameNode { node_id, name });
    }
    for raw in set_texts {
        let (node_id, characters) = split_kv_arg(raw, "--set-text")?;
        ops.push(PatchOp::SetText {
            node_id,
            characters,
        });
    }
    for raw in set_visibles {
        let (node_id, val) = split_kv_arg(raw, "--set-visible")?;
        let visible = val.parse::<bool>().map_err(|_| {
            CliError::Core(CoreError::InvalidPatch(format!(
                "invalid boolean `{val}` for --set-visible"
            )))
        })?;
        ops.push(PatchOp::SetVisible { node_id, visible });
    }
    for raw in set_opacities {
        let (node_id, val) = split_kv_arg(raw, "--set-opacity")?;
        let opacity = val.parse::<f32>().map_err(|_| {
            CliError::Core(CoreError::InvalidPatch(format!(
                "invalid float `{val}` for --set-opacity"
            )))
        })?;
        ops.push(PatchOp::SetOpacity { node_id, opacity });
    }
    for raw in set_fills {
        let (node_id, val) = split_kv_arg(raw, "--set-fill")?;
        let color = RgbaColor::from_hex(&val)?;
        ops.push(PatchOp::SetSolidFill { node_id, color });
    }
    if let Some(raw_json) = ops_json {
        let parsed: Vec<PatchOp> = serde_json::from_str(raw_json)?;
        ops.extend(parsed);
    }
    if ops.is_empty() {
        return Err(CliError::Core(CoreError::InvalidPatch(
            "no patch operations provided (pass --rename, --set-text, --set-visible, --set-opacity, --set-fill, or --ops-json)".to_owned(),
        )));
    }
    Ok(ops)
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

    use op_core::CoreError;
    use op_lua::{PluginError, PluginMeta, PluginToolSpec};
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
            Command::Diff { ref before, ref after, page: 4 }
                if before == Path::new("a.fig") && after == Path::new("b.fig")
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
}
