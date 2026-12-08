use serde_json::json;

use crate::contract::{
    PluginCapability, PluginCommandSpec, PluginError, PluginHooksSpec, PluginHostApi, PluginMeta,
    PluginToolSpec,
};

#[derive(Debug, Default, Clone)]
pub struct MockPluginHost;

impl MockPluginHost {
    fn hello_meta() -> PluginMeta {
        PluginMeta {
            name: "hello".to_owned(),
            version: "0.1.0".to_owned(),
            description: "Example OpenPencil Lua 5.4 plugin".to_owned(),
            capabilities: vec![PluginCapability::DocRead],
            hooks: PluginHooksSpec::default(),
            commands: vec![PluginCommandSpec {
                name: "summary".to_owned(),
                description: "Return supported formats summary".to_owned(),
            }],
            tools: vec![PluginToolSpec {
                plugin: "hello".to_owned(),
                tool: "summary".to_owned(),
                full_name: "plugin:hello:summary".to_owned(),
                description: "Return supported formats summary via MCP".to_owned(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "note": { "type": "string" }
                    }
                }),
            }],
            prompts: Vec::new(),
        }
    }
}

impl PluginHostApi for MockPluginHost {
    fn list_plugins(&self) -> Vec<PluginMeta> {
        vec![Self::hello_meta()]
    }

    fn list_mcp_tools(&self) -> Vec<PluginToolSpec> {
        Self::hello_meta().tools
    }

    fn run_command(
        &self,
        plugin: &str,
        command: &str,
        input: serde_json::Value,
    ) -> Result<serde_json::Value, PluginError> {
        if plugin != "hello" {
            return Err(PluginError::PluginNotFound(plugin.to_owned()));
        }
        if command != "summary" {
            return Err(PluginError::CommandNotFound {
                plugin: plugin.to_owned(),
                command: command.to_owned(),
            });
        }
        Ok(json!({
            "plugin": "hello",
            "formats": open_pencil_core::supported_formats(),
            "input": input,
        }))
    }

    fn call_mcp_tool(
        &self,
        full_name: &str,
        args: serde_json::Value,
    ) -> Result<serde_json::Value, PluginError> {
        if full_name == "plugin:hello:summary" {
            return self.run_command("hello", "summary", args);
        }
        Err(PluginError::ToolNotFound(full_name.to_owned()))
    }

    fn eval_script(
        &self,
        _code: &str,
        _input: serde_json::Value,
    ) -> Result<serde_json::Value, PluginError> {
        Err(PluginError::NotImplemented(
            "Lua eval implemented in Wave 1 L-lua",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_plugin_host_runs_hello_summary() {
        let host = MockPluginHost;
        let out = host
            .call_mcp_tool("plugin:hello:summary", json!({ "note": "wave0" }))
            .unwrap();
        assert_eq!(out["plugin"], "hello");
    }

    #[test]
    fn mock_plugin_host_reports_metadata_and_errors() {
        let host = MockPluginHost;
        assert_eq!(host.list_plugins().len(), 1);
        assert_eq!(host.list_mcp_tools().len(), 1);
        assert!(host.list_prompts().is_empty());

        assert!(matches!(
            host.run_command("missing", "summary", json!({})),
            Err(PluginError::PluginNotFound(_))
        ));
        assert!(matches!(
            host.run_command("hello", "unknown", json!({})),
            Err(PluginError::CommandNotFound { .. })
        ));
        assert!(matches!(
            host.call_mcp_tool("plugin:hello:missing", json!({})),
            Err(PluginError::ToolNotFound(_))
        ));
        assert!(matches!(
            host.get_prompt("plugin:hello:none", json!({})),
            Err(PluginError::PromptNotFound(_))
        ));
        assert!(matches!(
            host.eval_script("return 1", json!({})),
            Err(PluginError::NotImplemented(_))
        ));
    }
}
