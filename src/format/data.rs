//! Data page encoding and row serialization.

use crc32fast::hash;
use serde_json::{Map, Number, Value};

use crate::engine::db::GifDbError;
use crate::format::constants::{DATA_HEADER_LEN, FRAME_PIXELS, USABLE_BYTES_PER_PAGE};
use crate::format::frame::{Channel, FrameHeader, FrameType};
use crate::format::schema::{ColumnType, Schema};

/// Header embedded in all three frames of a logical data page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DataFrameHeader {
    /// Channel stored by this frame.
    pub channel: Channel,
    /// Stable page identifier within the table.
    pub page_id: u32,
    /// Stable table identifier.
    pub table_id: u32,
    /// Payload length after re-interleaving.
    pub payload_len: u32,
    /// Number of rows encoded in this payload.
    pub row_count: u32,
    /// R-frame index of the next page, or `0`.
    pub next_page_frame: u32,
    /// CRC32 of the decoded payload.
    pub payload_crc32: u32,
}

impl DataFrameHeader {
    /// Encodes the header into the 32-byte data frame header region.
    pub fn encode(self) -> [u8; DATA_HEADER_LEN] {
        let mut bytes = [0_u8; DATA_HEADER_LEN];
        let base = FrameHeader {
            frame_type: FrameType::Data,
            channel: self.channel,
        }
        .encode();
        bytes[0..4].copy_from_slice(&base);
        bytes[4..8].copy_from_slice(&self.page_id.to_le_bytes());
        bytes[8..12].copy_from_slice(&self.table_id.to_le_bytes());
        bytes[12..16].copy_from_slice(&self.payload_len.to_le_bytes());
        bytes[16..20].copy_from_slice(&self.row_count.to_le_bytes());
        bytes[20..24].copy_from_slice(&self.next_page_frame.to_le_bytes());
        bytes[24..28].copy_from_slice(&self.payload_crc32.to_le_bytes());
        bytes
    }

    /// Decodes a header from the start of a data frame.
    pub fn decode(frame: &[u8]) -> Result<Self, GifDbError> {
        if frame.len() < DATA_HEADER_LEN {
            return Err(GifDbError::InvalidFormat(
                "data frame is too small".to_string(),
            ));
        }
        let header = FrameHeader::decode(frame)?;
        if header.frame_type != FrameType::Data {
            return Err(GifDbError::InvalidFormat(
                "frame is not a data frame".to_string(),
            ));
        }

        Ok(Self {
            channel: header.channel,
            page_id: read_u32(frame, 4)?,
            table_id: read_u32(frame, 8)?,
            payload_len: read_u32(frame, 12)?,
            row_count: read_u32(frame, 16)?,
            next_page_frame: read_u32(frame, 20)?,
            payload_crc32: read_u32(frame, 24)?,
        })
    }
}

/// Encodes a full logical page into an R/G/B triplet of frames.
pub fn encode_data_triplet(
    table_id: u32,
    page_id: u32,
    row_count: u32,
    next_page_frame: u32,
    payload: &[u8],
) -> Result<[Vec<u8>; 3], GifDbError> {
    if payload.len() > USABLE_BYTES_PER_PAGE {
        return Err(GifDbError::InvalidInput(format!(
            "payload exceeds page capacity: {} > {}",
            payload.len(),
            USABLE_BYTES_PER_PAGE
        )));
    }

    let payload_crc32 = hash(payload);
    let headers = [
        DataFrameHeader {
            channel: Channel::R,
            page_id,
            table_id,
            payload_len: payload.len() as u32,
            row_count,
            next_page_frame,
            payload_crc32,
        },
        DataFrameHeader {
            channel: Channel::G,
            page_id,
            table_id,
            payload_len: payload.len() as u32,
            row_count,
            next_page_frame,
            payload_crc32,
        },
        DataFrameHeader {
            channel: Channel::B,
            page_id,
            table_id,
            payload_len: payload.len() as u32,
            row_count,
            next_page_frame,
            payload_crc32,
        },
    ];
    let channels = split_payload(payload);

    Ok([
        encode_channel_frame(headers[0], &channels.0),
        encode_channel_frame(headers[1], &channels.1),
        encode_channel_frame(headers[2], &channels.2),
    ])
}

