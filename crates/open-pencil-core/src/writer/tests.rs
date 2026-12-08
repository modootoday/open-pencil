use std::path::{Path, PathBuf};

use open_pencil_fig::Document;

use crate::contract::{
    CoreError, CreateNodeSpec, DocumentEngine, MutationReport, NodeDetail, PageTree, StructuralOp,
};
use crate::fig_engine::FigDocumentEngine;
use crate::oplog::{list_oplog_entries, redo_fig_oplog, undo_fig_oplog};
use crate::patch::{PatchOp, RgbaColor};
use crate::safe_root::SafeRoot;
use crate::writer::{create_blank_fig, mutate_fig_file};

type TestResult = Result<(), Box<dyn std::error::Error>>;

struct Workspace {
    dir: PathBuf,
    root: SafeRoot,
    engine: FigDocumentEngine,
}

impl Workspace {
    fn new(name: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let dir =
            std::env::temp_dir().join(format!("open-pencil-writer-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        let root = SafeRoot::new(&dir)?;
        let engine = FigDocumentEngine::new(root.clone());
        Ok(Self { dir, root, engine })
    }

    fn mutate(
        &self,
        path: &str,
        ops: &[StructuralOp],
        oplog: bool,
    ) -> Result<MutationReport, CoreError> {
        mutate_fig_file(&self.root, Path::new(path), ops, oplog)
    }

    fn tree(&self, path: &str) -> Result<PageTree, CoreError> {
        self.engine.tree(Path::new(path), 0, None)
    }

    fn detail(&self, path: &str, id: &str) -> Result<NodeDetail, CoreError> {
        self.engine.node_detail(Path::new(path), 0, id)
    }

    fn bytes(&self, path: &str) -> Result<Vec<u8>, std::io::Error> {
        std::fs::read(self.dir.join(path))
    }

    fn id_of(&self, path: &str, name: &str) -> Result<String, Box<dyn std::error::Error>> {
        self.tree(path)?
            .nodes
            .into_iter()
            .find(|node| node.name == name)
            .map(|node| node.id)
            .ok_or_else(|| format!("no node named `{name}`").into())
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn spec(kind: &str, name: &str) -> CreateNodeSpec {
    CreateNodeSpec {
        kind: kind.to_owned(),
        name: name.to_owned(),
        ..CreateNodeSpec::default()
    }
}

fn create(spec: CreateNodeSpec) -> StructuralOp {
    StructuralOp::CreateNode { spec }
}

fn red() -> RgbaColor {
    RgbaColor {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    }
}

fn names(ws: &Workspace, path: &str) -> Result<Vec<String>, CoreError> {
    Ok(ws.tree(path)?.nodes.into_iter().map(|n| n.name).collect())
}

fn order_of(all: &[String], wanted: &[&str]) -> Vec<String> {
    all.iter()
        .filter(|name| wanted.contains(&name.as_str()))
        .cloned()
        .collect()
}

#[test]
fn creates_blank_document_readable_by_reader_and_engine() -> TestResult {
    let ws = Workspace::new("blank")?;
    let report = create_blank_fig(&ws.root, Path::new("scratch/new.fig"), None)?;
    assert_eq!(report.created_node_ids, vec!["0:0", "0:1"]);
    assert!(report.output_bytes > 0);

    let bytes = ws.bytes("scratch/new.fig")?;
    assert_eq!(bytes.len(), report.output_bytes);
    let document = Document::open(&bytes)?;
    assert_eq!(document.index.pages.len(), 1);

    let pages = ws.engine.pages(Path::new("scratch/new.fig"))?;
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].name, "Page 1");
    let info = ws.engine.info(Path::new("scratch/new.fig"))?;
    assert_eq!(info.page_count, 1);
    assert_eq!(info.variable_count, 0);

    create_blank_fig(&ws.root, Path::new("named.fig"), Some("Landing"))?;
    assert_eq!(ws.engine.pages(Path::new("named.fig"))?[0].name, "Landing");
    Ok(())
}

#[test]
fn blank_creation_is_fail_closed() -> TestResult {
    let ws = Workspace::new("blank-guard")?;
    create_blank_fig(&ws.root, Path::new("a.fig"), None)?;
    assert!(matches!(
        create_blank_fig(&ws.root, Path::new("a.fig"), None),
        Err(CoreError::Io(err)) if err.kind() == std::io::ErrorKind::AlreadyExists
    ));
    assert!(matches!(
        create_blank_fig(&ws.root, Path::new("../escape.fig"), None),
        Err(CoreError::PathOutsideRoot(_))
    ));
    assert!(matches!(
        create_blank_fig(&ws.root, Path::new("a.txt"), None),
        Err(CoreError::InvalidPatch(_))
    ));
    for bad in ["", "   ", "tab\there"] {
        assert!(matches!(
            create_blank_fig(&ws.root, Path::new("b.fig"), Some(bad)),
            Err(CoreError::InvalidPatch(_))
        ));
    }
    assert!(!ws.dir.join("b.fig").exists());
    assert!(
        !ws.dir
            .parent()
            .is_some_and(|p| p.join("escape.fig").exists())
    );
    Ok(())
}

#[test]
fn creates_every_supported_node_kind_with_properties() -> TestResult {
    let ws = Workspace::new("create")?;
    create_blank_fig(&ws.root, Path::new("doc.fig"), None)?;

    let mut frame = spec("FRAME", "Card");
    frame.x = Some(10.0);
    frame.y = Some(20.0);
    frame.width = Some(300.0);
    frame.height = Some(200.0);
    frame.corner_radius = Some(8.0);
    frame.fill = Some(red());
    frame.layout_mode = Some("vertical".to_owned());
    frame.item_spacing = Some(12.0);
    frame.padding = Some(16.0);
    let report = ws.mutate("doc.fig", &[create(frame)], false)?;
    assert_eq!(report.created_node_ids.len(), 1);
    assert_eq!(report.op_id, None);
    let frame_id = report.created_node_ids[0].clone();

    let detail = ws.detail("doc.fig", &frame_id)?;
    assert_eq!(detail.name, "Card");
    assert_eq!(detail.kind, "FRAME");
    assert!(detail.visible);
    assert!((detail.opacity - 1.0).abs() < 1e-6);
    let bounds = detail.bounds.ok_or("frame bounds")?;
    assert_eq!((bounds.x, bounds.y), (10.0, 20.0));
    assert_eq!((bounds.width, bounds.height), (300.0, 200.0));
    assert_eq!(detail.corner_radius, Some(8.0));
    assert_eq!(detail.fills.len(), 1);
    assert_eq!(detail.fills[0].color, Some(red()));
    let layout = detail.layout.ok_or("auto layout")?;
    assert_eq!(layout.mode.to_ascii_uppercase(), "VERTICAL");
    assert_eq!(layout.item_spacing, 12.0);
    assert_eq!(layout.padding_left, 16.0);
    assert_eq!(layout.padding_top, 16.0);
    assert_eq!(layout.padding_right, 16.0);
    assert_eq!(layout.padding_bottom, 16.0);

    let mut text = spec("TEXT", "Title");
    text.parent_id = Some(frame_id.clone());
    text.text = Some("Hello".to_owned());
    text.font_size = Some(20.0);
    let mut rect = spec("RECTANGLE", "Box");
    rect.parent_id = Some(frame_id.clone());
    rect.corner_radius = Some(4.0);
    let rounded = spec("ROUNDED_RECTANGLE", "Pill");
    let mut ellipse = spec("ellipse", "Dot");
    ellipse.width = Some(24.0);
    ellipse.height = Some(24.0);
    let section = spec("SECTION", "Group A");
    let component = spec("COMPONENT", "Button");
    let symbol = spec("SYMBOL", "");
    let report = ws.mutate(
        "doc.fig",
        &[
            create(text),
            create(rect),
            create(rounded),
            create(ellipse),
            create(section),
            create(component),
            create(symbol),
        ],
        false,
    )?;
    assert_eq!(report.applied_count, 7);
    let unique: std::collections::BTreeSet<_> = report.created_node_ids.iter().collect();
    assert_eq!(unique.len(), 7);
    assert!(!report.created_node_ids.contains(&frame_id));

    let tree = ws.tree("doc.fig")?;
    let kind_of = |name: &str| {
        tree.nodes
            .iter()
            .find(|n| n.name == name)
            .map(|n| n.kind.clone())
    };
    assert_eq!(kind_of("Title").as_deref(), Some("TEXT"));
    assert_eq!(kind_of("Box").as_deref(), Some("RECTANGLE"));
    assert_eq!(kind_of("Pill").as_deref(), Some("ROUNDED_RECTANGLE"));
    assert_eq!(kind_of("Dot").as_deref(), Some("ELLIPSE"));
    assert_eq!(kind_of("Group A").as_deref(), Some("SECTION"));
    assert_eq!(kind_of("Button").as_deref(), Some("SYMBOL"));
    assert_eq!(kind_of("Component").as_deref(), Some("SYMBOL"));

    let title = ws.detail("doc.fig", &ws.id_of("doc.fig", "Title")?)?;
    let text_style = title.text.ok_or("text style")?;
    assert_eq!(text_style.characters, "Hello");
    assert_eq!(text_style.font_size, Some(20.0));
    assert_eq!(text_style.font_family.as_deref(), Some("Inter"));
    assert!(title.fills[0].color.is_some());

    let box_detail = ws.detail("doc.fig", &ws.id_of("doc.fig", "Box")?)?;
    assert_eq!(box_detail.corner_radius, Some(4.0));
    assert_eq!(box_detail.depth, tree_depth(&tree, "Title"));

    let details = ws.engine.page_details(Path::new("doc.fig"), 0, None)?;
    assert!(details.iter().any(|d| d.name == "Card"));
    assert!(details.iter().any(|d| d.name == "Dot"));
    assert_eq!(
        ws.engine
            .find(Path::new("doc.fig"), "button", Some(0))?
            .len(),
        1
    );
    Ok(())
}

fn tree_depth(tree: &PageTree, name: &str) -> usize {
    tree.nodes
        .iter()
        .find(|n| n.name == name)
        .map_or(usize::MAX, |n| n.depth)
}

#[test]
fn rejects_invalid_create_specs() -> TestResult {
    let ws = Workspace::new("create-invalid")?;
    create_blank_fig(&ws.root, Path::new("doc.fig"), None)?;
    let before = ws.bytes("doc.fig")?;

    let mut bad_text = spec("RECTANGLE", "R");
    bad_text.text = Some("nope".to_owned());
    let mut negative = spec("FRAME", "F");
    negative.width = Some(-1.0);
    let mut nan = spec("FRAME", "F");
    nan.x = Some(f64::NAN);
    let mut bad_fill = spec("FRAME", "F");
    bad_fill.fill = Some(RgbaColor { r: 2.0, ..red() });
    let mut bad_layout = spec("FRAME", "F");
    bad_layout.layout_mode = Some("DIAGONAL".to_owned());
    let mut leaf_layout = spec("RECTANGLE", "R");
    leaf_layout.padding = Some(4.0);
    let mut round_text = spec("TEXT", "T");
    round_text.corner_radius = Some(2.0);
    let mut zero_font = spec("TEXT", "T");
    zero_font.font_size = Some(0.0);
    let mut missing_parent = spec("FRAME", "F");
    missing_parent.parent_id = Some("9:9".to_owned());
    let mut garbage_parent = spec("FRAME", "F");
    garbage_parent.parent_id = Some("not-a-guid".to_owned());

    for bad in [
        spec("TRIANGLE", "X"),
        bad_text,
        negative,
        nan,
        bad_fill,
        bad_layout,
        leaf_layout,
        round_text,
        zero_font,
        missing_parent,
        garbage_parent,
    ] {
        assert!(ws.mutate("doc.fig", &[create(bad)], false).is_err());
    }
    assert!(matches!(
        ws.mutate("doc.fig", &[], false),
        Err(CoreError::InvalidPatch(_))
    ));

    // A leaf cannot be a parent, and pages only live under the document.
    let leaf = ws.mutate("doc.fig", &[create(spec("RECTANGLE", "Leaf"))], false)?;
    let mut under_leaf = spec("FRAME", "Child");
    under_leaf.parent_id = Some(leaf.created_node_ids[0].clone());
    assert!(matches!(
        ws.mutate("doc.fig", &[create(under_leaf)], false),
        Err(CoreError::InvalidPatch(_))
    ));
    // Failed batches leave the file untouched.
    let after_leaf = ws.bytes("doc.fig")?;
    let mixed = ws.mutate(
        "doc.fig",
        &[create(spec("FRAME", "Ok")), create(spec("BOGUS", "Bad"))],
        false,
    );
    assert!(mixed.is_err());
    assert_eq!(ws.bytes("doc.fig")?, after_leaf);
    assert_ne!(before, after_leaf);
    Ok(())
}

#[test]
fn clones_subtrees_with_fresh_identity() -> TestResult {
    let ws = Workspace::new("clone")?;
    create_blank_fig(&ws.root, Path::new("doc.fig"), None)?;
    let frame = ws.mutate("doc.fig", &[create(spec("FRAME", "Card"))], false)?;
    let frame_id = frame.created_node_ids[0].clone();
    let mut text = spec("TEXT", "Label");
    text.parent_id = Some(frame_id.clone());
    text.text = Some("Hi".to_owned());
    let mut rect = spec("RECTANGLE", "Box");
    rect.parent_id = Some(frame_id.clone());
    ws.mutate("doc.fig", &[create(text), create(rect)], false)?;

    let report = ws.mutate(
        "doc.fig",
        &[StructuralOp::CloneNode {
            node_id: frame_id.clone(),
            new_name: Some("Card Copy".to_owned()),
            parent_id: None,
        }],
        false,
    )?;
    assert_eq!(report.created_node_ids.len(), 3);
    assert!(!report.created_node_ids.contains(&frame_id));

    let tree = ws.tree("doc.fig")?;
    let count = |name: &str| tree.nodes.iter().filter(|n| n.name == name).count();
    assert_eq!((count("Card"), count("Card Copy")), (1, 1));
    assert_eq!((count("Label"), count("Box")), (2, 2));
    let copy = tree
        .nodes
        .iter()
        .find(|n| n.name == "Card Copy")
        .ok_or("copy missing")?;
    assert_eq!(copy.child_count, 2);
    assert_eq!(copy.id, report.created_node_ids[0]);
    let ids: std::collections::BTreeSet<_> = tree.nodes.iter().map(|n| &n.id).collect();
    assert_eq!(ids.len(), tree.nodes.len());

    let copied_children: Vec<_> = tree
        .nodes
        .iter()
        .filter(|n| report.created_node_ids[1..].contains(&n.id))
        .collect();
    assert_eq!(copied_children.len(), 2);
    assert!(copied_children.iter().all(|n| n.depth == copy.depth + 1));
    let label_id = copied_children
        .iter()
        .find(|n| n.name == "Label")
        .ok_or("label clone")?;
    let detail = ws.detail("doc.fig", &label_id.id)?;
    assert_eq!(detail.text.ok_or("text")?.characters, "Hi");

    // Clone into another parent keeps the original name.
    let nested = ws.mutate(
        "doc.fig",
        &[StructuralOp::CloneNode {
            node_id: report.created_node_ids[2].clone(),
            new_name: None,
            parent_id: Some(frame_id),
        }],
        false,
    )?;
    assert_eq!(nested.created_node_ids.len(), 1);
    assert_eq!(
        names(&ws, "doc.fig")?
            .iter()
            .filter(|n| *n == "Box")
            .count(),
        3
    );
    assert!(
        ws.mutate(
            "doc.fig",
            &[StructuralOp::CloneNode {
                node_id: "77:77".to_owned(),
                new_name: None,
                parent_id: None,
            }],
            false
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn reparents_with_deterministic_positions_and_rejects_cycles() -> TestResult {
    let ws = Workspace::new("reparent")?;
    create_blank_fig(&ws.root, Path::new("doc.fig"), None)?;
    let report = ws.mutate(
        "doc.fig",
        &[
            create(spec("FRAME", "Outer")),
            create(spec("RECTANGLE", "A")),
            create(spec("RECTANGLE", "B")),
            create(spec("RECTANGLE", "C")),
        ],
        false,
    )?;
    let [outer, a, b, c] = &report.created_node_ids[..] else {
        return Err("expected four ids".into());
    };
    assert_eq!(
        order_of(&names(&ws, "doc.fig")?, &["A", "B", "C"]),
        ["A", "B", "C"]
    );

    // Move C to the front of the page.
    let page = "0:1".to_owned();
    ws.mutate(
        "doc.fig",
        &[StructuralOp::ReparentNode {
            node_id: c.clone(),
            new_parent_id: page.clone(),
            position: Some(0),
        }],
        false,
    )?;
    assert_eq!(
        order_of(&names(&ws, "doc.fig")?, &["A", "B", "C"]),
        ["C", "A", "B"]
    );

    // Move A and B under Outer, B before A; identity is preserved.
    for (node, position) in [(a, None), (b, Some(0))] {
        ws.mutate(
            "doc.fig",
            &[StructuralOp::ReparentNode {
                node_id: node.clone(),
                new_parent_id: outer.clone(),
                position,
            }],
            false,
        )?;
    }
    let tree = ws.tree("doc.fig")?;
    let outer_node = tree.nodes.iter().find(|n| &n.id == outer).ok_or("outer")?;
    assert_eq!(outer_node.child_count, 2);
    assert_eq!(order_of(&names(&ws, "doc.fig")?, &["A", "B"]), ["B", "A"]);
    let moved = tree
        .nodes
        .iter()
        .find(|n| &n.id == a)
        .ok_or("A kept its id")?;
    assert_eq!(moved.depth, outer_node.depth + 1);

    // Out-of-range positions clamp to the end.
    ws.mutate(
        "doc.fig",
        &[StructuralOp::ReparentNode {
            node_id: b.clone(),
            new_parent_id: outer.clone(),
            position: Some(99),
        }],
        false,
    )?;
    assert_eq!(order_of(&names(&ws, "doc.fig")?, &["A", "B"]), ["A", "B"]);

    // Cycles, missing nodes, invalid parents, and protected roots are rejected.
    let before = ws.bytes("doc.fig")?;
    for (node, parent) in [
        (outer.as_str(), outer.as_str()),
        (outer.as_str(), a.as_str()),
        ("9:9", outer.as_str()),
        (a.as_str(), "9:9"),
        (a.as_str(), b.as_str()),
        ("0:0", outer.as_str()),
        ("0:1", outer.as_str()),
    ] {
        let result = ws.mutate(
            "doc.fig",
            &[StructuralOp::ReparentNode {
                node_id: node.to_owned(),
                new_parent_id: parent.to_owned(),
                position: None,
            }],
            false,
        );
        assert!(result.is_err(), "reparent {node} -> {parent} must fail");
    }
    assert_eq!(ws.bytes("doc.fig")?, before);
    Ok(())
}

#[test]
fn deletes_subtrees_and_protects_the_document_root() -> TestResult {
    let ws = Workspace::new("delete")?;
    create_blank_fig(&ws.root, Path::new("doc.fig"), None)?;
    let frame = ws.mutate("doc.fig", &[create(spec("FRAME", "Card"))], false)?;
    let frame_id = frame.created_node_ids[0].clone();
    let mut child = spec("TEXT", "Label");
    child.parent_id = Some(frame_id.clone());
    let mut grandchild_parent = spec("FRAME", "Inner");
    grandchild_parent.parent_id = Some(frame_id.clone());
    ws.mutate(
        "doc.fig",
        &[create(child), create(grandchild_parent)],
        false,
    )?;
    ws.mutate("doc.fig", &[create(spec("ELLIPSE", "Keep"))], false)?;

    let report = ws.mutate(
        "doc.fig",
        &[StructuralOp::DeleteNode {
            node_id: frame_id.clone(),
        }],
        false,
    )?;
    assert_eq!(report.deleted_node_ids.len(), 3);
    assert_eq!(report.deleted_node_ids[0], frame_id);
    let remaining = names(&ws, "doc.fig")?;
    assert!(remaining.iter().any(|n| n == "Keep"));
    assert!(
        !remaining
            .iter()
            .any(|n| matches!(n.as_str(), "Card" | "Label" | "Inner"))
    );

    for bad in [frame_id.as_str(), "0:0", "bogus", "42:42"] {
        let result = ws.mutate(
            "doc.fig",
            &[StructuralOp::DeleteNode {
                node_id: bad.to_owned(),
            }],
            false,
        );
        assert!(result.is_err(), "delete {bad} must fail");
    }
    Ok(())
}

#[test]
fn patch_ops_run_alongside_structural_ops_in_order() -> TestResult {
    let ws = Workspace::new("mixed")?;
    create_blank_fig(&ws.root, Path::new("doc.fig"), None)?;
    let report = ws.mutate(
        "doc.fig",
        &[create(spec("FRAME", "Hero")), create(spec("TEXT", "Copy"))],
        false,
    )?;
    let hero = report.created_node_ids[0].clone();
    let copy = report.created_node_ids[1].clone();

    let report = ws.mutate(
        "doc.fig",
        &[
            StructuralOp::Patch {
                patch: PatchOp::RenameNode {
                    node_id: hero.clone(),
                    name: "Hero Renamed".to_owned(),
                },
            },
            StructuralOp::Patch {
                patch: PatchOp::SetText {
                    node_id: copy.clone(),
                    characters: "Patched".to_owned(),
                },
            },
            StructuralOp::ReparentNode {
                node_id: copy.clone(),
                new_parent_id: hero.clone(),
                position: None,
            },
            StructuralOp::Patch {
                patch: PatchOp::SetBounds {
                    node_id: hero.clone(),
                    x: Some(5.0),
                    y: None,
                    width: Some(640.0),
                    height: Some(480.0),
                },
            },
        ],
        false,
    )?;
    assert_eq!(report.applied_count, 4);
    let detail = ws.detail("doc.fig", &hero)?;
    assert_eq!(detail.name, "Hero Renamed");
    assert_eq!(detail.child_count, 1);
    let bounds = detail.bounds.ok_or("bounds")?;
    assert_eq!((bounds.x, bounds.width, bounds.height), (5.0, 640.0, 480.0));
    let text = ws.detail("doc.fig", &copy)?.text.ok_or("text")?;
    assert_eq!(text.characters, "Patched");

    assert!(
        ws.mutate(
            "doc.fig",
            &[StructuralOp::Patch {
                patch: PatchOp::RenameNode {
                    node_id: "55:55".to_owned(),
                    name: "x".to_owned(),
                },
            }],
            false
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn undo_redo_walk_the_full_edit_history() -> TestResult {
    let ws = Workspace::new("history")?;
    create_blank_fig(&ws.root, Path::new("doc.fig"), None)?;
    let mut states = vec![ws.bytes("doc.fig")?];

    let first = ws.mutate("doc.fig", &[create(spec("FRAME", "Card"))], true)?;
    assert_eq!(first.op_id.as_deref(), Some("op-000001"));
    states.push(ws.bytes("doc.fig")?);
    let frame_id = first.created_node_ids[0].clone();

    let mut label = spec("TEXT", "Label");
    label.parent_id = Some(frame_id.clone());
    ws.mutate("doc.fig", &[create(label)], true)?;
    states.push(ws.bytes("doc.fig")?);

    ws.mutate(
        "doc.fig",
        &[StructuralOp::CloneNode {
            node_id: frame_id.clone(),
            new_name: Some("Card Copy".to_owned()),
            parent_id: None,
        }],
        true,
    )?;
    states.push(ws.bytes("doc.fig")?);
    ws.mutate(
        "doc.fig",
        &[StructuralOp::DeleteNode {
            node_id: frame_id.clone(),
        }],
        true,
    )?;
    states.push(ws.bytes("doc.fig")?);

    let history = ws.engine.history_fig(Path::new("doc.fig"))?;
    assert_eq!(history.len(), 4);
    assert!(
        history
            .iter()
            .all(|entry| !entry.reverted && entry.action == "mutate")
    );
    assert!(history[0].summary.contains("create_node x1"));
    assert!(history[3].summary.contains("delete_node x1"));
    assert!(
        !ws.root
            .root()
            .join(".openpencil")
            .join("oplog")
            .read_dir()?
            .next()
            .is_none()
    );

    for expected in states.iter().rev().skip(1) {
        let report = ws.engine.undo_fig(Path::new("doc.fig"))?;
        assert_eq!(report.action, "undo");
        assert_eq!(&ws.bytes("doc.fig")?, expected);
        assert_eq!(report.restored_bytes, expected.len());
        Document::open(&ws.bytes("doc.fig")?)?;
    }
    assert!(matches!(
        ws.engine.undo_fig(Path::new("doc.fig")),
        Err(CoreError::NotFound(_))
    ));
    assert_eq!(names(&ws, "doc.fig")?, ["Page 1"]);
    assert!(
        list_oplog_entries(&ws.root, Path::new("doc.fig"))?
            .iter()
            .all(|e| e.reverted)
    );

    for expected in states.iter().skip(1) {
        let report = ws.engine.redo_fig(Path::new("doc.fig"))?;
        assert_eq!(report.action, "redo");
        assert_eq!(&ws.bytes("doc.fig")?, expected);
    }
    assert!(matches!(
        ws.engine.redo_fig(Path::new("doc.fig")),
        Err(CoreError::NotFound(_))
    ));
    let final_names = names(&ws, "doc.fig")?;
    assert!(final_names.iter().any(|n| n == "Card Copy"));
    assert!(!final_names.iter().any(|n| n == "Card"));

    // Mutating after an undo discards the redo branch.
    undo_fig_oplog(&ws.root, Path::new("doc.fig"))?;
    ws.mutate("doc.fig", &[create(spec("ELLIPSE", "Branch"))], true)?;
    assert!(matches!(
        redo_fig_oplog(&ws.root, Path::new("doc.fig")),
        Err(CoreError::NotFound(_))
    ));
    Ok(())
}

#[test]
fn unrecorded_mutations_block_undo_instead_of_clobbering() -> TestResult {
    let ws = Workspace::new("diverge")?;
    create_blank_fig(&ws.root, Path::new("doc.fig"), None)?;
    ws.mutate("doc.fig", &[create(spec("FRAME", "Recorded"))], true)?;
    let unrecorded = ws.mutate("doc.fig", &[create(spec("FRAME", "Silent"))], false)?;
    assert_eq!(unrecorded.op_id, None);
    let current = ws.bytes("doc.fig")?;
    assert!(matches!(
        undo_fig_oplog(&ws.root, Path::new("doc.fig")),
        Err(CoreError::InvalidPatch(_))
    ));
    assert_eq!(ws.bytes("doc.fig")?, current);
    assert_eq!(list_oplog_entries(&ws.root, Path::new("doc.fig"))?.len(), 1);
    Ok(())
}

#[test]
fn rejects_traversal_missing_files_and_oversized_documents() -> TestResult {
    let ws = Workspace::new("limits")?;
    let ops = [create(spec("FRAME", "X"))];
    assert!(matches!(
        mutate_fig_file(&ws.root, Path::new("../outside.fig"), &ops, true),
        Err(CoreError::PathOutsideRoot(_))
    ));
    assert!(matches!(
        undo_fig_oplog(&ws.root, Path::new("../outside.fig")),
        Err(CoreError::PathOutsideRoot(_))
    ));
    assert!(matches!(
        redo_fig_oplog(&ws.root, Path::new("../../outside.fig")),
        Err(CoreError::PathOutsideRoot(_))
    ));
    assert!(matches!(
        list_oplog_entries(&ws.root, Path::new("../outside.fig")),
        Err(CoreError::PathOutsideRoot(_))
    ));
    assert!(matches!(
        mutate_fig_file(&ws.root, Path::new("missing.fig"), &ops, false),
        Err(CoreError::Io(_))
    ));

    let oversized = ws.dir.join("big.fig");
    let file = std::fs::File::create(&oversized)?;
    file.set_len(crate::writer::io::MAX_FIG_BYTES + 1)?;
    drop(file);
    assert!(matches!(
        mutate_fig_file(&ws.root, Path::new("big.fig"), &ops, false),
        Err(CoreError::Fig(open_pencil_fig::Error::TooLarge))
    ));
    std::fs::write(ws.dir.join("garbage.fig"), b"definitely not a figma file")?;
    assert!(mutate_fig_file(&ws.root, Path::new("garbage.fig"), &ops, false).is_err());
    Ok(())
}

fn fixture(name: &str) -> Result<Vec<u8>, std::io::Error> {
    std::fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../verify/fixtures")
            .join(name),
    )
}

#[test]
fn real_fixtures_round_trip_create_then_delete_losslessly() -> TestResult {
    for name in [
        "circle-text.fig",
        "slots.fig",
        "variable-override-precedence.fig",
    ] {
        let ws = Workspace::new(&format!("fixture-{}", name.replace('.', "-")))?;
        let original = fixture(name)?;
        std::fs::write(ws.dir.join("doc.fig"), &original)?;
        let original_doc = Document::open(&original)?;

        let created = ws.mutate("doc.fig", &[create(spec("FRAME", "Probe"))], false)?;
        let mutated = Document::open(&ws.bytes("doc.fig")?)?;
        assert_eq!(
            mutated.index.records.len(),
            original_doc.index.records.len() + 1,
            "{name}"
        );
        assert!(ws.tree("doc.fig")?.nodes.iter().any(|n| n.name == "Probe"));

        // Untouched records survive byte for byte.
        for (idx, record) in original_doc.index.records.iter().enumerate() {
            let next = &mutated.index.records[open_pencil_fig::index::RecordId::from(idx)];
            assert_eq!(
                &original_doc.message[record.span.range()],
                &mutated.message[next.span.range()],
                "{name}: record {idx} changed"
            );
        }

        ws.mutate(
            "doc.fig",
            &[StructuralOp::DeleteNode {
                node_id: created.created_node_ids[0].clone(),
            }],
            false,
        )?;
        let restored = Document::open(&ws.bytes("doc.fig")?)?;
        assert_eq!(restored.message, original_doc.message, "{name}");
        assert_eq!(
            restored.schema.definitions.len(),
            original_doc.schema.definitions.len()
        );
    }
    Ok(())
}

#[test]
fn real_fixture_supports_clone_reparent_and_oplog() -> TestResult {
    let ws = Workspace::new("fixture-ops")?;
    std::fs::write(ws.dir.join("doc.fig"), fixture("circle-text.fig")?)?;
    let before = ws.bytes("doc.fig")?;
    let baseline = ws.tree("doc.fig")?;
    let find = |tree: &PageTree, name: &str| {
        tree.nodes
            .iter()
            .find(|n| n.name == name)
            .map(|n| (n.id.clone(), n.child_count))
    };
    let (sticker_id, sticker_children) = find(&baseline, "DomeSticker").ok_or("DomeSticker")?;
    let (group_id, _) = find(&baseline, "Group 2").ok_or("Group 2")?;
    assert_eq!(sticker_children, 2);

    let probe = ws.mutate("doc.fig", &[create(spec("FRAME", "Target"))], false)?;
    let target_id = probe.created_node_ids[0].clone();
    let report = ws.mutate(
        "doc.fig",
        &[
            StructuralOp::CloneNode {
                node_id: sticker_id.clone(),
                new_name: Some("Cloned".to_owned()),
                parent_id: None,
            },
            StructuralOp::ReparentNode {
                node_id: group_id.clone(),
                new_parent_id: target_id.clone(),
                position: None,
            },
        ],
        true,
    )?;
    assert_eq!(report.created_node_ids.len(), 5);
    Document::open(&ws.bytes("doc.fig")?)?;

    let after = ws.tree("doc.fig")?;
    assert_eq!(find(&after, "Cloned").map(|n| n.1), Some(2));
    assert_eq!(find(&after, "Target").map(|n| n.1), Some(1));
    assert_eq!(find(&after, "DomeSticker").map(|n| n.1), Some(1));
    assert_eq!(after.nodes.len(), baseline.nodes.len() + 1 + 5);
    let moved = after
        .nodes
        .iter()
        .find(|n| n.id == group_id)
        .ok_or("moved node keeps its id")?;
    let target = after
        .nodes
        .iter()
        .find(|n| n.id == target_id)
        .ok_or("target")?;
    assert_eq!(moved.depth, target.depth + 1);

    undo_fig_oplog(&ws.root, Path::new("doc.fig"))?;
    assert_ne!(ws.bytes("doc.fig")?, before);
    assert_eq!(find(&ws.tree("doc.fig")?, "Cloned"), None);
    redo_fig_oplog(&ws.root, Path::new("doc.fig"))?;
    assert_eq!(find(&ws.tree("doc.fig")?, "Cloned").map(|n| n.1), Some(2));
    Ok(())
}
