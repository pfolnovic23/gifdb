//! Shared frame headers and discriminators.

use crate::engine::db::GifDbError;
use crate::format::constants::{
    CHANNEL_B, CHANNEL_G, CHANNEL_NA, CHANNEL_R, DB_MAGIC, FRAME_HEADER_LEN, FRAME_MAGIC,
    FRAME_TYPE_CATALOG, FRAME_TYPE_DATA, FRAME_TYPE_HEADER, FRAME_TYPE_INDEX, FRAME_TYPE_SCHEMA,
    FRAME_TYPE_TOMB,
};

/// Logical frame types used inside a gifdb file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameType {
    /// Frame 0: database metadata.
    Header,
    /// Frame 1: table catalog.
    Catalog,
    /// Table schema frame.
    Schema,
    /// A data channel frame.
    Data,
    /// An index frame.
    Index,
    /// A tombstone frame.
    Tomb,
}

impl FrameType {
    /// Converts a frame type into its on-disk byte.
    pub const fn as_byte(self) -> u8 {
        match self {
            Self::Header => FRAME_TYPE_HEADER,
            Self::Catalog => FRAME_TYPE_CATALOG,
            Self::Schema => FRAME_TYPE_SCHEMA,
            Self::Data => FRAME_TYPE_DATA,
            Self::Index => FRAME_TYPE_INDEX,
            Self::Tomb => FRAME_TYPE_TOMB,
        }
    }

    /// Parses a frame type byte.
    pub fn from_byte(value: u8) -> Result<Self, GifDbError> {
        match value {
            FRAME_TYPE_HEADER => Ok(Self::Header),
            FRAME_TYPE_CATALOG => Ok(Self::Catalog),
            FRAME_TYPE_SCHEMA => Ok(Self::Schema),
            FRAME_TYPE_DATA => Ok(Self::Data),
            FRAME_TYPE_INDEX => Ok(Self::Index),
            FRAME_TYPE_TOMB => Ok(Self::Tomb),
            _ => Err(GifDbError::InvalidFormat(format!(
                "unknown frame type byte: {value:#04x}"
            ))),
        }
    }

    /// Human-readable label used by inspection output.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Header => "HEADER",
            Self::Catalog => "CATALOG",
            Self::Schema => "SCHEMA",
            Self::Data => "DATA",
            Self::Index => "INDEX",
            Self::Tomb => "TOMB",
        }
    }
}

/// Channel identifier used by data frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    /// Red channel frame.
    R,
    /// Green channel frame.
    G,
    /// Blue channel frame.
    B,
    /// Not applicable for standalone frames.
    Na,
}

impl Channel {
    /// Converts a channel into its on-disk byte.
    pub const fn as_byte(self) -> u8 {
        match self {
            Self::R => CHANNEL_R,
            Self::G => CHANNEL_G,
            Self::B => CHANNEL_B,
            Self::Na => CHANNEL_NA,
        }
    }

    /// Parses a channel byte.
    pub fn from_byte(value: u8) -> Result<Self, GifDbError> {
        match value {
            CHANNEL_R => Ok(Self::R),
            CHANNEL_G => Ok(Self::G),
            CHANNEL_B => Ok(Self::B),
            CHANNEL_NA => Ok(Self::Na),
            _ => Err(GifDbError::InvalidFormat(format!(
                "unknown channel byte: {value:#04x}"
            ))),
        }
    }

    /// Human-readable channel label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::R => "R",
            Self::G => "G",
            Self::B => "B",
            Self::Na => "-",
        }
    }
}

/// Standard 4-byte header for non-database-header frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameHeader {
    /// The logical frame type.
    pub frame_type: FrameType,
    /// The channel marker.
    pub channel: Channel,
}

impl FrameHeader {
    /// Encodes the frame header into bytes.
    pub fn encode(self) -> [u8; FRAME_HEADER_LEN] {
        [
            FRAME_MAGIC[0],
            FRAME_MAGIC[1],
            self.frame_type.as_byte(),
            self.channel.as_byte(),
        ]
    }