/// Decodes a data triplet and validates that all three frames agree.
pub fn decode_data_triplet(
    red_frame: &[u8],
    green_frame: &[u8],
    blue_frame: &[u8],
) -> Result<(DataFrameHeader, Vec<u8>), GifDbError> {
    let red_header = DataFrameHeader::decode(red_frame)?;
    let green_header = DataFrameHeader::decode(green_frame)?;
    let blue_header = DataFrameHeader::decode(blue_frame)?;

    if red_header.channel != Channel::R
        || green_header.channel != Channel::G
        || blue_header.channel != Channel::B
    {
        return Err(GifDbError::InvalidFormat(
            "data triplet channels are out of order".to_string(),
        ));
    }

    if !headers_match(&red_header, &green_header) || !headers_match(&red_header, &blue_header) {
        return Err(GifDbError::InvalidFormat(
            "data triplet headers do not match".to_string(),
        ));
    }

    let payload_len = red_header.payload_len as usize;
    let (red_len, green_len, blue_len) = channel_lengths(payload_len);
    let red_payload = extract_channel(red_frame, red_len)?;
    let green_payload = extract_channel(green_frame, green_len)?;
    let blue_payload = extract_channel(blue_frame, blue_len)?;

    let mut payload = Vec::with_capacity(payload_len);
    let mut red_index = 0;
    let mut green_index = 0;
    let mut blue_index = 0;

    for index in 0..payload_len {
        match index % 3 {
            0 => {
                payload.push(red_payload[red_index]);
                red_index += 1;
            }
            1 => {
                payload.push(green_payload[green_index]);
                green_index += 1;
            }
            _ => {
                payload.push(blue_payload[blue_index]);
                blue_index += 1;
            }
        }
    }

    let actual_crc = hash(&payload);
    if actual_crc != red_header.payload_crc32 {
        return Err(GifDbError::InvalidFormat(
            "data page checksum mismatch".to_string(),
        ));
    }

    Ok((red_header, payload))
}

/// Encodes ordered rows for storage in a data page.
pub fn encode_rows(schema: &Schema, rows: &[Map<String, Value>]) -> Result<Vec<u8>, GifDbError> {
    let mut buffer = Vec::new();

    for row in rows {
        schema.validate_row(row)?;
        for column in &schema.columns {
            let normalized =
                column
                    .column_type
                    .normalize_json(row.get(&column.name).ok_or_else(|| {
                        GifDbError::Schema(format!("missing value for column {}", column.name))
                    })?)?;
            encode_value(&mut buffer, column.column_type, &normalized)?;
        }
    }

    Ok(buffer)
}

/// Decodes rows from a payload using the provided schema.
pub fn decode_rows(
    schema: &Schema,
    payload: &[u8],
    row_count: u32,
) -> Result<Vec<Value>, GifDbError> {
    let mut rows = Vec::with_capacity(row_count as usize);
    let mut offset = 0_usize;

    for _ in 0..row_count {
        let mut row = Map::new();
        for column in &schema.columns {
            let value = decode_value(column.column_type, payload, &mut offset)?;
            row.insert(column.name.clone(), value);
        }
        rows.push(Value::Object(row));
    }

    if offset != payload.len() {
        return Err(GifDbError::InvalidFormat(
            "payload contains trailing bytes after decoding rows".to_string(),
        ));
    }

    Ok(rows)
}

fn encode_channel_frame(header: DataFrameHeader, payload: &[u8]) -> Vec<u8> {
    let mut frame = vec![0_u8; FRAME_PIXELS];
    frame[0..DATA_HEADER_LEN].copy_from_slice(&header.encode());
    frame[DATA_HEADER_LEN..DATA_HEADER_LEN + payload.len()].copy_from_slice(payload);
    frame
}

fn split_payload(payload: &[u8]) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let mut red = Vec::with_capacity(payload.len().div_ceil(3));
    let mut green = Vec::with_capacity(payload.len().div_ceil(3));
    let mut blue = Vec::with_capacity(payload.len() / 3);

    for (index, byte) in payload.iter().enumerate() {
        match index % 3 {
            0 => red.push(*byte),
            1 => green.push(*byte),
            _ => blue.push(*byte),
        }
    }

    (red, green, blue)
}

fn headers_match(left: &DataFrameHeader, right: &DataFrameHeader) -> bool {
    left.page_id == right.page_id
        && left.table_id == right.table_id
        && left.payload_len == right.payload_len
        && left.row_count == right.row_count
        && left.next_page_frame == right.next_page_frame
        && left.payload_crc32 == right.payload_crc32
}

