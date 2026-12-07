#![allow(clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::Parser as _;
use open_pencil_cli::{Cli, McpServer, run_live};
use open_pencil_core::{DocumentEngine, FigDocumentEngine, PatchOp, SafeRoot};
use open_pencil_lua::{LuaPluginHost, SandboxLimits};
use open_pencil_mcp::ToolPolicy;
use serde_json::{Value, json};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

fn run_cli_raw(args: &[&str]) -> Result<String, open_pencil_cli::CliError> {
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
    run_live(&cli).map(|opt| opt.expect("command output"))
}

fn run_cli(args: &[&str]) -> String {
    run_cli_raw(args).expect("cli execution succeeds")
}

struct ScopedTargetDir {
    dir: PathBuf,
    rel: String,
}

impl ScopedTargetDir {
    fn create(name: &str) -> Self {
        let rel = format!("target/e2e-wave7/{name}");
        let dir = repo_root().join(&rel);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create target workdir");
        Self { dir, rel }
    }

    fn copy_fixture(&self, fixture: &str, dest_name: &str) -> String {
        let src = repo_root().join(fixture);
        let dst = self.dir.join(dest_name);
        fs::copy(src, dst).expect("copy fixture");
        format!("{}/{dest_name}", self.rel)
    }

    fn write_text(&self, file_name: &str, text: &str) -> String {
        let dst = self.dir.join(file_name);
        fs::write(dst, text).expect("write temp file");
        format!("{}/{file_name}", self.rel)
    }
}

impl Drop for ScopedTargetDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn e2e_wave7_extended_patch_ops_and_lint_pixel_snap_fix() {
    let work = ScopedTargetDir::create("patch-and-snap");
    let work_fig = work.copy_fixture("verify/fixtures/slots.fig", "slots-work.fig");
    let out_fig = format!("{}/patched.fig", work.rel);

    let tree_raw = run_cli(&["--json", "tree", &work_fig, "--page", "0"]);
    let tree: Value = serde_json::from_str(&tree_raw).expect("tree json");
    let nodes = tree["nodes"].as_array().expect("nodes array");
    let target_node = nodes
        .iter()
        .find(|n| n["depth"].as_u64() == Some(1) && n["kind"] != "TEXT")
        .or_else(|| nodes.iter().find(|n| n["depth"].as_u64() == Some(1)))
        .expect("depth 1 node");
    let node_id = target_node["id"].as_str().expect("node id");

    // Apply fractional bounds + radius + stroke via CLI flags.
    let bounds_arg = format!("{node_id}=10.25,20.75,120.5,48.5");
    let radius_arg = format!("{node_id}=8");
    let stroke_arg = format!("{node_id}=#112233:2");
    let patched_raw = run_cli(&[
        "--json",
        "patch",
        &work_fig,
        "--output",
        &out_fig,
        "--set-bounds",
        &bounds_arg,
        "--set-radius",
        &radius_arg,
        "--set-stroke",
        &stroke_arg,
        "--write",
    ]);
    let patched: Value = serde_json::from_str(&patched_raw).expect("patch json");
    assert_eq!(patched["wrote"], true);
    assert!(patched["changed_count"].as_u64().unwrap_or(0) >= 3);

    // Run `lint --rule non-integer-bounds --fix` and verify SetBounds snap plan.
    let snap_raw = run_cli(&[
        "--json",
        "lint",
        &out_fig,
        "--page",
        "0",
        "--rule",
        "non-integer-bounds",
        "--fix",
    ]);
    let snap: Value = serde_json::from_str(&snap_raw).expect("lint snap json");
    assert!(snap["issue_count"].as_u64().unwrap_or(0) >= 1);
    assert_eq!(snap["patch"]["dry_run"], true);
    assert!(
        snap["patch"]["changes"]
            .as_array()
            .expect("patch changes")
            .iter()
            .any(|c| c["node_id"] == node_id),
        "expected SetBounds fix for fractional node {node_id}"
    );

