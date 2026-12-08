//! Record-level model of a `.fig` Kiwi message.
//!
//! The top-level message is split into raw segments and `nodeChanges` records. Records keep
//! their original bytes, so untouched nodes round-trip byte for byte.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use open_pencil_fig::index::NO_GUID;
use open_pencil_fig::kiwi::{DefinitionKind, Reader, Schema};

use crate::contract::CoreError;
use crate::writer::encode::{definition, field_definition};
use crate::writer::wire::Wire;

fn message_err() -> CoreError {
    CoreError::Fig(open_pencil_fig::Error::Message)
}

fn malformed<T>(_: T) -> CoreError {
    message_err()
}

/// Packs a GUID pair into the 64-bit form used by the reader's index.
pub(super) fn pack_guid(session: u32, local: u32) -> u64 {
    (u64::from(session) << 32) | u64::from(local)
}

/// Formats a packed GUID as `session:local`.
pub(super) fn guid_text(packed: u64) -> String {
    open_pencil_fig::index::guid_string(packed)
}

/// Parses `session:local` into its packed form.
pub(super) fn parse_guid(text: &str) -> Result<u64, CoreError> {
    let bad = || CoreError::NotFound(format!("node `{text}` (expected `session:local`)"));
    let (session, local) = text.split_once(':').ok_or_else(bad)?;
    let session: u32 = session.parse().map_err(|_| bad())?;
    let local: u32 = local.parse().map_err(|_| bad())?;
    Ok(pack_guid(session, local))
}

/// One `nodeChanges` record.
#[derive(Debug, Clone)]
pub(super) struct NodeRecord {
    pub(super) guid: u64,
    pub(super) parent: Option<u64>,
    pub(super) position: String,
    pub(super) node_type: u32,
    pub(super) removed: bool,
    pub(super) bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
enum Segment {
    Raw(Vec<u8>),
    NodeChanges {
        field_id: u32,
        records: Vec<NodeRecord>,
    },
}

/// Definitions the writer needs from the file's own schema.
#[derive(Debug, Clone, Copy)]
pub(super) struct Ids {
    pub(super) message: usize,
    pub(super) node_change: usize,
    pub(super) guid: usize,
    pub(super) parent_index: usize,
    pub(super) node_type: usize,
    removed_phase: Option<u32>,
}

impl Ids {
    pub(super) fn resolve(schema: &Schema) -> Result<Self, CoreError> {
        let message = definition(schema, "Message")?;
        let node_change = definition(schema, "NodeChange")?;
        let removed_phase = field_definition(schema, node_change, "phase")
            .ok()
            .and_then(|phase| schema.enum_value(Some(phase), "REMOVED"));
        Ok(Self {
            message,
            node_change,
            guid: field_definition(schema, node_change, "guid")?,
            parent_index: field_definition(schema, node_change, "parentIndex")?,
            node_type: field_definition(schema, node_change, "type")?,
            removed_phase,
        })
    }

    /// Returns the `NodeType` value for a member name.
    pub(super) fn node_type_value(&self, schema: &Schema, name: &str) -> Option<u32> {
        schema.enum_value(Some(self.node_type), name)
    }

    /// Returns the `NodeType` member name for a value.
    pub(super) fn node_type_name<'a>(&self, schema: &'a Schema, value: u32) -> Option<&'a str> {
        schema.definitions[self.node_type]
            .fields
            .iter()
            .find(|field| field.id == value)
            .map(|field| field.name.as_str())
    }
}

