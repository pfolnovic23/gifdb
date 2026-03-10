//! Raw GIF helpers for fixed-frame tests and arbitrary carrier-mode storage.

use std::borrow::Cow;
use std::fs::{self, File};
use std::path::Path;

use crc32fast::hash;
use gif::{ColorOutput, DecodeOptions, Encoder, Frame, Repeat};

use crate::engine::db::GifDbError;
use crate::format::constants::{
    CARRIER_APP_IDENTIFIER, CARRIER_MAGIC, CARRIER_VERSION, FRAME_HEIGHT, FRAME_PIXELS,
    FRAME_WIDTH, GIF_BLOCK_EXTENSION, GIF_BLOCK_IMAGE, GIF_BLOCK_TRAILER,
    GIF_EXTENSION_APPLICATION, GIF_EXTENSION_COMMENT, GIF_EXTENSION_GRAPHIC_CONTROL,
    GIF_EXTENSION_PLAIN_TEXT,
};

const CARRIER_HEADER_LEN: usize = 4 + 1 + 8 + 4;
const MINIMAL_CARRIER_GIF: &[u8] = &[
    0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x01, 0x00, 0x01, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00,
    0xFF, 0xFF, 0xFF, 0x21, 0xF9, 0x04, 0x01, 0x00, 0x00, 0x00, 0x00, 0x2C, 0x00, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x01, 0x00, 0x00, 0x02, 0x02, 0x4C, 0x01, 0x00, 0x3B,
];

/// A carrier GIF with optional attached gifdb virtual frames.
#[derive(Debug, Clone)]
pub struct CarrierGif {
    /// The original GIF bytes without any gifdb application extension.
    pub carrier_bytes: Vec<u8>,
    /// Decoded virtual frames stored inside the carrier, if present.
    pub db_frames: Option<Vec<Vec<u8>>>,
}

/// Stateless helper for fixed-frame GIF tests and carrier GIF persistence.
#[derive(Debug, Default, Clone, Copy)]
pub struct GifCodec;

impl GifCodec {
    /// Builds the fixed 256-entry grayscale identity palette.
    pub fn identity_palette() -> Vec<u8> {
        let mut palette = Vec::with_capacity(256 * 3);
        for value in 0..=u8::MAX {
            palette.extend_from_slice(&[value, value, value]);
        }
        palette
    }

    /// Reads all frames from a strict fixed-size gifdb-style GIF file.
    pub fn read_frames<P: AsRef<Path>>(path: P) -> Result<Vec<Vec<u8>>, GifDbError> {
        let file = File::open(path)?;
        let mut options = DecodeOptions::new();
        options.set_color_output(ColorOutput::Indexed);

        let mut decoder = options
            .read_info(file)
            .map_err(|error| GifDbError::Gif(error.to_string()))?;
        let mut frames = Vec::new();

        while let Some(frame) = decoder
            .read_next_frame()
            .map_err(|error| GifDbError::Gif(error.to_string()))?
        {
            if frame.width != FRAME_WIDTH || frame.height != FRAME_HEIGHT {
                return Err(GifDbError::InvalidFormat(format!(
                    "unexpected frame dimensions: {}x{}",
                    frame.width, frame.height
                )));
            }
            if frame.buffer.len() != FRAME_PIXELS {
                return Err(GifDbError::InvalidFormat(format!(
                    "unexpected decoded frame size: {}",
                    frame.buffer.len()
                )));
            }
            frames.push(frame.buffer.to_vec());
        }

        Ok(frames)
    }

