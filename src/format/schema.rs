//! Table schema encoding and column typing.

use crc32fast::hash;
use serde_json::{Map, Number, Value};

use crate::engine::db::GifDbError;
use crate::format::constants::{
    COLUMN_FLAG_NOT_NULL, COLUMN_FLAG_PRIMARY_KEY, FRAME_HEADER_LEN, FRAME_PIXELS,
};
use crate::format::frame::{Channel, FrameHeader, FrameType};

/// Supported gifdb column types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnType {
    /// Unsigned 32-bit integer.
    U32,
    /// Signed 32-bit integer.
    I32,
    /// Unsigned 64-bit integer.
    U64,
    /// Signed 64-bit integer.
    I64,
    /// 64-bit floating-point number.
    F64,
    /// Boolean.
    Bool,
    /// UTF-8 string.
    Str,
    /// Raw bytes.
    Bytes,
}

impl ColumnType {
    /// Parses a CLI type name.
    pub fn parse(value: &str) -> Result<Self, GifDbError> {
        match value {
            "u32" => Ok(Self::U32),
            "i32" => Ok(Self::I32),
            "u64" => Ok(Self::U64),
            "i64" => Ok(Self::I64),
            "f64" => Ok(Self::F64),
            "bool" => Ok(Self::Bool),
            "str" => Ok(Self::Str),
            "bytes" => Ok(Self::Bytes),
            _ => Err(GifDbError::Schema(format!(
                "unsupported column type: {value}"
            ))),
        }
    }

    /// Serializes the type into its on-disk byte code.
    pub const fn code(self) -> u8 {
        match self {
            Self::U32 => 0x01,
            Self::I32 => 0x02,
            Self::U64 => 0x03,
            Self::I64 => 0x04,
            Self::F64 => 0x05,
            Self::Bool => 0x06,
            Self::Str => 0x07,
            Self::Bytes => 0x08,
        }
    }

    /// Parses an on-disk type code.
    pub fn from_code(code: u8) -> Result<Self, GifDbError> {
        match code {
            0x01 => Ok(Self::U32),
            0x02 => Ok(Self::I32),
            0x03 => Ok(Self::U64),
            0x04 => Ok(Self::I64),
            0x05 => Ok(Self::F64),
            0x06 => Ok(Self::Bool),
            0x07 => Ok(Self::Str),
            0x08 => Ok(Self::Bytes),
            _ => Err(GifDbError::Schema(format!(
                "unknown column type code: {code:#04x}"
            ))),
        }
    }