/// Byte ranges of the named members of a struct or message value.
pub(super) fn named_ranges<'a>(
    schema: &'a Schema,
    def_idx: usize,
    raw: &[u8],
) -> Result<Vec<(&'a str, Range<usize>)>, CoreError> {
    let def = &schema.definitions[def_idx];
    let mut reader = Reader::new(raw);
    let mut out = Vec::new();
    match def.kind {
        DefinitionKind::Struct => {
            for field in &def.fields {
                let start = reader.position;
                reader.skip_field(schema, field).map_err(malformed)?;
                out.push((field.name.as_str(), start..reader.position));
            }
        }
        DefinitionKind::Message => loop {
            let id = reader.varuint().map_err(malformed)?;
            if id == 0 {
                break;
            }
            let field = def
                .fields
                .iter()
                .find(|field| field.id == id)
                .ok_or_else(message_err)?;
            let start = reader.position;
            reader.skip_field(schema, field).map_err(malformed)?;
            out.push((field.name.as_str(), start..reader.position));
        },
        DefinitionKind::Enum => {
            return Err(CoreError::InvalidPatch(format!(
                "`{}` is an enum, not a struct or message",
                def.name
            )));
        }
    }
    Ok(out)
}

fn find_range<'a>(ranges: &'a [(&str, Range<usize>)], name: &str) -> Option<&'a Range<usize>> {
    ranges
        .iter()
        .find(|(field, _)| *field == name)
        .map(|(_, range)| range)
}

fn decode_guid(schema: &Schema, def_idx: usize, raw: &[u8]) -> Result<u64, CoreError> {
    let ranges = named_ranges(schema, def_idx, raw)?;
    let read = |name: &str| -> Result<u32, CoreError> {
        let range = find_range(&ranges, name).ok_or_else(message_err)?;
        Reader::new(&raw[range.clone()])
            .varuint()
            .map_err(malformed)
    };
    Ok(pack_guid(read("sessionID")?, read("localID")?))
}

fn decode_parent(
    schema: &Schema,
    ids: &Ids,
    raw: &[u8],
) -> Result<(Option<u64>, String), CoreError> {
    let ranges = named_ranges(schema, ids.parent_index, raw)?;
    let guid_def = field_definition(schema, ids.parent_index, "guid")?;
    let guid = match find_range(&ranges, "guid") {
        Some(range) => Some(decode_guid(schema, guid_def, &raw[range.clone()])?),
        None => None,
    };
    let position = match find_range(&ranges, "position") {
        Some(range) => {
            let span = Reader::new(&raw[range.clone()]).span().map_err(malformed)?;
            String::from_utf8_lossy(&raw[range.start..][span.range()]).into_owned()
        }
        None => String::new(),
    };
    Ok((guid.filter(|&packed| packed != NO_GUID), position))
}

fn read_enum(raw: &[u8]) -> Result<u32, CoreError> {
    Reader::new(raw).varuint().map_err(malformed)
}

fn parse_record(
    schema: &Schema,
    ids: &Ids,
    data: &[u8],
    reader: &mut Reader<'_>,
) -> Result<NodeRecord, CoreError> {
    let def = &schema.definitions[ids.node_change];
    let begin = reader.position;
    let mut guid = None;
    let mut parent = None;
    let mut position = String::new();
    let mut node_type = 0;
    let mut removed = false;
    loop {
        let id = reader.varuint().map_err(malformed)?;
        if id == 0 {
            break;
        }
        let field = def
            .fields
            .iter()
            .find(|field| field.id == id)
            .ok_or_else(message_err)?;
        let start = reader.position;
        reader.skip_field(schema, field).map_err(malformed)?;
        let raw = &data[start..reader.position];
        match field.name.as_str() {
            "guid" if !field.is_array => guid = Some(decode_guid(schema, ids.guid, raw)?),
            "parentIndex" if !field.is_array => {
                let (parent_guid, parent_position) = decode_parent(schema, ids, raw)?;
                parent = parent_guid;
                position = parent_position;
            }
            "type" if !field.is_array => node_type = read_enum(raw)?,
            "phase" if !field.is_array => {
                removed = ids.removed_phase == Some(read_enum(raw)?);
            }
            _ => {}
        }
    }
    Ok(NodeRecord {
        guid: guid.unwrap_or(NO_GUID),
        parent,
        position,
        node_type,
        removed,
        bytes: data[begin..reader.position].to_vec(),
    })
}

