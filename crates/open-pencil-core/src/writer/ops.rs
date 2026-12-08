//! Structural edits (create, delete, clone, reparent) over a decoded `.fig` message.

use open_pencil_fig::kiwi::Schema;

use crate::contract::{CoreError, CreateNodeSpec, StructuralOp};
use crate::patch::RgbaColor;
use crate::writer::encode::{Value, encode_field_value, encode_value};
use crate::writer::model::{Ids, Model, NodeRecord, guid_text, parse_guid, rewrite_message};
use crate::writer::position::between;

const SUPPORTED_KINDS: &str =
    "FRAME, RECTANGLE, ROUNDED_RECTANGLE, TEXT, ELLIPSE, SECTION, COMPONENT, SYMBOL";

/// Node ids produced and removed while applying a run of structural ops.
#[derive(Debug, Default)]
pub(super) struct Outcome {
    pub(super) created: Vec<String>,
    pub(super) deleted: Vec<String>,
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::InvalidPatch(message.into())
}

fn guid_value(packed: u64) -> Value {
    Value::Fields(vec![
        ("sessionID", Value::Uint((packed >> 32) as u32)),
        ("localID", Value::Uint(packed as u32)),
    ])
}

fn parent_value(parent: u64, position: &str) -> Value {
    Value::Fields(vec![
        ("guid", guid_value(parent)),
        ("position", Value::Str(position.to_owned())),
    ])
}

fn finite(label: &str, value: f64) -> Result<f32, CoreError> {
    if !value.is_finite() {
        return Err(invalid(format!("`{label}` must be finite, got {value}")));
    }
    let narrowed = value as f32;
    if narrowed.is_finite() {
        Ok(narrowed)
    } else {
        Err(invalid(format!("`{label}` is out of range: {value}")))
    }
}

fn non_negative(label: &str, value: f64) -> Result<f32, CoreError> {
    let number = finite(label, value)?;
    if number < 0.0 {
        return Err(invalid(format!(
            "`{label}` must be non-negative, got {value}"
        )));
    }
    Ok(number)
}

fn solid_paint(color: RgbaColor) -> Result<Value, CoreError> {
    for (label, channel) in [
        ("r", color.r),
        ("g", color.g),
        ("b", color.b),
        ("a", color.a),
    ] {
        if !channel.is_finite() || !(0.0..=1.0).contains(&channel) {
            return Err(invalid(format!(
                "color channel `{label}` must be in 0.0..=1.0, got {channel}"
            )));
        }
    }
    Ok(Value::Fields(vec![
        ("type", Value::Enum("SOLID")),
        (
            "color",
            Value::Fields(vec![
                ("r", Value::Float(color.r)),
                ("g", Value::Float(color.g)),
                ("b", Value::Float(color.b)),
                ("a", Value::Float(color.a)),
            ]),
        ),
        ("opacity", Value::Float(1.0)),
        ("visible", Value::Bool(true)),
        ("blendMode", Value::Enum("NORMAL")),
    ]))
}

/// Maps user-facing kind names onto `NodeType` members.
fn canonical_kind(kind: &str) -> Result<&'static str, CoreError> {
    let normalized: String = kind
        .trim()
        .chars()
        .map(|c| {
            if c == '-' || c == ' ' {
                '_'
            } else {
                c.to_ascii_uppercase()
            }
        })
        .collect();
    Ok(match normalized.as_str() {
        "FRAME" => "FRAME",
        "RECTANGLE" | "RECT" => "RECTANGLE",
        "ROUNDED_RECTANGLE" => "ROUNDED_RECTANGLE",
        "TEXT" => "TEXT",
        "ELLIPSE" | "OVAL" => "ELLIPSE",
        "SECTION" => "SECTION",
        "COMPONENT" | "SYMBOL" => "SYMBOL",
        _ => {
            return Err(invalid(format!(
                "unsupported node kind `{kind}` (supported: {SUPPORTED_KINDS})"
            )));
        }
    })
}

fn default_name(kind: &str) -> &'static str {
    match kind {
        "FRAME" => "Frame",
        "RECTANGLE" => "Rectangle",
        "ROUNDED_RECTANGLE" => "Rounded Rectangle",
        "TEXT" => "Text",
        "ELLIPSE" => "Ellipse",
        "SECTION" => "Section",
        _ => "Component",
    }
}

fn stack_mode(mode: &str) -> Result<&'static str, CoreError> {
    match mode.trim().to_ascii_uppercase().as_str() {
        "NONE" => Ok("NONE"),
        "HORIZONTAL" => Ok("HORIZONTAL"),
        "VERTICAL" => Ok("VERTICAL"),
        "GRID" => Ok("GRID"),
        other => Err(invalid(format!(
            "unsupported layout mode `{other}` (expected NONE, HORIZONTAL, VERTICAL, or GRID)"
        ))),
    }
}

