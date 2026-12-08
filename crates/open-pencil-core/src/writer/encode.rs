//! Schema-driven Kiwi value encoding.

use open_pencil_fig::kiwi::{
    BOOL, BYTE, DefinitionKind, FLOAT, INT, INT64, STRING, Schema, UINT, UINT64,
};

use crate::contract::CoreError;
use crate::writer::wire::Wire;

/// A dynamically typed value encoded against a schema field type.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Value {
    Bool(bool),
    Uint(u32),
    Float(f32),
    Str(String),
    /// Enum member addressed by its schema name.
    Enum(&'static str),
    /// Struct or message fields addressed by schema name.
    Fields(Vec<(&'static str, Self)>),
    Array(Vec<Self>),
}

fn invalid(message: impl Into<String>) -> CoreError {
    CoreError::InvalidPatch(message.into())
}

/// Returns the index of a named definition.
pub(super) fn definition(schema: &Schema, name: &str) -> Result<usize, CoreError> {
    schema
        .definition(name)
        .ok_or_else(|| invalid(format!("schema is missing the `{name}` definition")))
}

/// Returns the declared type of a field of a definition.
pub(super) fn field_type(schema: &Schema, def_idx: usize, name: &str) -> Result<i32, CoreError> {
    schema.definitions[def_idx]
        .fields
        .iter()
        .find(|field| field.name == name)
        .map(|field| field.ty)
        .ok_or_else(|| {
            invalid(format!(
                "schema `{}` is missing the `{name}` field",
                schema.definitions[def_idx].name
            ))
        })
}

/// Returns the definition index a field refers to.
pub(super) fn field_definition(
    schema: &Schema,
    def_idx: usize,
    name: &str,
) -> Result<usize, CoreError> {
    usize::try_from(field_type(schema, def_idx, name)?)
        .ok()
        .filter(|&idx| idx < schema.definitions.len())
        .ok_or_else(|| invalid(format!("field `{name}` is not a definition type")))
}

fn encode_scalar(
    wire: &mut Wire,
    schema: &Schema,
    ty: i32,
    value: &Value,
) -> Result<(), CoreError> {
    match (ty, value) {
        (BOOL, Value::Bool(flag)) => wire.bool(*flag),
        (BYTE, Value::Uint(raw)) => {
            wire.byte(u8::try_from(*raw).map_err(|_| invalid("byte value out of range"))?);
        }
        (UINT, Value::Uint(raw)) => wire.varuint(*raw),
        (FLOAT, Value::Float(number)) => {
            if !number.is_finite() {
                return Err(invalid("floating point values must be finite"));
            }
            wire.float(*number);
        }
        (STRING, Value::Str(text)) => wire.string(text),
        (INT | INT64 | UINT64, _) => return Err(invalid("unsupported integer encoding")),
        (primitive, _) if primitive < 0 => {
            return Err(invalid("value does not match the schema field type"));
        }
        (index, value) => {
            let def_idx = usize::try_from(index)
                .ok()
                .filter(|&idx| idx < schema.definitions.len())
                .ok_or_else(|| invalid("field refers to a missing definition"))?;
            encode_definition(wire, schema, def_idx, value)?;
        }
    }
    Ok(())
}

fn encode_definition(
    wire: &mut Wire,
    schema: &Schema,
    def_idx: usize,
    value: &Value,
) -> Result<(), CoreError> {
    let def = &schema.definitions[def_idx];
    match (def.kind, value) {
        (DefinitionKind::Enum, Value::Enum(member)) => {
            let raw = schema
                .enum_value(Some(def_idx), member)
                .ok_or_else(|| invalid(format!("enum `{}` has no `{member}`", def.name)))?;
            wire.varuint(raw);
        }
        (DefinitionKind::Enum, Value::Uint(raw)) => wire.varuint(*raw),
        (DefinitionKind::Struct, Value::Fields(fields)) => {
            for field in &def.fields {
                let (_, inner) = fields
                    .iter()
                    .find(|(name, _)| *name == field.name)
                    .ok_or_else(|| {
                        invalid(format!("struct `{}` needs `{}`", def.name, field.name))
                    })?;
                encode_field(wire, schema, field.ty, field.is_array, inner)?;
            }
            if let Some((name, _)) = fields
                .iter()
                .find(|(name, _)| !def.fields.iter().any(|field| field.name == *name))
            {
                return Err(invalid(format!(
                    "struct `{}` has no field `{name}`",
                    def.name
                )));
            }
        }
        (DefinitionKind::Message, Value::Fields(fields)) => {
            let mut ordered = Vec::with_capacity(fields.len());
            for (name, inner) in fields {
                let field = def
                    .fields
                    .iter()
                    .find(|field| field.name == *name)
                    .ok_or_else(|| {
                        invalid(format!("message `{}` has no field `{name}`", def.name))
                    })?;
                ordered.push((field, inner));
            }
            ordered.sort_by_key(|(field, _)| field.id);
            for (field, inner) in ordered {
                wire.varuint(field.id);
                encode_field(wire, schema, field.ty, field.is_array, inner)?;
            }
            wire.byte(0);
        }
        _ => {
            return Err(invalid(format!(
                "value does not match `{}` ({:?})",
                def.name, def.kind
            )));
        }
    }
    Ok(())
}

fn encode_field(
    wire: &mut Wire,
    schema: &Schema,
    ty: i32,
    is_array: bool,
    value: &Value,
) -> Result<(), CoreError> {
    if !is_array {
        return encode_scalar(wire, schema, ty, value);
    }
    let Value::Array(items) = value else {
        return Err(invalid("array field needs an array value"));
    };
    if ty == BYTE {
        return Err(invalid("byte arrays are not supported"));
    }
    wire.varuint(u32::try_from(items.len()).map_err(|_| invalid("array is too long"))?);
    for item in items {
        encode_scalar(wire, schema, ty, item)?;
    }
    Ok(())
}

/// Encodes a value of a named definition (struct or message) into standalone bytes.
pub(super) fn encode_value(
    schema: &Schema,
    def_idx: usize,
    value: &Value,
) -> Result<Vec<u8>, CoreError> {
    let mut wire = Wire::new();
    encode_definition(&mut wire, schema, def_idx, value)?;
    Ok(wire.into_bytes())
}

/// Encodes a field value as it appears after its field id inside a parent message.
pub(super) fn encode_field_value(
    schema: &Schema,
    parent_def: usize,
    field_name: &str,
    value: &Value,
) -> Result<Vec<u8>, CoreError> {
    let field = schema.definitions[parent_def]
        .fields
        .iter()
        .find(|field| field.name == field_name)
        .ok_or_else(|| {
            invalid(format!(
                "schema `{}` is missing the `{field_name}` field",
                schema.definitions[parent_def].name
            ))
        })?;
    let mut wire = Wire::new();
    encode_field(&mut wire, schema, field.ty, field.is_array, value)?;
    Ok(wire.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::writer::schema;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn built_in() -> Result<Schema, CoreError> {
        Schema::parse(&schema::binary_schema()?)
            .map_err(|_| CoreError::Fig(open_pencil_fig::Error::Schema("a valid schema")))
    }

    #[test]
    fn encodes_struct_and_message_values() -> TestResult {
        let schema = built_in()?;
        let guid = definition(&schema, "GUID")?;
        let bytes = encode_value(
            &schema,
            guid,
            &Value::Fields(vec![
                ("sessionID", Value::Uint(3)),
                ("localID", Value::Uint(300)),
            ]),
        )?;
        assert_eq!(bytes, vec![3, 0xac, 0x02]);

        let paint = definition(&schema, "Paint")?;
        let encoded = encode_value(
            &schema,
            paint,
            &Value::Fields(vec![
                ("opacity", Value::Float(1.0)),
                ("type", Value::Enum("SOLID")),
            ]),
        )?;
        assert_eq!(encoded.last(), Some(&0));
        Ok(())
    }

    #[test]
    fn rejects_mismatched_and_non_finite_values() -> TestResult {
        let schema = built_in()?;
        let guid = definition(&schema, "GUID")?;
        let missing = encode_value(
            &schema,
            guid,
            &Value::Fields(vec![("sessionID", Value::Uint(1))]),
        );
        assert!(missing.is_err());
        let extra = encode_value(
            &schema,
            guid,
            &Value::Fields(vec![
                ("sessionID", Value::Uint(1)),
                ("localID", Value::Uint(1)),
                ("bogus", Value::Uint(1)),
            ]),
        );
        assert!(extra.is_err());
        let nc = definition(&schema, "NodeChange")?;
        assert!(encode_field_value(&schema, nc, "opacity", &Value::Float(f32::NAN)).is_err());
        assert!(encode_field_value(&schema, nc, "nope", &Value::Bool(true)).is_err());
        assert!(encode_field_value(&schema, nc, "type", &Value::Enum("NOT_A_TYPE")).is_err());
        Ok(())
    }
}
