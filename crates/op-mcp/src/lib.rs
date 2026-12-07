pub mod protocol;
pub mod tools;
pub mod transport;

use op_core::{DocumentEngine, SafeRoot};
use op_lua::PluginHostApi;
use protocol::{
    INTERNAL_ERROR, INVALID_PARAMS, INVALID_REQUEST, JsonRpcRequest, JsonRpcResponse,
    MCP_PROTOCOL_VERSION, METHOD_NOT_FOUND, PARSE_ERROR,
};
use serde_json::{Value, json};
use tools::{ToolDispatchError, all_tool_definitions, dispatch_tool_call};

pub struct McpServer<D: DocumentEngine, P: PluginHostApi> {
    engine: D,
    plugins: P,
    safe_root: Option<SafeRoot>,
}

impl<D: DocumentEngine, P: PluginHostApi> McpServer<D, P> {
    #[must_use]
    pub const fn new(engine: D, plugins: P) -> Self {
        Self {
            engine,
            plugins,
            safe_root: None,
        }
    }

    #[must_use]
    pub fn with_safe_root(mut self, safe_root: SafeRoot) -> Self {
        self.safe_root = Some(safe_root);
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
                        "tools": {}
                    }
                }),
            ),
            "tools/list" => {
                let tools = all_tool_definitions(&self.plugins);
                JsonRpcResponse::ok(id, json!({ "tools": tools }))
            }
            "tools/call" => self.handle_tools_call(id, &req.params),
            other => JsonRpcResponse::err(
                id,
                METHOD_NOT_FOUND,
                format!("method not implemented: {other}"),
            ),
        };
        serde_json::to_string(&response).ok()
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

        match dispatch_tool_call(
            &self.engine,
            &self.plugins,
            self.safe_root.as_ref(),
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

    use op_core::MockDocumentEngine;
    use op_lua::MockPluginHost;

    use super::*;

    fn test_server() -> McpServer<MockDocumentEngine, MockPluginHost> {
        McpServer::new(MockDocumentEngine, MockPluginHost)
    }

    fn call_json(server: &McpServer<MockDocumentEngine, MockPluginHost>, req: &str) -> Value {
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
        assert_eq!(init["result"]["capabilities"], json!({ "tools": {} }));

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
            "fig_find",
            "fig_query",
            "fig_variables",
            "fig_diff",
            "plugin:hello:summary",
        ] {
            assert!(names.contains(&expected), "missing tool {expected}");
        }
        assert_eq!(tools.len(), 10);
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
        let temp_base = std::env::temp_dir().join("op-mcp-safe-root-test");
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
        assert_eq!(r3["result"]["tools"].as_array().unwrap().len(), 10);
    }
}