    /// Renders the canonical type name.
    pub const fn label(self) -> &'static str {
        match self {
            Self::U32 => "u32",
            Self::I32 => "i32",
            Self::U64 => "u64",
            Self::I64 => "i64",
            Self::F64 => "f64",
            Self::Bool => "bool",
            Self::Str => "str",
            Self::Bytes => "bytes",
        }
    }

    /// Converts a JSON value into the expected typed JSON value for comparisons.
    pub fn parse_query_literal(self, literal: &str) -> Result<Value, GifDbError> {
        match self {
            Self::U32 => parse_unsigned(literal, u32::MAX as u64).map(Value::from),
            Self::I32 => parse_signed(literal, i32::MIN as i64, i32::MAX as i64).map(Value::from),
            Self::U64 => parse_unsigned(literal, u64::MAX).map(Value::from),
            Self::I64 => parse_signed(literal, i64::MIN, i64::MAX).map(Value::from),
            Self::F64 => {
                let number = literal
                    .parse::<f64>()
                    .map_err(|error| GifDbError::Query(format!("invalid f64 literal: {error}")))?;
                let json_number = Number::from_f64(number)
                    .ok_or_else(|| GifDbError::Query("f64 literal must be finite".to_string()))?;
                Ok(Value::Number(json_number))
            }
            Self::Bool => match literal {
                "true" => Ok(Value::Bool(true)),
                "false" => Ok(Value::Bool(false)),
                _ => Err(GifDbError::Query(format!(
                    "invalid bool literal: {literal}"
                ))),
            },
            Self::Str => Ok(Value::String(literal.to_string())),
            Self::Bytes => {
                let value: Value = serde_json::from_str(literal).map_err(|error| {
                    GifDbError::Query(format!(
                        "invalid bytes literal, expected json array: {error}"
                    ))
                })?;
                Self::coerce_bytes(&value).map(Value::Array)
            }
        }
    }

    /// Validates and normalizes a JSON value for this column type.
    pub fn normalize_json(self, value: &Value) -> Result<Value, GifDbError> {
        match self {
            Self::U32 => {
                let number = value.as_u64().ok_or_else(|| type_error("u32", value))?;
                if number > u32::MAX as u64 {
                    return Err(GifDbError::TypeMismatch {
                        expected: "u32".to_string(),
                        actual: value.to_string(),
                    });
                }
                Ok(Value::from(number))
            }
            Self::I32 => {
                let number = value.as_i64().ok_or_else(|| type_error("i32", value))?;
                if !(i32::MIN as i64..=i32::MAX as i64).contains(&number) {
                    return Err(GifDbError::TypeMismatch {
                        expected: "i32".to_string(),
                        actual: value.to_string(),
                    });
                }
                Ok(Value::from(number))
            }
            Self::U64 => {
                let number = value.as_u64().ok_or_else(|| type_error("u64", value))?;
                Ok(Value::from(number))
            }
            Self::I64 => {
                let number = value.as_i64().ok_or_else(|| type_error("i64", value))?;
                Ok(Value::from(number))
            }
            Self::F64 => {
                let number = value.as_f64().ok_or_else(|| type_error("f64", value))?;
                let json_number =
                    Number::from_f64(number).ok_or_else(|| GifDbError::TypeMismatch {
                        expected: "f64".to_string(),
                        actual: value.to_string(),
                    })?;
                Ok(Value::Number(json_number))
            }
            Self::Bool => {
                let boolean = value.as_bool().ok_or_else(|| type_error("bool", value))?;
                Ok(Value::Bool(boolean))
            }
            Self::Str => {
                let string = value.as_str().ok_or_else(|| type_error("str", value))?;
                Ok(Value::String(string.to_string()))
            }
            Self::Bytes => Self::coerce_bytes(value).map(Value::Array),
        }
    }

    fn coerce_bytes(value: &Value) -> Result<Vec<Value>, GifDbError> {
        let array = value.as_array().ok_or_else(|| type_error("bytes", value))?;
        let mut normalized = Vec::with_capacity(array.len());

        for item in array {
            let number = item.as_u64().ok_or_else(|| type_error("byte", item))?;
            if number > u8::MAX as u64 {
                return Err(GifDbError::TypeMismatch {
                    expected: "byte".to_string(),
                    actual: item.to_string(),
                });
            }
            normalized.push(Value::from(number));
        }

        Ok(normalized)
    }
}

/// One schema column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnDef {
    /// Column name.
    pub name: String,
    /// Column type.
    pub column_type: ColumnType,
    /// Bit flags as stored in the schema.
    pub flags: u8,
}

impl ColumnDef {
    /// Parses a CLI column spec of the form `name:type`, with optional trailing `!` or `*`.
    pub fn parse_spec(spec: &str) -> Result<Self, GifDbError> {
        let (name, type_and_flags) = spec
            .split_once(':')
            .ok_or_else(|| GifDbError::Schema(format!("invalid column spec: {spec}")))?;
        if name.is_empty() {
            return Err(GifDbError::Schema(
                "column name cannot be empty".to_string(),
            ));
        }

        let mut raw_type = type_and_flags.to_string();
        let mut flags = 0_u8;
        while let Some(last) = raw_type.chars().last() {
            match last {
                '!' => {
                    flags |= COLUMN_FLAG_NOT_NULL;
                    raw_type.pop();
                }
                '*' => {
                    flags |= COLUMN_FLAG_PRIMARY_KEY;
                    raw_type.pop();
                }
                _ => break,
            }
        }

        let column_type = ColumnType::parse(raw_type.as_str())?;
        Ok(Self {
            name: name.to_string(),
            column_type,
            flags,
        })
    }