/// Applies structural ops to an in-memory message.
pub(super) struct Editor<'a> {
    schema: &'a Schema,
    ids: Ids,
    model: Model,
    next_guid: (u32, u32),
}

impl<'a> Editor<'a> {
    pub(super) fn new(schema: &'a Schema, message: &[u8]) -> Result<Self, CoreError> {
        let ids = Ids::resolve(schema)?;
        let model = Model::parse(schema, &ids, message)?;
        let next_guid = model.next_guid();
        Ok(Self {
            schema,
            ids,
            model,
            next_guid,
        })
    }

    pub(super) fn finish(self) -> Result<Vec<u8>, CoreError> {
        self.model.serialize()
    }

    pub(super) fn apply(
        &mut self,
        op: &StructuralOp,
        outcome: &mut Outcome,
    ) -> Result<(), CoreError> {
        match op {
            StructuralOp::CreateNode { spec } => {
                let id = self.create_node(spec)?;
                outcome.created.push(id);
            }
            StructuralOp::DeleteNode { node_id } => {
                outcome.deleted.extend(self.delete_node(node_id)?);
            }
            StructuralOp::CloneNode {
                node_id,
                new_name,
                parent_id,
            } => {
                outcome.created.extend(self.clone_node(
                    node_id,
                    new_name.as_deref(),
                    parent_id.as_deref(),
                )?);
            }
            StructuralOp::ReparentNode {
                node_id,
                new_parent_id,
                position,
            } => self.reparent_node(node_id, new_parent_id, *position)?,
            StructuralOp::Patch { .. } => {
                return Err(invalid("patch operations are not structural edits"));
            }
        }
        Ok(())
    }

    fn alloc_guid(&mut self) -> Result<u64, CoreError> {
        let (session, local) = self.next_guid;
        self.next_guid.1 = local
            .checked_add(1)
            .ok_or_else(|| invalid("node id space is exhausted"))?;
        Ok((u64::from(session) << 32) | u64::from(local))
    }

    fn type_name(&self, record: &NodeRecord) -> &str {
        self.ids
            .node_type_name(self.schema, record.node_type)
            .unwrap_or("")
    }

    fn live_node(&self, text: &str) -> Result<&NodeRecord, CoreError> {
        let guid = parse_guid(text)?;
        self.model
            .find(guid)
            .ok_or_else(|| CoreError::NotFound(format!("node `{text}`")))
    }

    fn check_accepts(&self, parent: &NodeRecord, child_type: &str) -> Result<(), CoreError> {
        let parent_type = self.type_name(parent);
        let accepted = if child_type == "CANVAS" {
            parent_type == "DOCUMENT"
        } else {
            matches!(
                parent_type,
                "CANVAS" | "FRAME" | "SECTION" | "SYMBOL" | "GROUP"
            )
        };
        if accepted {
            Ok(())
        } else {
            Err(invalid(format!(
                "a {parent_type} node cannot contain a {child_type} node"
            )))
        }
    }

    fn append_position(&self, parent: u64) -> Result<String, CoreError> {
        let last = self
            .model
            .children(parent)
            .last()
            .map(|record| record.position.clone());
        between(last.as_deref(), None)
    }

    fn default_page(&self) -> Result<u64, CoreError> {
        let canvas = self.ids.node_type_value(self.schema, "CANVAS");
        self.model
            .records()
            .find(|record| !record.removed && Some(record.node_type) == canvas)
            .map(|record| record.guid)
            .ok_or_else(|| invalid("document has no page to hold the new node"))
    }

