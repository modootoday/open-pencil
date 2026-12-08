mod calc;
#[cfg(feature = "http")]
pub mod http;
pub mod protocol;
pub mod resources;
mod tokens_import;
pub mod tools;
pub mod transport;

use open_pencil_core::{DocumentEngine, SafeRoot};
use open_pencil_lua::{PluginError, PluginHostApi};
use protocol::{
    INTERNAL_ERROR, INVALID_PARAMS, INVALID_REQUEST, JsonRpcRequest, JsonRpcResponse,
    MCP_PROTOCOL_VERSION, METHOD_NOT_FOUND, McpPromptArgument, McpPromptDefinition, PARSE_ERROR,
};
use resources::{ResourceReadError, list_resource_templates, list_resources, read_resource};
use serde_json::{Value, json};
pub use tools::ToolPolicy;
use tools::{ToolDispatchError, all_tool_definitions_with_policy, dispatch_tool_call_with_policy};

pub struct McpServer<D: DocumentEngine, P: PluginHostApi> {
    engine: D,
    plugins: P,
    safe_root: Option<SafeRoot>,
    tool_policy: ToolPolicy,
}

impl<D: DocumentEngine, P: PluginHostApi> McpServer<D, P> {
    #[must_use]
    pub fn new(engine: D, plugins: P) -> Self {
        Self {
            engine,
            plugins,
            safe_root: None,
            tool_policy: ToolPolicy::default(),
        }
    }

    #[must_use]
    pub fn with_safe_root(mut self, safe_root: SafeRoot) -> Self {
        self.safe_root = Some(safe_root);
        self
    }

    #[must_use]
    pub fn with_tool_policy(mut self, tool_policy: ToolPolicy) -> Self {
        self.tool_policy = tool_policy;
        self
    }

    #[must_use]
    pub const fn engine(&self) -> &D {
        &self.engine
    }

    #[must_use]
    pub const fn plugins(&self) -> &P {
        &self.plugins
    }

    #[must_use]
    pub const fn safe_root(&self) -> Option<&SafeRoot> {
        self.safe_root.as_ref()
    }

    #[must_use]
    pub const fn tool_policy(&self) -> &ToolPolicy {
        &self.tool_policy
    }

