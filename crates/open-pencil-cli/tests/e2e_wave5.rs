#![allow(clippy::expect_used)]

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use clap::Parser as _;
use open_pencil_cli::{Cli, McpServer, run_live};
use open_pencil_core::{DocumentEngine, FigDocumentEngine, SafeRoot};
use open_pencil_lua::{LuaPluginHost, PluginError, PluginHostApi, SandboxLimits};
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

struct ScopedWorkspaceFile {
    abs_path: PathBuf,
    rel_path: String,
}

impl ScopedWorkspaceFile {
    fn write_in_target(name: &str, contents: &str) -> Self {
        let dir = repo_root().join("target").join("e2e-wave5-fixtures");
        fs::create_dir_all(&dir).expect("create target fixture dir");
        let abs_path = dir.join(name);
        fs::write(&abs_path, contents).expect("write scoped fixture");
        Self {
            abs_path,
            rel_path: format!("target/e2e-wave5-fixtures/{name}"),
        }
    }
}

impl Drop for ScopedWorkspaceFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.abs_path);
    }
}

#[test]
fn e2e_wave5_semantic_core_cli_commands() {
    let resolved_raw = run_cli(&[
        "--json",
        "variables",
        "verify/fixtures/variable-override-precedence.fig",
        "--resolve",
    ]);
    let resolved: Value = serde_json::from_str(&resolved_raw).expect("resolved variables json");
    assert!(
        !resolved["collections"]
            .as_array()
            .expect("collections")
            .is_empty()
    );
    assert!(
        !resolved["variables"]
            .as_array()
            .expect("variables")
            .is_empty()
    );

    let first_col = resolved["collections"][0]["name"]
        .as_str()
        .expect("collection name")
        .to_owned();
    let first_mode = resolved["collections"][0]["default_mode_id"]
        .as_str()
        .map(str::to_owned);
    let mut filtered_args = vec![
        "--json",
        "variables",
        "verify/fixtures/variable-override-precedence.fig",
        "--resolve",
        "--collection",
        &first_col,
    ];
    if let Some(ref mode_id) = first_mode {
        filtered_args.extend(["--mode", mode_id.as_str()]);
    }
    let filtered_raw = run_cli(&filtered_args);
    let filtered: Value = serde_json::from_str(&filtered_raw).expect("filtered resolved json");
    assert!(filtered["variables"].is_array());

    let tree_raw = run_cli(&[
        "--json",
        "tree",
        "verify/fixtures/circle-text.fig",
        "--page",
        "0",
    ]);
    let tree: Value = serde_json::from_str(&tree_raw).expect("tree json");
    let first_id = tree["nodes"][0]["id"].as_str().expect("first node id");

    let detail_raw = run_cli(&[
        "--json",
        "node",
        "verify/fixtures/circle-text.fig",
        first_id,
        "--page",
        "0",
        "--detail",
    ]);
    let detail: Value = serde_json::from_str(&detail_raw).expect("node detail json");
    assert_eq!(detail["id"], first_id);
    assert!(detail["fills"].is_array());
    assert!(detail["bound_variables"].is_array());

    let components_raw = run_cli(&["--json", "components", "verify/fixtures/slots.fig"]);
    let components: Value = serde_json::from_str(&components_raw).expect("components json");
    assert!(components.is_array());

    let bindings_raw = run_cli(&[
        "--json",
        "bindings",
        "verify/fixtures/variable-override-precedence.fig",
    ]);
    let bindings: Value = serde_json::from_str(&bindings_raw).expect("bindings json");
    assert!(bindings.is_array());

    let fonts_raw = run_cli(&["--json", "fonts", "verify/fixtures/circle-text.fig"]);
    let fonts: Value = serde_json::from_str(&fonts_raw).expect("fonts json");
    assert!(fonts.is_array());

    let specs_raw = run_cli(&["--json", "specs", "verify/fixtures/circle-text.fig"]);
    let specs: Value = serde_json::from_str(&specs_raw).expect("specs json");
    assert!(specs.is_array());

    let diff_nodes_raw = run_cli(&[
        "--json",
        "diff",
        "verify/fixtures/slots.fig",
        "verify/fixtures/circle-text.fig",
        "--page",
        "0",
        "--nodes",
    ]);
    let diff_nodes: Value = serde_json::from_str(&diff_nodes_raw).expect("diff nodes json");
    assert_eq!(diff_nodes["page_index"], 0);
    assert!(diff_nodes["added"].is_array());
    assert!(diff_nodes["removed"].is_array());
    assert!(diff_nodes["changed"].is_array());
}

