use open_pencil_core::CoreError;
use open_pencil_lua::PluginError;

/// Errors returned by CLI argument handling, command execution, or MCP stdio transport.
#[derive(Debug, thiserror::Error)]
pub enum CliError {
    #[error(transparent)]
    Core(#[from] CoreError),
    #[error(transparent)]
    Plugin(#[from] PluginError),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("mcp subcommand requires stdio transport; call run_mcp_with or run_mcp_stdio")]
    McpStdioRequired,
    #[error("HTTP configuration error: {0}")]
    Http(String),
    #[error("tool error: {0}")]
    Tool(String),
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
}