    /// Writes a strict fixed-size frame GIF, used by low-level tests only.
    pub fn write_frames<P: AsRef<Path>>(path: P, frames: &[Vec<u8>]) -> Result<(), GifDbError> {
        for frame in frames {
            if frame.len() != FRAME_PIXELS {
                return Err(GifDbError::InvalidInput(format!(
                    "frame size mismatch: {}",
                    frame.len()
                )));
            }
        }

        let path = path.as_ref();
        let file = File::create(path)?;
        let palette = Self::identity_palette();
        let mut encoder = Encoder::new(file, FRAME_WIDTH, FRAME_HEIGHT, &palette)
            .map_err(|error| GifDbError::Gif(error.to_string()))?;
        encoder
            .set_repeat(Repeat::Infinite)
            .map_err(|error| GifDbError::Gif(error.to_string()))?;

        for pixels in frames {
            let frame = Frame {
                width: FRAME_WIDTH,
                height: FRAME_HEIGHT,
                buffer: Cow::Borrowed(pixels.as_slice()),
                ..Frame::default()
            };
            encoder
                .write_frame(&frame)
                .map_err(|error| GifDbError::Gif(error.to_string()))?;
        }

        Ok(())
    }

    /// Loads a GIF carrier and extracts the attached gifdb payload, if present.
    pub fn load_carrier<P: AsRef<Path>>(path: P) -> Result<CarrierGif, GifDbError> {
        let bytes = fs::read(path)?;
        Self::parse_carrier_bytes(&bytes)
    }

    /// Writes virtual gifdb frames into a GIF carrier while preserving its visual frames.
    pub fn write_carrier<P: AsRef<Path>>(
        path: P,
        carrier_bytes: &[u8],
        frames: &[Vec<u8>],
    ) -> Result<(), GifDbError> {
        let payload = Self::serialize_virtual_frames(frames)?;
        let envelope = Self::encode_carrier_payload(&payload)?;
        let extension = Self::encode_application_extension(&envelope);
        let bytes = Self::inject_extension(carrier_bytes, &extension)?;
        write_bytes_atomically(path.as_ref(), &bytes)
    }

    /// Returns a minimal valid GIF carrier without any attached database.
    pub fn minimal_carrier_bytes() -> Vec<u8> {
        MINIMAL_CARRIER_GIF.to_vec()
    }

    fn parse_carrier_bytes(bytes: &[u8]) -> Result<CarrierGif, GifDbError> {
        let mut offset = parse_header(bytes)?;
        let mut sanitized = bytes[..offset].to_vec();
        let mut db_payload = None;

        while offset < bytes.len() {
            match *bytes.get(offset).ok_or_else(|| {
                GifDbError::InvalidFormat("unexpected end of carrier gif".to_string())
            })? {
                GIF_BLOCK_IMAGE => {
                    let end = parse_image_block(bytes, offset)?;
                    sanitized.extend_from_slice(&bytes[offset..end]);
                    offset = end;
                }
                GIF_BLOCK_EXTENSION => {
                    let extension = parse_extension_block(bytes, offset)?;
                    if extension.is_gifdb {
                        if db_payload.is_some() {
                            return Err(GifDbError::InvalidFormat(
                                "multiple gifdb carrier extensions found".to_string(),
                            ));
                        }
                        db_payload = Some(Self::decode_carrier_payload(&extension.data)?);
                    } else {
                        sanitized.extend_from_slice(&bytes[offset..extension.end]);
                    }
                    offset = extension.end;
                }
                GIF_BLOCK_TRAILER => {
                    sanitized.push(GIF_BLOCK_TRAILER);
                    offset += 1;
                    sanitized.extend_from_slice(&bytes[offset..]);
                    offset = bytes.len();
                }
                byte => {
                    return Err(GifDbError::InvalidFormat(format!(
                        "unexpected gif block introducer: {byte:#04x}"
                    )));
                }
            }
        }

        if !sanitized.contains(&GIF_BLOCK_TRAILER) {
            return Err(GifDbError::InvalidFormat(
                "carrier gif is missing a trailer".to_string(),
            ));
        }

        Ok(CarrierGif {
            carrier_bytes: sanitized,
            db_frames: db_payload
                .as_deref()
                .map(Self::deserialize_virtual_frames)
                .transpose()?,
        })
    }