    fn create_node(&mut self, spec: &CreateNodeSpec) -> Result<String, CoreError> {
        let kind = canonical_kind(&spec.kind)?;
        let is_text = kind == "TEXT";
        let is_container = matches!(kind, "FRAME" | "SYMBOL");
        let node_type = self
            .ids
            .node_type_value(self.schema, kind)
            .ok_or_else(|| invalid(format!("schema has no `{kind}` node type")))?;

        let parent_guid = match &spec.parent_id {
            Some(text) => self.live_node(text)?.guid,
            None => self.default_page()?,
        };
        let parent = self
            .model
            .find(parent_guid)
            .ok_or_else(|| CoreError::NotFound(format!("node `{}`", guid_text(parent_guid))))?;
        self.check_accepts(parent, kind)?;

        if !is_text && (spec.text.is_some() || spec.font_size.is_some()) {
            return Err(invalid("`text` and `font_size` apply only to TEXT nodes"));
        }
        if !is_container
            && (spec.layout_mode.is_some() || spec.item_spacing.is_some() || spec.padding.is_some())
        {
            return Err(invalid(
                "auto-layout settings apply only to FRAME and COMPONENT nodes",
            ));
        }
        if spec.corner_radius.is_some() && matches!(kind, "TEXT" | "ELLIPSE") {
            return Err(invalid("`corner_radius` does not apply to TEXT or ELLIPSE"));
        }

        let font_size = match spec.font_size {
            Some(size) => {
                let value = finite("font_size", size)?;
                if value <= 0.0 {
                    return Err(invalid("`font_size` must be greater than zero"));
                }
                value
            }
            None => 14.0,
        };
        let characters = spec.text.clone().unwrap_or_default();
        let (default_w, default_h) = match kind {
            "TEXT" => (
                (characters.chars().count().max(1) as f32 * font_size * 0.55).ceil(),
                (font_size * 1.25).ceil(),
            ),
            "SECTION" => (400.0, 300.0),
            _ => (100.0, 100.0),
        };
        let width = spec
            .width
            .map_or(Ok(default_w), |w| non_negative("width", w))?;
        let height = spec
            .height
            .map_or(Ok(default_h), |h| non_negative("height", h))?;
        let x = spec.x.map_or(Ok(0.0), |v| finite("x", v))?;
        let y = spec.y.map_or(Ok(0.0), |v| finite("y", v))?;

        let guid = self.alloc_guid()?;
        let position = self.append_position(parent_guid)?;
        let name = if spec.name.trim().is_empty() {
            default_name(kind).to_owned()
        } else {
            spec.name.clone()
        };

        let mut fields: Vec<(&'static str, Value)> = vec![
            ("guid", guid_value(guid)),
            ("phase", Value::Enum("CREATED")),
            ("parentIndex", parent_value(parent_guid, &position)),
            ("type", Value::Enum(kind)),
            ("name", Value::Str(name)),
            ("visible", Value::Bool(true)),
            ("opacity", Value::Float(1.0)),
            (
                "size",
                Value::Fields(vec![
                    ("x", Value::Float(width)),
                    ("y", Value::Float(height)),
                ]),
            ),
            (
                "transform",
                Value::Fields(vec![
                    ("m00", Value::Float(1.0)),
                    ("m01", Value::Float(0.0)),
                    ("m02", Value::Float(x)),
                    ("m10", Value::Float(0.0)),
                    ("m11", Value::Float(1.0)),
                    ("m12", Value::Float(y)),
                ]),
            ),
        ];
        if let Some(radius) = spec.corner_radius {
            fields.push((
                "cornerRadius",
                Value::Float(non_negative("corner_radius", radius)?),
            ));
        }
        let fill = match (spec.fill, is_text) {
            (Some(color), _) => Some(color),
            (None, true) => Some(RgbaColor {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            }),
            (None, false) => None,
        };
        if let Some(color) = fill {
            fields.push(("fillPaints", Value::Array(vec![solid_paint(color)?])));
        }
        if is_text {
            fields.push((
                "textData",
                Value::Fields(vec![("characters", Value::Str(characters))]),
            ));
            fields.push(("fontSize", Value::Float(font_size)));
            fields.push((
                "fontName",
                Value::Fields(vec![
                    ("family", Value::Str("Inter".to_owned())),
                    ("style", Value::Str("Regular".to_owned())),
                    ("postscript", Value::Str("Inter-Regular".to_owned())),
                ]),
            ));
        }
        if let Some(mode) = &spec.layout_mode {
            fields.push(("stackMode", Value::Enum(stack_mode(mode)?)));
        }
        if let Some(spacing) = spec.item_spacing {
            fields.push((
                "stackSpacing",
                Value::Float(non_negative("item_spacing", spacing)?),
            ));
        }
        if let Some(padding) = spec.padding {
            let value = non_negative("padding", padding)?;
            for name in [
                "stackHorizontalPadding",
                "stackVerticalPadding",
                "stackPaddingRight",
                "stackPaddingBottom",
            ] {
                fields.push((name, Value::Float(value)));
            }
        }

        let bytes = encode_value(self.schema, self.ids.node_change, &Value::Fields(fields))?;
        self.model.push(NodeRecord {
            guid,
            parent: Some(parent_guid),
            position,
            node_type,
            removed: false,
            bytes,
        })?;
        Ok(guid_text(guid))
    }

    fn delete_node(&mut self, node_id: &str) -> Result<Vec<String>, CoreError> {
        let target = self.live_node(node_id)?;
        if self.type_name(target) == "DOCUMENT" {
            return Err(invalid("the document root cannot be deleted"));
        }
        let guid = target.guid;
        let doomed = self.model.subtree(guid, false);
        self.model.remove(&doomed);
        Ok(doomed.into_iter().map(guid_text).collect())
    }

