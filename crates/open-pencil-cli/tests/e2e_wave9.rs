#![allow(clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::Parser as _;
use open_pencil_cli::{Cli, McpServer, run_live};
#[cfg(feature = "html-import")]
use open_pencil_core::DocumentEngine as _;
use open_pencil_core::{FigDocumentEngine, SafeRoot};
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

fn run_cli_in(root: &Path, args: &[&str]) -> String {
    let root_str = root.to_string_lossy().into_owned();
    let plugins_dir = repo_root().join("plugins");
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
        .map(Option::unwrap_or_default)
        .expect("cli execution succeeds")
}

struct ScopedTargetDir {
    dir: PathBuf,
}

impl ScopedTargetDir {
    fn create(name: &str) -> Self {
        let dir = repo_root().join(format!("target/e2e-wave9/{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create target workdir");
        Self { dir }
    }

    #[cfg(feature = "html-import")]
    fn write_text(&self, file_name: &str, text: &str) -> String {
        let dst = self.dir.join(file_name);
        fs::write(&dst, text).expect("write file");
        file_name.to_owned()
    }

    fn path_rel(&self, file_name: &str) -> String {
        let _ = self;
        file_name.to_owned()
    }
}

impl Drop for ScopedTargetDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn zip_contains_name(bytes: &[u8], name: &str) -> bool {
    let needle = name.as_bytes();
    bytes.windows(needle.len()).any(|win| win == needle)
}

#[test]
fn e2e_wave9_binary_cli_smoke_version_and_formats() {
    let bin = env!("CARGO_BIN_EXE_openpencil");
    let version = std::process::Command::new(bin)
        .arg("--version")
        .output()
        .expect("spawn openpencil --version");
    assert!(
        version.status.success(),
        "openpencil --version failed: status={:?} stderr={}",
        version.status,
        String::from_utf8_lossy(&version.stderr)
    );
    assert!(
        String::from_utf8_lossy(&version.stdout).contains("openpencil"),
        "unexpected --version output"
    );

    let work = ScopedTargetDir::create("bin-smoke");
    let formats = std::process::Command::new(bin)
        .args([
            "--root",
            &work.dir.to_string_lossy(),
            "--plugins-dir",
            &repo_root().join("plugins").to_string_lossy(),
            "--json",
            "formats",
        ])
        .output()
        .expect("spawn openpencil --json formats");
    assert!(
        formats.status.success(),
        "openpencil formats failed: status={:?} stderr={}",
        formats.status,
        String::from_utf8_lossy(&formats.stderr)
    );
    let parsed: Value =
        serde_json::from_slice(&formats.stdout).expect("valid JSON from openpencil formats");
    assert!(parsed.as_array().is_some_and(|items| !items.is_empty()));
}

#[test]
fn e2e_wave9_scratch_fig_mutate_undo_redo_and_pptx_export() {
    let work = ScopedTargetDir::create("scratch-lifecycle");
    let fig_rel = work.path_rel("deck.fig");

    let created: Value = serde_json::from_str(&run_cli_in(
        &work.dir,
        &["--json", "create", &fig_rel, "--page-name", "Hero Slide"],
    ))
    .expect("create json");
    assert_eq!(created["applied_count"], 1);

    let ops = json!([
        {
            "op": "create_node",
            "spec": {
                "kind": "FRAME",
                "name": "Hero Card",
                "x": 24.0,
                "y": 32.0,
                "width": 640.0,
                "height": 360.0,
                "corner_radius": 16.0,
                "fill": {"r": 0.12, "g": 0.16, "b": 0.28, "a": 1.0},
                "layout_mode": "VERTICAL",
                "item_spacing": 12.0,
                "padding": 24.0
            }
        }
    ]);
    let mutated: Value = serde_json::from_str(&run_cli_in(
        &work.dir,
        &["--json", "mutate", &fig_rel, "--ops-json", &ops.to_string()],
    ))
    .expect("mutate json");
    let frame_id = mutated["created_node_ids"][0]
        .as_str()
        .expect("created frame id")
        .to_owned();

    let ops_child = json!([
        {
            "op": "create_node",
            "spec": {
                "kind": "TEXT",
                "name": "Headline",
                "parent_id": frame_id,
                "x": 0.0,
                "y": 0.0,
                "width": 400.0,
                "height": 48.0,
                "text": "Wave 9 Ready",
                "font_size": 32.0
            }
        }
    ]);
    run_cli_in(
        &work.dir,
        &[
            "--json",
            "mutate",
            &fig_rel,
            "--ops-json",
            &ops_child.to_string(),
        ],
    );

    let tree_before: Value =
        serde_json::from_str(&run_cli_in(&work.dir, &["--json", "tree", &fig_rel]))
            .expect("tree json");
    let nodes_before = tree_before["nodes"].as_array().expect("nodes array").len();
    assert!(
        nodes_before >= 3,
        "expected CANVAS + FRAME + TEXT, got {nodes_before}"
    );

    let history: Value =
        serde_json::from_str(&run_cli_in(&work.dir, &["--json", "history", &fig_rel]))
            .expect("history json");
    assert_eq!(history.as_array().expect("history list").len(), 2);

    let undone: Value = serde_json::from_str(&run_cli_in(&work.dir, &["--json", "undo", &fig_rel]))
        .expect("undo json");
    assert_eq!(undone["action"], "undo");
    let tree_undone: Value =
        serde_json::from_str(&run_cli_in(&work.dir, &["--json", "tree", &fig_rel]))
            .expect("tree after undo");
    assert_eq!(
        tree_undone["nodes"].as_array().expect("nodes").len(),
        nodes_before - 1
    );

    let redone: Value = serde_json::from_str(&run_cli_in(&work.dir, &["--json", "redo", &fig_rel]))
        .expect("redo json");
    assert_eq!(redone["action"], "redo");
    let tree_redone: Value =
        serde_json::from_str(&run_cli_in(&work.dir, &["--json", "tree", &fig_rel]))
            .expect("tree after redo");
    assert_eq!(
        tree_redone["nodes"].as_array().expect("nodes").len(),
        nodes_before
    );

    let pptx_rel = work.path_rel("deck.pptx");
    let pptx_report: Value = serde_json::from_str(&run_cli_in(
        &work.dir,
        &[
            "--json", "export", &fig_rel, "--format", "pptx", "--output", &pptx_rel,
        ],
    ))
    .expect("export pptx json");
    assert_eq!(pptx_report["format"], "pptx");
    assert_eq!(pptx_report["written"], true);

    let pptx_bytes = fs::read(work.dir.join(&pptx_rel)).expect("read exported pptx");
    assert!(pptx_bytes.starts_with(b"PK\x03\x04"));
    assert!(zip_contains_name(&pptx_bytes, "[Content_Types].xml"));
    assert!(zip_contains_name(&pptx_bytes, "ppt/presentation.xml"));
    assert!(zip_contains_name(&pptx_bytes, "ppt/slides/slide1.xml"));
}

#[test]
fn e2e_wave9_mcp_writer_lifecycle_and_safe_root() {
    let work = ScopedTargetDir::create("mcp-writer");
    let fig_rel = work.path_rel("mcp-doc.fig");

    let safe_root = SafeRoot::new(&work.dir).expect("safe root");
    let engine = FigDocumentEngine::new(safe_root.clone());
    let plugins = LuaPluginHost::discover(
        &repo_root().join("plugins"),
        Arc::new(engine.clone()),
        safe_root.clone(),
        SandboxLimits::default(),
    )
    .expect("discover plugins");
    let server = McpServer::new(engine, plugins)
        .with_safe_root(safe_root)
        .with_tool_policy(ToolPolicy::default());

    let create_req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": "fig_create", "arguments": { "path": fig_rel, "page_name": "API" } }
    });
    let resp: Value =
        serde_json::from_str(&server.handle_line(&create_req.to_string()).expect("resp"))
            .expect("json");
    assert_ne!(resp["result"]["isError"], true);

    let mutate_req = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "fig_mutate",
            "arguments": {
                "path": fig_rel,
                "ops": [{
                    "op": "create_node",
                    "spec": { "kind": "RECTANGLE", "name": "Badge", "width": 120.0, "height": 32.0 }
                }]
            }
        }
    });
    let m_resp: Value =
        serde_json::from_str(&server.handle_line(&mutate_req.to_string()).expect("resp"))
            .expect("json");
    assert_ne!(m_resp["result"]["isError"], true);

    let history_req = json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": { "name": "fig_history", "arguments": { "path": fig_rel } }
    });
    let h_resp: Value =
        serde_json::from_str(&server.handle_line(&history_req.to_string()).expect("resp"))
            .expect("json");
    assert_ne!(h_resp["result"]["isError"], true);

    let escape_req = json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": { "name": "fig_create", "arguments": { "path": "../../escape.fig" } }
    });
    let e_resp: Value =
        serde_json::from_str(&server.handle_line(&escape_req.to_string()).expect("resp"))
            .expect("json");
    assert_eq!(e_resp["result"]["isError"], true);
}