    fn serialize_virtual_frames(frames: &[Vec<u8>]) -> Result<Vec<u8>, GifDbError> {
        let mut payload = Vec::with_capacity(frames.len() * FRAME_PIXELS);
        for frame in frames {
            if frame.len() != FRAME_PIXELS {
                return Err(GifDbError::InvalidInput(format!(
                    "virtual frame size mismatch: {}",
                    frame.len()
                )));
            }
            payload.extend_from_slice(frame);
        }
        Ok(payload)
    }

    fn deserialize_virtual_frames(payload: &[u8]) -> Result<Vec<Vec<u8>>, GifDbError> {
        if payload.len() % FRAME_PIXELS != 0 {
            return Err(GifDbError::InvalidFormat(format!(
                "carrier payload length {} is not divisible by virtual frame size {}",
                payload.len(),
                FRAME_PIXELS
            )));
        }
        Ok(payload
            .chunks(FRAME_PIXELS)
            .map(|chunk| chunk.to_vec())
            .collect())
    }

    fn encode_carrier_payload(payload: &[u8]) -> Result<Vec<u8>, GifDbError> {
        let payload_len = u64::try_from(payload.len()).map_err(|_| {
            GifDbError::InvalidInput("carrier payload is too large to encode".to_string())
        })?;
        let mut envelope = Vec::with_capacity(CARRIER_HEADER_LEN + payload.len());
        envelope.extend_from_slice(&CARRIER_MAGIC);
        envelope.push(CARRIER_VERSION);
        envelope.extend_from_slice(&payload_len.to_le_bytes());
        envelope.extend_from_slice(&hash(payload).to_le_bytes());
        envelope.extend_from_slice(payload);
        Ok(envelope)
    }

    fn decode_carrier_payload(bytes: &[u8]) -> Result<Vec<u8>, GifDbError> {
        if bytes.len() < CARRIER_HEADER_LEN {
            return Err(GifDbError::InvalidFormat(
                "gifdb carrier payload is truncated".to_string(),
            ));
        }
        if bytes[0..4] != CARRIER_MAGIC {
            return Err(GifDbError::InvalidFormat(
                "gifdb carrier magic mismatch".to_string(),
            ));
        }
        if bytes[4] != CARRIER_VERSION {
            return Err(GifDbError::InvalidFormat(format!(
                "unsupported gifdb carrier version: {}",
                bytes[4]
            )));
        }

        let payload_len =
            u64::from_le_bytes(bytes[5..13].try_into().map_err(|_| {
                GifDbError::InvalidFormat("invalid carrier payload length".to_string())
            })?) as usize;
        let expected_crc = u32::from_le_bytes(bytes[13..17].try_into().map_err(|_| {
            GifDbError::InvalidFormat("invalid carrier payload checksum".to_string())
        })?);
        let payload = bytes.get(CARRIER_HEADER_LEN..).ok_or_else(|| {
            GifDbError::InvalidFormat("carrier payload body is missing".to_string())
        })?;
        if payload.len() != payload_len {
            return Err(GifDbError::InvalidFormat(format!(
                "carrier payload length mismatch: expected {payload_len}, got {}",
                payload.len()
            )));
        }
        let actual_crc = hash(payload);
        if actual_crc != expected_crc {
            return Err(GifDbError::InvalidFormat(
                "carrier payload checksum mismatch".to_string(),
            ));
        }

        Ok(payload.to_vec())
    }

    fn encode_application_extension(payload: &[u8]) -> Vec<u8> {
        let mut extension = Vec::with_capacity(3 + CARRIER_APP_IDENTIFIER.len() + payload.len());
        extension.push(GIF_BLOCK_EXTENSION);
        extension.push(GIF_EXTENSION_APPLICATION);
        extension.push(CARRIER_APP_IDENTIFIER.len() as u8);
        extension.extend_from_slice(&CARRIER_APP_IDENTIFIER);
        for chunk in payload.chunks(u8::MAX as usize) {
            extension.push(chunk.len() as u8);
            extension.extend_from_slice(chunk);
        }
        extension.push(0);
        extension
    }

