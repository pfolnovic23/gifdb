//! Index frame encoding.

use crc32fast::hash;

use crate::engine::db::GifDbError;
use crate::format::constants::FRAME_PIXELS;
use crate::format::frame::{Channel, FrameHeader, FrameType};

/// One index entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexEntry {
    /// Encoded key bytes.
    pub key_bytes: Vec<u8>,
    /// R-frame index of the target page.
    pub frame_index: u32,
}

/// A sorted standalone index frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexFrame {
    /// Stable table id.
    pub table_id: u32,
    /// Indexed column index.
    pub column_index: u8,
    /// Sorted entries.
    pub entries: Vec<IndexEntry>,
}

impl IndexFrame {
    /// Encodes the index into a full frame.
    pub fn encode_frame(&self) -> Result<Vec<u8>, GifDbError> {
        let mut payload = Vec::new();
        payload.extend_from_slice(
            &FrameHeader {
                frame_type: FrameType::Index,
                channel: Channel::Na,
            }
            .encode(),
        );
        payload.extend_from_slice(&self.table_id.to_le_bytes());
        payload.push(self.column_index);
        payload.extend_from_slice(&(self.entries.len() as u32).to_le_bytes());

        for entry in &self.entries {
            payload.extend_from_slice(&(entry.key_bytes.len() as u32).to_le_bytes());
            payload.extend_from_slice(&entry.key_bytes);
            payload.extend_from_slice(&entry.frame_index.to_le_bytes());
        }

        let crc = hash(&payload[4..]);
        payload.extend_from_slice(&crc.to_le_bytes());

        if payload.len() > FRAME_PIXELS {
            return Err(GifDbError::InvalidInput(
                "index frame exceeds frame capacity".to_string(),
            ));
        }

        let mut frame = vec![0_u8; FRAME_PIXELS];
        frame[..payload.len()].copy_from_slice(&payload);
        Ok(frame)
    }

    /// Decodes an index frame.
    pub fn decode_frame(frame: &[u8]) -> Result<Self, GifDbError> {
        if frame.len() != FRAME_PIXELS {
            return Err(GifDbError::InvalidFormat(format!(
                "invalid index frame size: {}",
                frame.len()
            )));
        }

        let header = FrameHeader::decode(frame)?;
        if header.frame_type != FrameType::Index {
            return Err(GifDbError::InvalidFormat(
                "frame is not an index frame".to_string(),
            ));
        }

        let table_id = read_u32(frame, 4)?;
        let column_index = *frame
            .get(8)
            .ok_or_else(|| GifDbError::InvalidFormat("index frame is truncated".to_string()))?;
        let entry_count = read_u32(frame, 9)? as usize;
        let mut offset = 13;
        let mut entries = Vec::with_capacity(entry_count);

        for _ in 0..entry_count {
            let key_len = read_u32(frame, offset)? as usize;
            offset += 4;
            let key_bytes = frame
                .get(offset..offset + key_len)
                .ok_or_else(|| GifDbError::InvalidFormat("index entry is truncated".to_string()))?
                .to_vec();
            offset += key_len;
            let frame_index = read_u32(frame, offset)?;
            offset += 4;
            entries.push(IndexEntry {
                key_bytes,
                frame_index,
            });
        }

        let expected_crc = read_u32(frame, offset)?;
        let actual_crc = hash(&frame[4..offset]);
        if expected_crc != actual_crc {
            return Err(GifDbError::InvalidFormat(
                "index frame checksum mismatch".to_string(),
            ));
        }

        Ok(Self {
            table_id,
            column_index,
            entries,
        })
    }
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, GifDbError> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| GifDbError::InvalidFormat("unexpected end of index frame".to_string()))?;
    let array: [u8; 4] = slice
        .try_into()
        .map_err(|_| GifDbError::InvalidFormat("invalid index u32 field".to_string()))?;
    Ok(u32::from_le_bytes(array))
}

#[cfg(test)]
mod tests {
    use super::{IndexEntry, IndexFrame};
    use crate::format::constants::FRAME_PIXELS;
    use crate::format::frame::{Channel, FrameHeader, FrameType};

    #[test]
    fn test_index_roundtrip() {
        let index = IndexFrame {
            table_id: 7,
            column_index: 2,
            entries: vec![
                IndexEntry {
                    key_bytes: b"alpha".to_vec(),
                    frame_index: 10,
                },
                IndexEntry {
                    key_bytes: b"beta".to_vec(),
                    frame_index: 20,
                },
            ],
        };

        let encoded = index.encode_frame().unwrap();
        let decoded = IndexFrame::decode_frame(&encoded).unwrap();
        assert_eq!(decoded, index);
    }

    #[test]
    fn test_index_rejects_invalid_inputs() {
        let oversized = IndexFrame {
            table_id: 1,
            column_index: 0,
            entries: vec![IndexEntry {
                key_bytes: vec![1_u8; FRAME_PIXELS],
                frame_index: 1,
            }],
        };
        assert!(oversized.encode_frame().is_err());

        let index = IndexFrame {
            table_id: 7,
            column_index: 2,
            entries: vec![IndexEntry {
                key_bytes: b"alpha".to_vec(),
                frame_index: 10,
            }],
        };
        let encoded = index.encode_frame().unwrap();
        assert!(IndexFrame::decode_frame(&encoded[..FRAME_PIXELS - 1]).is_err());

        let mut wrong_type = vec![0_u8; FRAME_PIXELS];
        wrong_type[0..4].copy_from_slice(
            &FrameHeader {
                frame_type: FrameType::Schema,
                channel: Channel::Na,
            }
            .encode(),
        );
        assert!(IndexFrame::decode_frame(&wrong_type).is_err());

        let mut bad_crc = encoded.clone();
        let crc_offset = 4 + 4 + 1 + 4 + 4 + "alpha".len() + 4;
        bad_crc[crc_offset] ^= 0xFF;
        assert!(IndexFrame::decode_frame(&bad_crc).is_err());

        let mut truncated = encoded.clone();
        truncated[13] = 0xFF;
        truncated[14] = 0xFF;
        truncated[15] = 0xFF;
        truncated[16] = 0x7F;
        assert!(IndexFrame::decode_frame(&truncated).is_err());
    }
}
