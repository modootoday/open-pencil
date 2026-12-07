#![allow(clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;

use clap::Parser as _;
use op_cli::{Cli, McpServer, run_live};
use op_core::{DocumentEngine, FigDocumentEngine, SafeRoot};
use op_lua::{LuaPluginHost, SandboxLimits};
use serde_json::{Value, json};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

fn run_cli(args: &[&str]) -> String {
    let root = repo_root();
    let root_str = root.to_string_lossy().into_owned();
    let plugins_dir = root.join("plugins");
    let plugins_str = plugins_dir.to_string_lossy().into_owned();
    let mut full_args = vec![
        "openpencil",
        "--root",
        &root_str,
        "--plugins-dir",
        &plugins_str,
    ];
    full_args.extend_from_slice(args);
    let cli = Cli::try_parse_from(full_args).expect("valid cli args");
    run_live(&cli)
        .expect("cli execution succeeds")
        .expect("non-mcp command returns output")
}

#[test]
fn e2e_cli_inspects_real_fig_fixtures() {
    for fixture in [
        "verify/fixtures/slots.fig",
        "verify/fixtures/variable-override-precedence.fig",
        "verify/fixtures/circle-text.fig",
    ] {
        let info_raw = run_cli(&["--json", "info", fixture]);
        let info: Value = serde_json::from_str(&info_raw).expect("valid info json");
        assert!(
            info["page_count"].as_u64().unwrap_or(0) >= 1,
            "expected at least 1 page in {fixture}"
        );

        let pages_raw = run_cli(&["--json", "pages", fixture]);
        let pages: Value = serde_json::from_str(&pages_raw).expect("valid pages json");
        assert!(!pages.as_array().expect("pages array").is_empty());

        let tree_raw = run_cli(&["--json", "tree", fixture, "--page", "0"]);
        let tree: Value = serde_json::from_str(&tree_raw).expect("valid tree json");
        let nodes = tree["nodes"].as_array().expect("nodes array");
        assert!(!nodes.is_empty(), "expected nodes in {fixture}");

        let first_id = nodes[0]["id"].as_str().expect("first node id");
        let node_raw = run_cli(&["--json", "node", fixture, first_id, "--page", "0"]);
        let node: Value = serde_json::from_str(&node_raw).expect("valid node json");
        assert_eq!(node["id"], first_id);

        let query_raw = run_cli(&["--json", "query", fixture, "*"]);
        let query: Value = serde_json::from_str(&query_raw).expect("valid query json");
        assert!(!query.as_array().expect("query array").is_empty());
    }

    let vars_raw = run_cli(&[
        "--json",
        "variables",
        "verify/fixtures/variable-override-precedence.fig",
    ]);
    let vars: Value = serde_json::from_str(&vars_raw).expect("valid variables json");
    assert!(vars["collections"].is_array());
    assert!(vars["variables"].is_array());

    let diff_raw = run_cli(&[
        "--json",
        "diff",
        "verify/fixtures/slots.fig",
        "verify/fixtures/circle-text.fig",
        "--page",
        "0",
    ]);
    let diff: Value = serde_json::from_str(&diff_raw).expect("valid diff json");
    assert_eq!(diff["page_index"], 0);
    assert!(diff["entries"].is_array());
}