#[test]
fn e2e_wave5_analyze_lint_tokens_and_export_plugins() {
    for kind in ["colors", "typography", "spacing", "clusters", "overlaps"] {
        let raw = run_cli(&[
            "--json",
            "analyze",
            "verify/fixtures/variable-override-precedence.fig",
            "--kind",
            kind,
        ]);
        let parsed: Value = serde_json::from_str(&raw).expect("analyze json");
        assert!(
            parsed.is_object(),
            "expected object for analyze kind {kind}"
        );
    }

    let list_rules_raw = run_cli(&["--json", "lint", "--list-rules"]);
    let list_rules: Value = serde_json::from_str(&list_rules_raw).expect("list-rules json");
    assert!(list_rules["rules"].is_array());
    assert!(list_rules["presets"]["strict"].is_array());

    let strict_raw = run_cli(&[
        "--json",
        "lint",
        "verify/fixtures/circle-text.fig",
        "--preset",
        "strict",
    ]);
    let strict: Value = serde_json::from_str(&strict_raw).expect("lint strict json");
    assert!(strict["pages_checked"].as_u64().unwrap_or(0) >= 1);
    assert!(strict["issues"].is_array());

    let strict_plugin_raw = run_cli(&[
        "plugin",
        "run",
        "lint",
        "check",
        "--input",
        r#"{"file":"verify/fixtures/circle-text.fig","preset":"strict"}"#,
    ]);
    let strict_plugin: Value = serde_json::from_str(&strict_plugin_raw).expect("lint plugin json");
    assert_eq!(strict_plugin["preset"], "strict");

    let fix_raw = run_cli(&["--json", "lint", "verify/fixtures/slots.fig", "--fix"]);
    let fix: Value = serde_json::from_str(&fix_raw).expect("lint fix dry-run json");
    assert!(fix["issues"].is_array());
    assert!(fix["issue_count"].is_number());
    if fix["patch"].is_object() {
        assert_eq!(fix["patch"]["dry_run"], true);
    }

    for fmt in ["dtcg", "css", "tailwind"] {
        let tok_raw = run_cli(&[
            "--json",
            "tokens",
            "verify/fixtures/variable-override-precedence.fig",
            "--format",
            fmt,
        ]);
        let tok: Value = serde_json::from_str(&tok_raw).expect("tokens json");
        assert_eq!(tok["format"], fmt);
        assert!(
            tok["variable_count"].as_u64().unwrap_or(0) > 0,
            "expected resolved tokens for format {fmt}"
        );
    }

    let mut exported_svg = None;
    for fmt in [
        "markdown",
        "spec",
        "svg",
        "jsx",
        "tailwind-jsx",
        "html",
        "vue",
        "react",
        "component-map",
    ] {
        let exp_raw = run_cli(&[
            "--json",
            "export",
            "verify/fixtures/circle-text.fig",
            "--format",
            fmt,
            "--page",
            "0",
        ]);
        let exp: Value = serde_json::from_str(&exp_raw).expect("export json");
        assert_eq!(exp["format"], fmt);
        if fmt == "component-map" {
            assert!(
                exp["output"].is_object(),
                "component-map output must be an object"
            );
            assert!(exp["output"]["components"].is_array());
        } else {
            let text = exp["output"].as_str().expect("export output string");
            assert!(!text.is_empty(), "empty export output for {fmt}");
            if fmt == "svg" {
                assert!(text.contains("<svg"), "svg format must emit <svg>");
                exported_svg = Some(text.to_owned());
            }
        }
    }

    #[cfg(feature = "render")]
    {
        let svg = exported_svg.expect("svg output captured");
        let png =
            open_pencil_core::render::render_svg_to_png(&svg, 1.0).expect("rasterize lua svg");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(png.len() > 64);
    }
    #[cfg(not(feature = "render"))]
    let _ = exported_svg;
}

