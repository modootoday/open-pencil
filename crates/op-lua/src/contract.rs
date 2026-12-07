use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum PluginError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("core error: {0}")]
    Core(#[from] op_core::CoreError),
    #[error("Lua error: {0}")]
    Lua(#[from] mlua::Error),
    #[error("sandbox violation: {0}")]
    SandboxViolation(String),
    #[error("invalid plugin manifest: {0}")]
    InvalidManifest(String),
    #[error("plugin not found: {0}")]
    PluginNotFound(String),
    #[error("command `{command}` not found in plugin `{plugin}`")]
    CommandNotFound { plugin: String, command: String },
    #[error("MCP tool not found: {0}")]
    ToolNotFound(String),
    #[error("not yet implemented: {0}")]
    NotImplemented(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxLimits {
    pub max_memory_bytes: usize,
    pub max_instructions: u64,
}

impl Default for SandboxLimits {
    fn default() -> Self {
        Self {
            max_memory_bytes: 32 * 1024 * 1024,
            max_instructions: 1_000_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginCommandSpec {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginToolSpec {
    pub plugin: String,
    pub tool: String,
    pub full_name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginMeta {
    pub name: String,
    pub version: String,
    pub description: String,
    pub commands: Vec<PluginCommandSpec>,
    pub tools: Vec<PluginToolSpec>,
}

pub trait PluginHostApi: Send + Sync {
    fn list_plugins(&self) -> Vec<PluginMeta>;
    fn list_mcp_tools(&self) -> Vec<PluginToolSpec>;
    fn run_command(
        &self,
        plugin: &str,
        command: &str,
        input: serde_json::Value,
    ) -> Result<serde_json::Value, PluginError>;
    fn call_mcp_tool(
        &self,
        full_name: &str,
        args: serde_json::Value,
    ) -> Result<serde_json::Value, PluginError>;
    fn eval_script(
        &self,
        code: &str,
        input: serde_json::Value,
    ) -> Result<serde_json::Value, PluginError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_defaults_match_architecture_sot() {
        let limits = SandboxLimits::default();
        assert_eq!(limits.max_memory_bytes, 32 * 1024 * 1024);
        assert_eq!(limits.max_instructions, 1_000_000);
    }
}