    // Verify PatchOp JSON variants parse and execute in core engine cleanly.
    let var_fig = work.copy_fixture(
        "verify/fixtures/variable-override-precedence.fig",
        "vars-work.fig",
    );
    let safe_root = SafeRoot::new(&repo_root()).expect("safe root");
    let engine = FigDocumentEngine::new(safe_root);
    let vars = engine
        .variables(Path::new(&repo_root().join(&var_fig)))
        .expect("vars");
    if let Some(bool_var) = vars.variables.iter().find(|v| v.value_type == "BOOLEAN") {
        let report = engine
            .patch_file(
                Path::new(&var_fig),
                None,
                &[PatchOp::SetVariableBoolean {
                    node_id: bool_var.id.clone(),
                    value: false,
                }],
                true,
            )
            .expect("SetVariableBoolean dry run");
        assert_eq!(report.changed_count, 1);
    }
}

#[test]
fn e2e_wave7_sketch_inspection_diff_workflows_tool_and_libraries() {
    let formats_raw = run_cli(&["--json", "formats"]);
    let formats: Value = serde_json::from_str(&formats_raw).expect("formats json");
    assert!(
        formats
            .as_array()
            .expect("formats array")
            .iter()
            .any(|f| f["id"] == "sketch"),
        "expected sketch in formats list"
    );

    // Direct sketch inspection + info/pages/tree automatic extension dispatch.
    let sketch_raw = run_cli(&["--json", "sketch", "verify/fixtures/minimal.sketch"]);
    let sketch: Value = serde_json::from_str(&sketch_raw).expect("sketch json");
    assert_eq!(sketch["app_version"], "99.1");
    assert_eq!(sketch["page_count"], 1);
    assert_eq!(sketch["symbol_count"], 1);
    assert_eq!(sketch["text_styles"][0]["name"], "Heading/H1");
    assert_eq!(sketch["colors"][0]["name"], "brand/primary");

    let sketch_info_raw = run_cli(&["--json", "info", "verify/fixtures/minimal.sketch"]);
    let sketch_info: Value = serde_json::from_str(&sketch_info_raw).expect("sketch info json");
    assert_eq!(sketch_info["page_count"], 1);

    let sketch_pages_raw = run_cli(&["--json", "pages", "verify/fixtures/minimal.sketch"]);
    let sketch_pages: Value = serde_json::from_str(&sketch_pages_raw).expect("sketch pages json");
    assert_eq!(sketch_pages[0]["name"], "Components");

    let sketch_tree_raw = run_cli(&[
        "--json",
        "tree",
        "verify/fixtures/minimal.sketch",
        "--page",
        "0",
    ]);
    let sketch_tree: Value = serde_json::from_str(&sketch_tree_raw).expect("sketch tree json");
    assert_eq!(sketch_tree["nodes"].as_array().expect("nodes").len(), 2);

    // Diff create / show / apply / jsx workflows.
    let work = ScopedTargetDir::create("diff-lib-tokens");
    let before = work.copy_fixture("verify/fixtures/slots.fig", "before.fig");
    let after = work.copy_fixture("verify/fixtures/slots.fig", "after.fig");
    let tree_raw = run_cli(&["--json", "tree", &before, "--page", "0"]);
    let tree: Value = serde_json::from_str(&tree_raw).expect("tree json");
    let node_id = tree["nodes"][0]["id"].as_str().expect("first node id");
    let rename_arg = format!("{node_id}=Wave7Renamed");
    run_cli(&[
        "--json",
        "patch",
        &after,
        "--rename",
        &rename_arg,
        "--write",
    ]);

    let patch_file = format!("{}/wave7.patch.json", work.rel);
    let diff_create_raw = run_cli(&[
        "--json",
        "diff",
        "create",
        "--before",
        &before,
        "--after",
        &after,
        "--output",
        &patch_file,
    ]);
    let diff_create: Value = serde_json::from_str(&diff_create_raw).expect("diff create json");
    assert!(diff_create["op_count"].as_u64().unwrap_or(0) >= 1);

    let diff_show_raw = run_cli(&["--json", "diff", "show", &patch_file]);
    let diff_show: Value = serde_json::from_str(&diff_show_raw).expect("diff show json");
    assert_eq!(diff_show["ops"][0]["node_id"], node_id);

    let applied_out = format!("{}/applied.fig", work.rel);
    let diff_apply_raw = run_cli(&[
        "--json",
        "diff",
        "apply",
        &patch_file,
        &before,
        "--output",
        &applied_out,
        "--write",
    ]);
    let diff_apply: Value = serde_json::from_str(&diff_apply_raw).expect("diff apply json");
    assert_eq!(diff_apply["wrote"], true);

    let diff_jsx_raw = run_cli(&[
        "--json", "diff", "jsx", "--before", &before, "--after", &after,
    ]);
    let diff_jsx: Value = serde_json::from_str(&diff_jsx_raw).expect("diff jsx json");
    assert!(diff_jsx["lines"].is_array());

    // CLI tool { list, describe, call }.
    let tool_list_raw = run_cli(&["--json", "tool", "list"]);
    let tool_list: Value = serde_json::from_str(&tool_list_raw).expect("tool list json");
    assert!(
        tool_list
            .as_array()
            .expect("tools array")
            .iter()
            .any(|t| t["name"] == "fig_calc")
    );

    let tool_desc_raw = run_cli(&["--json", "tool", "describe", "fig_calc"]);
    let tool_desc: Value = serde_json::from_str(&tool_desc_raw).expect("tool describe json");
    assert_eq!(tool_desc["name"], "fig_calc");

    let calc_raw = run_cli(&[
        "--json",
        "tool",
        "call",
        "fig_calc",
        "--args",
        r##"{"operation":"contrast_ratio","foreground":"#000000","background":"#ffffff"}"##,
    ]);
    let calc: Value = serde_json::from_str(&calc_raw).expect("fig_calc result json");
    let calc_payload: Value = serde_json::from_str(
        calc["content"][0]["text"]
            .as_str()
            .expect("calc payload text"),
    )
    .expect("calc inner json");
    assert_eq!(calc_payload["aaa_normal"], true);

    // Libraries publish & list.
    let lib_out = format!("{}/slots.library.json", work.rel);
    let lib_pub_raw = run_cli(&[
        "--json",
        "libraries",
        "publish",
        "verify/fixtures/slots.fig",
        "--output",
        &lib_out,
    ]);
    let lib_pub: Value = serde_json::from_str(&lib_pub_raw).expect("libraries publish json");
    assert_eq!(lib_pub["catalog"]["schema_version"], 1);

    let lib_list_raw = run_cli(&["--json", "libraries", "list", &work.rel]);
    let lib_list: Value = serde_json::from_str(&lib_list_raw).expect("libraries list json");
    assert_eq!(lib_list.as_array().expect("lib list").len(), 1);

    // Tokens import.
    let var_copy = work.copy_fixture(
        "verify/fixtures/variable-override-precedence.fig",
        "vars-import.fig",
    );
    let vars_raw = run_cli(&["--json", "variables", &var_copy]);
    let vars: Value = serde_json::from_str(&vars_raw).expect("vars json");
    let first_str = vars["variables"]
        .as_array()
        .expect("variables")
        .iter()
        .find(|v| {
            v["value_type"] == "STRING" || v["value_type"] == "FLOAT" || v["value_type"] == "COLOR"
        })
        .expect("at least one patchable variable");
    let vname = first_str["name"].as_str().expect("var name");
    let sample_val = match first_str["value_type"].as_str().expect("type") {
        "COLOR" => json!("#123456"),
        "FLOAT" => json!(16),
        _ => json!("wave7"),
    };
    let tokens_json = work.write_text("tokens.json", &json!({ vname: sample_val }).to_string());
    let tok_import_raw = run_cli(&[
        "--json",
        "tokens",
        "import",
        &tokens_json,
        &var_copy,
        "--write",
    ]);
    let tok_import: Value = serde_json::from_str(&tok_import_raw).expect("tokens import json");
    assert!(tok_import["op_count"].as_u64().unwrap_or(0) >= 1);
    assert_eq!(tok_import["patch"]["wrote"], true);

    // SafeRoot traversal denial across sketch/libraries.
    assert!(run_cli_raw(&["--json", "sketch", "../outside.sketch"]).is_err());
    assert!(run_cli_raw(&["--json", "libraries", "list", "../"]).is_err());
}