    /// Renders the column as `name:type`.
    pub fn render(&self) -> String {
        let mut spec = format!("{}:{}", self.name, self.column_type.label());
        if self.flags & COLUMN_FLAG_NOT_NULL != 0 {
            spec.push('!');
        }
        if self.flags & COLUMN_FLAG_PRIMARY_KEY != 0 {
            spec.push('*');
        }
        spec
    }
}

/// Table schema payload stored in a schema frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schema {
    /// Table name.
    pub table_name: String,
    /// Ordered columns.
    pub columns: Vec<ColumnDef>,
}

impl Schema {
    /// Looks up a column by name.
    pub fn column(&self, name: &str) -> Option<&ColumnDef> {
        self.columns.iter().find(|column| column.name == name)
    }

    /// Validates a JSON object for insert operations.
    pub fn validate_row(&self, row: &Map<String, Value>) -> Result<(), GifDbError> {
        if row.len() != self.columns.len() {
            return Err(GifDbError::Schema(format!(
                "expected {} columns, got {}",
                self.columns.len(),
                row.len()
            )));
        }

        for column in &self.columns {
            let value = row.get(&column.name).ok_or_else(|| {
                GifDbError::Schema(format!("missing value for column {}", column.name))
            })?;
            column.column_type.normalize_json(value)?;
        }

        for key in row.keys() {
            if self.column(key).is_none() {
                return Err(GifDbError::Schema(format!("unknown column: {key}")));
            }
        }

        Ok(())
    }

    /// Encodes the schema into a full frame.
    pub fn encode_frame(&self) -> Result<Vec<u8>, GifDbError> {
        let table_name = self.table_name.as_bytes();
        if table_name.len() > u8::MAX as usize {
            return Err(GifDbError::Schema(
                "table name exceeds 255 bytes".to_string(),
            ));
        }

        let mut payload = Vec::new();
        payload.extend_from_slice(
            &FrameHeader {
                frame_type: FrameType::Schema,
                channel: Channel::Na,
            }
            .encode(),
        );
        payload.push(table_name.len() as u8);
        payload.extend_from_slice(table_name);
        payload.extend_from_slice(&(self.columns.len() as u16).to_le_bytes());

        for column in &self.columns {
            let name_bytes = column.name.as_bytes();
            if name_bytes.len() > u8::MAX as usize {
                return Err(GifDbError::Schema(format!(
                    "column name exceeds {} bytes",
                    u8::MAX
                )));
            }

            payload.push(name_bytes.len() as u8);
            payload.extend_from_slice(name_bytes);
            payload.push(column.column_type.code());
            payload.push(column.flags);
        }

        let crc = hash(&payload[FRAME_HEADER_LEN..]);
        payload.extend_from_slice(&crc.to_le_bytes());

        if payload.len() > FRAME_PIXELS {
            return Err(GifDbError::Schema(
                "schema frame exceeds frame capacity".to_string(),
            ));
        }

        let mut frame = vec![0_u8; FRAME_PIXELS];
        frame[..payload.len()].copy_from_slice(&payload);
        Ok(frame)
    }