fn channel_lengths(payload_len: usize) -> (usize, usize, usize) {
    let full_groups = payload_len / 3;
    let remainder = payload_len % 3;
    let red = full_groups + usize::from(remainder > 0);
    let green = full_groups + usize::from(remainder > 1);
    let blue = full_groups;
    (red, green, blue)
}

fn extract_channel(frame: &[u8], expected_len: usize) -> Result<Vec<u8>, GifDbError> {
    let slice = frame
        .get(DATA_HEADER_LEN..DATA_HEADER_LEN + expected_len)
        .ok_or_else(|| {
            GifDbError::InvalidFormat("channel frame payload is truncated".to_string())
        })?;
    Ok(slice.to_vec())
}

fn encode_value(
    buffer: &mut Vec<u8>,
    column_type: ColumnType,
    value: &Value,
) -> Result<(), GifDbError> {
    match column_type {
        ColumnType::U32 => buffer.extend_from_slice(
            &(value.as_u64().ok_or_else(|| type_error("u32", value))? as u32).to_le_bytes(),
        ),
        ColumnType::I32 => buffer.extend_from_slice(
            &(value.as_i64().ok_or_else(|| type_error("i32", value))? as i32).to_le_bytes(),
        ),
        ColumnType::U64 => buffer.extend_from_slice(
            &value
                .as_u64()
                .ok_or_else(|| type_error("u64", value))?
                .to_le_bytes(),
        ),
        ColumnType::I64 => buffer.extend_from_slice(
            &value
                .as_i64()
                .ok_or_else(|| type_error("i64", value))?
                .to_le_bytes(),
        ),
        ColumnType::F64 => buffer.extend_from_slice(
            &value
                .as_f64()
                .ok_or_else(|| type_error("f64", value))?
                .to_le_bytes(),
        ),
        ColumnType::Bool => buffer.push(u8::from(
            value.as_bool().ok_or_else(|| type_error("bool", value))?,
        )),
        ColumnType::Str => {
            let string = value.as_str().ok_or_else(|| type_error("str", value))?;
            let bytes = string.as_bytes();
            buffer.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            buffer.extend_from_slice(bytes);
        }
        ColumnType::Bytes => {
            let array = value.as_array().ok_or_else(|| type_error("bytes", value))?;
            buffer.extend_from_slice(&(array.len() as u32).to_le_bytes());
            for item in array {
                let byte = item.as_u64().ok_or_else(|| type_error("byte", item))?;
                if byte > u8::MAX as u64 {
                    return Err(type_error("byte", item));
                }
                buffer.push(byte as u8);
            }
        }
    }
    Ok(())
}

fn decode_value(
    column_type: ColumnType,
    payload: &[u8],
    offset: &mut usize,
) -> Result<Value, GifDbError> {
    match column_type {
        ColumnType::U32 => {
            let value = read_u32(payload, *offset)?;
            *offset += 4;
            Ok(Value::from(value))
        }
        ColumnType::I32 => {
            let value = read_i32(payload, *offset)?;
            *offset += 4;
            Ok(Value::from(value))
        }
        ColumnType::U64 => {
            let value = read_u64(payload, *offset)?;
            *offset += 8;
            Ok(Value::from(value))
        }
        ColumnType::I64 => {
            let value = read_i64(payload, *offset)?;
            *offset += 8;
            Ok(Value::from(value))
        }
        ColumnType::F64 => {
            let value = read_f64(payload, *offset)?;
            *offset += 8;
            let number = Number::from_f64(value)
                .ok_or_else(|| GifDbError::InvalidFormat("stored f64 is not finite".to_string()))?;
            Ok(Value::Number(number))
        }
        ColumnType::Bool => {
            let value = *payload.get(*offset).ok_or_else(|| {
                GifDbError::InvalidFormat("unexpected end of payload decoding bool".to_string())
            })?;
            *offset += 1;
            Ok(Value::Bool(value != 0))
        }
        ColumnType::Str => {
            let len = read_u32(payload, *offset)? as usize;
            *offset += 4;
            let bytes = payload.get(*offset..*offset + len).ok_or_else(|| {
                GifDbError::InvalidFormat("unexpected end of payload decoding string".to_string())
            })?;
            *offset += len;
            let string = String::from_utf8(bytes.to_vec()).map_err(|error| {
                GifDbError::InvalidFormat(format!("stored string is not utf-8: {error}"))
            })?;
            Ok(Value::String(string))
        }
        ColumnType::Bytes => {
            let len = read_u32(payload, *offset)? as usize;
            *offset += 4;
            let bytes = payload.get(*offset..*offset + len).ok_or_else(|| {
                GifDbError::InvalidFormat("unexpected end of payload decoding bytes".to_string())
            })?;
            *offset += len;
            Ok(Value::Array(
                bytes.iter().map(|byte| Value::from(*byte)).collect(),
            ))
        }
    }
}

