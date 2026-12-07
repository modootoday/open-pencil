use std::collections::BTreeMap;
use std::ops::Range;

use open_pencil_fig::index::guid_string;
use open_pencil_fig::kiwi::{Definition, DefinitionKind, Field, Reader, Schema};

use crate::contract::CoreError;
use crate::patch::kiwi_wire::KiwiWriter;
use crate::patch::{PatchOp, PatchRecordChange, RgbaColor};

#[derive(Debug, Clone)]
pub(crate) enum MessageSegment {
    Raw(Range<usize>),
    NodeChanges {
        field_id: u32,
        records: Vec<ScannedRecord>,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct ScannedRecord {
    pub(crate) guid: Option<String>,
    pub(crate) range: Range<usize>,
}

#[derive(Debug, Clone)]
pub(crate) struct ScannedField<'a> {
    pub(crate) field_id: u32,
    pub(crate) name: &'a str,
    pub(crate) value_range: Range<usize>,
}

fn find_field_by_id(def: &Definition, id: u32) -> Result<(usize, &Field), CoreError> {
    def.fields
        .iter()
        .enumerate()
        .find(|(_, field)| field.id == id)
        .ok_or_else(|| {
            CoreError::InvalidPatch(format!("unknown Kiwi field id {id} in `{}`", def.name))
        })
}

fn find_def(schema: &Schema, name: &str) -> Result<usize, CoreError> {
    schema
        .definition(name)
        .ok_or_else(|| CoreError::InvalidPatch(format!("schema missing `{name}` definition")))
}

fn find_field<'a>(
    schema: &'a Schema,
    def_idx: usize,
    field_name: &str,
) -> Result<&'a Field, CoreError> {
    let field_idx = schema.field(Some(def_idx), field_name).ok_or_else(|| {
        CoreError::InvalidPatch(format!(
            "schema `{}` missing `{field_name}` field",
            schema.definitions[def_idx].name
        ))
    })?;
    Ok(&schema.definitions[def_idx].fields[field_idx])
}

fn field_msg_def(schema: &Schema, def_idx: usize, field_name: &str) -> Result<usize, CoreError> {
    let field = find_field(schema, def_idx, field_name)?;
    usize::try_from(field.ty).map_err(|_| {
        CoreError::InvalidPatch(format!(
            "field `{field_name}` on `{}` is not a definition type",
            schema.definitions[def_idx].name
        ))
    })
}

pub(crate) fn scan_top_message(
    schema: &Schema,
    data: &[u8],
) -> Result<Vec<MessageSegment>, CoreError> {
    let msg_def = find_def(schema, "Message")?;
    let def = &schema.definitions[msg_def];
    let mut reader = Reader::new(data);
    let mut segments = Vec::new();

    loop {
        let start = reader.position;
        let id = reader
            .varuint()
            .map_err(|_| open_pencil_fig::Error::Message)?;
        if id == 0 {
            break;
        }
        let (_, field) = find_field_by_id(def, id)?;
        if field.name == "nodeChanges" && field.is_array {
            let nc_def = usize::try_from(field.ty).map_err(|_| {
                CoreError::InvalidPatch("`nodeChanges` is not a message definition".to_owned())
            })?;
            let count = reader
                .varuint()
                .map_err(|_| open_pencil_fig::Error::Message)? as usize;
            let mut records = Vec::with_capacity(count.min(4096));
            for _ in 0..count {
                let rec_begin = reader.position;
                let guid = scan_record_guid(schema, nc_def, &mut reader, data)?;
                records.push(ScannedRecord {
                    guid,
                    range: rec_begin..reader.position,
                });
            }
            segments.push(MessageSegment::NodeChanges {
                field_id: id,
                records,
            });
        } else {
            reader
                .skip_field(schema, field)
                .map_err(|_| open_pencil_fig::Error::Message)?;
            segments.push(MessageSegment::Raw(start..reader.position));
        }
    }

    Ok(segments)
}

fn scan_record_guid(
    schema: &Schema,
    nc_def: usize,
    reader: &mut Reader<'_>,
    data: &[u8],
) -> Result<Option<String>, CoreError> {
    let def = &schema.definitions[nc_def];
    let mut guid = None;
    loop {
        let id = reader
            .varuint()
            .map_err(|_| open_pencil_fig::Error::Message)?;
        if id == 0 {
            break;
        }
        let (_, field) = find_field_by_id(def, id)?;
        if field.name == "guid" && !field.is_array {
            let start = reader.position;
            reader
                .skip_field(schema, field)
                .map_err(|_| open_pencil_fig::Error::Message)?;
            let mut guid_reader = Reader::at(data, start);
            if let Ok(packed) = guid_reader.guid() {
                guid = Some(guid_string(packed));
            }
        } else {
            reader
                .skip_field(schema, field)
                .map_err(|_| open_pencil_fig::Error::Message)?;
        }
    }
    Ok(guid)
}