#[test]
fn e2e_wave5_interchange_plugins_pen_drawio_mermaid() {
    for pen_fixture in [
        "verify/fixtures/pencil_button.pen",
        "verify/fixtures/pen-variables.pen",
    ] {
        let input = json!({ "file": pen_fixture }).to_string();
        let raw = run_cli(&[
            "--json", "plugin", "run", "pen", "inspect", "--input", &input,
        ]);
        let parsed: Value = serde_json::from_str(&raw).expect("pen json");
        assert_eq!(parsed["format"], "pen");
        assert!(parsed["node_count"].as_u64().unwrap_or(0) > 0);
    }

    let drawio_xml = r#"<mxfile host="app.diagrams.net"><diagram id="d1" name="Auth"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/><mxCell id="n1" value="Login" vertex="1" parent="1"><mxGeometry x="10" y="20" width="120" height="40" as="geometry"/></mxCell><mxCell id="e1" edge="1" source="n1" target="n1" parent="1"/></root></mxGraphModel></diagram></mxfile>"#;
    let drawio_file = ScopedWorkspaceFile::write_in_target("sample.drawio", drawio_xml);
    let drawio_file_raw = run_cli(&[
        "--json",
        "plugin",
        "run",
        "drawio",
        "inspect",
        "--input",
        &json!({ "file": drawio_file.rel_path }).to_string(),
    ]);
    let drawio_res: Value = serde_json::from_str(&drawio_file_raw).expect("drawio json");
    assert_eq!(drawio_res["format"], "drawio");
    assert_eq!(drawio_res["vertex_count"], 1);
    assert_eq!(drawio_res["edge_count"], 1);

    let mermaid_src = "flowchart LR\n  A[Start] --> B{Ready?}\n  B -->|Yes| C[Ship]";
    let mermaid_file = ScopedWorkspaceFile::write_in_target("sample.mmd", mermaid_src);
    let mermaid_file_raw = run_cli(&[
        "--json",
        "plugin",
        "run",
        "mermaid",
        "inspect",
        "--input",
        &json!({ "file": mermaid_file.rel_path }).to_string(),
    ]);
    let mermaid_res: Value = serde_json::from_str(&mermaid_file_raw).expect("mermaid json");
    assert_eq!(mermaid_res["format"], "mermaid");
    assert_eq!(mermaid_res["direction"], "LR");
    assert_eq!(mermaid_res["node_count"], 3);
    assert_eq!(mermaid_res["edge_count"], 2);
}