fn type_error(expected: &str, value: &Value) -> GifDbError {
    GifDbError::TypeMismatch {
        expected: expected.to_string(),
        actual: value.to_string(),
    }
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, GifDbError> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| GifDbError::InvalidFormat("unexpected end of payload".to_string()))?;
    let array: [u8; 4] = slice
        .try_into()
        .map_err(|_| GifDbError::InvalidFormat("invalid u32 payload field".to_string()))?;
    Ok(u32::from_le_bytes(array))
}

fn read_i32(bytes: &[u8], offset: usize) -> Result<i32, GifDbError> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| GifDbError::InvalidFormat("unexpected end of payload".to_string()))?;
    let array: [u8; 4] = slice
        .try_into()
        .map_err(|_| GifDbError::InvalidFormat("invalid i32 payload field".to_string()))?;
    Ok(i32::from_le_bytes(array))
}

fn read_u64(bytes: &[u8], offset: usize) -> Result<u64, GifDbError> {
    let slice = bytes
        .get(offset..offset + 8)
        .ok_or_else(|| GifDbError::InvalidFormat("unexpected end of payload".to_string()))?;
    let array: [u8; 8] = slice
        .try_into()
        .map_err(|_| GifDbError::InvalidFormat("invalid u64 payload field".to_string()))?;
    Ok(u64::from_le_bytes(array))
}

fn read_i64(bytes: &[u8], offset: usize) -> Result<i64, GifDbError> {
    let slice = bytes
        .get(offset..offset + 8)
        .ok_or_else(|| GifDbError::InvalidFormat("unexpected end of payload".to_string()))?;
    let array: [u8; 8] = slice
        .try_into()
        .map_err(|_| GifDbError::InvalidFormat("invalid i64 payload field".to_string()))?;
    Ok(i64::from_le_bytes(array))
}

