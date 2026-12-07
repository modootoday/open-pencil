pub mod error;
mod format;

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::{Parser, Subcommand};
use op_core::{DocumentEngine, FigDocumentEngine, MockDocumentEngine, SafeRoot};
use op_lua::{LuaPluginHost, MockPluginHost, PluginHostApi, SandboxLimits};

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
    /// Manage and invoke Lua 5.4 plugins
    Plugin {
        /// Plugin subcommand
        #[command(subcommand)]
        action: PluginCommand,
    },
    /// Start the stdio MCP JSON-RPC server
    Mcp,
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
        Command::Plugin { action } => execute_plugin(cli.json, action, plugins),
        Command::Mcp => Err(CliError::McpStdioRequired),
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
pub fn run_with<D: DocumentEngine, P: PluginHostApi>(
    cli: &Cli,
    engine: D,
    plugins: P,
) -> Result<Option<String>, CliError> {
    if matches!(cli.command, Command::Mcp) {
        let safe_root = SafeRoot::new(&cli.root)?;
        let server = McpServer::new(engine, plugins).with_safe_root(safe_root);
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

fn execute_plugin<P: PluginHostApi>(
    json: bool,
    action: &PluginCommand,
    plugins: &P,
) -> Result<String, CliError> {
    match action {
        PluginCommand::List => {
            let list = plugins.list_plugins();
            format::render_output(json, &list, |items| format::format_plugins(items))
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
            Command::Mcp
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
        assert!(human.contains("[read=true, write=false]"));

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
