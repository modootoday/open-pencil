//! Unit tests for the Wave 9 CLI subcommands, driven through [`execute_with`] against
//! `MockDocumentEngine` and `MockPluginHost` backends.

use std::path::{Path, PathBuf};

use clap::Parser as _;
use open_pencil_core::{
    CoreError, DiffReport, DocumentEngine, DocumentInfo, LayerMatch, MockDocumentEngine,
    NodeSummary, PageSummary, PageTree, VariablesSummary,
};
use open_pencil_lua::{MockPluginHost, PluginError, PluginHostApi, PluginMeta, PluginToolSpec};
use serde_json::{Value, json};

use crate::{Cli, CliError, Command, execute_with};

/// Base64 of the bytes `PK\x03\x04hello`.
const FAKE_ZIP_B64: &str = "UEsDBGhlbGxv";

fn unique_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "open-pencil-cli-wave9-{label}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn parse_in(root: &Path, args: &[&str]) -> Cli {
    let mut full = vec!["openpencil".to_owned(), "--root".to_owned()];
    full.push(root.display().to_string());
    full.extend(args.iter().map(|arg| (*arg).to_owned()));
    match Cli::try_parse_from(full) {
        Ok(cli) => cli,
        Err(err) => panic!("failed to parse {args:?}: {err}"),
    }
}

fn run_in<D: DocumentEngine, P: PluginHostApi>(
    root: &Path,
    engine: &D,
    plugins: &P,
    args: &[&str],
) -> Result<String, CliError> {
    execute_with(&parse_in(root, args), engine, plugins)
}

fn run(root: &Path, args: &[&str]) -> Result<String, CliError> {
    run_in(root, &MockDocumentEngine, &MockPluginHost, args)
}

fn json_of(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or(Value::Null)
}

#[allow(clippy::needless_pass_by_value)]
fn assert_escape<T: std::fmt::Debug>(result: Result<T, CliError>) {
    assert!(
        matches!(result, Err(CliError::Core(CoreError::PathOutsideRoot(_)))),
        "expected PathOutsideRoot, got {result:?}"
    );
}

/// Delegates required reads to the mock engine so tests can override single Wave 9 methods.
#[cfg(any(feature = "pdf", feature = "render"))]
struct PngEngine {
    diff_png_base64: Option<String>,
}

#[cfg(any(feature = "pdf", feature = "render"))]
impl DocumentEngine for PngEngine {
    fn info(&self, path: &Path) -> Result<DocumentInfo, CoreError> {
        MockDocumentEngine.info(path)
    }
    fn pages(&self, path: &Path) -> Result<Vec<PageSummary>, CoreError> {
        MockDocumentEngine.pages(path)
    }
    fn tree(&self, path: &Path, page: usize, depth: Option<usize>) -> Result<PageTree, CoreError> {
        MockDocumentEngine.tree(path, page, depth)
    }
    fn node(&self, path: &Path, page: usize, id: &str) -> Result<NodeSummary, CoreError> {
        MockDocumentEngine.node(path, page, id)
    }
    fn find(
        &self,
        path: &Path,
        query: &str,
        page: Option<usize>,
    ) -> Result<Vec<LayerMatch>, CoreError> {
        MockDocumentEngine.find(path, query, page)
    }
    fn query(
        &self,
        path: &Path,
        selector: &str,
        page: Option<usize>,
    ) -> Result<Vec<LayerMatch>, CoreError> {
        MockDocumentEngine.query(path, selector, page)
    }
    fn variables(&self, path: &Path) -> Result<VariablesSummary, CoreError> {
        MockDocumentEngine.variables(path)
    }
    fn diff_files(&self, a: &Path, b: &Path, page: usize) -> Result<DiffReport, CoreError> {
        MockDocumentEngine.diff_files(a, b, page)
    }
    fn export_pdf_bytes(&self, _: &Path, _: usize, _: f32) -> Result<Vec<u8>, CoreError> {
        Ok(b"not a pdf".to_vec())
    }
    fn diff_pixels(
        &self,
        before: &Path,
        after: &Path,
        page: usize,
        scale: f32,
        include_diff_png: bool,
    ) -> Result<open_pencil_core::PixelDiffReport, CoreError> {
        let mut report = MockDocumentEngine.diff_pixels(before, after, page, scale, false)?;
        report.mismatch_pixels = 16_000;
        report.mismatch_ratio = 0.25;
        if include_diff_png {
            report.diff_png_base64.clone_from(&self.diff_png_base64);
        }
        Ok(report)
    }
}