fn read_f64(bytes: &[u8], offset: usize) -> Result<f64, GifDbError> {
    let slice = bytes
        .get(offset..offset + 8)
        .ok_or_else(|| GifDbError::InvalidFormat("unexpected end of payload".to_string()))?;
    let array: [u8; 8] = slice
        .try_into()
        .map_err(|_| GifDbError::InvalidFormat("invalid f64 payload field".to_string()))?;
    Ok(f64::from_le_bytes(array))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{decode_data_triplet, decode_rows, encode_data_triplet, encode_rows};
    use crate::format::schema::{ColumnDef, ColumnType, Schema};
    use crate::format::{constants::USABLE_BYTES_PER_PAGE, data::DataFrameHeader, frame::Channel};

    #[test]
    fn test_data_triplet_roundtrip() {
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
                    flags: 0,
                },
            ],
        };
        let row = json!({"id": 1, "name": "Pavel"})
            .as_object()
            .unwrap()
            .clone();

        let payload = encode_rows(&schema, &[row]).unwrap();
        let encoded = encode_data_triplet(3, 4, 1, 0, &payload).unwrap();
        let (header, decoded_payload) =
            decode_data_triplet(&encoded[0], &encoded[1], &encoded[2]).unwrap();
        let rows = decode_rows(&schema, &decoded_payload, header.row_count).unwrap();

        assert_eq!(header.table_id, 3);
        assert_eq!(header.page_id, 4);
        assert_eq!(rows, vec![json!({"id": 1, "name": "Pavel"})]);
    }

    #[test]
    fn test_encode_rows_and_decode_rows_all_types_multiple_rows() {
        let schema = Schema {
            table_name: "all_types".to_string(),
            columns: vec![
                ColumnDef::parse_spec("u32_col:u32").unwrap(),
                ColumnDef::parse_spec("i32_col:i32").unwrap(),
                ColumnDef::parse_spec("u64_col:u64").unwrap(),
                ColumnDef::parse_spec("i64_col:i64").unwrap(),
                ColumnDef::parse_spec("f64_col:f64").unwrap(),
                ColumnDef::parse_spec("bool_col:bool").unwrap(),
                ColumnDef::parse_spec("str_col:str").unwrap(),
                ColumnDef::parse_spec("bytes_col:bytes").unwrap(),
            ],
        };
        let rows = vec![
            json!({
                "u32_col": 1,
                "i32_col": -1,
                "u64_col": 10,
                "i64_col": -10,
                "f64_col": 1.5,
                "bool_col": true,
                "str_col": "alpha",
                "bytes_col": [1, 2, 3]
            })
            .as_object()
            .unwrap()
            .clone(),
            json!({
                "u32_col": 2,
                "i32_col": -2,
                "u64_col": 20,
                "i64_col": -20,
                "f64_col": 2.5,
                "bool_col": false,
                "str_col": "beta",
                "bytes_col": [4, 5]
            })
            .as_object()
            .unwrap()
            .clone(),
        ];

        let payload = encode_rows(&schema, &rows).unwrap();
        let decoded = decode_rows(&schema, &payload, 2).unwrap();

        assert_eq!(
            decoded,
            vec![
                json!({
                    "u32_col": 1,
                    "i32_col": -1,
                    "u64_col": 10,
                    "i64_col": -10,
                    "f64_col": 1.5,
                    "bool_col": true,
                    "str_col": "alpha",
                    "bytes_col": [1, 2, 3]
                }),
                json!({
                    "u32_col": 2,
                    "i32_col": -2,
                    "u64_col": 20,
                    "i64_col": -20,
                    "f64_col": 2.5,
                    "bool_col": false,
                    "str_col": "beta",
                    "bytes_col": [4, 5]
                })
            ]
        );
    }

    #[test]
    fn test_data_triplet_rejects_invalid_inputs() {
        assert!(encode_data_triplet(1, 2, 1, 0, &vec![0_u8; USABLE_BYTES_PER_PAGE + 1]).is_err());

        let payload = vec![1_u8, 2, 3, 4];
        let encoded = encode_data_triplet(1, 2, 1, 0, &payload).unwrap();

        let mut wrong_channel = encoded.clone();
        wrong_channel[1][3] = Channel::B.as_byte();
        assert!(
            decode_data_triplet(&wrong_channel[0], &wrong_channel[1], &wrong_channel[2]).is_err()
        );

        let mut mismatched_header = encoded.clone();
        mismatched_header[1][4..8].copy_from_slice(&99_u32.to_le_bytes());
        assert!(decode_data_triplet(
            &mismatched_header[0],
            &mismatched_header[1],
            &mismatched_header[2]
        )
        .is_err());

        let mut bad_checksum = encoded.clone();
        bad_checksum[0][crate::format::constants::DATA_HEADER_LEN] ^= 0xFF;
        assert!(decode_data_triplet(&bad_checksum[0], &bad_checksum[1], &bad_checksum[2]).is_err());

        let truncated = encoded[0][..crate::format::constants::DATA_HEADER_LEN].to_vec();
        assert!(decode_data_triplet(&truncated, &encoded[1], &encoded[2]).is_err());
    }

    #[test]
    fn test_encode_rows_and_decode_rows_reject_invalid_payloads() {
        let schema = Schema {
            table_name: "users".to_string(),
            columns: vec![
                ColumnDef::parse_spec("id:u32").unwrap(),
                ColumnDef::parse_spec("name:str").unwrap(),
            ],
        };

        assert!(encode_rows(
            &schema,
            &[json!({"id": "bad", "name": "Pavel"})
                .as_object()
                .unwrap()
                .clone()]
        )
        .is_err());

        let mut payload = encode_rows(
            &schema,
            &[json!({"id": 1, "name": "Pavel"})
                .as_object()
                .unwrap()
                .clone()],
        )
        .unwrap();
        payload.push(0);
        assert!(decode_rows(&schema, &payload, 1).is_err());
    }

    #[test]
    fn test_data_frame_header_roundtrip() {
        let header = DataFrameHeader {
            channel: Channel::G,
            page_id: 7,
            table_id: 8,
            payload_len: 15,
            row_count: 2,
            next_page_frame: 9,
            payload_crc32: 10,
        };
        let encoded = header.encode();
        assert_eq!(DataFrameHeader::decode(&encoded).unwrap(), header);
    }
}