    /// Decodes a schema frame and validates its checksum.
    pub fn decode_frame(frame: &[u8]) -> Result<Self, GifDbError> {
        if frame.len() != FRAME_PIXELS {
            return Err(GifDbError::InvalidFormat(format!(
                "invalid schema frame size: {}",
                frame.len()
            )));
        }

        let header = FrameHeader::decode(frame)?;
        if header.frame_type != FrameType::Schema {
            return Err(GifDbError::InvalidFormat(
                "frame is not a schema frame".to_string(),
            ));
        }

        let table_name_len = *frame
            .get(FRAME_HEADER_LEN)
            .ok_or_else(|| GifDbError::InvalidFormat("schema frame is truncated".to_string()))?
            as usize;
        let mut offset = FRAME_HEADER_LEN + 1;
        let table_name = String::from_utf8(
            frame
                .get(offset..offset + table_name_len)
                .ok_or_else(|| {
                    GifDbError::InvalidFormat("schema table name is truncated".to_string())
                })?
                .to_vec(),
        )
        .map_err(|error| GifDbError::InvalidFormat(format!("schema name is not utf-8: {error}")))?;
        offset += table_name_len;

        let column_count = read_u16(frame, offset)? as usize;
        offset += 2;

        let mut columns = Vec::with_capacity(column_count);
        for _ in 0..column_count {
            let name_len = *frame.get(offset).ok_or_else(|| {
                GifDbError::InvalidFormat("schema column definition is truncated".to_string())
            })? as usize;
            offset += 1;

            let name = String::from_utf8(
                frame
                    .get(offset..offset + name_len)
                    .ok_or_else(|| {
                        GifDbError::InvalidFormat("schema column name is truncated".to_string())
                    })?
                    .to_vec(),
            )
            .map_err(|error| {
                GifDbError::InvalidFormat(format!("schema column name is not utf-8: {error}"))
            })?;
            offset += name_len;

            let type_code = *frame.get(offset).ok_or_else(|| {
                GifDbError::InvalidFormat("schema type code is missing".to_string())
            })?;
            offset += 1;
            let flags = *frame
                .get(offset)
                .ok_or_else(|| GifDbError::InvalidFormat("schema flags are missing".to_string()))?;
            offset += 1;

            columns.push(ColumnDef {
                name,
                column_type: ColumnType::from_code(type_code)?,
                flags,
            });
        }

        let expected_crc = read_u32(frame, offset)?;
        let actual_crc = hash(&frame[FRAME_HEADER_LEN..offset]);
        if expected_crc != actual_crc {
            return Err(GifDbError::InvalidFormat(
                "schema frame checksum mismatch".to_string(),
            ));
        }

        Ok(Self {
            table_name,
            columns,
        })
    }
}

fn parse_unsigned(literal: &str, max: u64) -> Result<u64, GifDbError> {
    let number = literal
        .parse::<u64>()
        .map_err(|error| GifDbError::Query(format!("invalid unsigned integer literal: {error}")))?;
    if number > max {
        return Err(GifDbError::Query(format!(
            "unsigned integer literal exceeds maximum {max}"
        )));
    }
    Ok(number)
}

fn parse_signed(literal: &str, min: i64, max: i64) -> Result<i64, GifDbError> {
    let number = literal
        .parse::<i64>()
        .map_err(|error| GifDbError::Query(format!("invalid signed integer literal: {error}")))?;
    if !(min..=max).contains(&number) {
        return Err(GifDbError::Query(format!(
            "signed integer literal must be between {min} and {max}"
        )));
    }
    Ok(number)
}

fn type_error(expected: &str, value: &Value) -> GifDbError {
    GifDbError::TypeMismatch {
        expected: expected.to_string(),
        actual: value.to_string(),
    }
}