pub(crate) fn scan_message_fields<'a>(
    schema: &'a Schema,
    def_idx: usize,
    raw: &[u8],
) -> Result<Vec<ScannedField<'a>>, CoreError> {
    let def = &schema.definitions[def_idx];
    if def.kind != DefinitionKind::Message {
        return Err(CoreError::InvalidPatch(format!(
            "`{}` is not a Kiwi message",
            def.name
        )));
    }
    let mut reader = Reader::new(raw);
    let mut fields = Vec::new();
    loop {
        let id = reader
            .varuint()
            .map_err(|_| open_pencil_fig::Error::Message)?;
        if id == 0 {
            break;
        }
        let (_, field) = find_field_by_id(def, id)?;
        let value_start = reader.position;
        reader
            .skip_field(schema, field)
            .map_err(|_| open_pencil_fig::Error::Message)?;
        fields.push(ScannedField {
            field_id: id,
            name: field.name.as_str(),
            value_range: value_start..reader.position,
        });
    }
    Ok(fields)
}

fn rewrite_message_fields(
    schema: &Schema,
    def_idx: usize,
    raw: Option<&[u8]>,
    replacements: Vec<(String, Vec<u8>)>,
) -> Result<Vec<u8>, CoreError> {
    let mut replacement_map: BTreeMap<String, Vec<u8>> = replacements.into_iter().collect();
    let mut writer = KiwiWriter::new();

    if let Some(raw_bytes) = raw {
        let scanned = scan_message_fields(schema, def_idx, raw_bytes)?;
        for item in scanned {
            writer.write_varuint(item.field_id);
            if let Some(updated) = replacement_map.remove(item.name) {
                writer.write_bytes(&updated);
            } else {
                writer.write_bytes(&raw_bytes[item.value_range]);
            }
        }
    }

    for (field_name, value_bytes) in replacement_map {
        let field = find_field(schema, def_idx, &field_name)?;
        writer.write_varuint(field.id);
        writer.write_bytes(&value_bytes);
    }

    writer.write_byte(0);
    Ok(writer.into_bytes())
}

pub(crate) fn apply_ops_to_message(
    schema: &Schema,
    message_bytes: &[u8],
    ops: &[PatchOp],
) -> Result<(Vec<u8>, Vec<PatchRecordChange>), CoreError> {
    let nc_def = find_def(schema, "NodeChange")?;
    let segments = scan_top_message(schema, message_bytes)?;

    let mut ops_by_node: BTreeMap<String, Vec<&PatchOp>> = BTreeMap::new();
    for op in ops {
        ops_by_node
            .entry(op.node_id().to_owned())
            .or_default()
            .push(op);
    }

    let mut matched_nodes: BTreeMap<String, bool> = BTreeMap::new();
    for node_id in ops_by_node.keys() {
        matched_nodes.insert(node_id.clone(), false);
    }

    let mut writer = KiwiWriter::new();
    let mut changes = Vec::new();
    let mut found_node_changes = false;

    for segment in &segments {
        match segment {
            MessageSegment::Raw(range) => {
                writer.write_bytes(&message_bytes[range.clone()]);
            }
            MessageSegment::NodeChanges { field_id, records } => {
                found_node_changes = true;
                writer.write_varuint(*field_id);
                let count = u32::try_from(records.len()).map_err(|_| {
                    CoreError::InvalidPatch("nodeChanges record count exceeds u32".to_owned())
                })?;
                writer.write_varuint(count);
                for record in records {
                    let raw_record = &message_bytes[record.range.clone()];
                    if let Some(guid) = &record.guid
                        && let Some(node_ops) = ops_by_node.get(guid)
                    {
                        matched_nodes.insert(guid.clone(), true);
                        let (patched, rec_changes) =
                            patch_single_record(schema, nc_def, guid, raw_record, node_ops)?;
                        writer.write_bytes(&patched);
                        changes.extend(rec_changes);
                    } else {
                        writer.write_bytes(raw_record);
                    }
                }
            }
        }
    }

    if !found_node_changes {
        return Err(CoreError::InvalidPatch(
            "message contains no nodeChanges field".to_owned(),
        ));
    }

    writer.write_byte(0);

    for (node_id, matched) in matched_nodes {
        if !matched {
            return Err(CoreError::NotFound(format!("node `{node_id}`")));
        }
    }

    Ok((writer.into_bytes(), changes))
}