/// Plugin host whose `pptx:export` command returns a configurable payload.
struct PptxHost {
    result: Result<Value, String>,
}

impl PluginHostApi for PptxHost {
    fn list_plugins(&self) -> Vec<PluginMeta> {
        MockPluginHost.list_plugins()
    }
    fn list_mcp_tools(&self) -> Vec<PluginToolSpec> {
        MockPluginHost.list_mcp_tools()
    }
    fn run_command(&self, plugin: &str, command: &str, input: Value) -> Result<Value, PluginError> {
        if plugin == "export" && command == "outline" {
            return Ok(
                json!({ "output": format!("// {} export", input["format"].as_str().unwrap_or("?")) }),
            );
        }
        if plugin == "pptx" && command == "export" {
            assert_eq!(input["file"], "demo.fig");
            return self
                .result
                .clone()
                .map_err(|msg| PluginError::CommandNotFound {
                    plugin: plugin.to_owned(),
                    command: format!("{command}: {msg}"),
                });
        }
        MockPluginHost.run_command(plugin, command, input)
    }
    fn call_mcp_tool(&self, full_name: &str, args: Value) -> Result<Value, PluginError> {
        MockPluginHost.call_mcp_tool(full_name, args)
    }
    fn eval_script(&self, code: &str, input: Value) -> Result<Value, PluginError> {
        MockPluginHost.eval_script(code, input)
    }
}

#[test]
fn parses_document_lifecycle_subcommands() {
    let root = Path::new(".");
    assert!(matches!(
        parse_in(root, &["create", "new.fig", "--page-name", "Landing"]).command,
        Command::Create { ref file, page_name: Some(ref name) }
            if file == Path::new("new.fig") && name == "Landing"
    ));
    assert!(matches!(
        parse_in(root, &["create", "new.fig"]).command,
        Command::Create {
            page_name: None,
            ..
        }
    ));
    assert!(matches!(
        parse_in(root, &["mutate", "a.fig", "--ops-json", "[]", "--no-oplog"]).command,
        Command::Mutate { no_oplog: true, ref ops_json, .. } if ops_json == "[]"
    ));
    assert!(matches!(
        parse_in(root, &["mutate", "a.fig", "--ops-json", "ops.json"]).command,
        Command::Mutate {
            no_oplog: false,
            ..
        }
    ));
    assert!(matches!(
        parse_in(root, &["undo", "a.fig"]).command,
        Command::Undo { .. }
    ));
    assert!(matches!(
        parse_in(root, &["redo", "a.fig"]).command,
        Command::Redo { .. }
    ));
    assert!(matches!(
        parse_in(root, &["history", "a.fig"]).command,
        Command::History { .. }
    ));
    assert!(Cli::try_parse_from(["openpencil", "mutate", "a.fig"]).is_err());

    assert!(matches!(
        parse_in(
            root,
            &["export", "a.fig", "--format", "pdf", "--output", "o.pdf", "--page", "2"]
        )
        .command,
        Command::Export { ref format, page: 2, output: Some(ref out), .. }
            if format == "pdf" && out == Path::new("o.pdf")
    ));
    assert!(matches!(
        parse_in(root, &["export", "a.fig"]).command,
        Command::Export {
            output: None,
            page: 0,
            ..
        }
    ));
}