/// A decoded message ready for structural edits.
#[derive(Debug)]
pub(super) struct Model {
    segments: Vec<Segment>,
}

impl Model {
    pub(super) fn parse(schema: &Schema, ids: &Ids, data: &[u8]) -> Result<Self, CoreError> {
        let def = &schema.definitions[ids.message];
        let mut reader = Reader::new(data);
        let mut segments = Vec::new();
        loop {
            let start = reader.position;
            let id = reader.varuint().map_err(malformed)?;
            if id == 0 {
                break;
            }
            let field = def
                .fields
                .iter()
                .find(|field| field.id == id)
                .ok_or_else(message_err)?;
            if field.name == "nodeChanges" && field.is_array {
                let count = reader.varuint().map_err(malformed)? as usize;
                let mut records = Vec::with_capacity(count.min(4096));
                for _ in 0..count {
                    records.push(parse_record(schema, ids, data, &mut reader)?);
                }
                segments.push(Segment::NodeChanges {
                    field_id: id,
                    records,
                });
            } else {
                reader.skip_field(schema, field).map_err(malformed)?;
                segments.push(Segment::Raw(data[start..reader.position].to_vec()));
            }
        }
        if !segments
            .iter()
            .any(|segment| matches!(segment, Segment::NodeChanges { .. }))
        {
            return Err(CoreError::InvalidPatch(
                "message contains no nodeChanges field".to_owned(),
            ));
        }
        Ok(Self { segments })
    }

    pub(super) fn serialize(&self) -> Result<Vec<u8>, CoreError> {
        let mut wire = Wire::new();
        for segment in &self.segments {
            match segment {
                Segment::Raw(bytes) => wire.bytes(bytes),
                Segment::NodeChanges { field_id, records } => {
                    wire.varuint(*field_id);
                    wire.varuint(u32::try_from(records.len()).map_err(|_| {
                        CoreError::InvalidPatch("nodeChanges count exceeds u32".to_owned())
                    })?);
                    for record in records {
                        wire.bytes(&record.bytes);
                    }
                }
            }
        }
        wire.byte(0);
        Ok(wire.into_bytes())
    }

    /// Every record in file order, including removed ones.
    pub(super) fn records(&self) -> impl Iterator<Item = &NodeRecord> {
        self.segments.iter().flat_map(|segment| match segment {
            Segment::NodeChanges { records, .. } => records.iter(),
            Segment::Raw(_) => [].iter(),
        })
    }

    fn records_mut(&mut self) -> impl Iterator<Item = &mut NodeRecord> {
        self.segments.iter_mut().flat_map(|segment| match segment {
            Segment::NodeChanges { records, .. } => records.iter_mut(),
            Segment::Raw(_) => [].iter_mut(),
        })
    }

    /// Finds a live (not removed) record by GUID.
    pub(super) fn find(&self, guid: u64) -> Option<&NodeRecord> {
        self.records()
            .find(|record| record.guid == guid && !record.removed)
    }

    /// Live children of `parent`, ordered by sibling position then file order.
    pub(super) fn children(&self, parent: u64) -> Vec<&NodeRecord> {
        let mut children: Vec<&NodeRecord> = self
            .records()
            .filter(|record| record.parent == Some(parent) && !record.removed)
            .collect();
        children.sort_by(|a, b| a.position.cmp(&b.position));
        children
    }