#[test]
fn e2e_wave7_plugins_19_rules_storybook_drawio_mermaid_and_security() {
    // 19 lint rules + presets + a11y/design-system.
    let rules_raw = run_cli(&["--json", "lint", "--list-rules"]);
    let rules_json: Value = serde_json::from_str(&rules_raw).expect("rules json");
    let rule_ids: Vec<&str> = rules_json["rules"]
        .as_array()
        .expect("rules array")
        .iter()
        .filter_map(|r| r["id"].as_str())
        .collect();
    assert_eq!(rule_ids.len(), 19, "expected 19 lint rules: {rule_ids:?}");
    for expected in [
        "color-contrast",
        "min-text-size",
        "touch-target-size",
        "consistent-spacing",
        "consistent-radius",
        "no-empty-frames",
        "no-groups",
        "no-hidden-layers",
        "prefer-auto-layout",
        "text-style-required",
        "effect-style-required",
        "no-detached-instances",
    ] {
        assert!(rule_ids.contains(&expected), "missing rule {expected}");
    }

    for preset in ["recommended", "strict", "a11y", "design-system"] {
        let lint_raw = run_cli(&[
            "--json",
            "lint",
            "verify/fixtures/slots.fig",
            "--preset",
            preset,
        ]);
        let lint: Value = serde_json::from_str(&lint_raw).expect("lint preset json");
        assert!(lint["issues"].is_array());
    }

    // Export storybook + component-map markdown inventory.
    let storybook_raw = run_cli(&[
        "--json",
        "export",
        "verify/fixtures/slots.fig",
        "--format",
        "storybook",
        "--page",
        "0",
    ]);
    let storybook: Value = serde_json::from_str(&storybook_raw).expect("storybook json");
    assert_eq!(storybook["format"], "storybook");
    assert!(
        storybook["output"]
            .as_str()
            .expect("storybook string")
            .contains("Meta")
    );

    let cmap_raw = run_cli(&[
        "plugin",
        "run",
        "export",
        "outline",
        "--input",
        r#"{"file":"verify/fixtures/slots.fig","format":"component-map","inventory_format":"markdown"}"#,
    ]);
    let cmap: Value = serde_json::from_str(&cmap_raw).expect("cmap json");
    assert!(
        cmap["output"]
            .as_str()
            .expect("component-map markdown")
            .contains("# Component Map")
    );

    // Drawio and Mermaid .fig export commands.
    let drawio_raw = run_cli(&[
        "plugin",
        "run",
        "drawio",
        "export",
        "--input",
        r#"{"file":"verify/fixtures/circle-text.fig","page":0}"#,
    ]);
    let drawio: Value = serde_json::from_str(&drawio_raw).expect("drawio export json");
    assert!(
        drawio["output"]
            .as_str()
            .expect("drawio xml")
            .contains("<mxfile")
    );

    let mermaid_raw = run_cli(&[
        "plugin",
        "run",
        "mermaid",
        "export",
        "--input",
        r#"{"file":"verify/fixtures/circle-text.fig","page":0}"#,
    ]);
    let mermaid: Value = serde_json::from_str(&mermaid_raw).expect("mermaid export json");
    assert!(
        mermaid["output"]
            .as_str()
            .expect("mermaid mmd")
            .contains("flowchart")
    );

    // Lua sandbox check: `op` legacy global MUST be nil, `openpencil` active.
    let eval_raw = run_cli(&[
        "--json",
        "plugin",
        "eval",
        r#"return { op_is_nil = (op == nil), openpencil_formats = #openpencil.formats(), sketch = openpencil.sketch_inspect("verify/fixtures/minimal.sketch").symbol_count }"#,
    ]);
    let eval: Value = serde_json::from_str(&eval_raw).expect("eval json");
    assert_eq!(eval["op_is_nil"], true);
    assert_eq!(eval["openpencil_formats"], 2);
    assert_eq!(eval["sketch"], 1);
}