#[cfg(feature = "layout")]
#[test]
fn e2e_wave9_taffy_layout_computes_bounds() {
    let work = ScopedTargetDir::create("layout");
    let fig_rel = work.path_rel("flex.fig");
    run_cli_in(
        &work.dir,
        &["--json", "create", &fig_rel, "--page-name", "Flex"],
    );
    let ops = json!([{
        "op": "create_node",
        "spec": {
            "kind": "FRAME",
            "name": "Row",
            "width": 400.0,
            "height": 120.0,
            "layout_mode": "HORIZONTAL",
            "item_spacing": 16.0,
            "padding": 16.0
        }
    }]);
    run_cli_in(
        &work.dir,
        &["--json", "mutate", &fig_rel, "--ops-json", &ops.to_string()],
    );

    let layout: Value =
        serde_json::from_str(&run_cli_in(&work.dir, &["--json", "layout", &fig_rel]))
            .expect("layout json");
    assert!(layout["nodes"].as_array().expect("nodes").len() >= 2);
}

#[cfg(feature = "vector")]
#[test]
fn e2e_wave9_boolean_vector_ops() {
    let work = ScopedTargetDir::create("vector");
    let out: Value = serde_json::from_str(&run_cli_in(
        &work.dir,
        &[
            "--json",
            "boolean",
            "union",
            "M 0 0 L 20 0 L 20 20 L 0 20 Z",
            "M 10 0 L 30 0 L 30 20 L 10 20 Z",
        ],
    ))
    .expect("boolean json");
    assert_eq!(out["operation"], "union");
    assert!(out["subpath_count"].as_u64().expect("subpaths") >= 1);
    assert!(!out["svg_path"].as_str().expect("svg path").is_empty());
}

