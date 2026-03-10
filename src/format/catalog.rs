//! Catalog frame encoding.

use crc32fast::hash;

use crate::engine::db::GifDbError;
use crate::format::constants::{FRAME_HEADER_LEN, FRAME_PIXELS};
use crate::format::frame::{Channel, FrameHeader, FrameType};

/// Catalog metadata for one table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogEntry {
    /// Stable table identifier used by data and tomb frames.
    pub table_id: u32,
    /// Table name.
    pub name: String,
    /// Frame index of the table schema.
    pub schema_frame: u32,
    /// Frame index of the first data page's R frame, or `0` if the table is empty.
    pub first_data_frame: u32,
    /// Number of live rows in the table.
    pub row_count: u32,
}

/// The catalog frame payload.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catalog {
    /// All registered tables.
    pub entries: Vec<CatalogEntry>,
}

impl Catalog {
    /// Returns the next stable table identifier.
    pub fn next_table_id(&self) -> u32 {
        self.entries
            .iter()
            .map(|entry| entry.table_id)
            .max()
            .map_or(0, |table_id| table_id + 1)
    }

    /// Finds a table by name.
    pub fn get(&self, name: &str) -> Option<&CatalogEntry> {
        self.entries.iter().find(|entry| entry.name == name)
    }

    /// Finds a table by name mutably.
    pub fn get_mut(&mut self, name: &str) -> Option<&mut CatalogEntry> {
        self.entries.iter_mut().find(|entry| entry.name == name)
    }

    /// Finds a table by id.
    pub fn get_by_id(&self, table_id: u32) -> Option<&CatalogEntry> {
        self.entries.iter().find(|entry| entry.table_id == table_id)
    }

    /// Encodes the catalog into a full frame.
    pub fn encode_frame(&self) -> Result<Vec<u8>, GifDbError> {
        let mut payload = Vec::new();
        payload.extend_from_slice(
            &FrameHeader {
                frame_type: FrameType::Catalog,
                channel: Channel::Na,
            }
            .encode(),
        );
        payload.extend_from_slice(&(self.entries.len() as u16).to_le_bytes());

        for entry in &self.entries {
            let name_bytes = entry.name.as_bytes();
            if name_bytes.len() > u8::MAX as usize {
                return Err(GifDbError::InvalidInput(format!(
                    "table name exceeds {} bytes",
                    u8::MAX
                )));
            }

            let mut entry_bytes = Vec::new();
            entry_bytes.extend_from_slice(&entry.table_id.to_le_bytes());
            entry_bytes.push(name_bytes.len() as u8);
            entry_bytes.extend_from_slice(name_bytes);
            entry_bytes.extend_from_slice(&entry.schema_frame.to_le_bytes());
            entry_bytes.extend_from_slice(&entry.first_data_frame.to_le_bytes());
            entry_bytes.extend_from_slice(&entry.row_count.to_le_bytes());
            let entry_crc = hash(&entry_bytes);

            payload.extend_from_slice(&entry_bytes);
            payload.extend_from_slice(&entry_crc.to_le_bytes());
        }

        let frame_crc = hash(&payload[FRAME_HEADER_LEN..]);
        payload.extend_from_slice(&frame_crc.to_le_bytes());

        if payload.len() > FRAME_PIXELS {
            return Err(GifDbError::InvalidInput(
                "catalog frame exceeds frame capacity".to_string(),
            ));
        }

        let mut frame = vec![0_u8; FRAME_PIXELS];
        frame[..payload.len()].copy_from_slice(&payload);
        Ok(frame)
    }

    /// Decodes a catalog frame and validates all checksums.
    pub fn decode_frame(frame: &[u8]) -> Result<Self, GifDbError> {
        if frame.len() != FRAME_PIXELS {
            return Err(GifDbError::InvalidFormat(format!(
                "invalid catalog frame size: {}",
                frame.len()
            )));
        }

        let header = FrameHeader::decode(frame)?;
        if header.frame_type != FrameType::Catalog || header.channel != Channel::Na {
            return Err(GifDbError::InvalidFormat(
                "frame is not a catalog frame".to_string(),
            ));
        }

        let entry_count = read_u16(frame, FRAME_HEADER_LEN)? as usize;
        let mut offset = FRAME_HEADER_LEN + 2;
        let mut entries = Vec::with_capacity(entry_count);

        for _ in 0..entry_count {
            let table_id = read_u32(frame, offset)?;
            offset += 4;

            let name_len = *frame.get(offset).ok_or_else(|| {
                GifDbError::InvalidFormat("unexpected end of catalog entry".to_string())
            })? as usize;
            offset += 1;

            let name_slice = frame.get(offset..offset + name_len).ok_or_else(|| {
                GifDbError::InvalidFormat("unexpected end of catalog table name".to_string())
            })?;
            let name = String::from_utf8(name_slice.to_vec()).map_err(|error| {
                GifDbError::InvalidFormat(format!("catalog table name is not utf-8: {error}"))
            })?;
            offset += name_len;

            let schema_frame = read_u32(frame, offset)?;
            offset += 4;
            let first_data_frame = read_u32(frame, offset)?;
            offset += 4;
            let row_count = read_u32(frame, offset)?;
            offset += 4;
            let expected_crc = read_u32(frame, offset)?;
            offset += 4;

            let mut entry_bytes = Vec::new();
            entry_bytes.extend_from_slice(&table_id.to_le_bytes());
            entry_bytes.push(name_len as u8);
            entry_bytes.extend_from_slice(name.as_bytes());
            entry_bytes.extend_from_slice(&schema_frame.to_le_bytes());
            entry_bytes.extend_from_slice(&first_data_frame.to_le_bytes());
            entry_bytes.extend_from_slice(&row_count.to_le_bytes());
            let actual_crc = hash(&entry_bytes);
            if expected_crc != actual_crc {
                return Err(GifDbError::InvalidFormat(format!(
                    "catalog entry checksum mismatch for table {name}"
                )));
            }

            entries.push(CatalogEntry {
                table_id,
                name,
                schema_frame,
                first_data_frame,
                row_count,
            });
        }

        let expected_frame_crc = read_u32(frame, offset)?;
        let actual_frame_crc = hash(&frame[FRAME_HEADER_LEN..offset]);
        if expected_frame_crc != actual_frame_crc {
            return Err(GifDbError::InvalidFormat(
                "catalog frame checksum mismatch".to_string(),
            ));
        }

        Ok(Self { entries })
    }
}