fn patch_single_record(
    schema: &Schema,
    nc_def: usize,
    node_id: &str,
    raw_record: &[u8],
    ops: &[&PatchOp],
) -> Result<(Vec<u8>, Vec<PatchRecordChange>), CoreError> {
    let mut current = raw_record.to_vec();
    let mut changes = Vec::new();

    for op in ops {
        let mut replacements: Vec<(String, Vec<u8>)> = Vec::new();
        let field_label: &'static str = match op {
            PatchOp::RenameNode { name, .. } => {
                let mut w = KiwiWriter::new();
                w.write_string(name);
                replacements.push(("name".to_owned(), w.into_bytes()));
                "name"
            }
            PatchOp::SetVisible { visible, .. } => {
                let mut w = KiwiWriter::new();
                w.write_bool(*visible);
                replacements.push(("visible".to_owned(), w.into_bytes()));
                "visible"
            }
            PatchOp::SetOpacity { opacity, .. } => {
                if !opacity.is_finite() || !(0.0..=1.0).contains(opacity) {
                    return Err(CoreError::InvalidPatch(format!(
                        "opacity must be between 0.0 and 1.0, got {opacity}"
                    )));
                }
                let mut w = KiwiWriter::new();
                w.write_float(*opacity);
                replacements.push(("opacity".to_owned(), w.into_bytes()));
                "opacity"
            }
            PatchOp::SetText { characters, .. } => {
                let text_def = field_msg_def(schema, nc_def, "textData")?;
                let existing = find_scanned_field_bytes(schema, nc_def, &current, "textData")?;
                let mut char_writer = KiwiWriter::new();
                char_writer.write_string(characters);
                let patched_text_data = rewrite_message_fields(
                    schema,
                    text_def,
                    existing,
                    vec![("characters".to_owned(), char_writer.into_bytes())],
                )?;
                replacements.push(("textData".to_owned(), patched_text_data));
                "textData.characters"
            }
            PatchOp::SetSolidFill { color, .. } => {
                validate_color(color)?;
                let existing = find_scanned_field_bytes(schema, nc_def, &current, "fillPaints")?;
                let patched_paints = patch_fill_paints(schema, nc_def, existing, *color)?;
                replacements.push(("fillPaints".to_owned(), patched_paints));
                "fillPaints[0].color"
            }
            PatchOp::SetVariableString { value, .. } => {
                let existing =
                    find_scanned_field_bytes(schema, nc_def, &current, "variableDataValues")?;
                let patched = patch_first_variable_value(
                    schema,
                    nc_def,
                    existing,
                    VarPatchKind::Text(value.as_str()),
                )?;
                replacements.push(("variableDataValues".to_owned(), patched));
                "variableDataValues.textValue"
            }
            PatchOp::SetVariableFloat { value, .. } => {
                if !value.is_finite() {
                    return Err(CoreError::InvalidPatch(format!(
                        "variable float value must be finite, got {value}"
                    )));
                }
                let existing =
                    find_scanned_field_bytes(schema, nc_def, &current, "variableDataValues")?;
                let patched = patch_first_variable_value(
                    schema,
                    nc_def,
                    existing,
                    VarPatchKind::Float(*value),
                )?;
                replacements.push(("variableDataValues".to_owned(), patched));
                "variableDataValues.floatValue"
            }
            PatchOp::SetVariableColor { color, .. } => {
                validate_color(color)?;
                let existing =
                    find_scanned_field_bytes(schema, nc_def, &current, "variableDataValues")?;
                let patched = patch_first_variable_value(
                    schema,
                    nc_def,
                    existing,
                    VarPatchKind::Color(*color),
                )?;
                replacements.push(("variableDataValues".to_owned(), patched));
                "variableDataValues.colorValue"
            }
            PatchOp::SetBounds { .. }
            | PatchOp::SetCornerRadius { .. }
            | PatchOp::SetStroke { .. }
            | PatchOp::SetAutoLayout { .. }
            | PatchOp::SetTextStyle { .. }
            | PatchOp::SetVariableBoolean { .. } => {
                return Err(CoreError::NotImplemented(
                    "extended Wave 7 PatchOp variants are scheduled for Wave 7B",
                ));
            }
        };

        current = rewrite_message_fields(schema, nc_def, Some(&current), replacements)?;
        changes.push(PatchRecordChange {
            node_id: node_id.to_owned(),
            field: field_label.to_owned(),
        });
    }

    Ok((current, changes))
}