    /// GUIDs of `root` and all of its descendants, parents before children.
    ///
    /// With `live_only`, removed-phase records are skipped together with their descendants.
    pub(super) fn subtree(&self, root: u64, live_only: bool) -> Vec<u64> {
        let mut by_parent: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for record in self.records() {
            if live_only && record.removed {
                continue;
            }
            if let Some(parent) = record.parent {
                by_parent.entry(parent).or_default().push(record.guid);
            }
        }
        let mut out = vec![root];
        let mut seen: BTreeSet<u64> = BTreeSet::from([root]);
        let mut cursor = 0;
        while cursor < out.len() {
            if let Some(kids) = by_parent.get(&out[cursor]) {
                for kid in kids {
                    if seen.insert(*kid) {
                        out.push(*kid);
                    }
                }
            }
            cursor += 1;
        }
        out
    }

    /// Next unused GUID: the highest session in the file, one past its highest local id.
    pub(super) fn next_guid(&self) -> (u32, u32) {
        let session = self
            .records()
            .filter(|record| record.guid != NO_GUID)
            .map(|record| (record.guid >> 32) as u32)
            .max()
            .unwrap_or(0)
            .max(1);
        let local = self
            .records()
            .filter(|record| record.guid != NO_GUID && (record.guid >> 32) as u32 == session)
            .map(|record| record.guid as u32)
            .max()
            .map_or(1, |highest| highest.saturating_add(1));
        (session, local)
    }

    /// Appends a record to the last `nodeChanges` segment.
    pub(super) fn push(&mut self, record: NodeRecord) -> Result<(), CoreError> {
        for segment in self.segments.iter_mut().rev() {
            if let Segment::NodeChanges { records, .. } = segment {
                records.push(record);
                return Ok(());
            }
        }
        Err(CoreError::InvalidPatch(
            "message contains no nodeChanges field".to_owned(),
        ))
    }

    /// Removes every record whose GUID is in `guids`.
    pub(super) fn remove(&mut self, guids: &[u64]) {
        for segment in &mut self.segments {
            if let Segment::NodeChanges { records, .. } = segment {
                records.retain(|record| !guids.contains(&record.guid));
            }
        }
    }

    /// Replaces the bytes and cached parent link of a live record.
    pub(super) fn update(
        &mut self,
        guid: u64,
        parent: Option<u64>,
        position: String,
        bytes: Vec<u8>,
    ) -> Result<(), CoreError> {
        let record = self
            .records_mut()
            .find(|record| record.guid == guid && !record.removed)
            .ok_or_else(|| CoreError::NotFound(format!("node `{}`", guid_text(guid))))?;
        record.parent = parent;
        record.position = position;
        record.bytes = bytes;
        Ok(())
    }
}

/// Rewrites selected members of one encoded message, keeping every other member verbatim.
pub(super) fn rewrite_message(
    schema: &Schema,
    def_idx: usize,
    raw: &[u8],
    replacements: &[(&str, Vec<u8>)],
) -> Result<Vec<u8>, CoreError> {
    let def = &schema.definitions[def_idx];
    let mut reader = Reader::new(raw);
    let mut wire = Wire::new();
    let mut pending: Vec<&(&str, Vec<u8>)> = replacements.iter().collect();
    loop {
        let id = reader.varuint().map_err(malformed)?;
        if id == 0 {
            break;
        }
        let field = def
            .fields
            .iter()
            .find(|field| field.id == id)
            .ok_or_else(message_err)?;
        let start = reader.position;
        reader.skip_field(schema, field).map_err(malformed)?;
        wire.varuint(id);
        if let Some(at) = pending.iter().position(|(name, _)| *name == field.name) {
            let (_, bytes) = pending.remove(at);
            wire.bytes(bytes);
        } else {
            wire.bytes(&raw[start..reader.position]);
        }
    }
    for (name, bytes) in pending {
        let field = def
            .fields
            .iter()
            .find(|field| field.name == *name)
            .ok_or_else(|| {
                CoreError::InvalidPatch(format!(
                    "schema `{}` is missing the `{name}` field",
                    def.name
                ))
            })?;
        wire.varuint(field.id);
        wire.bytes(bytes);
    }
    wire.byte(0);
    Ok(wire.into_bytes())
}