#[cfg(feature = "pdf")]
#[test]
fn e2e_wave9_pdf_export() {
    let pdf_work = ScopedTargetDir::create("pdf");
    let fig_rel = pdf_work.path_rel("card.fig");
    let pdf_rel = pdf_work.path_rel("card.pdf");
    run_cli_in(&pdf_work.dir, &["--json", "create", &fig_rel]);
    let ops = json!([{
        "op": "create_node",
        "spec": {
            "kind": "RECTANGLE",
            "name": "Banner",
            "x": 0.0,
            "y": 0.0,
            "width": 320.0,
            "height": 180.0,
            "fill": {"r": 0.2, "g": 0.5, "b": 0.9, "a": 1.0}
        }
    }]);
    run_cli_in(
        &pdf_work.dir,
        &["--json", "mutate", &fig_rel, "--ops-json", &ops.to_string()],
    );
    let report: Value = serde_json::from_str(&run_cli_in(
        &pdf_work.dir,
        &[
            "--json", "export", &fig_rel, "--format", "pdf", "--output", &pdf_rel,
        ],
    ))
    .expect("pdf report");
    assert_eq!(report["written"], true);
    let bytes = fs::read(pdf_work.dir.join(&pdf_rel)).expect("read pdf");
    assert!(bytes.starts_with(b"%PDF-"));
    assert!(bytes.windows(5).any(|w| w == b"%%EOF"));
}

