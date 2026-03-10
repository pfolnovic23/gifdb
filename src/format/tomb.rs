//! Tombstone frame encoding.

use crc32fast::hash;

use crate::engine::db::GifDbError;
use crate::format::constants::FRAME_PIXELS;
use crate::format::frame::{Channel, FrameHeader, FrameType};

/// A tombstone frame that marks a logical page as deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TombFrame {
    /// Deleted page id.
    pub page_id: u32,
    /// Stable table id.
    pub table_id: u32,
    /// Deletion timestamp as Unix seconds.
    pub deleted_at: u32,
}

impl TombFrame {
    /// Encodes the tombstone into a full frame.
    pub fn encode_frame(self) -> Vec<u8> {
        let mut payload = Vec::new();
        payload.extend_from_slice(
            &FrameHeader {
                frame_type: FrameType::Tomb,
                channel: Channel::Na,
            }
            .encode(),
        );
        payload.extend_from_slice(&self.page_id.to_le_bytes());
        payload.extend_from_slice(&self.table_id.to_le_bytes());
        payload.extend_from_slice(&self.deleted_at.to_le_bytes());
        let crc = hash(&payload[4..]);
        payload.extend_from_slice(&crc.to_le_bytes());

        let mut frame = vec![0_u8; FRAME_PIXELS];
        frame[..payload.len()].copy_from_slice(&payload);
        frame
    }

    /// Decodes a tombstone frame and validates its checksum.
    pub fn decode_frame(frame: &[u8]) -> Result<Self, GifDbError> {
        if frame.len() != FRAME_PIXELS {
            return Err(GifDbError::InvalidFormat(format!(
                "invalid tomb frame size: {}",
                frame.len()
            )));
        }

        let header = FrameHeader::decode(frame)?;
        if header.frame_type != FrameType::Tomb {
            return Err(GifDbError::InvalidFormat(
                "frame is not a tomb frame".to_string(),
            ));
        }

        let page_id = read_u32(frame, 4)?;
        let table_id = read_u32(frame, 8)?;
        let deleted_at = read_u32(frame, 12)?;
        let expected_crc = read_u32(frame, 16)?;
        let actual_crc = hash(&frame[4..16]);
        if expected_crc != actual_crc {
            return Err(GifDbError::InvalidFormat(
                "tomb frame checksum mismatch".to_string(),
            ));
        }

        Ok(Self {
            page_id,
            table_id,
            deleted_at,
        })
    }
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, GifDbError> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| GifDbError::InvalidFormat("unexpected end of tomb frame".to_string()))?;
    let array: [u8; 4] = slice
        .try_into()
        .map_err(|_| GifDbError::InvalidFormat("invalid tomb u32 field".to_string()))?;
    Ok(u32::from_le_bytes(array))
}

#[cfg(test)]
mod tests {
    use super::TombFrame;
    use crate::format::constants::FRAME_PIXELS;
    use crate::format::frame::{Channel, FrameHeader, FrameType};

    #[test]
    fn test_tomb_roundtrip() {
        let tomb = TombFrame {
            page_id: 10,
            table_id: 11,
            deleted_at: 12,
        };
        let encoded = tomb.encode_frame();
        assert_eq!(TombFrame::decode_frame(&encoded).unwrap(), tomb);
    }

    #[test]
    fn test_tomb_rejects_invalid_inputs() {
        let tomb = TombFrame {
            page_id: 10,
            table_id: 11,
            deleted_at: 12,
        };
        let encoded = tomb.encode_frame();
        assert!(TombFrame::decode_frame(&encoded[..FRAME_PIXELS - 1]).is_err());

        let mut wrong_type = vec![0_u8; FRAME_PIXELS];
        wrong_type[0..4].copy_from_slice(
            &FrameHeader {
                frame_type: FrameType::Catalog,
                channel: Channel::Na,
            }
            .encode(),
        );
        assert!(TombFrame::decode_frame(&wrong_type).is_err());

        let mut bad_crc = encoded.clone();
        bad_crc[16] ^= 0xFF;
        assert!(TombFrame::decode_frame(&bad_crc).is_err());
    }
}