#[test]
fn e2e_wave7_mcp_config_tool_policy_and_new_tools() {
    let cfg_stdio_raw = run_cli(&["mcp", "config"]);
    let cfg_stdio: Value = serde_json::from_str(&cfg_stdio_raw).expect("mcp config stdio json");
    assert_eq!(
        cfg_stdio["mcpServers"]["openpencil"]["command"],
        "openpencil"
    );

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

    let mut disabled = std::collections::HashSet::new();
    disabled.insert("fig_calc".to_owned());
    let policy = ToolPolicy {
        disabled_tools: disabled,
        allow_eval: false,
    };
    let server = McpServer::new(engine, plugins)
        .with_safe_root(safe_root)
        .with_tool_policy(policy);

    let list_raw = server
        .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#)
        .expect("tools/list");
    let list_json: Value = serde_json::from_str(&list_raw).expect("list json");
    let names: Vec<&str> = list_json["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert!(!names.contains(&"fig_calc"));
    assert!(names.contains(&"fig_ancestors"));
    assert!(names.contains(&"fig_bounds"));
    assert!(names.contains(&"fig_describe"));
    assert!(names.contains(&"fig_import_tokens"));
    assert!(names.contains(&"sketch_inspect"));

    let denied_call_raw = server
        .handle_line(
            &json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "name": "fig_calc",
                    "arguments": { "operation": "px_to_rem", "px": 16.0 }
                }
            })
            .to_string(),
        )
        .expect("denied call");
    let denied_call: Value = serde_json::from_str(&denied_call_raw).expect("denied json");
    assert!(denied_call.get("error").is_some() || denied_call["result"]["isError"] == json!(true));

    // Exercise fig_ancestors, fig_bounds, fig_describe, sketch_inspect on real fixtures.
    let tree_raw = run_cli(&[
        "--json",
        "tree",
        "verify/fixtures/circle-text.fig",
        "--page",
        "0",
    ]);
    let tree: Value = serde_json::from_str(&tree_raw).expect("tree json");
    let node_id = tree["nodes"][1]["id"]
        .as_str()
        .or_else(|| tree["nodes"][0]["id"].as_str())
        .expect("node id");

    for (id, name, args) in [
        (
            3,
            "fig_ancestors",
            json!({ "path": "verify/fixtures/circle-text.fig", "node_id": node_id, "page_index": 0 }),
        ),
        (
            4,
            "fig_bounds",
            json!({ "path": "verify/fixtures/circle-text.fig", "node_id": node_id, "page_index": 0 }),
        ),
        (
            5,
            "fig_describe",
            json!({ "path": "verify/fixtures/circle-text.fig", "node_id": node_id, "page_index": 0 }),
        ),
        (
            6,
            "sketch_inspect",
            json!({ "path": "verify/fixtures/minimal.sketch" }),
        ),
    ] {
        let resp_raw = server
            .handle_line(
                &json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "method": "tools/call",
                    "params": { "name": name, "arguments": args }
                })
                .to_string(),
            )
            .expect("tool call");
        let resp: Value = serde_json::from_str(&resp_raw).expect("tool json");
        assert_eq!(resp["result"]["isError"], json!(false), "{name}: {resp}");
    }
}