    fn clone_node(
        &mut self,
        node_id: &str,
        new_name: Option<&str>,
        parent_id: Option<&str>,
    ) -> Result<Vec<String>, CoreError> {
        let source = self.live_node(node_id)?;
        let source_type = self.type_name(source).to_owned();
        if source_type == "DOCUMENT" {
            return Err(invalid("the document root cannot be cloned"));
        }
        let source_guid = source.guid;
        let target_parent = match parent_id {
            Some(text) => self.live_node(text)?.guid,
            None => source
                .parent
                .ok_or_else(|| invalid("node has no parent to clone into"))?,
        };
        let parent = self
            .model
            .find(target_parent)
            .ok_or_else(|| CoreError::NotFound(format!("node `{}`", guid_text(target_parent))))?;
        self.check_accepts(parent, &source_type)?;

        let root_position = self.append_position(target_parent)?;
        let originals = self.model.subtree(source_guid, true);
        let mut mapping: Vec<(u64, u64)> = Vec::with_capacity(originals.len());
        let mut clones = Vec::with_capacity(originals.len());
        for original in &originals {
            let record = self
                .model
                .find(*original)
                .ok_or_else(|| CoreError::NotFound(format!("node `{}`", guid_text(*original))))?
                .clone();
            let fresh = self.alloc_guid()?;
            mapping.push((*original, fresh));
            let is_root = *original == source_guid;
            let (parent_guid, position) = if is_root {
                (target_parent, root_position.clone())
            } else {
                let old_parent = record
                    .parent
                    .ok_or_else(|| invalid("descendant without a parent link"))?;
                let mapped = mapping
                    .iter()
                    .find(|(old, _)| *old == old_parent)
                    .map(|(_, new)| *new)
                    .ok_or_else(|| invalid("descendant visited before its parent"))?;
                (mapped, record.position.clone())
            };
            let mut replacements = vec![
                (
                    "guid",
                    encode_field_value(
                        self.schema,
                        self.ids.node_change,
                        "guid",
                        &guid_value(fresh),
                    )?,
                ),
                (
                    "parentIndex",
                    encode_field_value(
                        self.schema,
                        self.ids.node_change,
                        "parentIndex",
                        &parent_value(parent_guid, &position),
                    )?,
                ),
            ];
            if is_root && let Some(name) = new_name {
                replacements.push((
                    "name",
                    encode_field_value(
                        self.schema,
                        self.ids.node_change,
                        "name",
                        &Value::Str(name.to_owned()),
                    )?,
                ));
            }
            let bytes = rewrite_message(
                self.schema,
                self.ids.node_change,
                &record.bytes,
                &replacements,
            )?;
            clones.push(NodeRecord {
                guid: fresh,
                parent: Some(parent_guid),
                position,
                node_type: record.node_type,
                removed: false,
                bytes,
            });
        }
        let created = clones.iter().map(|record| guid_text(record.guid)).collect();
        for clone in clones {
            self.model.push(clone)?;
        }
        Ok(created)
    }

    fn reparent_node(
        &mut self,
        node_id: &str,
        new_parent_id: &str,
        position: Option<usize>,
    ) -> Result<(), CoreError> {
        let node = self.live_node(node_id)?;
        let node_type = self.type_name(node).to_owned();
        if node_type == "DOCUMENT" {
            return Err(invalid("the document root cannot be reparented"));
        }
        let node_guid = node.guid;
        let node_bytes = node.bytes.clone();
        let parent_guid = self.live_node(new_parent_id)?.guid;
        if self.model.subtree(node_guid, false).contains(&parent_guid) {
            return Err(invalid(format!(
                "moving `{node_id}` under `{new_parent_id}` would create a cycle"
            )));
        }
        let parent = self
            .model
            .find(parent_guid)
            .ok_or_else(|| CoreError::NotFound(format!("node `{new_parent_id}`")))?;
        self.check_accepts(parent, &node_type)?;

        let siblings: Vec<String> = self
            .model
            .children(parent_guid)
            .into_iter()
            .filter(|record| record.guid != node_guid)
            .map(|record| record.position.clone())
            .collect();
        let index = position.map_or(siblings.len(), |wanted| wanted.min(siblings.len()));
        let lower = index.checked_sub(1).and_then(|at| siblings.get(at));
        let upper = siblings.get(index);
        let new_position = match (lower, upper) {
            (Some(lo), Some(hi)) if lo >= hi => between(siblings.last().map(String::as_str), None)?,
            _ => between(lower.map(String::as_str), upper.map(String::as_str))?,
        };

        let encoded = encode_field_value(
            self.schema,
            self.ids.node_change,
            "parentIndex",
            &parent_value(parent_guid, &new_position),
        )?;
        let bytes = rewrite_message(
            self.schema,
            self.ids.node_change,
            &node_bytes,
            &[("parentIndex", encoded)],
        )?;
        self.model
            .update(node_guid, Some(parent_guid), new_position, bytes)
    }
}