    #[must_use]
    pub fn handle_line(&self, line: &str) -> Option<String> {
        let req: JsonRpcRequest = match serde_json::from_str(line) {
            Ok(parsed) => parsed,
            Err(err) => {
                let resp =
                    JsonRpcResponse::err(Value::Null, PARSE_ERROR, format!("parse error: {err}"));
                return serde_json::to_string(&resp).ok();
            }
        };

        let id = req.id?;

        if req.jsonrpc != "2.0" {
            let resp = JsonRpcResponse::err(
                id,
                INVALID_REQUEST,
                "invalid request: jsonrpc must be \"2.0\"",
            );
            return serde_json::to_string(&resp).ok();
        }

        let response = match req.method.as_str() {
            "ping" => JsonRpcResponse::ok(id, json!({})),
            "initialize" => JsonRpcResponse::ok(
                id,
                json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "serverInfo": {
                        "name": "open-pencil-mcp",
                        "version": env!("CARGO_PKG_VERSION"),
                    },
                    "capabilities": {
                        "tools": {},
                        "resources": {},
                        "prompts": {}
                    }
                }),
            ),
            "tools/list" => {
                let tools = all_tool_definitions_with_policy(&self.plugins, &self.tool_policy);
                JsonRpcResponse::ok(id, json!({ "tools": tools }))
            }
            "tools/call" => self.handle_tools_call(id, &req.params),
            "resources/list" => {
                let items = list_resources(self.safe_root.as_ref());
                JsonRpcResponse::ok(id, json!({ "resources": items }))
            }
            "resources/templates/list" => {
                let templates = list_resource_templates();
                JsonRpcResponse::ok(id, json!({ "resourceTemplates": templates }))
            }
            "resources/read" => self.handle_resources_read(id, &req.params),
            "prompts/list" => self.handle_prompts_list(id),
            "prompts/get" => self.handle_prompts_get(id, &req.params),
            other => JsonRpcResponse::err(
                id,
                METHOD_NOT_FOUND,
                format!("method not implemented: {other}"),
            ),
        };
        serde_json::to_string(&response).ok()
    }

    fn handle_resources_read(&self, id: Value, params: &Value) -> JsonRpcResponse {
        let Some(params_obj) = params.as_object() else {
            return JsonRpcResponse::err(id, INVALID_PARAMS, "invalid params: expected object");
        };
        let Some(uri) = params_obj
            .get("uri")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            return JsonRpcResponse::err(
                id,
                INVALID_PARAMS,
                "invalid params: missing string `uri`",
            );
        };

        match read_resource(&self.engine, &self.plugins, self.safe_root.as_ref(), uri) {
            Ok(result) => JsonRpcResponse::ok(id, result),
            Err(ResourceReadError::InvalidUri(msg) | ResourceReadError::NotFound(msg)) => {
                JsonRpcResponse::err(id, INVALID_PARAMS, msg)
            }
            Err(ResourceReadError::TooLarge { bytes, limit }) => JsonRpcResponse::err(
                id,
                INVALID_PARAMS,
                format!(
                    "resource `{uri}` exceeds byte limit ({}KB > {}KB)",
                    bytes / 1024,
                    limit / 1024
                ),
            ),
            Err(ResourceReadError::Internal(msg)) => JsonRpcResponse::err(id, INTERNAL_ERROR, msg),
        }
    }

    fn handle_prompts_list(&self, id: Value) -> JsonRpcResponse {
        let prompts: Vec<McpPromptDefinition> = self
            .plugins
            .list_prompts()
            .into_iter()
            .map(|p| McpPromptDefinition {
                name: p.full_name,
                description: p.description,
                arguments: p
                    .arguments
                    .into_iter()
                    .map(|a| McpPromptArgument {
                        name: a.name,
                        description: a.description,
                        required: a.required,
                    })
                    .collect(),
            })
            .collect();
        JsonRpcResponse::ok(id, json!({ "prompts": prompts }))
    }

    fn handle_prompts_get(&self, id: Value, params: &Value) -> JsonRpcResponse {
        let Some(params_obj) = params.as_object() else {
            return JsonRpcResponse::err(id, INVALID_PARAMS, "invalid params: expected object");
        };
        let Some(name) = params_obj
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            return JsonRpcResponse::err(
                id,
                INVALID_PARAMS,
                "invalid params: missing string `name`",
            );
        };
        let arguments = match params_obj.get("arguments") {
            None | Some(Value::Null) => Value::Object(serde_json::Map::new()),
            Some(obj @ Value::Object(_)) => obj.clone(),
            Some(_) => {
                return JsonRpcResponse::err(
                    id,
                    INVALID_PARAMS,
                    "invalid params: `arguments` must be an object",
                );
            }
        };

        match self.plugins.get_prompt(name, arguments) {
            Ok(messages) => {
                let mapped: Vec<Value> = messages
                    .into_iter()
                    .map(|m| {
                        json!({
                            "role": m.role,
                            "content": {
                                "type": "text",
                                "text": m.content,
                            }
                        })
                    })
                    .collect();
                JsonRpcResponse::ok(id, json!({ "messages": mapped }))
            }
            Err(PluginError::PromptNotFound(msg)) => {
                JsonRpcResponse::err(id, INVALID_PARAMS, format!("unknown prompt `{msg}`"))
            }
            Err(err) => JsonRpcResponse::err(id, INTERNAL_ERROR, err.to_string()),
        }
    }

    fn handle_tools_call(&self, id: Value, params: &Value) -> JsonRpcResponse {
        let Some(params_obj) = params.as_object() else {
            return JsonRpcResponse::err(id, INVALID_PARAMS, "invalid params: expected object");
        };

        let Some(name) = params_obj
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            return JsonRpcResponse::err(
                id,
                INVALID_PARAMS,
                "invalid params: missing string `name`",
            );
        };

        let arguments = match params_obj.get("arguments") {
            None | Some(Value::Null) => Value::Object(serde_json::Map::new()),
            Some(obj @ Value::Object(_)) => obj.clone(),
            Some(_) => {
                return JsonRpcResponse::err(
                    id,
                    INVALID_PARAMS,
                    "invalid params: `arguments` must be an object",
                );
            }
        };

        match dispatch_tool_call_with_policy(
            &self.engine,
            &self.plugins,
            self.safe_root.as_ref(),
            &self.tool_policy,
            name,
            arguments,
        ) {
            Ok(result) => JsonRpcResponse::ok(id, result),
            Err(ToolDispatchError::InvalidParams(msg)) => {
                JsonRpcResponse::err(id, INVALID_PARAMS, msg)
            }
            Err(ToolDispatchError::UnknownTool(msg)) => {
                JsonRpcResponse::err(id, METHOD_NOT_FOUND, msg)
            }
            Err(ToolDispatchError::Internal(msg)) => JsonRpcResponse::err(id, INTERNAL_ERROR, msg),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use open_pencil_core::MockDocumentEngine;
    use open_pencil_lua::MockPluginHost;

    use super::*;

    fn test_server() -> McpServer<MockDocumentEngine, MockPluginHost> {
        McpServer::new(MockDocumentEngine, MockPluginHost)
    }

    /// Total tools listed for the mock host under the enabled cargo features.
    fn expected_tool_count() -> usize {
        31 + 2 * usize::from(cfg!(feature = "render"))
            + usize::from(cfg!(feature = "layout"))
            + usize::from(cfg!(feature = "vector"))
            + usize::from(cfg!(feature = "pdf"))
            + usize::from(cfg!(feature = "html-import"))
    }

    fn call_json<D: DocumentEngine, P: PluginHostApi>(
        server: &McpServer<D, P>,
        req: &str,
    ) -> Value {
        let raw = server.handle_line(req).unwrap();
        serde_json::from_str(&raw).unwrap()
    }

    #[test]
    fn handles_ping_initialize_and_notifications() {
        let server = test_server();

        let ping = call_json(&server, r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#);
        assert_eq!(ping["id"], 1);
        assert_eq!(ping["result"], json!({}));

        let init = call_json(&server, r#"{"jsonrpc":"2.0","id":2,"method":"initialize"}"#);
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(init["result"]["serverInfo"]["name"], "open-pencil-mcp");
        assert_eq!(
            init["result"]["capabilities"],
            json!({ "tools": {}, "resources": {}, "prompts": {} })
        );

        let notif = server.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
        assert!(notif.is_none());
    }

    #[test]
    fn lists_core_and_plugin_tools() {
        let server = test_server();
        let resp = call_json(&server, r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#);
        let tools = resp["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();

        for expected in [
            "fig_formats",
            "fig_info",
            "fig_pages",
            "fig_tree",
            "fig_node",
            "fig_node_detail",
            "fig_page_details",
            "fig_find",
            "fig_query",
            "fig_variables",
            "fig_resolved_variables",
            "fig_components",
            "fig_bindings",
            "fig_fonts",
            "fig_specs",
            "fig_diff",
            "fig_diff_nodes",
            "fig_preview_patch",
            "fig_patch",
            "fig_ancestors",
            "fig_bounds",
            "fig_describe",
            "fig_calc",
            "fig_import_tokens",
            "sketch_inspect",
            "plugin:hello:summary",
        ] {
            assert!(names.contains(&expected), "missing tool {expected}");
        }
        assert_eq!(tools.len(), expected_tool_count());

        for tool in tools {
            assert!(
                tool["annotations"]["readOnlyHint"].is_boolean(),
                "missing annotations on tool {}",
                tool["name"]
            );
            if matches!(
                tool["name"].as_str(),
                Some(
                    "fig_patch"
                        | "fig_import_tokens"
                        | "fig_create"
                        | "fig_mutate"
                        | "fig_undo"
                        | "fig_redo"
                        | "fig_export_pdf"
                        | "fig_import_html"
                )
            ) {
                assert_eq!(tool["annotations"]["readOnlyHint"], false);
                assert_eq!(tool["annotations"]["destructiveHint"], true);
            } else {
                assert_eq!(tool["annotations"]["readOnlyHint"], true);
                assert_eq!(tool["annotations"]["destructiveHint"], false);
                assert_eq!(tool["annotations"]["idempotentHint"], true);
                assert_eq!(tool["annotations"]["openWorldHint"], false);
            }
        }
    }

    #[test]
    fn calls_all_core_fig_tools_and_plugin_tools() {
        let server = test_server();

        let formats = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"fig_formats"}}"#,
        );
        assert_eq!(formats["result"]["isError"], false);
        let formats_text = formats["result"]["content"][0]["text"].as_str().unwrap();
        assert!(formats_text.contains("\"fig\""));

        let info = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"fig_info","arguments":{"path":"demo.fig"}}}"#,
        );
        assert_eq!(info["result"]["isError"], false);
        assert!(
            info["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("\"page_count\": 1")
        );

        let pages = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"fig_pages","arguments":{"path":"demo.fig"}}}"#,
        );
        assert_eq!(pages["result"]["isError"], false);
        assert!(
            pages["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Page 1")
        );

        let tree = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"fig_tree","arguments":{"path":"demo.fig","page_index":0,"max_depth":2}}}"#,
        );
        assert_eq!(tree["result"]["isError"], false);
        assert!(
            tree["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Card")
        );

        let node = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":14,"method":"tools/call","params":{"name":"fig_node","arguments":{"path":"demo.fig","page_index":0,"node_id":"1:2"}}}"#,
        );
        assert_eq!(node["result"]["isError"], false);
        assert!(
            node["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("FRAME")
        );

        let find = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":15,"method":"tools/call","params":{"name":"fig_find","arguments":{"path":"demo.fig","query":"card"}}}"#,
        );
        assert_eq!(find["result"]["isError"], false);
        assert!(
            find["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("1:2")
        );

        let query = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":16,"method":"tools/call","params":{"name":"fig_query","arguments":{"path":"demo.fig","selector":"card"}}}"#,
        );
        assert_eq!(query["result"]["isError"], false);

        let vars = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":17,"method":"tools/call","params":{"name":"fig_variables","arguments":{"path":"demo.fig"}}}"#,
        );
        assert_eq!(vars["result"]["isError"], false);
        assert!(
            vars["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("surface/primary")
        );

        let diff = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":18,"method":"tools/call","params":{"name":"fig_diff","arguments":{"before":"a.fig","after":"b.fig","page_index":0}}}"#,
        );
        assert_eq!(diff["result"]["isError"], false);
        assert!(
            diff["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("unchanged")
        );

        let plugin = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":19,"method":"tools/call","params":{"name":"plugin:hello:summary","arguments":{"note":"wave1"}}}"#,
        );
        assert_eq!(plugin["result"]["isError"], false);
        assert!(
            plugin["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("wave1")
        );
    }

    #[test]
    fn surfaces_engine_and_plugin_errors_as_is_error_true() {
        let server = test_server();

        let missing_node = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":20,"method":"tools/call","params":{"name":"fig_node","arguments":{"path":"demo.fig","node_id":"99:99"}}}"#,
        );
        assert_eq!(missing_node["result"]["isError"], true);
        assert!(
            missing_node["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("99:99")
        );

        let missing_plugin_tool = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":21,"method":"tools/call","params":{"name":"plugin:hello:missing","arguments":{}}}"#,
        );
        assert_eq!(missing_plugin_tool["result"]["isError"], true);
        assert!(
            missing_plugin_tool["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("plugin:hello:missing")
        );
    }

    #[test]
    fn enforces_safe_root_containment_when_configured() {
        let temp_base = std::env::temp_dir().join("open-pencil-mcp-safe-root-test");
        let _ = std::fs::remove_dir_all(&temp_base);
        let root_dir = temp_base.join("workspace");
        let outside_dir = temp_base.join("outside");
        std::fs::create_dir_all(&root_dir).unwrap();
        std::fs::create_dir_all(&outside_dir).unwrap();
        std::fs::write(root_dir.join("inside.fig"), b"ok").unwrap();
        std::fs::write(outside_dir.join("escape.fig"), b"no").unwrap();

        let safe_root = SafeRoot::new(&root_dir).unwrap();
        let server = test_server().with_safe_root(safe_root);
        assert!(server.safe_root().is_some());

        let inside = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":30,"method":"tools/call","params":{"name":"fig_info","arguments":{"path":"inside.fig"}}}"#,
        );
        assert_eq!(inside["result"]["isError"], false);

        let escaped = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":31,"method":"tools/call","params":{"name":"fig_info","arguments":{"path":"../outside/escape.fig"}}}"#,
        );
        assert_eq!(escaped["result"]["isError"], true);
        assert!(
            escaped["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("escapes workspace root")
        );

        let diff_escaped = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":32,"method":"tools/call","params":{"name":"fig_diff","arguments":{"before":"inside.fig","after":"../outside/escape.fig"}}}"#,
        );
        assert_eq!(diff_escaped["result"]["isError"], true);

        let node_detail_escaped = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":33,"method":"tools/call","params":{"name":"fig_node_detail","arguments":{"path":"../outside/escape.fig","node_id":"1:2"}}}"#,
        );
        assert_eq!(node_detail_escaped["result"]["isError"], true);
        assert!(
            node_detail_escaped["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("escapes workspace root")
        );

        let diff_nodes_after_escaped = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":34,"method":"tools/call","params":{"name":"fig_diff_nodes","arguments":{"before":"inside.fig","after":"../outside/escape.fig"}}}"#,
        );
        assert_eq!(diff_nodes_after_escaped["result"]["isError"], true);
        assert!(
            diff_nodes_after_escaped["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("escapes workspace root")
        );

        let diff_nodes_before_escaped = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":35,"method":"tools/call","params":{"name":"fig_diff_nodes","arguments":{"before":"../outside/escape.fig","after":"inside.fig"}}}"#,
        );
        assert_eq!(diff_nodes_before_escaped["result"]["isError"], true);
        assert!(
            diff_nodes_before_escaped["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("escapes workspace root")
        );

        let _ = std::fs::remove_dir_all(&temp_base);
    }

    #[test]
    fn handles_json_rpc_error_codes() {
        let server = test_server();

        let parse_err = call_json(&server, "{not-valid-json");
        assert_eq!(parse_err["error"]["code"], -32700);
        assert_eq!(parse_err["id"], Value::Null);

        let unknown_method = call_json(&server, r#"{"jsonrpc":"2.0","id":40,"method":"bogus"}"#);
        assert_eq!(unknown_method["error"]["code"], -32601);

        let missing_name = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":41,"method":"tools/call","params":{"arguments":{}}}"#,
        );
        assert_eq!(missing_name["error"]["code"], -32602);

        let bad_args_type = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":42,"method":"tools/call","params":{"name":"fig_formats","arguments":[]}}"#,
        );
        assert_eq!(bad_args_type["error"]["code"], -32602);

        let missing_path = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":43,"method":"tools/call","params":{"name":"fig_info","arguments":{}}}"#,
        );
        assert_eq!(missing_path["error"]["code"], -32602);

        let negative_page = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":44,"method":"tools/call","params":{"name":"fig_tree","arguments":{"path":"demo.fig","page_index":-1}}}"#,
        );
        assert_eq!(negative_page["error"]["code"], -32602);

        let unknown_tool = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":45,"method":"tools/call","params":{"name":"does_not_exist","arguments":{}}}"#,
        );
        assert_eq!(unknown_tool["error"]["code"], -32601);
    }

    #[test]
    fn serve_io_handles_multiline_framing_and_skips_blanks_and_notifications() {
        let server = test_server();
        let input = concat!(
            "\n",
            "   \r\n",
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#,
            "\n",
        );

        let reader = Cursor::new(input.as_bytes());
        let mut output = Vec::new();
        server.serve_io(reader, &mut output).unwrap();

        let text = String::from_utf8(output).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3);

        let r1: Value = serde_json::from_str(lines[0]).unwrap();
        let r2: Value = serde_json::from_str(lines[1]).unwrap();
        let r3: Value = serde_json::from_str(lines[2]).unwrap();
        assert_eq!(r1["id"], 1);
        assert_eq!(r1["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(r2["id"], 2);
        assert_eq!(r2["result"], json!({}));
        assert_eq!(r3["id"], 3);
        assert_eq!(
            r3["result"]["tools"].as_array().unwrap().len(),
            expected_tool_count()
        );
    }

    #[cfg(feature = "render")]
    #[test]
    fn fig_preview_returns_valid_base64_png_image_content() {
        use base64::Engine as _;

        let server = test_server();
        let resp = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":80,"method":"tools/call","params":{"name":"fig_preview","arguments":{"path":"demo.fig","page_index":0,"scale":1.0}}}"#,
        );
        assert_eq!(resp["result"]["isError"], false);
        let item = &resp["result"]["content"][0];
        assert_eq!(item["type"], "image");
        assert_eq!(item["mimeType"], "image/png");
        let raw_b64 = item["data"].as_str().unwrap();
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(raw_b64)
            .unwrap();
        assert!(decoded.starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn enforces_max_result_bytes_and_supports_pagination() {
        let oversized_vec = vec!["x".repeat(4096); 300];
        let over = protocol::tool_result_ok_budgeted(
            Some("fig_tree"),
            &oversized_vec,
            protocol::MAX_RESULT_BYTES,
        )
        .unwrap();
        assert_eq!(over["isError"], true);
        let msg = over["content"][0]["text"].as_str().unwrap();
        assert!(msg.contains("too large"));
        assert!(msg.contains("node_types"));

        let server = test_server();
        let paged = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":60,"method":"tools/call","params":{"name":"fig_tree","arguments":{"path":"demo.fig","cursor":"0","limit":1}}}"#,
        );
        assert_eq!(paged["result"]["isError"], false);
        let body: Value =
            serde_json::from_str(paged["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(body["total"], 2);
        assert_eq!(body["nextCursor"], "1");
        assert_eq!(body["nodes"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn supports_resources_and_lua_prompts_with_safe_root() {
        let temp_base = std::env::temp_dir().join("open-pencil-mcp-resources-test");
        let _ = std::fs::remove_dir_all(&temp_base);
        let root_dir = temp_base.join("ws");
        std::fs::create_dir_all(&root_dir).unwrap();
        std::fs::write(root_dir.join("demo.fig"), b"ok").unwrap();

        let safe_root = SafeRoot::new(&root_dir).unwrap();
        let server = test_server().with_safe_root(safe_root);

        let list = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":70,"method":"resources/list"}"#,
        );
        let resources = list["result"]["resources"].as_array().unwrap();
        assert_eq!(resources.len(), 1);
        assert_eq!(resources[0]["uri"], "fig://doc/demo.fig/tree");

        let templates = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":71,"method":"resources/templates/list"}"#,
        );
        let template_list = templates["result"]["resourceTemplates"].as_array().unwrap();
        assert_eq!(template_list.len(), 6);
        let template_uris: Vec<&str> = template_list
            .iter()
            .filter_map(|t| t["uriTemplate"].as_str())
            .collect();
        for expected_uri in [
            "fig://doc/{path}/tree",
            "fig://doc/{path}/variables",
            "fig://doc/{path}/tokens/{format}",
            "fig://doc/{path}/components",
            "fig://doc/{path}/fonts",
            "fig://doc/{path}/bindings",
        ] {
            assert!(
                template_uris.contains(&expected_uri),
                "missing template {expected_uri}"
            );
        }

        let read_tree = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":72,"method":"resources/read","params":{"uri":"fig://doc/demo.fig/tree"}}"#,
        );
        assert!(
            read_tree["result"]["contents"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Card")
        );

        let read_components = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":74,"method":"resources/read","params":{"uri":"fig://doc/demo.fig/components"}}"#,
        );
        assert_eq!(
            read_components["result"]["contents"][0]["mimeType"],
            "application/json"
        );
        assert!(
            read_components["result"]["contents"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Card")
        );

        let read_fonts = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":75,"method":"resources/read","params":{"uri":"fig://doc/demo.fig/fonts"}}"#,
        );
        assert_eq!(
            read_fonts["result"]["contents"][0]["mimeType"],
            "application/json"
        );
        assert!(
            read_fonts["result"]["contents"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Inter")
        );

        let read_bindings = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":76,"method":"resources/read","params":{"uri":"fig://doc/demo.fig/bindings"}}"#,
        );
        assert_eq!(
            read_bindings["result"]["contents"][0]["mimeType"],
            "application/json"
        );
        assert!(
            read_bindings["result"]["contents"][0]["text"]
                .as_str()
                .unwrap()
                .contains("surface/primary")
        );

        let escape_read = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":73,"method":"resources/read","params":{"uri":"fig://doc/../outside.fig/tree"}}"#,
        );
        assert_eq!(escape_read["error"]["code"], -32602);

        for escaped_suffix in ["components", "fonts", "bindings"] {
            let escaped = call_json(
                &server,
                &format!(
                    r#"{{"jsonrpc":"2.0","id":77,"method":"resources/read","params":{{"uri":"fig://doc/../outside.fig/{escaped_suffix}"}}}}"#
                ),
            );
            assert_eq!(escaped["error"]["code"], -32602);
        }

        let too_large = resources::read_resource_with_budget(
            server.engine(),
            server.plugins(),
            server.safe_root(),
            "fig://doc/demo.fig/components",
            10,
        );
        assert!(matches!(
            too_large,
            Err(ResourceReadError::TooLarge { limit: 10, .. })
        ));

        let _ = std::fs::remove_dir_all(&temp_base);
    }

    #[test]
    fn calls_all_new_inspection_and_preview_tools() {
        let server = test_server();

        let node_detail = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":101,"method":"tools/call","params":{"name":"fig_node_detail","arguments":{"path":"demo.fig","node_id":"1:2"}}}"#,
        );
        assert_eq!(node_detail["result"]["isError"], false);
        let detail_text = node_detail["result"]["content"][0]["text"]
            .as_str()
            .unwrap();
        assert!(detail_text.contains("\"font_family\": \"Inter\""));
        assert!(detail_text.contains("\"bound_variables\""));

        let page_details = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":102,"method":"tools/call","params":{"name":"fig_page_details","arguments":{"path":"demo.fig","page_index":0,"max_depth":1,"cursor":"0","limit":1}}}"#,
        );
        assert_eq!(page_details["result"]["isError"], false);
        let page_details_body: Value = serde_json::from_str(
            page_details["result"]["content"][0]["text"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(page_details_body["total"], 2);
        assert_eq!(page_details_body["nextCursor"], "1");
        assert_eq!(page_details_body["items"].as_array().unwrap().len(), 1);

        let resolved_vars = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":103,"method":"tools/call","params":{"name":"fig_resolved_variables","arguments":{"path":"demo.fig","mode":"mode:1"}}}"#,
        );
        assert_eq!(resolved_vars["result"]["isError"], false);
        let resolved_text = resolved_vars["result"]["content"][0]["text"]
            .as_str()
            .unwrap();
        assert!(resolved_text.contains("surface/primary"));
        assert!(resolved_text.contains("\"mode\": \"mode:1\""));

        let components = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":104,"method":"tools/call","params":{"name":"fig_components","arguments":{"path":"demo.fig","cursor":"0","limit":1}}}"#,
        );
        assert_eq!(components["result"]["isError"], false);
        let components_body: Value =
            serde_json::from_str(components["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(components_body["total"], 1);
        assert_eq!(components_body["items"][0]["name"], "Card");

        let bindings = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":105,"method":"tools/call","params":{"name":"fig_bindings","arguments":{"path":"demo.fig","page_index":0,"cursor":"0","limit":1}}}"#,
        );
        assert_eq!(bindings["result"]["isError"], false);
        let bindings_body: Value =
            serde_json::from_str(bindings["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(bindings_body["total"], 1);
        assert_eq!(bindings_body["items"][0]["field"], "fills[0].color");

        let fonts = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":106,"method":"tools/call","params":{"name":"fig_fonts","arguments":{"path":"demo.fig"}}}"#,
        );
        assert_eq!(fonts["result"]["isError"], false);
        assert!(
            fonts["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Inter")
        );

        let specs = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":107,"method":"tools/call","params":{"name":"fig_specs","arguments":{"path":"demo.fig"}}}"#,
        );
        assert_eq!(specs["result"]["isError"], false);
        assert_eq!(
            specs["result"]["content"][0]["text"].as_str().unwrap(),
            "[]"
        );

        let diff_nodes = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":108,"method":"tools/call","params":{"name":"fig_diff_nodes","arguments":{"before":"a.fig","after":"b.fig","page_index":0}}}"#,
        );
        assert_eq!(diff_nodes["result"]["isError"], false);
        let diff_body: Value =
            serde_json::from_str(diff_nodes["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(diff_body["page_index"], 0);
        assert!(diff_body["added"].is_array());
        assert!(diff_body["removed"].is_array());
        assert!(diff_body["changed"].is_array());

        let preview_patch = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":109,"method":"tools/call","params":{"name":"fig_preview_patch","arguments":{"path":"demo.fig","ops":[{"op":"rename_node","node_id":"1:2","name":"Updated Card"}]}}}"#,
        );
        assert_eq!(preview_patch["result"]["isError"], false);
        let preview_body: Value = serde_json::from_str(
            preview_patch["result"]["content"][0]["text"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(preview_body["dry_run"], true);
        assert_eq!(preview_body["wrote"], false);
        assert_eq!(preview_body["changed_count"], 1);
        assert_eq!(preview_body["changes"][0]["field"], "name");
    }

    #[cfg(feature = "http")]
    #[test]
    fn http_streamable_endpoint_enforces_bearer_scopes_and_loopback() {
        use std::io::{Read, Write};
        use std::net::TcpStream;

        let server = std::sync::Arc::new(test_server());
        let non_loopback = http::HttpServerConfig {
            bind_addr: "0.0.0.0:8787".parse().unwrap(),
            allow_non_loopback: false,
            tokens: Vec::new(),
        };
        assert!(matches!(
            http::start_http_server(std::sync::Arc::clone(&server), non_loopback),
            Err(http::HttpServerError::NonLoopbackForbidden(_))
        ));

        let mut cfg = http::HttpServerConfig::loopback_default(0);
        cfg.tokens = vec![
            http::ScopedToken {
                token: "rpc-only".to_owned(),
                scopes: vec![http::TokenScope::Rpc],
            },
            http::ScopedToken {
                token: "full-mcp".to_owned(),
                scopes: vec![
                    http::TokenScope::Mcp,
                    http::TokenScope::Rpc,
                    http::TokenScope::Files,
                ],
            },
        ];

        let handle = http::start_http_server(server, cfg).unwrap();
        let addr = handle.addr();

        let send_http = |token: Option<&str>, body: &str| -> String {
            let mut stream = TcpStream::connect(addr).unwrap();
            let auth = token.map_or_else(String::new, |t| format!("Authorization: Bearer {t}\r\n"));
            let req = format!(
                "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\n{auth}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(req.as_bytes()).unwrap();
            let mut resp = String::new();
            stream.read_to_string(&mut resp).unwrap();
            resp
        };

        let unauth = send_http(None, r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#);
        assert!(unauth.starts_with("HTTP/1.1 401"));

        let forbidden_res = send_http(
            Some("rpc-only"),
            r#"{"jsonrpc":"2.0","id":2,"method":"resources/read","params":{"uri":"fig://doc/demo.fig/tree"}}"#,
        );
        assert!(forbidden_res.starts_with("HTTP/1.1 403"));

        let ok_ping = send_http(
            Some("full-mcp"),
            r#"{"jsonrpc":"2.0","id":3,"method":"ping"}"#,
        );
        assert!(ok_ping.starts_with("HTTP/1.1 200"));
        assert!(ok_ping.contains("\"jsonrpc\":\"2.0\""));

        let send_raw = |raw_req: &str| -> String {
            let mut stream = TcpStream::connect(addr).unwrap();
            stream.write_all(raw_req.as_bytes()).unwrap();
            let mut resp = String::new();
            stream.read_to_string(&mut resp).unwrap();
            resp
        };

        let health =
            send_raw("GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
        assert!(health.starts_with("HTTP/1.1 200"));
        let health_body = health.split("\r\n\r\n").nth(1).unwrap();
        let health_json: Value = serde_json::from_str(health_body).unwrap();
        assert_eq!(health_json["status"], "ok");
        assert_eq!(health_json["version"], env!("CARGO_PKG_VERSION"));

        let health_post = send_raw(
            "POST /health HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        assert!(health_post.starts_with("HTTP/1.1 405"));

        let notif = send_http(
            Some("full-mcp"),
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        );
        assert!(notif.starts_with("HTTP/1.1 202"));

        handle.shutdown();
    }

    struct EvalTestPluginHost;

    impl PluginHostApi for EvalTestPluginHost {
        fn list_plugins(&self) -> Vec<open_pencil_lua::PluginMeta> {
            let mut plugins = MockPluginHost.list_plugins();
            plugins.push(open_pencil_lua::PluginMeta {
                name: "evalhost".to_owned(),
                version: "0.1.0".to_owned(),
                description: "Test plugin exposing an eval tool".to_owned(),
                capabilities: vec![open_pencil_lua::PluginCapability::DocRead],
                hooks: open_pencil_lua::PluginHooksSpec::default(),
                commands: Vec::new(),
                tools: vec![open_pencil_lua::PluginToolSpec {
                    plugin: "evalhost".to_owned(),
                    tool: "eval".to_owned(),
                    full_name: "plugin:evalhost:eval".to_owned(),
                    description: "Evaluate expression".to_owned(),
                    input_schema: json!({ "type": "object" }),
                }],
                prompts: Vec::new(),
            });
            plugins
        }

        fn list_mcp_tools(&self) -> Vec<open_pencil_lua::PluginToolSpec> {
            let mut tools = MockPluginHost.list_mcp_tools();
            tools.push(open_pencil_lua::PluginToolSpec {
                plugin: "evalhost".to_owned(),
                tool: "eval".to_owned(),
                full_name: "plugin:evalhost:eval".to_owned(),
                description: "Evaluate expression".to_owned(),
                input_schema: json!({ "type": "object" }),
            });
            tools
        }

        fn run_command(
            &self,
            plugin: &str,
            command: &str,
            input: Value,
        ) -> Result<Value, PluginError> {
            MockPluginHost.run_command(plugin, command, input)
        }

        fn call_mcp_tool(&self, full_name: &str, args: Value) -> Result<Value, PluginError> {
            if full_name == "plugin:evalhost:eval" {
                return Ok(json!({ "evaluated": true, "args": args }));
            }
            MockPluginHost.call_mcp_tool(full_name, args)
        }

        fn eval_script(&self, code: &str, input: Value) -> Result<Value, PluginError> {
            MockPluginHost.eval_script(code, input)
        }
    }

    #[derive(Clone, Default)]
    struct MultiVarEngine;

    impl DocumentEngine for MultiVarEngine {
        fn info(
            &self,
            path: &std::path::Path,
        ) -> Result<open_pencil_core::DocumentInfo, open_pencil_core::CoreError> {
            MockDocumentEngine.info(path)
        }

        fn pages(
            &self,
            path: &std::path::Path,
        ) -> Result<Vec<open_pencil_core::PageSummary>, open_pencil_core::CoreError> {
            MockDocumentEngine.pages(path)
        }

        fn tree(
            &self,
            path: &std::path::Path,
            page_index: usize,
            max_depth: Option<usize>,
        ) -> Result<open_pencil_core::PageTree, open_pencil_core::CoreError> {
            MockDocumentEngine.tree(path, page_index, max_depth)
        }

        fn node(
            &self,
            path: &std::path::Path,
            page_index: usize,
            node_id: &str,
        ) -> Result<open_pencil_core::NodeSummary, open_pencil_core::CoreError> {
            MockDocumentEngine.node(path, page_index, node_id)
        }

        fn find(
            &self,
            path: &std::path::Path,
            query: &str,
            page_index: Option<usize>,
        ) -> Result<Vec<open_pencil_core::LayerMatch>, open_pencil_core::CoreError> {
            MockDocumentEngine.find(path, query, page_index)
        }

        fn query(
            &self,
            path: &std::path::Path,
            selector: &str,
            page_index: Option<usize>,
        ) -> Result<Vec<open_pencil_core::LayerMatch>, open_pencil_core::CoreError> {
            MockDocumentEngine.query(path, selector, page_index)
        }

        fn variables(
            &self,
            _path: &std::path::Path,
        ) -> Result<open_pencil_core::VariablesSummary, open_pencil_core::CoreError> {
            Ok(open_pencil_core::VariablesSummary {
                collections: vec![open_pencil_core::VariableCollectionSummary {
                    id: "col:1".to_owned(),
                    name: "Tokens".to_owned(),
                    mode_count: 1,
                }],
                variables: vec![
                    open_pencil_core::VariableSummary {
                        id: "var:1".to_owned(),
                        name: "surface/primary".to_owned(),
                        collection_id: "col:1".to_owned(),
                        value_type: "COLOR".to_owned(),
                    },
                    open_pencil_core::VariableSummary {
                        id: "var:2".to_owned(),
                        name: "spacing/md".to_owned(),
                        collection_id: "col:1".to_owned(),
                        value_type: "FLOAT".to_owned(),
                    },
                    open_pencil_core::VariableSummary {
                        id: "var:3".to_owned(),
                        name: "label/greeting".to_owned(),
                        collection_id: "col:1".to_owned(),
                        value_type: "STRING".to_owned(),
                    },
                    open_pencil_core::VariableSummary {
                        id: "var:4".to_owned(),
                        name: "feature/enabled".to_owned(),
                        collection_id: "col:1".to_owned(),
                        value_type: "BOOLEAN".to_owned(),
                    },
                ],
            })
        }

        fn resolved_variables(
            &self,
            path: &std::path::Path,
            mode: Option<&str>,
        ) -> Result<open_pencil_core::ResolvedVariablesReport, open_pencil_core::CoreError>
        {
            let summary = self.variables(path)?;
            Ok(open_pencil_core::ResolvedVariablesReport {
                mode: mode.map(str::to_owned),
                collections: vec![open_pencil_core::ResolvedCollectionSummary {
                    id: "col:1".to_owned(),
                    name: "Tokens".to_owned(),
                    default_mode_id: "mode:1".to_owned(),
                    modes: vec![open_pencil_core::VariableModeSummary {
                        id: "mode:1".to_owned(),
                        name: "Default".to_owned(),
                    }],
                }],
                variables: summary
                    .variables
                    .into_iter()
                    .map(|v| open_pencil_core::ResolvedVariableEntry {
                        id: v.id,
                        name: v.name,
                        collection_id: v.collection_id,
                        value_type: v.value_type,
                        mode_id: mode.unwrap_or("mode:1").to_owned(),
                        resolved: None,
                        alias_target: None,
                    })
                    .collect(),
            })
        }

        fn diff_files(
            &self,
            before: &std::path::Path,
            after: &std::path::Path,
            page_index: usize,
        ) -> Result<open_pencil_core::DiffReport, open_pencil_core::CoreError> {
            MockDocumentEngine.diff_files(before, after, page_index)
        }

        fn patch_file(
            &self,
            path: &std::path::Path,
            output: Option<&std::path::Path>,
            ops: &[open_pencil_core::PatchOp],
            dry_run: bool,
        ) -> Result<open_pencil_core::PatchReport, open_pencil_core::CoreError> {
            MockDocumentEngine.patch_file(path, output, ops, dry_run)
        }

        fn node_detail(
            &self,
            path: &std::path::Path,
            page_index: usize,
            node_id: &str,
        ) -> Result<open_pencil_core::NodeDetail, open_pencil_core::CoreError> {
            MockDocumentEngine.node_detail(path, page_index, node_id)
        }

        fn ancestors(
            &self,
            path: &std::path::Path,
            page_index: usize,
            node_id: &str,
        ) -> Result<Vec<open_pencil_core::NodeSummary>, open_pencil_core::CoreError> {
            MockDocumentEngine.ancestors(path, page_index, node_id)
        }

        fn describe(
            &self,
            path: &std::path::Path,
            page_index: usize,
            node_id: &str,
        ) -> Result<open_pencil_core::NodeDescribe, open_pencil_core::CoreError> {
            MockDocumentEngine.describe(path, page_index, node_id)
        }

        fn sketch_inspect(
            &self,
            path: &std::path::Path,
        ) -> Result<open_pencil_core::SketchDocumentSummary, open_pencil_core::CoreError> {
            MockDocumentEngine.sketch_inspect(path)
        }
    }

    #[test]
    fn enforces_tool_policy_in_list_and_call() {
        let default_policy = ToolPolicy::default();
        assert!(default_policy.allow_eval);
        assert!(default_policy.disabled_tools.is_empty());

        let server_allowed = McpServer::new(MockDocumentEngine, EvalTestPluginHost);
        let list_allowed = serde_json::from_str::<Value>(
            &server_allowed
                .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
                .unwrap(),
        )
        .unwrap();
        let names_allowed: Vec<&str> = list_allowed["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert!(names_allowed.contains(&"plugin:evalhost:eval"));
        assert!(names_allowed.contains(&"fig_patch"));

        let mut disabled = std::collections::HashSet::new();
        disabled.insert("fig_patch".to_owned());
        let policy = ToolPolicy {
            disabled_tools: disabled,
            allow_eval: false,
        };
        let server_restricted =
            McpServer::new(MockDocumentEngine, EvalTestPluginHost).with_tool_policy(policy);
        assert!(!server_restricted.tool_policy().allow_eval);

        let list_restricted = serde_json::from_str::<Value>(
            &server_restricted
                .handle_line(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
                .unwrap(),
        )
        .unwrap();
        let names_restricted: Vec<&str> = list_restricted["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert!(!names_restricted.contains(&"fig_patch"));
        assert!(!names_restricted.contains(&"plugin:evalhost:eval"));
        assert!(names_restricted.contains(&"fig_info"));

        let disabled_call = serde_json::from_str::<Value>(
            &server_restricted
                .handle_line(
                    r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"fig_patch","arguments":{"path":"demo.fig","ops":[]}}}"#,
                )
                .unwrap(),
        )
        .unwrap();
        assert_eq!(disabled_call["error"]["code"], -32602);
        assert!(
            disabled_call["error"]["message"]
                .as_str()
                .unwrap()
                .contains("disabled")
        );

        let eval_plugin_call = serde_json::from_str::<Value>(
            &server_restricted
                .handle_line(
                    r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"plugin:evalhost:eval","arguments":{}}}"#,
                )
                .unwrap(),
        )
        .unwrap();
        assert_eq!(eval_plugin_call["error"]["code"], -32602);
        assert!(
            eval_plugin_call["error"]["message"]
                .as_str()
                .unwrap()
                .contains("eval")
        );

        let eval_core_call = serde_json::from_str::<Value>(
            &server_restricted
                .handle_line(
                    r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"eval","arguments":{}}}"#,
                )
                .unwrap(),
        )
        .unwrap();
        assert_eq!(eval_core_call["error"]["code"], -32602);
        assert!(
            eval_core_call["error"]["message"]
                .as_str()
                .unwrap()
                .contains("eval")
        );
    }

    #[test]
    fn calls_wave7_core_tools_and_enforces_safe_root() {
        let temp_base = std::env::temp_dir().join("open-pencil-mcp-wave7-tools-test");
        let _ = std::fs::remove_dir_all(&temp_base);
        let root_dir = temp_base.join("ws");
        std::fs::create_dir_all(&root_dir).unwrap();
        std::fs::write(root_dir.join("demo.fig"), b"ok").unwrap();
        std::fs::write(root_dir.join("demo.sketch"), b"ok").unwrap();

        let safe_root = SafeRoot::new(&root_dir).unwrap();
        let server = McpServer::new(MultiVarEngine, MockPluginHost).with_safe_root(safe_root);

        let ancestors = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":200,"method":"tools/call","params":{"name":"fig_ancestors","arguments":{"path":"demo.fig","page_index":0,"node_id":"1:2"}}}"#,
        );
        assert_eq!(ancestors["result"]["isError"], false);
        let ancestors_body: Value =
            serde_json::from_str(ancestors["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(ancestors_body[0]["id"], "0:1");

        let bounds = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":201,"method":"tools/call","params":{"name":"fig_bounds","arguments":{"path":"demo.fig","page_index":0,"node_id":"1:2"}}}"#,
        );
        assert_eq!(bounds["result"]["isError"], false);
        let bounds_body: Value =
            serde_json::from_str(bounds["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(bounds_body["has_bounds"], true);
        assert_eq!(bounds_body["rect"]["width"], 320.0);
        assert_eq!(bounds_body["rect"]["height"], 200.0);
        assert_eq!(bounds_body["center"]["x"], 160.0);
        assert_eq!(bounds_body["center"]["y"], 100.0);

        let describe = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":202,"method":"tools/call","params":{"name":"fig_describe","arguments":{"path":"demo.fig","page_index":0,"node_id":"1:2"}}}"#,
        );
        assert_eq!(describe["result"]["isError"], false);
        let describe_body: Value =
            serde_json::from_str(describe["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(describe_body["node"]["id"], "1:2");
        assert_eq!(describe_body["ancestors"][0]["id"], "0:1");

        let sketch = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":203,"method":"tools/call","params":{"name":"sketch_inspect","arguments":{"path":"demo.sketch"}}}"#,
        );
        assert_eq!(sketch["result"]["isError"], false);
        let sketch_body: Value =
            serde_json::from_str(sketch["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(sketch_body["app_version"], "99.0");
        assert_eq!(sketch_body["pages"][0]["layers"][0]["name"], "Card");

        let import_dtcg = call_json(
            &server,
            r##"{"jsonrpc":"2.0","id":204,"method":"tools/call","params":{"name":"fig_import_tokens","arguments":{"path":"demo.fig","tokens":{"surface":{"primary":{"$type":"color","$value":"#112233"}},"spacing":{"md":{"$type":"number","$value":16}},"label":{"greeting":{"$type":"string","$value":"Hi"}},"feature":{"enabled":{"$type":"boolean","$value":true}}}}}}"##,
        );
        assert_eq!(import_dtcg["result"]["isError"], false);
        let import_body: Value = serde_json::from_str(
            import_dtcg["result"]["content"][0]["text"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(import_body["dry_run"], true);
        assert_eq!(import_body["wrote"], false);
        assert_eq!(import_body["matched_count"], 4);
        assert_eq!(import_body["patch"]["changed_count"], 4);
        assert_eq!(import_body["ops"][0]["op"], "set_variable_boolean");
        assert_eq!(import_body["ops"][1]["op"], "set_variable_string");
        assert_eq!(import_body["ops"][2]["op"], "set_variable_float");
        assert_eq!(import_body["ops"][3]["op"], "set_variable_color");

        let import_flat = call_json(
            &server,
            r##"{"jsonrpc":"2.0","id":205,"method":"tools/call","params":{"name":"fig_import_tokens","arguments":{"path":"demo.fig","output":"out.fig","dry_run":false,"tokens":{"surface/primary":"#445566","feature/enabled":false,"missing/token":"x"}}}}"##,
        );
        assert_eq!(import_flat["result"]["isError"], false);
        let flat_body: Value = serde_json::from_str(
            import_flat["result"]["content"][0]["text"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(flat_body["dry_run"], false);
        assert_eq!(flat_body["wrote"], true);
        assert_eq!(flat_body["matched_count"], 2);
        assert_eq!(flat_body["unmatched"].as_array().unwrap().len(), 1);

        let import_skipped = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":206,"method":"tools/call","params":{"name":"fig_import_tokens","arguments":{"path":"demo.fig","tokens":{"surface/primary":{"$type":"boolean","$value":true}}}}}"#,
        );
        assert_eq!(import_skipped["result"]["isError"], false);
        let skipped_body: Value = serde_json::from_str(
            import_skipped["result"]["content"][0]["text"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(skipped_body["matched_count"], 0);
        assert_eq!(skipped_body["skipped"].as_array().unwrap().len(), 1);

        for (id, tool_name, arguments) in [
            (
                210,
                "fig_ancestors",
                json!({ "path": "../outside.fig", "node_id": "1:2" }),
            ),
            (
                211,
                "fig_bounds",
                json!({ "path": "../outside.fig", "node_id": "1:2" }),
            ),
            (
                212,
                "fig_describe",
                json!({ "path": "../outside.fig", "node_id": "1:2" }),
            ),
            (
                213,
                "sketch_inspect",
                json!({ "path": "../outside.sketch" }),
            ),
            (
                214,
                "fig_import_tokens",
                json!({ "path": "../outside.fig", "tokens": { "surface/primary": "#000000" } }),
            ),
            (
                215,
                "fig_import_tokens",
                json!({ "path": "demo.fig", "output": "../outside.fig", "tokens": { "surface/primary": "#000000" } }),
            ),
        ] {
            let escaped = call_json(
                &server,
                &json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "method": "tools/call",
                    "params": {
                        "name": tool_name,
                        "arguments": arguments,
                    }
                })
                .to_string(),
            );
            assert_eq!(
                escaped["result"]["isError"], true,
                "{tool_name} must deny SafeRoot escape"
            );
            assert!(
                escaped["result"]["content"][0]["text"]
                    .as_str()
                    .unwrap()
                    .contains("escapes workspace root"),
                "{tool_name} should report SafeRoot escape"
            );
        }

        let _ = std::fs::remove_dir_all(&temp_base);
    }

    #[test]
    fn fig_calc_computes_deterministic_design_math() {
        let server = test_server();

        let contrast_max = call_json(
            &server,
            r##"{"jsonrpc":"2.0","id":300,"method":"tools/call","params":{"name":"fig_calc","arguments":{"operation":"contrast_ratio","foreground":"#000000","background":"#ffffff"}}}"##,
        );
        assert_eq!(contrast_max["result"]["isError"], false);
        let c_body: Value = serde_json::from_str(
            contrast_max["result"]["content"][0]["text"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        assert!((c_body["ratio"].as_f64().unwrap() - 21.0).abs() < 1e-6);
        assert_eq!(c_body["aa_normal"], true);
        assert_eq!(c_body["aaa_normal"], true);
        assert_eq!(c_body["level"], "AAA");

        let contrast_fail = call_json(
            &server,
            r##"{"jsonrpc":"2.0","id":301,"method":"tools/call","params":{"name":"fig_calc","arguments":{"operation":"contrast_ratio","foreground":"#999999","background":"#aaaaaa"}}}"##,
        );
        let cf_body: Value = serde_json::from_str(
            contrast_fail["result"]["content"][0]["text"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(cf_body["aa_normal"], false);
        assert_eq!(cf_body["aa_large"], false);
        assert_eq!(cf_body["level"], "FAIL");

        let spacing_single = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":302,"method":"tools/call","params":{"name":"fig_calc","arguments":{"operation":"spacing_check","value":18,"base":8}}}"#,
        );
        let ss_body: Value = serde_json::from_str(
            spacing_single["result"]["content"][0]["text"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(ss_body["aligned"], false);
        assert_eq!(ss_body["nearest"], 16.0);
        assert_eq!(ss_body["delta"], -2.0);

        let spacing_many = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":303,"method":"tools/call","params":{"name":"fig_calc","arguments":{"operation":"spacing_check","values":[8,16,24],"base":8}}}"#,
        );
        let sm_body: Value = serde_json::from_str(
            spacing_many["result"]["content"][0]["text"]
                .as_str()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(sm_body["all_aligned"], true);
        assert_eq!(sm_body["items"].as_array().unwrap().len(), 3);

        let px_to_rem = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":304,"method":"tools/call","params":{"name":"fig_calc","arguments":{"operation":"px_to_rem","value":24,"base_font_size":16}}}"#,
        );
        let p2r: Value =
            serde_json::from_str(px_to_rem["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(p2r["rem"], 1.5);
        assert_eq!(p2r["css"], "1.5rem");

        let rem_to_px = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":305,"method":"tools/call","params":{"name":"fig_calc","arguments":{"operation":"rem_to_px","value":1.25,"base_font_size":16}}}"#,
        );
        let r2p: Value =
            serde_json::from_str(rem_to_px["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(r2p["px"], 20.0);
        assert_eq!(r2p["css"], "20px");

        let aspect = call_json(
            &server,
            r#"{"jsonrpc":"2.0","id":306,"method":"tools/call","params":{"name":"fig_calc","arguments":{"operation":"aspect_ratio","width":1920,"height":1080,"target_width":1280}}}"#,
        );
        let ar: Value =
            serde_json::from_str(aspect["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(ar["simplified"], "16:9");
        assert_eq!(ar["ratio_width"], 16);
        assert_eq!(ar["ratio_height"], 9);
        assert_eq!(ar["orientation"], "landscape");
        assert_eq!(ar["computed_height"], 720.0);

        let bad_hex = call_json(
            &server,
            r##"{"jsonrpc":"2.0","id":307,"method":"tools/call","params":{"name":"fig_calc","arguments":{"operation":"contrast_ratio","foreground":"not-hex","background":"#ffffff"}}}"##,
        );
        assert_eq!(bad_hex["error"]["code"], -32602);
    }
}
