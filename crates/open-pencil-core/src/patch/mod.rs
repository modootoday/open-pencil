mod container;
mod kiwi_wire;
mod scanner;

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use open_pencil_fig::kiwi::Schema;
use serde::{Deserialize, Serialize};

use crate::contract::CoreError;
use crate::safe_root::SafeRoot;

/// Normalized RGBA color channel values in `0.0..=1.0`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RgbaColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl RgbaColor {
    /// Parses `#RRGGBB` or `#RRGGBBAA` hex color strings into normalized `[0.0, 1.0]` channels.
    pub fn from_hex(hex: &str) -> Result<Self, CoreError> {
        let stripped = hex.strip_prefix('#').unwrap_or(hex);
        let parse_byte = |slice: &str| -> Result<f32, CoreError> {
            let val = u8::from_str_radix(slice, 16)
                .map_err(|_| CoreError::InvalidPatch(format!("invalid hex color `{hex}`")))?;
            Ok(f32::from(val) / 255.0)
        };
        match stripped.len() {
            6 => Ok(Self {
                r: parse_byte(&stripped[0..2])?,
                g: parse_byte(&stripped[2..4])?,
                b: parse_byte(&stripped[4..6])?,
                a: 1.0,
            }),
            8 => Ok(Self {
                r: parse_byte(&stripped[0..2])?,
                g: parse_byte(&stripped[2..4])?,
                b: parse_byte(&stripped[4..6])?,
                a: parse_byte(&stripped[6..8])?,
            }),
            _ => Err(CoreError::InvalidPatch(format!(
                "invalid hex color `{hex}` (expected #RRGGBB or #RRGGBBAA)"
            ))),
        }
    }
}

/// A lossless incremental patch operation targeting a single `.fig` record by canonical GUID.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum PatchOp {
    RenameNode {
        node_id: String,
        name: String,
    },
    SetText {
        node_id: String,
        characters: String,
    },
    SetVisible {
        node_id: String,
        visible: bool,
    },
    SetOpacity {
        node_id: String,
        opacity: f32,
    },
    SetSolidFill {
        node_id: String,
        color: RgbaColor,
    },
    SetVariableString {
        node_id: String,
        value: String,
    },
    SetVariableFloat {
        node_id: String,
        value: f32,
    },
    SetVariableColor {
        node_id: String,
        color: RgbaColor,
    },
    SetBounds {
        node_id: String,
        x: Option<f32>,
        y: Option<f32>,
        width: Option<f32>,
        height: Option<f32>,
    },
    SetCornerRadius {
        node_id: String,
        radius: f32,
    },
    SetStroke {
        node_id: String,
        color: RgbaColor,
        weight: Option<f32>,
    },
    SetAutoLayout {
        node_id: String,
        item_spacing: Option<f32>,
        padding_top: Option<f32>,
        padding_right: Option<f32>,
        padding_bottom: Option<f32>,
        padding_left: Option<f32>,
    },
    SetTextStyle {
        node_id: String,
        font_size: Option<f32>,
        line_height: Option<f32>,
        letter_spacing: Option<f32>,
    },
    SetVariableBoolean {
        node_id: String,
        value: bool,
    },
}

impl PatchOp {
    /// Returns the target record GUID string (`session:local`).
    #[must_use]
    pub fn node_id(&self) -> &str {
        match self {
            Self::RenameNode { node_id, .. }
            | Self::SetText { node_id, .. }
            | Self::SetVisible { node_id, .. }
            | Self::SetOpacity { node_id, .. }
            | Self::SetSolidFill { node_id, .. }
            | Self::SetVariableString { node_id, .. }
            | Self::SetVariableFloat { node_id, .. }
            | Self::SetVariableColor { node_id, .. }
            | Self::SetBounds { node_id, .. }
            | Self::SetCornerRadius { node_id, .. }
            | Self::SetStroke { node_id, .. }
            | Self::SetAutoLayout { node_id, .. }
            | Self::SetTextStyle { node_id, .. }
            | Self::SetVariableBoolean { node_id, .. } => node_id,
        }
    }
}

/// Summary of one modified field applied to a record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatchRecordChange {
    pub node_id: String,
    pub field: String,
}

/// Summary returned by `.fig` incremental patch operations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatchReport {
    pub input_path: String,
    pub output_path: String,
    pub dry_run: bool,
    pub wrote: bool,
    pub input_bytes: usize,
    pub output_bytes: usize,
    pub changed_count: usize,
    pub changes: Vec<PatchRecordChange>,
}