fn find_scanned_field_bytes<'a>(
    schema: &Schema,
    def_idx: usize,
    raw: &'a [u8],
    field_name: &str,
) -> Result<Option<&'a [u8]>, CoreError> {
    let fields = scan_message_fields(schema, def_idx, raw)?;
    Ok(fields
        .into_iter()
        .find(|item| item.name == field_name)
        .map(|item| &raw[item.value_range]))
}

fn validate_color(color: &RgbaColor) -> Result<(), CoreError> {
    for (label, component) in [
        ("r", color.r),
        ("g", color.g),
        ("b", color.b),
        ("a", color.a),
    ] {
        if !component.is_finite() || !(0.0..=1.0).contains(&component) {
            return Err(CoreError::InvalidPatch(format!(
                "color channel `{label}` must be in 0.0..=1.0, got {component}"
            )));
        }
    }
    Ok(())
}

fn encode_color(schema: &Schema, def_idx: usize, color: RgbaColor) -> Result<Vec<u8>, CoreError> {
    let def = &schema.definitions[def_idx];
    let mut writer = KiwiWriter::new();
    match def.kind {
        DefinitionKind::Struct => {
            for field in &def.fields {
                let channel = match field.name.as_str() {
                    "r" => color.r,
                    "g" => color.g,
                    "b" => color.b,
                    "a" => color.a,
                    other => {
                        return Err(CoreError::InvalidPatch(format!(
                            "unexpected field `{other}` in Color struct"
                        )));
                    }
                };
                writer.write_float(channel);
            }
        }
        DefinitionKind::Message => {
            for (name, val) in [
                ("r", color.r),
                ("g", color.g),
                ("b", color.b),
                ("a", color.a),
            ] {
                let f = find_field(schema, def_idx, name)?;
                writer.write_varuint(f.id);
                writer.write_float(val);
            }
            writer.write_byte(0);
        }
        DefinitionKind::Enum => {
            return Err(CoreError::InvalidPatch(
                "`Color` definition is unexpectedly an enum".to_owned(),
            ));
        }
    }
    Ok(writer.into_bytes())
}

fn patch_fill_paints(
    schema: &Schema,
    nc_def: usize,
    existing: Option<&[u8]>,
    color: RgbaColor,
) -> Result<Vec<u8>, CoreError> {
    let paint_def = field_msg_def(schema, nc_def, "fillPaints")?;
    let color_def = field_msg_def(schema, paint_def, "color")?;
    let paint_type_enum = field_msg_def(schema, paint_def, "type")?;
    let solid_id = schema
        .enum_value(Some(paint_type_enum), "SOLID")
        .ok_or_else(|| {
            CoreError::InvalidPatch("schema PaintType enum missing `SOLID`".to_owned())
        })?;

    let encoded_color = encode_color(schema, color_def, color)?;
    let mut type_writer = KiwiWriter::new();
    type_writer.write_varuint(solid_id);
    let mut visible_writer = KiwiWriter::new();
    visible_writer.write_bool(true);
    let mut opacity_writer = KiwiWriter::new();
    opacity_writer.write_float(1.0);

    let mut out = KiwiWriter::new();
    if let Some(raw_arr) = existing {
        let mut reader = Reader::new(raw_arr);
        let count = reader
            .varuint()
            .map_err(|_| open_pencil_fig::Error::Message)? as usize;
        if count > 0 {
            let first_start = reader.position;
            reader
                .skip_typed(schema, paint_def as i32, false)
                .map_err(|_| open_pencil_fig::Error::Message)?;
            let first_slice = &raw_arr[first_start..reader.position];
            let tail_slice = &raw_arr[reader.position..];
            let patched_first = rewrite_message_fields(
                schema,
                paint_def,
                Some(first_slice),
                vec![
                    ("type".to_owned(), type_writer.into_bytes()),
                    ("color".to_owned(), encoded_color),
                    ("visible".to_owned(), visible_writer.into_bytes()),
                    ("opacity".to_owned(), opacity_writer.into_bytes()),
                ],
            )?;
            out.write_varuint(u32::try_from(count).map_err(|_| {
                CoreError::InvalidPatch("fillPaints array length exceeds u32".to_owned())
            })?);
            out.write_bytes(&patched_first);
            out.write_bytes(tail_slice);
            return Ok(out.into_bytes());
        }
    }

    let fresh_paint = rewrite_message_fields(
        schema,
        paint_def,
        None,
        vec![
            ("type".to_owned(), type_writer.into_bytes()),
            ("color".to_owned(), encoded_color),
            ("visible".to_owned(), visible_writer.into_bytes()),
            ("opacity".to_owned(), opacity_writer.into_bytes()),
        ],
    )?;
    out.write_varuint(1);
    out.write_bytes(&fresh_paint);
    Ok(out.into_bytes())
}