#[test]
fn e2e_cli_runs_all_official_lua_plugins_against_real_fixtures() {
    let list_raw = run_cli(&["--json", "plugin", "list"]);
    let plugins: Value = serde_json::from_str(&list_raw).expect("valid plugin list json");
    let names: Vec<&str> = plugins
        .as_array()
        .expect("plugins array")
        .iter()
        .filter_map(|p| p["name"].as_str())
        .collect();
    for expected in ["analyze", "export", "hello", "lint", "tokens"] {
        assert!(names.contains(&expected), "missing plugin {expected}");
    }

    let hello_raw = run_cli(&[
        "plugin",
        "run",
        "hello",
        "summary",
        "--input",
        r#"{"note":"mvp"}"#,
    ]);
    let hello: Value = serde_json::from_str(&hello_raw).expect("hello json");
    assert_eq!(hello["plugin"], "hello");
    assert_eq!(hello["note"], "mvp");

    let lint_raw = run_cli(&[
        "plugin",
        "run",
        "lint",
        "check",
        "--input",
        r#"{"file":"verify/fixtures/slots.fig","max_depth":8}"#,
    ]);
    let lint: Value = serde_json::from_str(&lint_raw).expect("lint json");
    assert_eq!(lint["file"], "verify/fixtures/slots.fig");
    assert!(lint["issues"].is_array());

    let analyze_raw = run_cli(&[
        "plugin",
        "run",
        "analyze",
        "summary",
        "--input",
        r#"{"file":"verify/fixtures/circle-text.fig"}"#,
    ]);
    let analyze: Value = serde_json::from_str(&analyze_raw).expect("analyze json");
    assert!(analyze["node_count"].as_u64().unwrap_or(0) > 0);
    assert!(analyze["kind_counts"].is_object());

    let tokens_raw = run_cli(&[
        "plugin",
        "run",
        "tokens",
        "extract",
        "--input",
        r#"{"file":"verify/fixtures/variable-override-precedence.fig","format":"css"}"#,
    ]);
    let tokens: Value = serde_json::from_str(&tokens_raw).expect("tokens json");
    assert_eq!(tokens["format"], "css");
    assert!(
        tokens["output"]
            .as_str()
            .expect("css string")
            .contains(":root {")
    );

    let export_raw = run_cli(&[
        "plugin",
        "run",
        "export",
        "outline",
        "--input",
        r#"{"file":"verify/fixtures/circle-text.fig","format":"markdown"}"#,
    ]);
    let export: Value = serde_json::from_str(&export_raw).expect("export json");
    assert_eq!(export["format"], "markdown");
    assert!(export["node_count"].as_u64().unwrap_or(0) > 0);

    let eval_raw = run_cli(&[
        "plugin",
        "eval",
        "return { ok = io == nil and os == nil and debug == nil, x = INPUT.x }",
        "--input",
        r#"{"x":42}"#,
    ]);
    let eval: Value = serde_json::from_str(&eval_raw).expect("eval json");
    assert_eq!(eval["ok"], true);
    assert_eq!(eval["x"], 42);
}

#[test]
fn e2e_mcp_server_dispatches_core_and_plugin_tools_with_safe_root() {
    let root = repo_root();
    let safe_root = SafeRoot::new(&root).expect("safe root");
    let engine = FigDocumentEngine::new(safe_root.clone());
    let engine_arc: Arc<dyn DocumentEngine> = Arc::new(engine.clone());
    let plugins = LuaPluginHost::discover(
        &root.join("plugins"),
        engine_arc,
        safe_root.clone(),
        SandboxLimits::default(),
    )
    .expect("discover plugins");
    let server = McpServer::new(engine, plugins).with_safe_root(safe_root);

    let init: Value = serde_json::from_str(
        &server
            .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#)
            .expect("init response"),
    )
    .expect("init json");
    assert_eq!(init["result"]["serverInfo"]["name"], "open-pencil-mcp");

    assert!(
        server
            .handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
            .is_none()
    );

    let list: Value = serde_json::from_str(
        &server
            .handle_line(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
            .expect("list response"),
    )
    .expect("list json");
    let tool_names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    for expected in [
        "fig_info",
        "fig_variables",
        "plugin:hello:summary",
        "plugin:lint:check",
        "plugin:analyze:summary",
        "plugin:tokens:extract",
        "plugin:export:outline",
    ] {
        assert!(
            tool_names.contains(&expected),
            "missing MCP tool {expected}"
        );
    }

    let info_call: Value = serde_json::from_str(
        &server
            .handle_line(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 3,
                    "method": "tools/call",
                    "params": {
                        "name": "fig_info",
                        "arguments": { "path": "verify/fixtures/slots.fig" }
                    }
                })
                .to_string(),
            )
            .expect("fig_info response"),
    )
    .expect("fig_info json");
    assert_eq!(info_call["result"]["isError"], false);

    let plugin_call: Value = serde_json::from_str(
        &server
            .handle_line(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 4,
                    "method": "tools/call",
                    "params": {
                        "name": "plugin:tokens:extract",
                        "arguments": {
                            "file": "verify/fixtures/variable-override-precedence.fig",
                            "format": "dtcg"
                        }
                    }
                })
                .to_string(),
            )
            .expect("plugin call response"),
    )
    .expect("plugin call json");
    assert_eq!(plugin_call["result"]["isError"], false);

    let escape_call: Value = serde_json::from_str(
        &server
            .handle_line(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 5,
                    "method": "tools/call",
                    "params": {
                        "name": "fig_info",
                        "arguments": { "path": "../outside.fig" }
                    }
                })
                .to_string(),
            )
            .expect("escape response"),
    )
    .expect("escape json");
    assert_eq!(escape_call["result"]["isError"], true);
}