/// Applies incremental record patches to in-memory `.fig` bytes without full re-serialization.
pub fn patch_fig_bytes(
    bytes: &[u8],
    ops: &[PatchOp],
) -> Result<(Vec<u8>, Vec<PatchRecordChange>), CoreError> {
    if ops.is_empty() {
        return Err(CoreError::InvalidPatch(
            "at least one patch operation is required".to_owned(),
        ));
    }

    let canvas = open_pencil_fig::container::read_canvas(bytes)?;
    let schema = Schema::parse(&canvas.schema)
        .map_err(|_| CoreError::Fig(open_pencil_fig::Error::Schema("a valid schema")))?;

    let (fig_container, raw_canvas) = container::extract_canvas_bytes(bytes)?;
    let canvas_meta = container::inspect_canvas_chunks(&raw_canvas)?;

    let (patched_message, changes) = scanner::apply_ops_to_message(&schema, &canvas.message, ops)?;
    let rebuilt_canvas = container::rebuild_canvas_bytes(&canvas_meta, &patched_message)?;
    let patched_archive = container::repackage_container(&fig_container, &rebuilt_canvas)?;

    // Verify patched archive decodes cleanly before returning.
    open_pencil_fig::Document::open(&patched_archive)?;

    Ok((patched_archive, changes))
}

/// Patches a `.fig` file under `safe_root` and optionally writes atomically via a sibling temp file.
pub fn patch_fig_file(
    safe_root: &SafeRoot,
    input: &Path,
    output: Option<&Path>,
    ops: &[PatchOp],
    dry_run: bool,
) -> Result<PatchReport, CoreError> {
    let resolved_in = safe_root.resolve(input)?;
    let resolved_out = match output {
        Some(out_path) => safe_root.resolve(out_path)?,
        None => resolved_in.clone(),
    };

    let original_bytes = std::fs::read(&resolved_in)?;
    let (patched_bytes, changes) = patch_fig_bytes(&original_bytes, ops)?;

    let mut wrote = false;
    if !dry_run {
        atomic_write_file(&resolved_out, &patched_bytes)?;
        wrote = true;
    }

    Ok(PatchReport {
        input_path: resolved_in.display().to_string(),
        output_path: resolved_out.display().to_string(),
        dry_run,
        wrote,
        input_bytes: original_bytes.len(),
        output_bytes: patched_bytes.len(),
        changed_count: changes.len(),
        changes,
    })
}

