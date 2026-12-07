pub mod protocol;

use op_core::DocumentEngine;
use op_lua::PluginHostApi;
use protocol::{JsonRpcRequest, JsonRpcResponse};
use serde_json::json;

pub struct McpServer<D: DocumentEngine, P: PluginHostApi> {
    engine: D,
    plugins: P,
}

impl<D: DocumentEngine, P: PluginHostApi> McpServer<D, P> {
    #[must_use]
    pub const fn new(engine: D, plugins: P) -> Self {
        Self { engine, plugins }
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
    pub fn handle_line(&self, line: &str) -> Option<String> {
        let req: JsonRpcRequest = match serde_json::from_str(line) {
            Ok(parsed) => parsed,
            Err(err) => {
                let resp = JsonRpcResponse::err(
                    serde_json::Value::Null,
                    -32700,
                    format!("parse error: {err}"),
                );
                return serde_json::to_string(&resp).ok();
            }
        };

        let id = req.id?;

        let response = match req.method.as_str() {
            "ping" => JsonRpcResponse::ok(id, json!({})),
            "initialize" => JsonRpcResponse::ok(
                id,
                json!({
                    "protocolVersion": "2025-03-26",
                    "serverInfo": {
                        "name": "open-pencil-mcp",
                        "version": env!("CARGO_PKG_VERSION"),
                    },
                    "capabilities": {
                        "tools": {}
                    }
                }),
            ),
            other => JsonRpcResponse::err(id, -32601, format!("method not implemented: {other}")),
        };
        serde_json::to_string(&response).ok()
    }
}

#[cfg(test)]
mod tests {
    use op_core::MockDocumentEngine;
    use op_lua::MockPluginHost;

    use super::*;

    #[test]
    fn handles_ping_and_initialize() {
        let server = McpServer::new(MockDocumentEngine, MockPluginHost);
        let ping_raw = server
            .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#)
            .unwrap();
        let ping: serde_json::Value = serde_json::from_str(&ping_raw).unwrap();
        assert_eq!(ping["id"], 1);
        assert_eq!(ping["result"], json!({}));

        let init_raw = server
            .handle_line(r#"{"jsonrpc":"2.0","id":2,"method":"initialize"}"#)
            .unwrap();
        let init: serde_json::Value = serde_json::from_str(&init_raw).unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "open-pencil-mcp");
        assert_eq!(server.engine().formats().len(), 1);
        assert_eq!(server.plugins().list_plugins().len(), 1);
    }
}