    fn inject_extension(carrier_bytes: &[u8], extension: &[u8]) -> Result<Vec<u8>, GifDbError> {
        let trailer_index = find_trailer_offset(carrier_bytes)?;
        let mut bytes = Vec::with_capacity(carrier_bytes.len() + extension.len());
        bytes.extend_from_slice(&carrier_bytes[..trailer_index]);
        bytes.extend_from_slice(extension);
        bytes.extend_from_slice(&carrier_bytes[trailer_index..]);
        Ok(bytes)
    }
}

struct ParsedExtension {
    end: usize,
    is_gifdb: bool,
    data: Vec<u8>,
}

fn parse_header(bytes: &[u8]) -> Result<usize, GifDbError> {
    if bytes.len() < 13 {
        return Err(GifDbError::InvalidFormat(
            "file is too small to be a valid gif".to_string(),
        ));
    }
    if &bytes[0..6] != b"GIF87a" && &bytes[0..6] != b"GIF89a" {
        return Err(GifDbError::InvalidFormat(
            "file does not start with a gif header".to_string(),
        ));
    }

    let mut offset = 13;
    let packed = bytes[10];
    if packed & 0x80 != 0 {
        let color_table_len = 3 * color_table_entries(packed);
        let end = offset + color_table_len;
        if end > bytes.len() {
            return Err(GifDbError::InvalidFormat(
                "global color table is truncated".to_string(),
            ));
        }
        offset = end;
    }
    Ok(offset)
}

fn parse_image_block(bytes: &[u8], start: usize) -> Result<usize, GifDbError> {
    let descriptor_end = start + 10;
    if descriptor_end > bytes.len() {
        return Err(GifDbError::InvalidFormat(
            "gif image descriptor is truncated".to_string(),
        ));
    }
    let packed = bytes[start + 9];
    let mut offset = descriptor_end;
    if packed & 0x80 != 0 {
        let color_table_len = 3 * color_table_entries(packed);
        let end = offset + color_table_len;
        if end > bytes.len() {
            return Err(GifDbError::InvalidFormat(
                "local color table is truncated".to_string(),
            ));
        }
        offset = end;
    }
    if offset >= bytes.len() {
        return Err(GifDbError::InvalidFormat(
            "gif image data is truncated before lzw minimum code size".to_string(),
        ));
    }
    offset += 1;
    skip_sub_blocks(bytes, offset)
}

fn parse_extension_block(bytes: &[u8], start: usize) -> Result<ParsedExtension, GifDbError> {
    let label = *bytes
        .get(start + 1)
        .ok_or_else(|| GifDbError::InvalidFormat("gif extension is truncated".to_string()))?;

    match label {
        GIF_EXTENSION_APPLICATION => {
            let block_len = *bytes.get(start + 2).ok_or_else(|| {
                GifDbError::InvalidFormat("gif application extension is truncated".to_string())
            })? as usize;
            let header_start = start + 3;
            let header_end = header_start + block_len;
            let app_identifier = bytes.get(header_start..header_end).ok_or_else(|| {
                GifDbError::InvalidFormat(
                    "gif application extension header is truncated".to_string(),
                )
            })?;
            let (end, data) = collect_sub_blocks(bytes, header_end)?;
            Ok(ParsedExtension {
                end,
                is_gifdb: app_identifier == CARRIER_APP_IDENTIFIER,
                data,
            })
        }
        GIF_EXTENSION_GRAPHIC_CONTROL => {
            let block_len = *bytes.get(start + 2).ok_or_else(|| {
                GifDbError::InvalidFormat("gif graphic control extension is truncated".to_string())
            })? as usize;
            let terminator = start + 3 + block_len;
            if terminator >= bytes.len() {
                return Err(GifDbError::InvalidFormat(
                    "gif graphic control extension is truncated".to_string(),
                ));
            }
            Ok(ParsedExtension {
                end: terminator + 1,
                is_gifdb: false,
                data: Vec::new(),
            })
        }
        GIF_EXTENSION_PLAIN_TEXT => {
            let block_len = *bytes.get(start + 2).ok_or_else(|| {
                GifDbError::InvalidFormat("gif plain text extension is truncated".to_string())
            })? as usize;
            let data_start = start + 3 + block_len;
            let (end, _) = collect_sub_blocks(bytes, data_start)?;
            Ok(ParsedExtension {
                end,
                is_gifdb: false,
                data: Vec::new(),
            })
        }
        GIF_EXTENSION_COMMENT => {
            let (end, _) = collect_sub_blocks(bytes, start + 2)?;
            Ok(ParsedExtension {
                end,
                is_gifdb: false,
                data: Vec::new(),
            })
        }
        _ => {
            let (end, _) = collect_sub_blocks(bytes, start + 2)?;
            Ok(ParsedExtension {
                end,
                is_gifdb: false,
                data: Vec::new(),
            })
        }
    }
}

