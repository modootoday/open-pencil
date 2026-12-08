//! Binary Kiwi schema chunk for scratch documents, compiled from the text subset in
//! `schema.txt` (field ids and enum values match the upstream `.fig` schema).

use std::collections::BTreeMap;

use open_pencil_fig::Schema;

use crate::contract::CoreError;
use crate::writer::wire::Wire;

const SCHEMA_TEXT: &str = include_str!("schema.txt");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Enum,
    Struct,
    Message,
}

struct Draft<'a> {
    name: &'a str,
    kind: Kind,
    rows: Vec<Vec<&'a str>>,
}

fn bad(reason: &str) -> CoreError {
    CoreError::InvalidPatch(format!("built-in schema is invalid: {reason}"))
}

fn parse_text(text: &str) -> Result<Vec<Draft<'_>>, CoreError> {
    let mut drafts: Vec<Draft<'_>> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        if line.starts_with(char::is_whitespace) {
            let draft = drafts
                .last_mut()
                .ok_or_else(|| bad("member before header"))?;
            draft.rows.push(tokens);
            continue;
        }
        let [kind, name] = tokens[..] else {
            return Err(bad("malformed definition header"));
        };
        let kind = match kind {
            "enum" => Kind::Enum,
            "struct" => Kind::Struct,
            "message" => Kind::Message,
            _ => return Err(bad("unknown definition kind")),
        };
        drafts.push(Draft {
            name,
            kind,
            rows: Vec::new(),
        });
    }
    Ok(drafts)
}

fn primitive(name: &str) -> Option<i32> {
    Some(match name {
        "bool" => -1,
        "byte" => -2,
        "int" => -3,
        "uint" => -4,
        "float" => -5,
        "string" => -6,
        "int64" => -7,
        "uint64" => -8,
        _ => return None,
    })
}

fn write_field(
    wire: &mut Wire,
    indexes: &BTreeMap<&str, i32>,
    name: &str,
    type_token: &str,
    id: u32,
) -> Result<(), CoreError> {
    let (type_name, is_array) = match type_token.strip_suffix("[]") {
        Some(inner) => (inner, true),
        None => (type_token, false),
    };
    let ty = match primitive(type_name) {
        Some(ty) => ty,
        None => *indexes
            .get(type_name)
            .ok_or_else(|| bad("field refers to an unknown type"))?,
    };
    wire.string(name);
    wire.varint(ty);
    wire.byte(u8::from(is_array));
    wire.varuint(id);
    Ok(())
}

/// Encodes the built-in schema text into the uncompressed Kiwi binary schema.
pub(super) fn binary_schema() -> Result<Vec<u8>, CoreError> {
    let drafts = parse_text(SCHEMA_TEXT)?;
    let mut indexes: BTreeMap<&str, i32> = BTreeMap::new();
    for (index, draft) in drafts.iter().enumerate() {
        let index = i32::try_from(index).map_err(|_| bad("too many definitions"))?;
        if indexes.insert(draft.name, index).is_some() {
            return Err(bad("duplicate definition name"));
        }
    }

    let mut wire = Wire::new();
    wire.varuint(u32::try_from(drafts.len()).map_err(|_| bad("too many definitions"))?);
    for draft in &drafts {
        wire.string(draft.name);
        wire.byte(match draft.kind {
            Kind::Enum => 0,
            Kind::Struct => 1,
            Kind::Message => 2,
        });
        wire.varuint(u32::try_from(draft.rows.len()).map_err(|_| bad("too many members"))?);
        for (row_index, row) in draft.rows.iter().enumerate() {
            match (draft.kind, &row[..]) {
                (Kind::Enum, [value, member]) => {
                    wire.string(member);
                    wire.varint(0);
                    wire.byte(0);
                    wire.varuint(value.parse().map_err(|_| bad("bad enum value"))?);
                }
                (Kind::Struct, [type_token, member]) => {
                    let id = u32::try_from(row_index + 1).map_err(|_| bad("too many members"))?;
                    write_field(&mut wire, &indexes, member, type_token, id)?;
                }
                (Kind::Message, [id, type_token, member]) => {
                    let id = id.parse().map_err(|_| bad("bad field id"))?;
                    write_field(&mut wire, &indexes, member, type_token, id)?;
                }
                _ => return Err(bad("malformed member row")),
            }
        }
    }
    Ok(wire.into_bytes())
}

/// The built-in schema, parsed, together with its raw-deflate chunk as stored in a canvas.
pub(super) struct BuiltIn {
    pub(super) schema: Schema,
    pub(super) chunk: Vec<u8>,
}

pub(super) fn built_in() -> Result<BuiltIn, CoreError> {
    let binary = binary_schema()?;
    let schema = Schema::parse(&binary)
        .map_err(|_| CoreError::Fig(open_pencil_fig::Error::Schema("a valid schema")))?;
    Ok(BuiltIn {
        schema,
        chunk: miniz_oxide::deflate::compress_to_vec(&binary, 6),
    })
}

#[cfg(test)]
mod tests {
    use open_pencil_fig::Schema;

    use super::*;

    #[test]
    fn built_in_schema_parses_and_satisfies_reader_requirements() -> Result<(), CoreError> {
        let binary = binary_schema()?;
        let schema = Schema::parse(&binary)
            .map_err(|_| CoreError::Fig(open_pencil_fig::Error::Schema("a valid schema")))?;
        for name in [
            "Message",
            "NodeChange",
            "NodeType",
            "GUID",
            "ParentIndex",
            "Paint",
        ] {
            assert!(schema.definition(name).is_some(), "missing {name}");
        }
        let node_type = schema.definition("NodeType");
        assert_eq!(schema.enum_value(node_type, "DOCUMENT"), Some(1));
        assert_eq!(schema.enum_value(node_type, "CANVAS"), Some(2));
        Ok(())
    }
}