fn read_u16(bytes: &[u8], offset: usize) -> Result<u16, GifDbError> {
    let slice = bytes
        .get(offset..offset + 2)
        .ok_or_else(|| GifDbError::InvalidFormat("unexpected end of schema frame".to_string()))?;
    let array: [u8; 2] = slice
        .try_into()
        .map_err(|_| GifDbError::InvalidFormat("invalid schema u16 field".to_string()))?;
    Ok(u16::from_le_bytes(array))
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, GifDbError> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| GifDbError::InvalidFormat("unexpected end of schema frame".to_string()))?;
    let array: [u8; 4] = slice
        .try_into()
        .map_err(|_| GifDbError::InvalidFormat("invalid schema u32 field".to_string()))?;
    Ok(u32::from_le_bytes(array))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{ColumnDef, ColumnType, Schema};
    use crate::format::constants::{COLUMN_FLAG_NOT_NULL, COLUMN_FLAG_PRIMARY_KEY, FRAME_PIXELS};
    use crate::format::frame::{Channel, FrameHeader, FrameType};

    #[test]
    fn test_schema_roundtrip() {
        let schema = Schema {
            table_name: "users".to_string(),
            columns: vec![
                ColumnDef {
                    name: "id".to_string(),
                    column_type: ColumnType::U32,
                    flags: 0,
                },
                ColumnDef {
                    name: "name".to_string(),
                    column_type: ColumnType::Str,
                    flags: 1,
                },
            ],
        };

        let encoded = schema.encode_frame().unwrap();
        let decoded = Schema::decode_frame(&encoded).unwrap();

        assert_eq!(decoded, schema);
    }

    #[test]
    fn test_column_type_parse_codes_and_labels() {
        let cases = [
            ("u32", ColumnType::U32),
            ("i32", ColumnType::I32),
            ("u64", ColumnType::U64),
            ("i64", ColumnType::I64),
            ("f64", ColumnType::F64),
            ("bool", ColumnType::Bool),
            ("str", ColumnType::Str),
            ("bytes", ColumnType::Bytes),
        ];

        for (label, column_type) in cases {
            assert_eq!(ColumnType::parse(label).unwrap(), column_type);
            assert_eq!(
                ColumnType::from_code(column_type.code()).unwrap(),
                column_type
            );
            assert_eq!(column_type.label(), label);
        }

        assert!(ColumnType::parse("nope").is_err());
        assert!(ColumnType::from_code(0xFF).is_err());
    }

    #[test]
    fn test_column_type_parse_query_literals_and_normalize_json() {
        assert_eq!(ColumnType::U32.parse_query_literal("5").unwrap(), json!(5));
        assert_eq!(
            ColumnType::I32.parse_query_literal("-5").unwrap(),
            json!(-5)
        );
        assert_eq!(ColumnType::U64.parse_query_literal("9").unwrap(), json!(9));
        assert_eq!(
            ColumnType::I64.parse_query_literal("-9").unwrap(),
            json!(-9)
        );
        assert_eq!(
            ColumnType::F64.parse_query_literal("3.5").unwrap(),
            json!(3.5)
        );
        assert_eq!(
            ColumnType::Bool.parse_query_literal("true").unwrap(),
            json!(true)
        );
        assert_eq!(
            ColumnType::Str.parse_query_literal("demo").unwrap(),
            json!("demo")
        );
        assert_eq!(
            ColumnType::Bytes.parse_query_literal("[1,2,3]").unwrap(),
            json!([1, 2, 3])
        );

        assert!(ColumnType::Bool.parse_query_literal("maybe").is_err());
        assert!(ColumnType::Bytes.parse_query_literal("not-json").is_err());
        assert!(ColumnType::I32.parse_query_literal("999999999999").is_err());

        assert_eq!(
            ColumnType::U32.normalize_json(&json!(12)).unwrap(),
            json!(12)
        );
        assert_eq!(
            ColumnType::I32.normalize_json(&json!(-12)).unwrap(),
            json!(-12)
        );
        assert_eq!(
            ColumnType::U64.normalize_json(&json!(12)).unwrap(),
            json!(12)
        );
        assert_eq!(
            ColumnType::I64.normalize_json(&json!(-12)).unwrap(),
            json!(-12)
        );
        assert_eq!(
            ColumnType::F64.normalize_json(&json!(1.25)).unwrap(),
            json!(1.25)
        );
        assert_eq!(
            ColumnType::Bool.normalize_json(&json!(false)).unwrap(),
            json!(false)
        );
        assert_eq!(
            ColumnType::Str.normalize_json(&json!("demo")).unwrap(),
            json!("demo")
        );
        assert_eq!(
            ColumnType::Bytes.normalize_json(&json!([0, 255])).unwrap(),
            json!([0, 255])
        );

        assert!(ColumnType::U32.normalize_json(&json!(-1)).is_err());
        assert!(ColumnType::Str.normalize_json(&json!(5)).is_err());
        assert!(ColumnType::Bytes.normalize_json(&json!([999])).is_err());
    }

    #[test]
    fn test_column_def_parse_spec_and_render() {
        let column = ColumnDef::parse_spec("id:u32!*").unwrap();
        assert_eq!(column.name, "id");
        assert_eq!(column.column_type, ColumnType::U32);
        assert_eq!(column.flags, COLUMN_FLAG_NOT_NULL | COLUMN_FLAG_PRIMARY_KEY);
        assert_eq!(column.render(), "id:u32!*");

        assert!(ColumnDef::parse_spec("missingtype").is_err());
        assert!(ColumnDef::parse_spec(":u32").is_err());
    }

    #[test]
    fn test_schema_validate_row_and_errors() {
        let schema = Schema {
            table_name: "users".to_string(),
            columns: vec![
                ColumnDef::parse_spec("id:u32").unwrap(),
                ColumnDef::parse_spec("name:str").unwrap(),
            ],
        };

        schema
            .validate_row(json!({"id": 1, "name": "Pavel"}).as_object().unwrap())
            .unwrap();
        assert!(schema.column("id").is_some());
        assert!(schema.column("missing").is_none());

        assert!(schema
            .validate_row(json!({"id": 1}).as_object().unwrap())
            .is_err());
        assert!(schema
            .validate_row(
                json!({"id": 1, "name": "Pavel", "extra": true})
                    .as_object()
                    .unwrap()
            )
            .is_err());
        assert!(schema
            .validate_row(json!({"id": "bad", "name": "Pavel"}).as_object().unwrap())
            .is_err());
    }

    #[test]
    fn test_schema_decode_rejects_invalid_inputs() {
        let schema = Schema {
            table_name: "users".to_string(),
            columns: vec![ColumnDef::parse_spec("id:u32").unwrap()],
        };
        let encoded = schema.encode_frame().unwrap();

        assert!(Schema::decode_frame(&encoded[..FRAME_PIXELS - 1]).is_err());

        let mut wrong_type = vec![0_u8; FRAME_PIXELS];
        wrong_type[0..4].copy_from_slice(
            &FrameHeader {
                frame_type: FrameType::Catalog,
                channel: Channel::Na,
            }
            .encode(),
        );
        assert!(Schema::decode_frame(&wrong_type).is_err());

        let mut bad_crc = encoded.clone();
        let crc_offset = 4 + 1 + "users".len() + 2 + 1 + "id".len() + 1 + 1;
        bad_crc[crc_offset] ^= 0xFF;
        assert!(Schema::decode_frame(&bad_crc).is_err());

        let mut invalid_type = encoded.clone();
        let type_offset = 4 + 1 + "users".len() + 2 + 1 + "id".len();
        invalid_type[type_offset] = 0xFF;
        assert!(Schema::decode_frame(&invalid_type).is_err());
    }

    #[test]
    fn test_schema_encode_rejects_oversized_names() {
        let schema = Schema {
            table_name: "x".repeat(256),
            columns: vec![ColumnDef::parse_spec("id:u32").unwrap()],
        };
        assert!(schema.encode_frame().is_err());

        let schema = Schema {
            table_name: "users".to_string(),
            columns: vec![ColumnDef {
                name: "x".repeat(256),
                column_type: ColumnType::U32,
                flags: 0,
            }],
        };
        assert!(schema.encode_frame().is_err());
    }
}