fn collect_sub_blocks(bytes: &[u8], mut offset: usize) -> Result<(usize, Vec<u8>), GifDbError> {
    let mut data = Vec::new();
    loop {
        let block_len = *bytes
            .get(offset)
            .ok_or_else(|| GifDbError::InvalidFormat("gif sub-block is truncated".to_string()))?
            as usize;
        offset += 1;
        if block_len == 0 {
            return Ok((offset, data));
        }
        let end = offset + block_len;
        let slice = bytes.get(offset..end).ok_or_else(|| {
            GifDbError::InvalidFormat("gif sub-block payload is truncated".to_string())
        })?;
        data.extend_from_slice(slice);
        offset = end;
    }
}

fn skip_sub_blocks(bytes: &[u8], offset: usize) -> Result<usize, GifDbError> {
    collect_sub_blocks(bytes, offset).map(|(end, _)| end)
}

fn color_table_entries(packed: u8) -> usize {
    1_usize << (usize::from(packed & 0x07) + 1)
}

fn find_trailer_offset(bytes: &[u8]) -> Result<usize, GifDbError> {
    let mut offset = parse_header(bytes)?;
    while offset < bytes.len() {
        match bytes[offset] {
            GIF_BLOCK_IMAGE => offset = parse_image_block(bytes, offset)?,
            GIF_BLOCK_EXTENSION => offset = parse_extension_block(bytes, offset)?.end,
            GIF_BLOCK_TRAILER => return Ok(offset),
            byte => {
                return Err(GifDbError::InvalidFormat(format!(
                    "unexpected gif block introducer while locating trailer: {byte:#04x}"
                )));
            }
        }
    }
    Err(GifDbError::InvalidFormat(
        "carrier gif is missing a trailer".to_string(),
    ))
}