#[cfg(feature = "render")]
#[test]
fn e2e_wave9_pixel_diff_detects_change_and_writes_png() {
    let work = ScopedTargetDir::create("pixel-diff");
    let before_rel = work.path_rel("before.fig");
    let after_rel = work.path_rel("after.fig");
    let diff_png_rel = work.path_rel("diff.png");

    run_cli_in(&work.dir, &["--json", "create", &before_rel]);
    run_cli_in(&work.dir, &["--json", "create", &after_rel]);
    let before_ops = json!([{
        "op": "create_node",
        "spec": {
            "kind": "RECTANGLE",
            "name": "Box",
            "x": 10.0,
            "y": 10.0,
            "width": 100.0,
            "height": 100.0,
            "fill": {"r": 0.1, "g": 0.2, "b": 0.8, "a": 1.0}
        }
    }]);
    let after_ops = json!([{
        "op": "create_node",
        "spec": {
            "kind": "RECTANGLE",
            "name": "Box",
            "x": 10.0,
            "y": 10.0,
            "width": 100.0,
            "height": 100.0,
            "fill": {"r": 0.9, "g": 0.1, "b": 0.1, "a": 1.0}
        }
    }]);
    run_cli_in(
        &work.dir,
        &[
            "--json",
            "mutate",
            &before_rel,
            "--ops-json",
            &before_ops.to_string(),
        ],
    );
    run_cli_in(
        &work.dir,
        &[
            "--json",
            "mutate",
            &after_rel,
            "--ops-json",
            &after_ops.to_string(),
        ],
    );

    let report: Value = serde_json::from_str(&run_cli_in(
        &work.dir,
        &[
            "--json",
            "diff",
            "pixels",
            &before_rel,
            &after_rel,
            "--diff-png",
            &diff_png_rel,
        ],
    ))
    .expect("diff pixels json");
    assert!(report["mismatch_pixels"].as_u64().expect("mismatch") > 0);
    let png = fs::read(work.dir.join(&diff_png_rel)).expect("read diff png");
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
}

#[cfg(feature = "html-import")]
#[test]
fn e2e_wave9_html_import_round_trips_through_fig_writer() {
    let work = ScopedTargetDir::create("html-import");
    let html_rel = work.write_text(
        "card.html",
        r#"<html><body><div id="card" style="width: 320px; height: 180px; background: #1e293b; border-radius: 12px;"><p style="font-size: 18px; color: #ffffff;">Hello OpenPencil</p></div></body></html>"#,
    );
    let out_rel = work.path_rel("imported.fig");

    let report: Value = serde_json::from_str(&run_cli_in(
        &work.dir,
        &[
            "--json",
            "import",
            "html",
            &html_rel,
            &out_rel,
            "--page-name",
            "Imported Web",
        ],
    ))
    .expect("import html json");
    assert!(report["created_nodes"].as_u64().expect("created") >= 1);

    let safe_root = SafeRoot::new(&work.dir).expect("safe root");
    let engine = FigDocumentEngine::new(safe_root);
    let info = engine
        .info(&work.dir.join(&out_rel))
        .expect("inspect imported fig");
    assert_eq!(info.page_count, 1);
    assert_eq!(info.pages[0].name, "Imported Web");
}

#[cfg(feature = "studio")]
#[test]
fn e2e_wave9_studio_renders_created_fig_headless() {
    let work = ScopedTargetDir::create("studio-headless");
    let fig_rel = work.path_rel("studio.fig");
    run_cli_in(
        &work.dir,
        &["--json", "create", &fig_rel, "--page-name", "Canvas"],
    );
    let ops = json!([{
        "op": "create_node",
        "spec": {
            "kind": "FRAME",
            "name": "Artboard",
            "x": 20.0,
            "y": 20.0,
            "width": 240.0,
            "height": 160.0,
            "fill": {"r": 0.25, "g": 0.45, "b": 0.85, "a": 1.0}
        }
    }]);
    run_cli_in(
        &work.dir,
        &["--json", "mutate", &fig_rel, "--ops-json", &ops.to_string()],
    );

    let (state, _ui) =
        open_pencil_cli::studio::prepare_studio(Some(&work.dir.join(&fig_rel)), &work.dir)
            .expect("prepare studio state");
    let frame = open_pencil_cli::studio::render_studio_offscreen_rgba(&state, 640, 400)
        .expect("offscreen studio render");
    assert_eq!(frame.len(), 640 * 400 * 4);
    assert!(frame.as_chunks::<4>().0.iter().any(|px| px[3] > 0));
}
