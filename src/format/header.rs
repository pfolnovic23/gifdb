//! Database header frame encoding.

use crc32fast::hash;

use crate::engine::db::GifDbError;
use crate::format::constants::{
    DB_HEADER_STRUCT_LEN, DB_MAGIC, FORMAT_VERSION, FRAME_PIXELS, MAX_DB_NAME_BYTES,
};

/// Metadata stored in frame 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbHeader {
    /// Format version stored in the file.
    pub format_version: u8,
    /// Total number of frames in the GIF file.
    pub total_frames: u32,
    /// Number of cataloged tables.
    pub table_count: u32,
    /// Creation timestamp as Unix seconds.
    pub created_at: u32,
    /// Last modification timestamp as Unix seconds.
    pub modified_at: u32,
    /// User-visible database name.
    pub name: String,
}

impl DbHeader {
    /// Constructs a new header with the current format version.
    pub fn new(name: String, timestamp: u32) -> Self {
        Self {
            format_version: FORMAT_VERSION,
            total_frames: 0,
            table_count: 0,
            created_at: timestamp,
            modified_at: timestamp,
            name,
        }
    }

    /// Encodes the header into a full frame.
    pub fn encode_frame(&self) -> Result<Vec<u8>, GifDbError> {
        let name_bytes = self.name.as_bytes();
        if name_bytes.len() > MAX_DB_NAME_BYTES {
            return Err(GifDbError::InvalidInput(format!(
                "database name exceeds {MAX_DB_NAME_BYTES} bytes"
            )));
        }

        let mut frame = vec![0_u8; FRAME_PIXELS];
        frame[0..3].copy_from_slice(&DB_MAGIC);
        frame[3] = self.format_version;
        frame[4..8].copy_from_slice(&self.total_frames.to_le_bytes());
        frame[8..12].copy_from_slice(&self.table_count.to_le_bytes());
        frame[12..16].copy_from_slice(&self.created_at.to_le_bytes());
        frame[16..20].copy_from_slice(&self.modified_at.to_le_bytes());

        let checksum = hash(&frame[0..20]);
        frame[20..24].copy_from_slice(&checksum.to_le_bytes());
        frame[24..24 + name_bytes.len()].copy_from_slice(name_bytes);

        debug_assert_eq!(DB_HEADER_STRUCT_LEN, 64);
        Ok(frame)
    }

    /// Decodes a header frame and validates its checksum.
    pub fn decode_frame(frame: &[u8]) -> Result<Self, GifDbError> {
        if frame.len() != FRAME_PIXELS {
            return Err(GifDbError::InvalidFormat(format!(
                "invalid header frame size: {}",
                frame.len()
            )));
        }
        if frame[0..3] != DB_MAGIC {
            return Err(GifDbError::InvalidFormat(
                "database header magic mismatch".to_string(),
            ));
        }
        if frame[3] != FORMAT_VERSION {
            return Err(GifDbError::InvalidFormat(format!(
                "unsupported format version: {}",
                frame[3]
            )));
        }

        let expected_crc = u32::from_le_bytes(
            frame[20..24]
                .try_into()
                .map_err(|_| GifDbError::InvalidFormat("invalid header checksum".to_string()))?,
        );
        let actual_crc = hash(&frame[0..20]);
        if expected_crc != actual_crc {
            return Err(GifDbError::InvalidFormat(
                "database header checksum mismatch".to_string(),
            ));
        }

        let total_frames = read_u32(frame, 4)?;
        let table_count = read_u32(frame, 8)?;
        let created_at = read_u32(frame, 12)?;
        let modified_at = read_u32(frame, 16)?;

        let name_end = frame[24..24 + MAX_DB_NAME_BYTES]
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(MAX_DB_NAME_BYTES);
        let name = String::from_utf8(frame[24..24 + name_end].to_vec()).map_err(|error| {
            GifDbError::InvalidFormat(format!("database name is not valid utf-8: {error}"))
        })?;

        Ok(Self {
            format_version: frame[3],
            total_frames,
            table_count,
            created_at,
            modified_at,
            name,
        })
    }
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, GifDbError> {
    let end = offset + 4;
    let slice = bytes.get(offset..end).ok_or_else(|| {
        GifDbError::InvalidFormat("unexpected end of database header".to_string())
    })?;
    let array: [u8; 4] = slice
        .try_into()
        .map_err(|_| GifDbError::InvalidFormat("invalid database header field".to_string()))?;
    Ok(u32::from_le_bytes(array))
}

#[cfg(test)]
mod tests {
    use super::DbHeader;
    use crate::format::constants::{DB_MAGIC, FORMAT_VERSION, FRAME_PIXELS, MAX_DB_NAME_BYTES};

    #[test]
    fn test_header_roundtrip() {
        let header = DbHeader {
            format_version: 1,
            total_frames: 9,
            table_count: 2,
            created_at: 100,
            modified_at: 200,
            name: "demo".to_string(),
        };

        let encoded = header.encode_frame().unwrap();
        let decoded = DbHeader::decode_frame(&encoded).unwrap();

        assert_eq!(decoded, header);
    }

    #[test]
    fn test_header_new_initializes_defaults() {
        let header = DbHeader::new("demo".to_string(), 123);
        assert_eq!(header.format_version, FORMAT_VERSION);
        assert_eq!(header.total_frames, 0);
        assert_eq!(header.table_count, 0);
        assert_eq!(header.created_at, 123);
        assert_eq!(header.modified_at, 123);
        assert_eq!(header.name, "demo");
    }

    #[test]
    fn test_header_rejects_long_name() {
        let header = DbHeader::new("x".repeat(MAX_DB_NAME_BYTES + 1), 1);
        assert!(header.encode_frame().is_err());
    }

    #[test]
    fn test_header_decode_rejects_invalid_variants() {
        assert!(DbHeader::decode_frame(&[0_u8; 1]).is_err());

        let mut wrong_magic = vec![0_u8; FRAME_PIXELS];
        wrong_magic[0..3].copy_from_slice(b"BAD");
        wrong_magic[3] = FORMAT_VERSION;
        assert!(DbHeader::decode_frame(&wrong_magic).is_err());

        let mut unsupported = DbHeader::new("demo".to_string(), 1).encode_frame().unwrap();
        unsupported[3] = FORMAT_VERSION + 1;
        assert!(DbHeader::decode_frame(&unsupported).is_err());

        let mut bad_checksum = DbHeader::new("demo".to_string(), 1).encode_frame().unwrap();
        bad_checksum[20] ^= 0xFF;
        assert!(DbHeader::decode_frame(&bad_checksum).is_err());

        let mut invalid_utf8 = vec![0_u8; FRAME_PIXELS];
        invalid_utf8[0..3].copy_from_slice(&DB_MAGIC);
        invalid_utf8[3] = FORMAT_VERSION;
        invalid_utf8[24] = 0xFF;
        let crc = crc32fast::hash(&invalid_utf8[0..20]);
        invalid_utf8[20..24].copy_from_slice(&crc.to_le_bytes());
        assert!(DbHeader::decode_frame(&invalid_utf8).is_err());
    }
}
