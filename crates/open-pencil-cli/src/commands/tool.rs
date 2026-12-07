use std::fmt::Write as _;

use clap::Subcommand;
use open_pencil_core::{DocumentEngine, SafeRoot};
use open_pencil_lua::PluginHostApi;
use open_pencil_mcp::protocol::McpToolDefinition;
use open_pencil_mcp::tools::{ToolDispatchError, all_tool_definitions, dispatch_tool_call};
use serde_json::Value;

use crate::{Cli, CliError, format};

/// Subcommands under `openpencil tool`.
#[derive(Debug, Subcommand)]
pub enum ToolCommand {
    /// List all core and plugin MCP tool definitions
    List,
    /// Show the JSON schema and annotations for a named MCP tool
    Describe {
        /// MCP tool name (e.g. fig_info or plugin:hello:summary)
        name: String,
    },
    /// Invoke an MCP tool directly with SafeRoot containment enforced
    Call {
        /// MCP tool name (e.g. fig_info or plugin:hello:summary)
        name: String,
        /// JSON object of tool arguments
        #[arg(long, default_value = "{}")]
        args: String,
    },
}

pub(crate) fn execute_tool<D: DocumentEngine, P: PluginHostApi>(
    cli: &Cli,
    engine: &D,
    plugins: &P,
    action: &ToolCommand,
) -> Result<String, CliError> {
    match action {
        ToolCommand::List => {
            let tools = all_tool_definitions(plugins);
            format::render_output(cli.json, &tools, |items| format_tool_list(items))
        }
        ToolCommand::Describe { name } => {
            let tools = all_tool_definitions(plugins);
            let tool = tools
                .into_iter()
                .find(|item| item.name == *name)
                .ok_or_else(|| CliError::Tool(format!("unknown tool `{name}`")))?;
            format::render_output(cli.json, &tool, format_tool_detail)
        }
        ToolCommand::Call { name, args } => {
            let safe_root = SafeRoot::new(&cli.root)?;
            let parsed_args: Value = serde_json::from_str(args)?;
            let result = dispatch_tool_call(engine, plugins, Some(&safe_root), name, parsed_args)
                .map_err(map_dispatch_error)?;

            if result.get("isError").and_then(Value::as_bool) == Some(true) {
                let message = extract_text_content(&result)
                    .unwrap_or_else(|| "tool execution failed".to_owned());
                return Err(CliError::Tool(message));
            }

            if cli.json {
                format::format_json_value(&result)
            } else if let Some(text) = extract_text_content(&result) {
                Ok(text)
            } else {
                format::format_json_value(&result)
            }
        }
    }
}

fn map_dispatch_error(err: ToolDispatchError) -> CliError {
    match err {
        ToolDispatchError::InvalidParams(msg) => CliError::InvalidArgument(msg),
        ToolDispatchError::UnknownTool(msg) | ToolDispatchError::Internal(msg) => {
            CliError::Tool(msg)
        }
    }
}

fn extract_text_content(result: &Value) -> Option<String> {
    let items = result.get("content")?.as_array()?;
    let mut parts = Vec::new();
    for item in items {
        match item.get("type").and_then(Value::as_str) {
            Some("text") => {
                if let Some(text) = item.get("text").and_then(Value::as_str) {
                    parts.push(text.to_owned());
                }
            }
            Some("image") => {
                let mime = item
                    .get("mimeType")
                    .and_then(Value::as_str)
                    .unwrap_or("image/*");
                let data_len = item.get("data").and_then(Value::as_str).map_or(0, str::len);
                parts.push(format!("[image {mime}: {data_len} base64 chars]"));
            }
            _ => {}
        }
    }
    (!parts.is_empty()).then(|| parts.join("\n"))
}

fn format_tool_list(tools: &[McpToolDefinition]) -> String {
    if tools.is_empty() {
        return "(no tools)".to_owned();
    }
    tools
        .iter()
        .map(|tool| {
            let mode = if tool.annotations.read_only_hint {
                "read-only"
            } else {
                "mutating"
            };
            format!("{} [{mode}] - {}", tool.name, tool.description)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn format_tool_detail(tool: &McpToolDefinition) -> String {
    let mode = if tool.annotations.read_only_hint {
        "read-only"
    } else {
        "mutating"
    };
    let schema = serde_json::to_string_pretty(&tool.input_schema)
        .unwrap_or_else(|_| tool.input_schema.to_string());
    let mut out = format!("Tool: {} [{mode}]\n", tool.name);
    let _ = writeln!(out, "Description: {}", tool.description);
    let _ = write!(out, "Schema:\n{schema}");
    out
}
