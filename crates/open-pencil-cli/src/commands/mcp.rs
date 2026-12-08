use std::collections::BTreeSet;
use std::io::{BufRead, Write};
use std::net::SocketAddr;

use clap::Subcommand;
use open_pencil_core::{DocumentEngine, SafeRoot};
use open_pencil_lua::PluginHostApi;
use open_pencil_mcp::protocol::{JsonRpcRequest, JsonRpcResponse, METHOD_NOT_FOUND};
use open_pencil_mcp::{McpServer, ToolPolicy};
use serde_json::{Value, json};

use crate::{Cli, CliError, format};

/// Subcommands under `openpencil mcp`.
#[derive(Debug, Subcommand)]
pub enum McpCommand {
    /// Print ready-to-paste MCP client JSON configuration snippets
    Config {
        /// Generate a Streamable HTTP client config snippet instead of stdio
        #[arg(long)]
        http: bool,
        /// Socket address for HTTP MCP transport
        #[arg(long, default_value = "127.0.0.1:8787")]
        bind: String,
        /// Optional bearer token included in Authorization header for HTTP snippet
        #[arg(long)]
        token: Option<String>,
    },
}

/// CLI-side MCP tool policy built from `--disable-tool` and `--no-eval`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliToolPolicy {
    pub disabled_tools: BTreeSet<String>,
    pub allow_eval: bool,
}

impl Default for CliToolPolicy {
    fn default() -> Self {
        Self {
            disabled_tools: BTreeSet::new(),
            allow_eval: true,
        }
    }
}

impl CliToolPolicy {
    #[must_use]
    pub fn from_flags(disable_tools: &[String], no_eval: bool) -> Self {
        Self {
            disabled_tools: disable_tools
                .iter()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect(),
            allow_eval: !no_eval,
        }
    }

    #[must_use]
    pub fn is_unrestricted(&self) -> bool {
        self.disabled_tools.is_empty() && self.allow_eval
    }

    #[must_use]
    pub fn tool_allowed(&self, name: &str) -> bool {
        if self.disabled_tools.contains(name) {
            return false;
        }
        if !self.allow_eval && is_eval_tool_name(name) {
            return false;
        }
        true
    }
}

fn is_eval_tool_name(name: &str) -> bool {
    matches!(name, "eval" | "fig_eval" | "lua_eval" | "plugin_eval") || name.ends_with(":eval")
}

/// Builds an `McpServer` confined to `safe_root` with CLI `ToolPolicy` applied.
#[must_use]
pub(crate) fn build_mcp_server<D: DocumentEngine, P: PluginHostApi>(
    engine: D,
    plugins: P,
    safe_root: SafeRoot,
    policy: &CliToolPolicy,
) -> McpServer<D, P> {
    let mcp_policy = ToolPolicy {
        disabled_tools: policy.disabled_tools.iter().cloned().collect(),
        allow_eval: policy.allow_eval,
    };
    McpServer::new(engine, plugins)
        .with_safe_root(safe_root)
        .with_tool_policy(mcp_policy)
}

/// Renders ready-to-paste MCP client JSON configuration for `openpencil mcp config`.
pub(crate) fn execute_mcp_config(
    cli: &Cli,
    http: bool,
    bind: &str,
    token: Option<&str>,
    disable_tools: &[String],
    no_eval: bool,
) -> Result<String, CliError> {
    let snippet = if http {
        let addr: SocketAddr = bind
            .parse()
            .map_err(|err| CliError::Http(format!("invalid --bind `{bind}`: {err}")))?;
        let mut entry = serde_json::Map::new();
        entry.insert("type".to_owned(), json!("http"));
        entry.insert("url".to_owned(), json!(format!("http://{addr}/mcp")));
        if let Some(tok) = token.filter(|t| !t.is_empty()) {
            entry.insert(
                "headers".to_owned(),
                json!({
                    "Authorization": format!("Bearer {tok}"),
                }),
            );
        }
        json!({
            "mcpServers": {
                "openpencil": Value::Object(entry),
            }
        })
    } else {
        let mut args = vec![
            "mcp".to_owned(),
            "--root".to_owned(),
            cli.root.display().to_string(),
        ];
        if cli.plugins_dir != std::path::Path::new("plugins") {
            args.push("--plugins-dir".to_owned());
            args.push(cli.plugins_dir.display().to_string());
        }
        for tool in disable_tools {
            args.push("--disable-tool".to_owned());
            args.push(tool.clone());
        }
        if no_eval {
            args.push("--no-eval".to_owned());
        }
        json!({
            "mcpServers": {
                "openpencil": {
                    "command": "openpencil",
                    "args": args,
                }
            }
        })
    };

    format::format_json_value(&snippet)
}

/// Processes a single JSON-RPC line while enforcing CLI `--disable-tool` / `--no-eval` policy.
#[must_use]
pub(crate) fn handle_mcp_line_with_policy<D: DocumentEngine, P: PluginHostApi>(
    server: &McpServer<D, P>,
    policy: &CliToolPolicy,
    line: &str,
) -> Option<String> {
    if policy.is_unrestricted() {
        return server.handle_line(line);
    }

    if let Ok(req) = serde_json::from_str::<JsonRpcRequest>(line)
        && req.jsonrpc == "2.0"
        && let Some(id) = req.id.clone()
    {
        if req.method == "tools/call"
            && let Some(name) = req
                .params
                .get("name")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            && !policy.tool_allowed(name)
        {
            let resp = JsonRpcResponse::err(
                id,
                METHOD_NOT_FOUND,
                format!("tool `{name}` is disabled by policy"),
            );
            return serde_json::to_string(&resp).ok();
        }

        if req.method == "tools/list" {
            let raw_reply = server.handle_line(line)?;
            if let Ok(mut parsed) = serde_json::from_str::<Value>(&raw_reply)
                && let Some(tools) = parsed
                    .get_mut("result")
                    .and_then(|r| r.get_mut("tools"))
                    .and_then(Value::as_array_mut)
            {
                tools.retain(|item| {
                    item.get("name")
                        .and_then(Value::as_str)
                        .is_none_or(|name| policy.tool_allowed(name))
                });
                return serde_json::to_string(&parsed).ok();
            }
            return Some(raw_reply);
        }
    }

    server.handle_line(line)
}

/// Serves line-delimited JSON-RPC MCP requests while enforcing `policy`.
pub fn run_mcp_with_policy<D, P, R, W>(
    server: &McpServer<D, P>,
    policy: &CliToolPolicy,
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
        if let Some(response) = handle_mcp_line_with_policy(server, policy, trimmed) {
            writeln!(writer, "{response}")?;
            writer.flush()?;
        }
    }
    Ok(())
}