    /// Decodes the frame header from the start of a frame.
    pub fn decode(bytes: &[u8]) -> Result<Self, GifDbError> {
        if bytes.len() < FRAME_HEADER_LEN {
            return Err(GifDbError::InvalidFormat(
                "frame is too small to contain a header".to_string(),
            ));
        }
        if bytes[0..2] != FRAME_MAGIC {
            return Err(GifDbError::InvalidFormat(
                "frame magic mismatch".to_string(),
            ));
        }

        Ok(Self {
            frame_type: FrameType::from_byte(bytes[2])?,
            channel: Channel::from_byte(bytes[3])?,
        })
    }
}

/// Classifies a raw frame without fully decoding it.
pub fn classify_frame(frame: &[u8]) -> Result<FrameType, GifDbError> {
    if frame.len() < FRAME_HEADER_LEN {
        return Err(GifDbError::InvalidFormat(
            "frame is too small to classify".to_string(),
        ));
    }
    if frame[0..3] == DB_MAGIC {
        return Ok(FrameType::Header);
    }
    FrameHeader::decode(frame).map(|header| header.frame_type)
}

#[cfg(test)]
mod tests {
    use super::{classify_frame, Channel, FrameHeader, FrameType};
    use crate::format::constants::{DB_MAGIC, FRAME_HEADER_LEN, FRAME_PIXELS};

    #[test]
    fn test_frame_type_and_channel_roundtrip() {
        let frame_types = [
            FrameType::Header,
            FrameType::Catalog,
            FrameType::Schema,
            FrameType::Data,
            FrameType::Index,
            FrameType::Tomb,
        ];
        for frame_type in frame_types {
            assert_eq!(
                FrameType::from_byte(frame_type.as_byte()).unwrap(),
                frame_type
            );
            assert!(!frame_type.label().is_empty());
        }

        let channels = [Channel::R, Channel::G, Channel::B, Channel::Na];
        for channel in channels {
            assert_eq!(Channel::from_byte(channel.as_byte()).unwrap(), channel);
            assert!(!channel.label().is_empty());
        }
    }

    #[test]
    fn test_frame_header_decode_and_classify() {
        let header = FrameHeader {
            frame_type: FrameType::Schema,
            channel: Channel::Na,
        };
        let encoded = header.encode();
        assert_eq!(FrameHeader::decode(&encoded).unwrap(), header);

        let mut header_frame = vec![0_u8; FRAME_PIXELS];
        header_frame[0..3].copy_from_slice(&DB_MAGIC);
        assert_eq!(classify_frame(&header_frame).unwrap(), FrameType::Header);

        let mut schema_frame = vec![0_u8; FRAME_PIXELS];
        schema_frame[0..FRAME_HEADER_LEN].copy_from_slice(&encoded);
        assert_eq!(classify_frame(&schema_frame).unwrap(), FrameType::Schema);
    }

    #[test]
    fn test_frame_header_rejects_invalid_inputs() {
        assert!(FrameHeader::decode(&[0_u8; 3]).is_err());

        let mut wrong_magic = vec![0_u8; FRAME_HEADER_LEN];
        wrong_magic[2] = FrameType::Catalog.as_byte();
        wrong_magic[3] = Channel::Na.as_byte();
        assert!(FrameHeader::decode(&wrong_magic).is_err());

        let mut invalid_type = FrameHeader {
            frame_type: FrameType::Catalog,
            channel: Channel::Na,
        }
        .encode();
        invalid_type[2] = 0xFE;
        assert!(FrameHeader::decode(&invalid_type).is_err());

        let mut invalid_channel = FrameHeader {
            frame_type: FrameType::Catalog,
            channel: Channel::Na,
        }
        .encode();
        invalid_channel[3] = 0x7E;
        assert!(FrameHeader::decode(&invalid_channel).is_err());

        assert!(classify_frame(&[0_u8; 2]).is_err());
    }
}