fn read_u16(bytes: &[u8], offset: usize) -> Result<u16, GifDbError> {
    let end = offset + 2;
    let slice = bytes
        .get(offset..end)
        .ok_or_else(|| GifDbError::InvalidFormat("unexpected end of catalog frame".to_string()))?;
    let array: [u8; 2] = slice
        .try_into()
        .map_err(|_| GifDbError::InvalidFormat("invalid catalog u16 field".to_string()))?;
    Ok(u16::from_le_bytes(array))
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, GifDbError> {
    let end = offset + 4;
    let slice = bytes
        .get(offset..end)
        .ok_or_else(|| GifDbError::InvalidFormat("unexpected end of catalog frame".to_string()))?;
    let array: [u8; 4] = slice
        .try_into()
        .map_err(|_| GifDbError::InvalidFormat("invalid catalog u32 field".to_string()))?;
    Ok(u32::from_le_bytes(array))
}

#[cfg(test)]
mod tests {
    use super::{Catalog, CatalogEntry};
    use crate::format::constants::{FRAME_HEADER_LEN, FRAME_PIXELS};
    use crate::format::frame::{Channel, FrameHeader, FrameType};

    #[test]
    fn test_catalog_roundtrip() {
        let catalog = Catalog {
            entries: vec![
                CatalogEntry {
                    table_id: 7,
                    name: "users".to_string(),
                    schema_frame: 2,
                    first_data_frame: 5,
                    row_count: 10,
                },
                CatalogEntry {
                    table_id: 8,
                    name: "posts".to_string(),
                    schema_frame: 3,
                    first_data_frame: 0,
                    row_count: 0,
                },
            ],
        };

        let encoded = catalog.encode_frame().unwrap();
        let decoded = Catalog::decode_frame(&encoded).unwrap();

        assert_eq!(decoded, catalog);
    }

    #[test]
    fn test_catalog_helpers_and_next_table_id() {
        let mut catalog = Catalog {
            entries: vec![CatalogEntry {
                table_id: 4,
                name: "users".to_string(),
                schema_frame: 2,
                first_data_frame: 5,
                row_count: 1,
            }],
        };

        assert_eq!(catalog.next_table_id(), 5);
        assert_eq!(catalog.get("users").unwrap().table_id, 4);
        catalog.get_mut("users").unwrap().row_count = 9;
        assert_eq!(catalog.get_by_id(4).unwrap().row_count, 9);
        assert!(catalog.get("missing").is_none());
    }

    #[test]
    fn test_catalog_encode_rejects_invalid_inputs() {
        let catalog = Catalog {
            entries: vec![CatalogEntry {
                table_id: 0,
                name: "x".repeat(256),
                schema_frame: 1,
                first_data_frame: 0,
                row_count: 0,
            }],
        };
        assert!(catalog.encode_frame().is_err());

        let huge_catalog = Catalog {
            entries: (0..7000_u32)
                .map(|table_id| CatalogEntry {
                    table_id,
                    name: "table".to_string(),
                    schema_frame: 2,
                    first_data_frame: 0,
                    row_count: 0,
                })
                .collect(),
        };
        assert!(huge_catalog.encode_frame().is_err());
    }

    #[test]
    fn test_catalog_decode_rejects_corruption() {
        let catalog = Catalog {
            entries: vec![CatalogEntry {
                table_id: 7,
                name: "users".to_string(),
                schema_frame: 2,
                first_data_frame: 5,
                row_count: 10,
            }],
        };
        let mut encoded = catalog.encode_frame().unwrap();

        assert!(Catalog::decode_frame(&encoded[..FRAME_PIXELS - 1]).is_err());

        let mut wrong_type = vec![0_u8; FRAME_PIXELS];
        wrong_type[0..4].copy_from_slice(
            &FrameHeader {
                frame_type: FrameType::Schema,
                channel: Channel::Na,
            }
            .encode(),
        );
        assert!(Catalog::decode_frame(&wrong_type).is_err());

        let name_len_offset = FRAME_HEADER_LEN + 2 + 4;
        encoded[name_len_offset] ^= 0x01;
        assert!(Catalog::decode_frame(&encoded).is_err());

        let mut encoded = catalog.encode_frame().unwrap();
        let last_crc_offset = FRAME_HEADER_LEN + 2 + 4 + 1 + "users".len() + 4 + 4 + 4;
        encoded[last_crc_offset] ^= 0xFF;
        assert!(Catalog::decode_frame(&encoded).is_err());

        let mut encoded = catalog.encode_frame().unwrap();
        let frame_crc_offset = FRAME_HEADER_LEN + 2 + 4 + 1 + "users".len() + 4 + 4 + 4 + 4;
        encoded[frame_crc_offset] ^= 0xFF;
        assert!(Catalog::decode_frame(&encoded).is_err());
    }
}