#[test]
fn e2e_wave5_mcp_semantic_tools_resources_and_sandbox_security() {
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

    // Security negative check: extension allowlist blocks Cargo.toml.
    let ext_err = plugins
        .eval_script(r#"return openpencil.read_text("Cargo.toml")"#, Value::Null)
        .expect_err("non-design extension must fail closed");
    assert!(
        matches!(ext_err, PluginError::Core(_)),
        "expected Core error for Cargo.toml, got: {ext_err}"
    );

    // Security negative check: SafeRoot rejects traversal outside workspace root.
    let escape_err = plugins
        .eval_script(
            r#"return openpencil.read_text("../outside.pen")"#,
            Value::Null,
        )
        .expect_err("SafeRoot traversal must fail closed");
    assert!(
        matches!(
            escape_err,
            PluginError::Core(open_pencil_core::CoreError::PathOutsideRoot(_))
        ),
        "expected PathOutsideRoot for ../outside.pen, got: {escape_err}"
    );

    // Capability negative check: eval_script only receives DocRead, never DocPatch.
    let cap_err = plugins
        .eval_script(
            r#"return openpencil.patch("verify/fixtures/slots.fig", { { op = "rename_node", node_id = "0:1", name = "X" } }, { dry_run = true })"#,
            Value::Null,
        )
        .expect_err("eval_script must reject DocPatch without capability");
    assert!(
        matches!(cap_err, PluginError::SandboxViolation(_)),
        "expected SandboxViolation for DocPatch, got: {cap_err}"
    );

    let server = McpServer::new(engine, plugins).with_safe_root(safe_root);

    let list_tools: Value = serde_json::from_str(
        &server
            .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
            .expect("tools/list"),
    )
    .expect("tools json");
    let tool_names: Vec<&str> = list_tools["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    for expected in [
        "fig_node_detail",
        "fig_page_details",
        "fig_resolved_variables",
        "fig_components",
        "fig_bindings",
        "fig_fonts",
        "fig_specs",
        "fig_diff_nodes",
        "fig_preview_patch",
    ] {
        assert!(
            tool_names.contains(&expected),
            "missing Wave 5 MCP tool {expected}"
        );
    }

    let first_tree: Value = serde_json::from_str(
        &server
            .handle_line(
                &json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": {
                        "name": "fig_tree",
                        "arguments": { "path": "verify/fixtures/circle-text.fig", "page_index": 0, "limit": 1 }
                    }
                })
                .to_string(),
            )
            .expect("fig_tree"),
    )
    .expect("fig_tree json");
    let tree_payload: Value = serde_json::from_str(
        first_tree["result"]["content"][0]["text"]
            .as_str()
            .expect("tree text"),
    )
    .expect("tree payload");
    let node_id = tree_payload["nodes"][0]["id"].as_str().expect("node id");

    for (id, tool_name, arguments) in [
        (
            3,
            "fig_node_detail",
            json!({ "path": "verify/fixtures/circle-text.fig", "node_id": node_id, "page_index": 0 }),
        ),
        (
            4,
            "fig_page_details",
            json!({ "path": "verify/fixtures/circle-text.fig", "page_index": 0, "limit": 5 }),
        ),
        (
            5,
            "fig_resolved_variables",
            json!({ "path": "verify/fixtures/variable-override-precedence.fig" }),
        ),
        (
            6,
            "fig_components",
            json!({ "path": "verify/fixtures/slots.fig" }),
        ),
        (
            7,
            "fig_bindings",
            json!({ "path": "verify/fixtures/variable-override-precedence.fig" }),
        ),
        (
            8,
            "fig_fonts",
            json!({ "path": "verify/fixtures/circle-text.fig" }),
        ),
        (
            9,
            "fig_specs",
            json!({ "path": "verify/fixtures/circle-text.fig" }),
        ),
        (
            10,
            "fig_diff_nodes",
            json!({ "before": "verify/fixtures/slots.fig", "after": "verify/fixtures/circle-text.fig", "page_index": 0 }),
        ),
        (
            11,
            "fig_preview_patch",
            json!({
                "path": "verify/fixtures/circle-text.fig",
                "ops": [{ "op": "rename_node", "node_id": node_id, "name": "Previewed" }]
            }),
        ),
    ] {
        let resp: Value = serde_json::from_str(
            &server
                .handle_line(
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "method": "tools/call",
                        "params": { "name": tool_name, "arguments": arguments }
                    })
                    .to_string(),
                )
                .expect("tool response"),
        )
        .expect("tool json");
        assert_eq!(
            resp["result"]["isError"],
            json!(false),
            "MCP tool {tool_name} failed: {resp}"
        );
    }

    for (id, suffix) in [(12, "components"), (13, "fonts"), (14, "bindings")] {
        let uri = format!("fig://doc/verify/fixtures/variable-override-precedence.fig/{suffix}");
        let resp: Value = serde_json::from_str(
            &server
                .handle_line(
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "method": "resources/read",
                        "params": { "uri": uri }
                    })
                    .to_string(),
                )
                .expect("resource read response"),
        )
        .expect("resource json");
        assert!(
            resp["result"]["contents"][0]["text"].is_string(),
            "resource {uri} missing text: {resp}"
        );
    }
}