#[test]
fn create_reports_human_and_json_and_honors_safe_root() {
    let root = unique_dir("create");

    let human = run(
        &root,
        &["create", "scratch/new.fig", "--page-name", "Landing"],
    );
    let human = human.unwrap_or_default();
    assert!(human.contains("Applied 1 operation(s) to"));
    assert!(human.contains("new.fig"));
    assert!(human.contains("created: 0:1"));
    assert!(human.contains("op-log entry: op:mock-create"));

    let raw = run(&root, &["--json", "create", "new.fig"]).unwrap_or_default();
    let parsed = json_of(&raw);
    assert_eq!(parsed["created_node_ids"][0], "0:1");
    assert_eq!(parsed["output_bytes"], 128);

    assert_escape(run(&root, &["create", "../outside.fig"]));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn mutate_accepts_inline_json_wrappers_and_files() {
    let root = unique_dir("mutate");
    let op = r#"{"op":"delete_node","node_id":"1:2"}"#;

    let array = format!("[{op},{op}]");
    let raw = run(
        &root,
        &["--json", "mutate", "demo.fig", "--ops-json", &array],
    );
    assert_eq!(json_of(&raw.unwrap_or_default())["applied_count"], 2);

    let single = run(&root, &["--json", "mutate", "demo.fig", "--ops-json", op]);
    assert_eq!(json_of(&single.unwrap_or_default())["applied_count"], 1);

    let wrapped = format!(r#"{{"ops":[{op}]}}"#);
    let wrapped = run(&root, &["mutate", "demo.fig", "--ops-json", &wrapped]);
    let wrapped = wrapped.unwrap_or_default();
    assert!(wrapped.contains("Applied 1 operation(s)"));
    assert!(wrapped.contains("op-log entry: op:mock-mutate"));

    let created = r#"[{"op":"create_node","spec":{"kind":"FRAME","name":"Card","width":320.0}}]"#;
    std::fs::write(root.join("ops.json"), created).unwrap_or_default();
    let from_file = run(
        &root,
        &[
            "--json",
            "mutate",
            "demo.fig",
            "--ops-json",
            "ops.json",
            "--no-oplog",
        ],
    );
    assert_eq!(json_of(&from_file.unwrap_or_default())["applied_count"], 1);

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn mutate_rejects_invalid_sources_and_escapes() {
    let root = unique_dir("mutate-bad");
    let bad = |ops: &str| run(&root, &["mutate", "demo.fig", "--ops-json", ops]);

    assert!(matches!(bad("  "), Err(CliError::InvalidArgument(_))));
    assert!(matches!(bad("[]"), Err(CliError::InvalidArgument(_))));
    assert!(matches!(
        bad(r#"{"ops":[]}"#),
        Err(CliError::InvalidArgument(_))
    ));
    assert!(matches!(
        bad(r#"[{"op":"explode"}]"#),
        Err(CliError::Json(_))
    ));
    assert!(matches!(bad("[not json"), Err(CliError::Json(_))));
    assert!(matches!(bad("42"), Err(CliError::Io(_))));
    assert!(matches!(bad("missing-ops.json"), Err(CliError::Io(_))));
    assert_escape(bad("../ops.json"));

    std::fs::write(root.join("scalar.json"), "42").unwrap_or_default();
    assert!(matches!(
        bad("scalar.json"),
        Err(CliError::InvalidArgument(_))
    ));

    let ops = r#"[{"op":"delete_node","node_id":"1:2"}]"#;
    assert_escape(run(&root, &["mutate", "../demo.fig", "--ops-json", ops]));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn undo_redo_history_render_human_and_json() {
    let root = unique_dir("history");

    let undo = run(&root, &["undo", "demo.fig"]).unwrap_or_default();
    assert!(undo.starts_with("undo: restored "));
    assert!(undo.contains("op:mock-mutate (128 bytes)"));
    let redo = run(&root, &["redo", "demo.fig"]).unwrap_or_default();
    assert!(redo.starts_with("redo: restored "));
    assert!(redo.contains("(256 bytes)"));

    let undo_json = json_of(&run(&root, &["--json", "undo", "demo.fig"]).unwrap_or_default());
    assert_eq!(undo_json["action"], "undo");
    assert_eq!(undo_json["restored_bytes"], 128);
    let redo_json = json_of(&run(&root, &["--json", "redo", "demo.fig"]).unwrap_or_default());
    assert_eq!(redo_json["action"], "redo");

    let history = run(&root, &["history", "demo.fig"]).unwrap_or_default();
    assert!(history.contains("op:mock-mutate [mutate] active"));
    let history_json = json_of(&run(&root, &["--json", "history", "demo.fig"]).unwrap_or_default());
    assert_eq!(history_json[0]["id"], "op:mock-mutate");
    assert_eq!(history_json[0]["reverted"], false);

    for command in ["undo", "redo", "history"] {
        assert_escape(run(&root, &[command, "../demo.fig"]));
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn engine_not_implemented_errors_propagate() {
    struct Bare;
    impl DocumentEngine for Bare {
        fn info(&self, path: &Path) -> Result<DocumentInfo, CoreError> {
            MockDocumentEngine.info(path)
        }
        fn pages(&self, path: &Path) -> Result<Vec<PageSummary>, CoreError> {
            MockDocumentEngine.pages(path)
        }
        fn tree(&self, p: &Path, page: usize, d: Option<usize>) -> Result<PageTree, CoreError> {
            MockDocumentEngine.tree(p, page, d)
        }
        fn node(&self, p: &Path, page: usize, id: &str) -> Result<NodeSummary, CoreError> {
            MockDocumentEngine.node(p, page, id)
        }
        fn find(
            &self,
            p: &Path,
            q: &str,
            page: Option<usize>,
        ) -> Result<Vec<LayerMatch>, CoreError> {
            MockDocumentEngine.find(p, q, page)
        }
        fn query(
            &self,
            p: &Path,
            q: &str,
            page: Option<usize>,
        ) -> Result<Vec<LayerMatch>, CoreError> {
            MockDocumentEngine.query(p, q, page)
        }
        fn variables(&self, p: &Path) -> Result<VariablesSummary, CoreError> {
            MockDocumentEngine.variables(p)
        }
        fn diff_files(&self, a: &Path, b: &Path, page: usize) -> Result<DiffReport, CoreError> {
            MockDocumentEngine.diff_files(a, b, page)
        }
    }

    let root = unique_dir("bare");
    let ops = r#"[{"op":"delete_node","node_id":"1:2"}]"#;
    for args in [
        vec!["create", "new.fig"],
        vec!["mutate", "demo.fig", "--ops-json", ops],
        vec!["undo", "demo.fig"],
        vec!["redo", "demo.fig"],
        vec!["history", "demo.fig"],
    ] {
        let result = run_in(&root, &Bare, &MockPluginHost, &args);
        assert!(
            matches!(result, Err(CliError::Core(CoreError::NotImplemented(_)))),
            "{args:?}: {result:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(not(feature = "layout"))]
#[test]
fn layout_subcommand_is_absent_without_feature() {
    assert!(Cli::try_parse_from(["openpencil", "layout", "a.fig"]).is_err());
}

#[cfg(feature = "layout")]
#[test]
fn layout_prints_computed_boxes() {
    let root = unique_dir("layout");
    assert!(matches!(
        parse_in(
            &root,
            &["layout", "a.fig", "--page", "1", "--width", "800", "--height", "600"]
        )
        .command,
        Command::Layout { page: 1, width, height, .. } if (width - 800.0).abs() < f32::EPSILON
            && (height - 600.0).abs() < f32::EPSILON
    ));

    let human = run(&root, &["layout", "demo.fig"]).unwrap_or_default();
    assert!(human.starts_with("Layout for page 0 at 1440x900 (1 node(s))"));
    assert!(human.contains("1:2 \"Card\" [FRAME]"));

    let raw = run(
        &root,
        &[
            "--json", "layout", "demo.fig", "--page", "3", "--width", "800", "--height", "600",
        ],
    );
    let parsed = json_of(&raw.unwrap_or_default());
    assert_eq!(parsed["page_index"], 3);
    assert_eq!(parsed["viewport_width"], 800.0);
    assert_eq!(parsed["viewport_height"], 600.0);
    assert_eq!(parsed["nodes"][0]["width"], 320.0);

    for width in ["0", "-3", "inf", "NaN"] {
        let flag = format!("--width={width}");
        let result = run(&root, &["layout", "demo.fig", &flag]);
        assert!(
            matches!(result, Err(CliError::InvalidArgument(_))),
            "width {width}: {result:?}"
        );
    }
    assert!(matches!(
        run(&root, &["layout", "demo.fig", "--height", "0"]),
        Err(CliError::InvalidArgument(_))
    ));
    assert_escape(run(&root, &["layout", "../demo.fig"]));
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(not(feature = "vector"))]
#[test]
fn boolean_subcommand_is_absent_without_feature() {
    assert!(Cli::try_parse_from(["openpencil", "boolean", "union", "M0 0", "M1 1"]).is_err());
}

#[cfg(feature = "vector")]
#[test]
fn boolean_supports_inline_and_file_paths() {
    let root = unique_dir("boolean");
    for op in ["union", "subtract", "intersect", "exclude"] {
        let raw = run(
            &root,
            &[
                "--json",
                "boolean",
                op,
                "M0 0 L10 0 L10 10 Z",
                "M5 5 L9 5 L9 9 Z",
            ],
        );
        let parsed = json_of(&raw.unwrap_or_default());
        assert_eq!(parsed["operation"], op);
        assert_eq!(parsed["svg_path"], "M0 0 L10 0 L10 10 Z");
    }

    std::fs::write(root.join("lhs.svg"), "  M1 1 L2 2 Z\n").unwrap_or_default();
    std::fs::write(root.join("rhs.svg"), "M3 3 L4 4 Z").unwrap_or_default();
    let human = run(&root, &["boolean", "union", "@lhs.svg", "@rhs.svg"]).unwrap_or_default();
    assert!(human.starts_with("Boolean Union: 1 subpath(s)"));
    assert!(human.contains("M1 1 L2 2 Z"));

    assert!(Cli::try_parse_from(["openpencil", "boolean", "merge", "M0 0", "M1 1"]).is_err());
    assert!(matches!(
        run(&root, &["boolean", "union", "  ", "M1 1"]),
        Err(CliError::InvalidArgument(_))
    ));
    assert!(matches!(
        run(&root, &["boolean", "union", "@missing.svg", "M1 1"]),
        Err(CliError::Io(_))
    ));
    assert_escape(run(&root, &["boolean", "union", "@../lhs.svg", "M1 1"]));

    std::fs::write(root.join("huge.svg"), "M".repeat(300 * 1024)).unwrap_or_default();
    assert!(matches!(
        run(&root, &["boolean", "union", "@huge.svg", "M1 1"]),
        Err(CliError::InvalidArgument(_))
    ));
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(not(feature = "pdf"))]
#[test]
fn export_pdf_requires_feature() {
    let root = unique_dir("pdf-off");
    assert!(matches!(
        run(&root, &["export", "demo.fig", "--format", "pdf"]),
        Err(CliError::InvalidArgument(msg)) if msg.contains("`pdf` cargo feature")
    ));
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(feature = "pdf")]
#[test]
fn export_pdf_reports_metadata_or_writes_inside_root() {
    let root = unique_dir("pdf");

    let summary = run(&root, &["export", "demo.fig", "--format", "pdf"]).unwrap_or_default();
    assert!(summary.contains("Exported pdf page 0"));
    assert!(summary.contains("pass --output"));
    assert!(!root.join("demo.pdf").exists());

    let written = run(
        &root,
        &[
            "--json",
            "export",
            "demo.fig",
            "--format",
            "PDF",
            "--output",
            "out/demo.pdf",
        ],
    );
    let parsed = json_of(&written.unwrap_or_default());
    assert_eq!(parsed["format"], "pdf");
    assert_eq!(parsed["written"], true);
    assert_eq!(parsed["mime_type"], "application/pdf");
    let on_disk = std::fs::read(root.join("out").join("demo.pdf")).unwrap_or_default();
    assert!(on_disk.starts_with(b"%PDF-"));
    assert_eq!(parsed["bytes"], on_disk.len());

    assert_escape(run(
        &root,
        &[
            "export",
            "demo.fig",
            "--format",
            "pdf",
            "--output",
            "../evil.pdf",
        ],
    ));
    assert_escape(run(&root, &["export", "../demo.fig", "--format", "pdf"]));
    assert!(!root.join("..").join("evil.pdf").exists());

    let bogus = run_in(
        &root,
        &PngEngine {
            diff_png_base64: None,
        },
        &MockPluginHost,
        &[
            "export", "demo.fig", "--format", "pdf", "--output", "bad.pdf",
        ],
    );
    assert!(matches!(bogus, Err(CliError::Tool(_))));
    assert!(!root.join("bad.pdf").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn export_pptx_decodes_zip_and_writes_inside_root() {
    let root = unique_dir("pptx");
    let host = PptxHost {
        result: Ok(json!({ "zip_base64": FAKE_ZIP_B64 })),
    };

    let summary = run_in(
        &root,
        &MockDocumentEngine,
        &host,
        &["export", "demo.fig", "--format", "pptx"],
    )
    .unwrap_or_default();
    assert!(summary.contains("Exported pptx page 0"));
    assert!(summary.contains("(9 bytes"));
    assert!(summary.contains("pass --output"));

    let written = run_in(
        &root,
        &MockDocumentEngine,
        &host,
        &[
            "--json",
            "export",
            "demo.fig",
            "--format",
            "pptx",
            "--output",
            "deck/demo.pptx",
        ],
    );
    let parsed = json_of(&written.unwrap_or_default());
    assert_eq!(parsed["written"], true);
    assert_eq!(parsed["bytes"], 9);
    assert_eq!(
        std::fs::read(root.join("deck").join("demo.pptx")).unwrap_or_default(),
        b"PK\x03\x04hello"
    );

    assert_escape(run_in(
        &root,
        &MockDocumentEngine,
        &host,
        &[
            "export",
            "demo.fig",
            "--format",
            "pptx",
            "--output",
            "../deck.pptx",
        ],
    ));

    let alt_key = PptxHost {
        result: Ok(json!({ "output": FAKE_ZIP_B64 })),
    };
    assert!(
        run_in(
            &root,
            &MockDocumentEngine,
            &alt_key,
            &["export", "demo.fig", "--format", "pptx"]
        )
        .is_ok()
    );

    let missing = PptxHost {
        result: Ok(json!({ "slides": 3 })),
    };
    assert!(matches!(
        run_in(
            &root,
            &MockDocumentEngine,
            &missing,
            &["export", "demo.fig", "--format", "pptx"]
        ),
        Err(CliError::Tool(_))
    ));
    let not_zip = PptxHost {
        result: Ok(json!({ "zip_base64": "aGVsbG8=" })),
    };
    assert!(matches!(
        run_in(
            &root,
            &MockDocumentEngine,
            &not_zip,
            &["export", "demo.fig", "--format", "pptx"]
        ),
        Err(CliError::Tool(_))
    ));
    let bad_b64 = PptxHost {
        result: Ok(json!({ "zip_base64": "!!!" })),
    };
    assert!(matches!(
        run_in(
            &root,
            &MockDocumentEngine,
            &bad_b64,
            &["export", "demo.fig", "--format", "pptx"]
        ),
        Err(CliError::InvalidArgument(_))
    ));
    let failing = PptxHost {
        result: Err("missing plugin".to_owned()),
    };
    assert!(matches!(
        run_in(
            &root,
            &MockDocumentEngine,
            &failing,
            &["export", "demo.fig", "--format", "pptx"]
        ),
        Err(CliError::Plugin(_))
    ));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn export_text_formats_keep_plugin_output_and_can_write_files() {
    let root = unique_dir("text-export");
    let host = PptxHost {
        result: Ok(Value::Null),
    };
    let run = |args: &[&str]| run_in(&root, &MockDocumentEngine, &host, args);

    let printed = run(&["export", "demo.fig", "--format", "jsx"]).unwrap_or_default();
    assert!(printed.contains("// jsx export"));
    assert!(!printed.contains("Exported"));

    let written = run(&[
        "--json",
        "export",
        "demo.fig",
        "--format",
        "jsx",
        "--output",
        "out/demo.jsx",
    ]);
    let parsed = json_of(&written.unwrap_or_default());
    assert_eq!(parsed["format"], "jsx");
    assert_eq!(parsed["written"], true);
    assert_eq!(parsed["mime_type"], "text/plain");
    let on_disk = std::fs::read_to_string(root.join("out").join("demo.jsx")).unwrap_or_default();
    assert_eq!(parsed["bytes"], on_disk.len());
    assert_eq!(on_disk, "// jsx export");

    assert_escape(run(&[
        "export",
        "demo.fig",
        "--format",
        "jsx",
        "--output",
        "../evil.jsx",
    ]));
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(not(feature = "render"))]
#[test]
fn diff_pixels_subcommand_is_absent_without_feature() {
    // Without the render feature `pixels` is treated as a positional baseline path.
    let cli = Cli::try_parse_from([
        "openpencil",
        "diff",
        "pixels",
        "b.fig",
        "--diff-png",
        "o.png",
    ]);
    assert!(cli.is_err());
}

#[cfg(feature = "render")]
#[test]
fn diff_pixels_reports_summary_and_writes_png_inside_root() {
    use crate::DiffCommand;

    let root = unique_dir("diff-pixels");
    assert!(matches!(
        parse_in(
            &root,
            &[
                "diff",
                "pixels",
                "a.fig",
                "b.fig",
                "--page",
                "2",
                "--scale",
                "2.0",
                "--diff-png",
                "d.png"
            ]
        )
        .command,
        Command::Diff {
            action: Some(DiffCommand::Pixels {
                page: 2,
                diff_png: Some(_),
                ..
            }),
            ..
        }
    ));
    // The positional diff form keeps working next to the new subcommand.
    assert!(matches!(
        parse_in(&root, &["diff", "a.fig", "b.fig"]).command,
        Command::Diff { action: None, .. }
    ));

    let human = run(&root, &["diff", "pixels", "a.fig", "b.fig"]).unwrap_or_default();
    assert!(human.contains("Pixel diff (identical)"));
    assert!(human.contains("0 / 64000 px"));

    let engine = PngEngine {
        diff_png_base64: Some("iVBORw0KGgo=".to_owned()),
    };
    let raw = run_in(
        &root,
        &engine,
        &MockPluginHost,
        &[
            "--json",
            "diff",
            "pixels",
            "a.fig",
            "b.fig",
            "--scale",
            "0.5",
            "--diff-png",
            "out/d.png",
        ],
    );
    let parsed = json_of(&raw.unwrap_or_default());
    assert_eq!(parsed["mismatch_pixels"], 16_000);
    assert_eq!(parsed["mismatch_ratio"], 0.25);
    assert_eq!(parsed["scale"], 0.5);
    assert_eq!(parsed["diff_png_bytes"], 8);
    assert!(parsed.get("diff_png_base64").is_none());
    assert_eq!(
        std::fs::read(root.join("out").join("d.png")).unwrap_or_default(),
        b"\x89PNG\r\n\x1a\n"
    );

    let human_png = run_in(
        &root,
        &engine,
        &MockPluginHost,
        &["diff", "pixels", "a.fig", "b.fig", "--diff-png", "d2.png"],
    )
    .unwrap_or_default();
    assert!(human_png.contains("Pixel diff (different)"));
    assert!(human_png.contains("diff PNG:"));

    let no_png = run_in(
        &root,
        &PngEngine {
            diff_png_base64: None,
        },
        &MockPluginHost,
        &["diff", "pixels", "a.fig", "b.fig", "--diff-png", "d3.png"],
    );
    assert!(matches!(no_png, Err(CliError::Tool(_))));
    let not_png = run_in(
        &root,
        &PngEngine {
            diff_png_base64: Some("aGVsbG8=".to_owned()),
        },
        &MockPluginHost,
        &["diff", "pixels", "a.fig", "b.fig", "--diff-png", "d4.png"],
    );
    assert!(matches!(not_png, Err(CliError::Tool(_))));
    assert!(!root.join("d3.png").exists());
    assert!(!root.join("d4.png").exists());

    for scale in ["0", "0.01", "9", "inf"] {
        let result = run(
            &root,
            &["diff", "pixels", "a.fig", "b.fig", "--scale", scale],
        );
        assert!(
            matches!(result, Err(CliError::InvalidArgument(_))),
            "scale {scale}: {result:?}"
        );
    }
    assert_escape(run(&root, &["diff", "pixels", "../a.fig", "b.fig"]));
    assert_escape(run(&root, &["diff", "pixels", "a.fig", "../b.fig"]));
    assert_escape(run(
        &root,
        &[
            "diff",
            "pixels",
            "a.fig",
            "b.fig",
            "--diff-png",
            "../evil.png",
        ],
    ));
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(not(feature = "html-import"))]
#[test]
fn import_subcommand_is_absent_without_feature() {
    assert!(Cli::try_parse_from(["openpencil", "import", "html", "a.html", "o.fig"]).is_err());
}

#[cfg(feature = "html-import")]
#[test]
fn import_html_reads_inputs_inside_root() {
    use crate::ImportCommand;

    let root = unique_dir("import");
    assert!(matches!(
        parse_in(&root, &["import", "html", "page.html", "out.fig"]).command,
        Command::Import {
            action: ImportCommand::Html {
                width: 1440,
                height: 900,
                page_name: None,
                css: None,
                ..
            }
        }
    ));

    std::fs::write(root.join("page.html"), "<div>Hello</div>").unwrap_or_default();
    std::fs::write(root.join("base.css"), "body { margin: 0 }").unwrap_or_default();

    let human = run(
        &root,
        &[
            "import",
            "html",
            "page.html",
            "imports/out.fig",
            "--page-name",
            "Landing",
            "--css",
            "base.css",
            "--width",
            "800",
            "--height",
            "600",
        ],
    )
    .unwrap_or_default();
    assert!(human.contains("Imported HTML into"));
    assert!(human.contains("out.fig"));
    assert!(human.contains("page \"Landing\""));

    let raw = run(&root, &["--json", "import", "html", "page.html", "out.fig"]);
    let parsed = json_of(&raw.unwrap_or_default());
    assert_eq!(parsed["page_name"], "Imported");
    assert_eq!(parsed["created_nodes"], 1);

    for (flag, value) in [("--width", "0"), ("--height", "0"), ("--width", "99999")] {
        let result = run(
            &root,
            &["import", "html", "page.html", "out.fig", flag, value],
        );
        assert!(
            matches!(result, Err(CliError::InvalidArgument(_))),
            "{flag} {value}: {result:?}"
        );
    }
    assert!(matches!(
        run(
            &root,
            &["import", "html", "page.html", "out.fig", "--page-name", " "]
        ),
        Err(CliError::InvalidArgument(_))
    ));
    assert!(matches!(
        run(&root, &["import", "html", "missing.html", "out.fig"]),
        Err(CliError::Io(_))
    ));
    assert!(matches!(
        run(
            &root,
            &[
                "import",
                "html",
                "page.html",
                "out.fig",
                "--css",
                "missing.css"
            ]
        ),
        Err(CliError::Io(_))
    ));
    assert_escape(run(&root, &["import", "html", "../page.html", "out.fig"]));
    assert_escape(run(&root, &["import", "html", "page.html", "../out.fig"]));
    assert_escape(run(
        &root,
        &[
            "import",
            "html",
            "page.html",
            "out.fig",
            "--css",
            "../base.css",
        ],
    ));

    std::fs::write(root.join("huge.html"), vec![b'x'; 5 * 1024 * 1024]).unwrap_or_default();
    assert!(matches!(
        run(&root, &["import", "html", "huge.html", "out.fig"]),
        Err(CliError::InvalidArgument(_))
    ));
    let _ = std::fs::remove_dir_all(&root);
}