#[derive(Clone, Copy)]
enum VarPatchKind<'a> {
    Text(&'a str),
    Float(f32),
    Color(RgbaColor),
}

fn patch_first_variable_value(
    schema: &Schema,
    nc_def: usize,
    existing: Option<&[u8]>,
    patch: VarPatchKind<'_>,
) -> Result<Vec<u8>, CoreError> {
    let raw_vdv = existing.ok_or_else(|| {
        CoreError::InvalidPatch(
            "target record has no existing `variableDataValues` entries to patch".to_owned(),
        )
    })?;
    let vdv_def = field_msg_def(schema, nc_def, "variableDataValues")?;
    let raw_entries =
        find_scanned_field_bytes(schema, vdv_def, raw_vdv, "entries")?.ok_or_else(|| {
            CoreError::InvalidPatch("variableDataValues missing `entries` array".to_owned())
        })?;
    let entry_def = field_msg_def(schema, vdv_def, "entries")?;

    let mut reader = Reader::new(raw_entries);
    let count = reader
        .varuint()
        .map_err(|_| open_pencil_fig::Error::Message)? as usize;
    if count == 0 {
        return Err(CoreError::InvalidPatch(
            "variableDataValues.entries is empty".to_owned(),
        ));
    }
    let first_start = reader.position;
    reader
        .skip_typed(schema, entry_def as i32, false)
        .map_err(|_| open_pencil_fig::Error::Message)?;
    let first_entry = &raw_entries[first_start..reader.position];
    let tail_entries = &raw_entries[reader.position..];

    let vdata_def = field_msg_def(schema, entry_def, "variableData")?;
    let raw_vdata = find_scanned_field_bytes(schema, entry_def, first_entry, "variableData")?
        .ok_or_else(|| {
            CoreError::InvalidPatch("variable entry missing `variableData`".to_owned())
        })?;

    let any_def = field_msg_def(schema, vdata_def, "value")?;
    let raw_any = find_scanned_field_bytes(schema, vdata_def, raw_vdata, "value")?;
    let dt_enum = field_msg_def(schema, vdata_def, "dataType")?;

    let (any_field, any_bytes, expected_dt) = match patch {
        VarPatchKind::Text(text) => {
            let mut w = KiwiWriter::new();
            w.write_string(text);
            ("textValue", w.into_bytes(), "STRING")
        }
        VarPatchKind::Float(num) => {
            let mut w = KiwiWriter::new();
            w.write_float(num);
            ("floatValue", w.into_bytes(), "FLOAT")
        }
        VarPatchKind::Color(color) => {
            let color_def = field_msg_def(schema, any_def, "colorValue")?;
            (
                "colorValue",
                encode_color(schema, color_def, color)?,
                "COLOR",
            )
        }
    };

    let dt_val = schema
        .enum_value(Some(dt_enum), expected_dt)
        .ok_or_else(|| {
            CoreError::InvalidPatch(format!("schema VariableDataType missing `{expected_dt}`"))
        })?;
    let mut dt_writer = KiwiWriter::new();
    dt_writer.write_varuint(dt_val);

    let patched_any = rewrite_message_fields(
        schema,
        any_def,
        raw_any,
        vec![(any_field.to_owned(), any_bytes)],
    )?;
    let patched_vdata = rewrite_message_fields(
        schema,
        vdata_def,
        Some(raw_vdata),
        vec![
            ("value".to_owned(), patched_any),
            ("dataType".to_owned(), dt_writer.into_bytes()),
        ],
    )?;
    let patched_first_entry = rewrite_message_fields(
        schema,
        entry_def,
        Some(first_entry),
        vec![("variableData".to_owned(), patched_vdata)],
    )?;

    let mut new_entries = KiwiWriter::new();
    new_entries.write_varuint(u32::try_from(count).map_err(|_| {
        CoreError::InvalidPatch("variableDataValues.entries length exceeds u32".to_owned())
    })?);
    new_entries.write_bytes(&patched_first_entry);
    new_entries.write_bytes(tail_entries);

    rewrite_message_fields(
        schema,
        vdv_def,
        Some(raw_vdv),
        vec![("entries".to_owned(), new_entries.into_bytes())],
    )
}