fn atomic_write_file(target: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let pid = std::process::id();
    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("patched.fig");
    let tmp_path = target.with_file_name(format!(".{file_name}.{pid}.{nonce}.tmp"));

    if let Err(err) = std::fs::write(&tmp_path, bytes) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(CoreError::Io(err));
    }

    if let Err(err) = std::fs::rename(&tmp_path, target) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(CoreError::Io(err));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use open_pencil_fig::Document;

    use super::*;

    fn fixture_bytes(name: &str) -> Vec<u8> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../verify/fixtures")
            .join(name);
        std::fs::read(path).expect("fixture readable")
    }

    #[test]
    fn patches_circle_text_fixture_losslessly_and_round_trips() {
        let original = fixture_bytes("circle-text.fig");
        let orig_doc = Document::open(&original).expect("open original");
        let orig_exp = orig_doc.expand_page(0).expect("page 0");
        let orig_props = orig_doc.properties(&orig_exp).expect("props");

        let mut target_text_id = None;
        let mut target_frame_id = None;
        for occ in orig_exp.occurrences.keys() {
            let fields = orig_props.of(occ).expect("occ fields");
            let rec_idx = orig_exp.occurrences[occ].record;
            let guid = open_pencil_fig::index::guid_string(orig_doc.index.records[rec_idx].guid);
            if fields
                .text_data()
                .and_then(|td| td.characters.as_deref())
                .is_some()
                && target_text_id.is_none()
            {
                target_text_id = Some(guid);
            } else if fields.name().is_some() && target_frame_id.is_none() {
                target_frame_id = Some(guid);
            }
        }
        let text_id = target_text_id.expect("fixture has a text node");
        let frame_id = target_frame_id.expect("fixture has a named node");

        let ops = vec![
            PatchOp::SetText {
                node_id: text_id.clone(),
                characters: "Patched Title".to_owned(),
            },
            PatchOp::RenameNode {
                node_id: frame_id.clone(),
                name: "Patched Layer".to_owned(),
            },
            PatchOp::SetVisible {
                node_id: frame_id.clone(),
                visible: false,
            },
            PatchOp::SetOpacity {
                node_id: frame_id.clone(),
                opacity: 0.5,
            },
            PatchOp::SetSolidFill {
                node_id: frame_id.clone(),
                color: RgbaColor::from_hex("#112233cc").expect("valid hex"),
            },
        ];

        let (patched, changes) = patch_fig_bytes(&original, &ops).expect("patch succeeds");
        assert_eq!(changes.len(), 5);

        let next_doc = Document::open(&patched).expect("reopen patched");
        assert_eq!(next_doc.index.pages.len(), orig_doc.index.pages.len());
        assert_eq!(next_doc.index.records.len(), orig_doc.index.records.len());

        let next_exp = next_doc.expand_page(0).expect("next page 0");
        let next_props = next_doc.properties(&next_exp).expect("next props");

        let mut checked_text = false;
        let mut checked_frame = false;
        let mut untouched_exact_count = 0usize;

        for (idx, rec) in orig_doc.index.records.iter().enumerate() {
            let guid = open_pencil_fig::index::guid_string(rec.guid);
            let next_rec = &next_doc.index.records[open_pencil_fig::index::RecordId::from(idx)];
            if guid != text_id && guid != frame_id {
                assert_eq!(
                    &orig_doc.message[rec.span.range()],
                    &next_doc.message[next_rec.span.range()],
                    "untouched record {guid} bytes must be preserved verbatim"
                );
                untouched_exact_count += 1;
            }
        }
        assert!(untouched_exact_count > 0);

        for occ in next_exp.occurrences.keys() {
            let fields = next_props.of(occ).expect("next occ fields");
            let rec_idx = next_exp.occurrences[occ].record;
            let guid = open_pencil_fig::index::guid_string(next_doc.index.records[rec_idx].guid);
            if guid == text_id {
                assert_eq!(
                    fields.text_data().and_then(|td| td.characters.as_deref()),
                    Some("Patched Title")
                );
                checked_text = true;
            }
            if guid == frame_id {
                assert_eq!(fields.name().map(String::as_str), Some("Patched Layer"));
                assert_eq!(fields.visible(), Some(false));
                assert_eq!(fields.opacity(), Some(0.5));
                checked_frame = true;
            }
        }
        assert!(checked_text && checked_frame);
    }

    #[test]
    fn patches_variable_value_in_precedence_fixture() {
        let original = fixture_bytes("variable-override-precedence.fig");
        let doc = Document::open(&original).expect("open vars fixture");
        let (vars, _) = open_pencil_scene_graph::Variables::read(&doc).expect("read vars");
        let color_or_float = vars.variables().next().expect("at least one variable");
        let var_id = color_or_float.id.clone();

        let op = match color_or_float.ty {
            open_pencil_scene_graph::variables::VariableType::Color => PatchOp::SetVariableColor {
                node_id: var_id,
                color: RgbaColor::from_hex("#ff0000").expect("hex"),
            },
            open_pencil_scene_graph::variables::VariableType::String => {
                PatchOp::SetVariableString {
                    node_id: var_id,
                    value: "updated-token".to_owned(),
                }
            }
            _ => PatchOp::SetVariableFloat {
                node_id: var_id,
                value: 24.0,
            },
        };

        let (patched, changes) = patch_fig_bytes(&original, &[op]).expect("patch variable");
        assert_eq!(changes.len(), 1);
        let next_doc = Document::open(&patched).expect("reopen patched vars");
        let (_next_vars, _) =
            open_pencil_scene_graph::Variables::read(&next_doc).expect("reread vars");
    }

    #[test]
    fn rejects_nonexistent_node_and_path_traversal() {
        let original = fixture_bytes("slots.fig");
        let err = patch_fig_bytes(
            &original,
            &[PatchOp::RenameNode {
                node_id: "999:999999".to_owned(),
                name: "Missing".to_owned(),
            }],
        )
        .unwrap_err();
        assert!(matches!(err, CoreError::NotFound(_)));

        let temp_base = std::env::temp_dir().join("open-pencil-core-patch-escape-test");
        let _ = std::fs::remove_dir_all(&temp_base);
        std::fs::create_dir_all(&temp_base).expect("create temp");
        let safe = SafeRoot::new(&temp_base).expect("safe root");
        let escape_err = patch_fig_file(
            &safe,
            Path::new("../escape.fig"),
            None,
            &[PatchOp::RenameNode {
                node_id: "0:1".to_owned(),
                name: "Bad".to_owned(),
            }],
            true,
        )
        .unwrap_err();
        assert!(matches!(escape_err, CoreError::PathOutsideRoot(_)));
        let _ = std::fs::remove_dir_all(&temp_base);
    }
}