fn write_bytes_atomically(path: &Path, bytes: &[u8]) -> Result<(), GifDbError> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| GifDbError::InvalidInput("invalid output file path".to_string()))?;
    let temp_path = parent.join(format!(".{file_name}.tmp"));
    fs::write(&temp_path, bytes)?;
    if path.exists() {
        fs::remove_file(path)?;
    }
    fs::rename(temp_path, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use tempfile::NamedTempFile;

    use super::{
        collect_sub_blocks, find_trailer_offset, parse_extension_block, parse_header,
        parse_image_block, write_bytes_atomically, GifCodec, CARRIER_HEADER_LEN,
        MINIMAL_CARRIER_GIF,
    };
    use crate::format::constants::FRAME_PIXELS;

    #[test]
    fn test_roundtrip_frames() {
        let file = NamedTempFile::new().unwrap();
        let frames = vec![
            vec![1_u8; FRAME_PIXELS],
            vec![2_u8; FRAME_PIXELS],
            vec![3_u8; FRAME_PIXELS],
        ];

        GifCodec::write_frames(file.path(), &frames).unwrap();
        let decoded = GifCodec::read_frames(file.path()).unwrap();

        assert_eq!(decoded, frames);
    }

    #[test]
    fn test_identity_palette_is_grayscale_ramp() {
        let palette = GifCodec::identity_palette();
        assert_eq!(palette.len(), 256 * 3);
        assert_eq!(&palette[0..3], &[0, 0, 0]);
        assert_eq!(&palette[3..6], &[1, 1, 1]);
        assert_eq!(&palette[255 * 3..255 * 3 + 3], &[255, 255, 255]);
    }

    #[test]
    fn test_write_frames_rejects_bad_frame_size() {
        let file = NamedTempFile::new().unwrap();
        assert!(GifCodec::write_frames(file.path(), &[vec![0_u8; 10]]).is_err());
    }

    #[test]
    fn test_read_frames_rejects_arbitrary_carrier_dimensions_and_invalid_gifs() {
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("heart-smoking-heart.gif");
        assert!(GifCodec::read_frames(&fixture).is_err());

        let file = NamedTempFile::new().unwrap();
        std::fs::write(file.path(), b"not-a-gif").unwrap();
        assert!(GifCodec::read_frames(file.path()).is_err());
    }

    #[test]
    fn test_load_carrier_supports_regular_fixture_without_db() {
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("heart-smoking-heart.gif");
        let carrier = GifCodec::load_carrier(&fixture).unwrap();
        assert!(carrier.db_frames.is_none());
        assert!(!carrier.carrier_bytes.is_empty());
    }

    #[test]
    fn test_write_carrier_and_reload_roundtrip() {
        let file = NamedTempFile::new().unwrap();
        let frames = vec![vec![1_u8; FRAME_PIXELS], vec![2_u8; FRAME_PIXELS]];
        GifCodec::write_carrier(file.path(), &GifCodec::minimal_carrier_bytes(), &frames).unwrap();
        let carrier = GifCodec::load_carrier(file.path()).unwrap();
        assert_eq!(carrier.db_frames.unwrap(), frames);
    }

    #[test]
    fn test_write_carrier_preserves_arbitrary_fixture_bytes() {
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("heart-smoking-heart.gif");
        let original = std::fs::read(&fixture).unwrap();
        let carrier = GifCodec::load_carrier(&fixture).unwrap();
        let file = NamedTempFile::new().unwrap();

        let frames = vec![vec![3_u8; FRAME_PIXELS], vec![4_u8; FRAME_PIXELS]];
        GifCodec::write_carrier(file.path(), &carrier.carrier_bytes, &frames).unwrap();
        let rewritten = GifCodec::load_carrier(file.path()).unwrap();

        assert_eq!(rewritten.db_frames.unwrap(), frames);
        assert_eq!(rewritten.carrier_bytes, original);
    }

    #[test]
    fn test_parse_header_rejects_invalid_inputs() {
        assert!(parse_header(&[0_u8; 5]).is_err());

        let mut invalid = MINIMAL_CARRIER_GIF.to_vec();
        invalid[0..6].copy_from_slice(b"NOTGIF");
        assert!(parse_header(&invalid).is_err());

        let mut truncated_gct = MINIMAL_CARRIER_GIF.to_vec();
        truncated_gct[10] = 0x81;
        truncated_gct.truncate(13 + 3);
        assert!(parse_header(&truncated_gct).is_err());
    }

    #[test]
    fn test_parse_header_accepts_gif87a_without_global_color_table() {
        let bytes = vec![
            b'G', b'I', b'F', b'8', b'7', b'a', 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x3B,
        ];
        assert_eq!(parse_header(&bytes).unwrap(), 13);
    }

    #[test]
    fn test_parse_image_and_sub_blocks_reject_truncated_data() {
        let minimal = MINIMAL_CARRIER_GIF.to_vec();
        let image_start = minimal.iter().position(|byte| *byte == 0x2C).unwrap();
        assert!(parse_image_block(&minimal[..image_start + 5], image_start).is_err());

        let truncated_lzw = minimal[..minimal.len() - 2].to_vec();
        assert!(parse_image_block(&truncated_lzw, image_start).is_err());

        assert!(collect_sub_blocks(&[3, 1, 2], 0).is_err());
    }

    #[test]
    fn test_parse_image_block_supports_local_color_tables() {
        let image = vec![
            0x2C, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x80, 0x00, 0x00, 0x00, 0xFF,
            0xFF, 0xFF, 0x02, 0x02, 0x4C, 0x01, 0x00,
        ];
        assert_eq!(parse_image_block(&image, 0).unwrap(), image.len());

        let truncated = image[..15].to_vec();
        assert!(parse_image_block(&truncated, 0).is_err());
    }

    #[test]
    fn test_carrier_payload_roundtrip_and_rejects_invalid_envelope() {
        let payload = vec![1_u8; FRAME_PIXELS * 2];
        let envelope = GifCodec::encode_carrier_payload(&payload).unwrap();
        assert_eq!(
            GifCodec::decode_carrier_payload(&envelope).unwrap(),
            payload
        );

        let mut invalid_magic = envelope.clone();
        invalid_magic[0] ^= 0xFF;
        assert!(GifCodec::decode_carrier_payload(&invalid_magic).is_err());

        let mut invalid_version = envelope.clone();
        invalid_version[4] ^= 0x01;
        assert!(GifCodec::decode_carrier_payload(&invalid_version).is_err());

        let mut invalid_len = envelope.clone();
        invalid_len[5..13].copy_from_slice(&1_u64.to_le_bytes());
        assert!(GifCodec::decode_carrier_payload(&invalid_len).is_err());

        let mut invalid_crc = envelope.clone();
        invalid_crc[13] ^= 0xFF;
        assert!(GifCodec::decode_carrier_payload(&invalid_crc).is_err());

        assert!(GifCodec::decode_carrier_payload(&envelope[..CARRIER_HEADER_LEN - 1]).is_err());
    }

    #[test]
    fn test_parse_carrier_rejects_duplicate_and_invalid_extensions() {
        let frames = vec![vec![1_u8; FRAME_PIXELS], vec![2_u8; FRAME_PIXELS]];
        let payload = GifCodec::serialize_virtual_frames(&frames).unwrap();
        let envelope = GifCodec::encode_carrier_payload(&payload).unwrap();
        let extension = GifCodec::encode_application_extension(&envelope);
        let once =
            GifCodec::inject_extension(&GifCodec::minimal_carrier_bytes(), &extension).unwrap();

        let duplicate = GifCodec::inject_extension(&once, &extension).unwrap();
        assert!(GifCodec::parse_carrier_bytes(&duplicate).is_err());

        let mut bad_block = GifCodec::minimal_carrier_bytes();
        let trailer = bad_block.pop().unwrap();
        bad_block.push(0x7F);
        bad_block.push(trailer);
        assert!(GifCodec::parse_carrier_bytes(&bad_block).is_err());
    }

    #[test]
    fn test_parse_extension_block_handles_non_gifdb_and_truncated_cases() {
        let comment = vec![0x21, 0xFE, 0x03, b'a', b'b', b'c', 0x00];
        let parsed = parse_extension_block(&comment, 0).unwrap();
        assert!(!parsed.is_gifdb);
        assert_eq!(parsed.end, comment.len());

        let bad_gce = vec![0x21, 0xF9, 0x04, 0x00];
        assert!(parse_extension_block(&bad_gce, 0).is_err());
    }

    #[test]
    fn test_parse_extension_block_supports_application_plain_text_and_unknown_labels() {
        let app = vec![
            0x21, 0xFF, 0x0B, b'O', b'T', b'H', b'E', b'R', b'A', b'P', b'P', b'1', b'2', b'3',
            0x03, b'a', b'b', b'c', 0x03, b'd', b'e', b'f', 0x00,
        ];
        let parsed = parse_extension_block(&app, 0).unwrap();
        assert_eq!(parsed.end, app.len());
        assert_eq!(parsed.data, b"abcdef");
        assert!(!parsed.is_gifdb);

        let mut gifdb = vec![0x21, 0xFF, 0x0B];
        gifdb.extend_from_slice(b"GIFDB001GDB");
        gifdb.extend_from_slice(&[0x01, 0x42, 0x00]);
        let parsed = parse_extension_block(&gifdb, 0).unwrap();
        assert_eq!(parsed.data, vec![0x42]);
        assert!(parsed.is_gifdb);

        let mut plain = vec![0x21, 0x01, 0x0C];
        plain.extend_from_slice(&[0_u8; 12]);
        plain.extend_from_slice(&[0x02, b'o', b'k', 0x00]);
        let parsed = parse_extension_block(&plain, 0).unwrap();
        assert_eq!(parsed.end, plain.len());
        assert!(!parsed.is_gifdb);

        let unknown = vec![0x21, 0xEE, 0x02, b'x', b'y', 0x00];
        let parsed = parse_extension_block(&unknown, 0).unwrap();
        assert_eq!(parsed.end, unknown.len());
        assert!(!parsed.is_gifdb);
    }

    #[test]
    fn test_parse_extension_block_rejects_truncated_application_and_plain_text() {
        let bad_app = vec![0x21, 0xFF, 0x0B, b'G', b'I'];
        assert!(parse_extension_block(&bad_app, 0).is_err());

        let bad_plain = vec![0x21, 0x01, 0x0C, 0x00, 0x00];
        assert!(parse_extension_block(&bad_plain, 0).is_err());
    }

    #[test]
    fn test_parse_carrier_preserves_non_gifdb_extensions_and_trailing_bytes() {
        let extension = vec![
            0x21, 0xFF, 0x0B, b'O', b'T', b'H', b'E', b'R', b'A', b'P', b'P', b'1', b'2', b'3',
            0x03, b'a', b'b', b'c', 0x03, b'd', b'e', b'f', 0x00,
        ];
        let mut carrier =
            GifCodec::inject_extension(&GifCodec::minimal_carrier_bytes(), &extension).unwrap();
        carrier.extend_from_slice(&[0xAA, 0xBB]);

        let parsed = GifCodec::parse_carrier_bytes(&carrier).unwrap();
        assert!(parsed.db_frames.is_none());
        assert_eq!(parsed.carrier_bytes, carrier);
    }

    #[test]
    fn test_find_trailer_offset_and_injection_reject_invalid_inputs() {
        let carrier = GifCodec::minimal_carrier_bytes();
        let trailer = find_trailer_offset(&carrier).unwrap();
        assert_eq!(carrier[trailer], 0x3B);

        let no_trailer = &carrier[..carrier.len() - 1];
        assert!(find_trailer_offset(no_trailer).is_err());

        assert!(GifCodec::write_carrier(
            NamedTempFile::new().unwrap().path(),
            no_trailer,
            &[vec![0_u8; FRAME_PIXELS], vec![0_u8; FRAME_PIXELS]]
        )
        .is_err());

        assert!(GifCodec::write_carrier(
            NamedTempFile::new().unwrap().path(),
            &carrier,
            &[vec![0_u8; 10]]
        )
        .is_err());
    }

    #[test]
    fn test_deserialize_virtual_frames_and_write_bytes_validation() {
        assert_eq!(
            GifCodec::deserialize_virtual_frames(&[]).unwrap(),
            Vec::<Vec<u8>>::new()
        );
        assert!(GifCodec::deserialize_virtual_frames(&[1_u8, 2, 3]).is_err());
        assert!(write_bytes_atomically(Path::new("."), b"hello").is_err());
    }

    #[test]
    fn test_write_bytes_atomically_roundtrip() {
        let file = NamedTempFile::new().unwrap();
        write_bytes_atomically(file.path(), b"hello").unwrap();
        assert_eq!(std::fs::read(file.path()).unwrap(), b"hello");
    }
}
