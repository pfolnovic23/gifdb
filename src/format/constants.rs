//! Shared file format constants.

/// Standard frame magic for non-header frames.
pub const FRAME_MAGIC: [u8; 2] = [0x47, 0x44];
/// Database header magic.
pub const DB_MAGIC: [u8; 3] = [0x47, 0x44, 0x42];
/// Current file format version.
pub const FORMAT_VERSION: u8 = 0x01;

/// Fixed frame width in pixels.
pub const FRAME_WIDTH: u16 = 256;
/// Fixed frame height in pixels.
pub const FRAME_HEIGHT: u16 = 256;
/// Number of pixels in a frame.
pub const FRAME_PIXELS: usize = FRAME_WIDTH as usize * FRAME_HEIGHT as usize;

/// Special frame indices used by every database.
pub const HEADER_FRAME_INDEX: u32 = 0;
/// Special frame index for the catalog.
pub const CATALOG_FRAME_INDEX: u32 = 1;

/// Header bytes used by standalone non-data frames.
pub const FRAME_HEADER_LEN: usize = 4;
/// Header bytes used by data frames.
pub const DATA_HEADER_LEN: usize = 32;
/// Bytes reserved for the database header's structured metadata.
pub const DB_HEADER_STRUCT_LEN: usize = 64;
/// Bytes available for a channel payload inside a data frame.
pub const USABLE_BYTES_PER_CHANNEL_FRAME: usize = FRAME_PIXELS - DATA_HEADER_LEN;
/// Bytes available for a full logical page.
pub const USABLE_BYTES_PER_PAGE: usize = USABLE_BYTES_PER_CHANNEL_FRAME * 3;

/// Maximum bytes reserved for the database name in the header frame.
pub const MAX_DB_NAME_BYTES: usize = 40;

/// GIF image block introducer.
pub const GIF_BLOCK_IMAGE: u8 = 0x2C;
/// GIF extension block introducer.
pub const GIF_BLOCK_EXTENSION: u8 = 0x21;
/// GIF trailer byte.
pub const GIF_BLOCK_TRAILER: u8 = 0x3B;
/// GIF application extension label.
pub const GIF_EXTENSION_APPLICATION: u8 = 0xFF;
/// GIF comment extension label.
pub const GIF_EXTENSION_COMMENT: u8 = 0xFE;
/// GIF graphic control extension label.
pub const GIF_EXTENSION_GRAPHIC_CONTROL: u8 = 0xF9;
/// GIF plain text extension label.
pub const GIF_EXTENSION_PLAIN_TEXT: u8 = 0x01;

/// Application extension identifier used by carrier-mode gifdb files.
pub const CARRIER_APP_IDENTIFIER: [u8; 11] = *b"GIFDB001GDB";
/// Carrier payload envelope magic.
pub const CARRIER_MAGIC: [u8; 4] = *b"GDBX";
/// Carrier payload envelope version.
pub const CARRIER_VERSION: u8 = 0x01;

/// Frame type byte for the database header.
pub const FRAME_TYPE_HEADER: u8 = 0x00;
/// Frame type byte for the catalog.
pub const FRAME_TYPE_CATALOG: u8 = 0x01;
/// Frame type byte for schemas.
pub const FRAME_TYPE_SCHEMA: u8 = 0x02;
/// Frame type byte for data frames.
pub const FRAME_TYPE_DATA: u8 = 0x03;
/// Frame type byte for indexes.
pub const FRAME_TYPE_INDEX: u8 = 0x04;
/// Frame type byte for tombstones.
pub const FRAME_TYPE_TOMB: u8 = 0x05;

/// Data frame channel marker for the red channel.
pub const CHANNEL_R: u8 = 0x00;
/// Data frame channel marker for the green channel.
pub const CHANNEL_G: u8 = 0x01;
/// Data frame channel marker for the blue channel.
pub const CHANNEL_B: u8 = 0x02;
/// Channel marker for frames that are not channelized.
pub const CHANNEL_NA: u8 = 0xFF;

/// Column flag for NOT NULL.
pub const COLUMN_FLAG_NOT_NULL: u8 = 0x01;
/// Column flag for PRIMARY KEY.
pub const COLUMN_FLAG_PRIMARY_KEY: u8 = 0x02;
