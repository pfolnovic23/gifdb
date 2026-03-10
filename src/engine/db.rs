//! Database state, loading, and persistence.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use thiserror::Error;

use crate::format::catalog::{Catalog, CatalogEntry};
use crate::format::constants::{CATALOG_FRAME_INDEX, HEADER_FRAME_INDEX};
use crate::format::header::DbHeader;
use crate::format::schema::Schema;
use crate::gif::codec::GifCodec;

/// Top-level error type for gifdb.
#[derive(Debug, Error)]
pub enum GifDbError {
    /// Underlying filesystem error.
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    /// GIF codec failure.
    #[error("gif codec error: {0}")]
    Gif(String),
    /// Generic format corruption or parse failure.
    #[error("invalid format: {0}")]
    InvalidFormat(String),
    /// Missing table.
    #[error("table not found: {0}")]
    TableNotFound(String),
    /// Duplicate table.
    #[error("table already exists: {0}")]
    TableExists(String),
    /// Schema-related validation failure.
    #[error("schema error: {0}")]
    Schema(String),
    /// JSON type mismatch.
    #[error("type mismatch: expected {expected}, got {actual}")]
    TypeMismatch { expected: String, actual: String },
    /// Query parser or evaluator failure.
    #[error("query error: {0}")]
    Query(String),
    /// Invalid user input outside schema and query parsing.
    #[error("invalid input: {0}")]
    InvalidInput(String),
    /// JSON decode failure.
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

/// In-memory representation of a gifdb file.
#[derive(Debug, Clone)]
pub struct GifDb {
    pub(crate) path: PathBuf,
    pub(crate) carrier_bytes: Vec<u8>,
    pub(crate) frames: Vec<Vec<u8>>,
    pub(crate) header: DbHeader,
    pub(crate) catalog: Catalog,
    pub(crate) schemas: HashMap<String, Schema>,
}

impl GifDb {
    /// Creates a fresh database GIF on disk.
    pub fn create<P: AsRef<Path>>(path: P, name: Option<String>) -> Result<Self, GifDbError> {
        let path = path.as_ref().to_path_buf();
        let carrier_bytes = if path.exists() {
            let carrier = GifCodec::load_carrier(&path).map_err(|error| {
                GifDbError::InvalidInput(format!(
                    "existing file is not a valid gif carrier: {error}"
                ))
            })?;
            if carrier.db_frames.is_some() {
                return Err(GifDbError::InvalidInput(format!(
                    "gif already contains a gifdb payload: {}",
                    path.display()
                )));
            }
            carrier.carrier_bytes
        } else {
            GifCodec::minimal_carrier_bytes()
        };

        let db_name = match name {
            Some(name) => name,
            None => path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .filter(|stem| !stem.is_empty())
                .unwrap_or("gifdb")
                .to_string(),
        };

        let timestamp = current_timestamp();
        let header = DbHeader::new(db_name, timestamp);
        let catalog = Catalog::default();
        let frames = vec![header.encode_frame()?, catalog.encode_frame()?];

        let mut db = Self {
            path,
            carrier_bytes,
            frames,
            header,
            catalog,
            schemas: HashMap::new(),
        };
        db.save()?;
        Ok(db)
    }

    /// Opens an existing database GIF from disk.
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self, GifDbError> {
        let path = path.as_ref().to_path_buf();
        let carrier = GifCodec::load_carrier(&path)?;
        let frames = carrier.db_frames.ok_or_else(|| {
            GifDbError::InvalidFormat("gif does not contain a gifdb payload".to_string())
        })?;
        if frames.len() < 2 {
            return Err(GifDbError::InvalidFormat(
                "database must contain at least header and catalog frames".to_string(),
            ));
        }

        let header = DbHeader::decode_frame(frame_at(&frames, HEADER_FRAME_INDEX)?)?;
        if header.total_frames != frames.len() as u32 {
            return Err(GifDbError::InvalidFormat(format!(
                "header frame count {} does not match actual frame count {}",
                header.total_frames,
                frames.len()
            )));
        }

        let catalog = Catalog::decode_frame(frame_at(&frames, CATALOG_FRAME_INDEX)?)?;
        if header.table_count != catalog.entries.len() as u32 {
            return Err(GifDbError::InvalidFormat(format!(
                "header table count {} does not match catalog entry count {}",
                header.table_count,
                catalog.entries.len()
            )));
        }

        let mut schemas = HashMap::new();
        for entry in &catalog.entries {
            let schema = Schema::decode_frame(frame_at(&frames, entry.schema_frame)?)?;
            if schema.table_name != entry.name {
                return Err(GifDbError::InvalidFormat(format!(
                    "schema frame {} belongs to {}, expected {}",
                    entry.schema_frame, schema.table_name, entry.name
                )));
            }
            schemas.insert(entry.name.clone(), schema);
        }

        Ok(Self {
            path,
            carrier_bytes: carrier.carrier_bytes,
            frames,
            header,
            catalog,
            schemas,
        })
    }

    /// Returns the database name.
    pub fn name(&self) -> &str {
        &self.header.name
    }

    pub(crate) fn frame(&self, index: u32) -> Result<&[u8], GifDbError> {
        frame_at(&self.frames, index)
    }

    pub(crate) fn frame_mut(&mut self, index: u32) -> Result<&mut Vec<u8>, GifDbError> {
        self.frames
            .get_mut(index as usize)
            .ok_or_else(|| GifDbError::InvalidFormat(format!("frame index out of bounds: {index}")))
    }

    pub(crate) fn append_frame(&mut self, frame: Vec<u8>) -> u32 {
        let index = self.frames.len() as u32;
        self.frames.push(frame);
        index
    }

    pub(crate) fn table_entry(&self, name: &str) -> Result<&CatalogEntry, GifDbError> {
        self.catalog
            .get(name)
            .ok_or_else(|| GifDbError::TableNotFound(name.to_string()))
    }

    pub(crate) fn table_entry_mut(&mut self, name: &str) -> Result<&mut CatalogEntry, GifDbError> {
        self.catalog
            .get_mut(name)
            .ok_or_else(|| GifDbError::TableNotFound(name.to_string()))
    }

    pub(crate) fn schema(&self, name: &str) -> Result<&Schema, GifDbError> {
        self.schemas
            .get(name)
            .ok_or_else(|| GifDbError::TableNotFound(name.to_string()))
    }

    pub(crate) fn save(&mut self) -> Result<(), GifDbError> {
        self.header.total_frames = self.frames.len() as u32;
        self.header.table_count = self.catalog.entries.len() as u32;
        self.header.modified_at = current_timestamp();

        if self.frames.len() <= HEADER_FRAME_INDEX as usize {
            self.frames.resize(HEADER_FRAME_INDEX as usize + 1, vec![]);
        }
        if self.frames.len() <= CATALOG_FRAME_INDEX as usize {
            self.frames.resize(CATALOG_FRAME_INDEX as usize + 1, vec![]);
        }

        self.frames[HEADER_FRAME_INDEX as usize] = self.header.encode_frame()?;
        self.frames[CATALOG_FRAME_INDEX as usize] = self.catalog.encode_frame()?;

        for entry in &self.catalog.entries {
            let schema = self.schemas.get(&entry.name).ok_or_else(|| {
                GifDbError::InvalidFormat(format!("missing in-memory schema for {}", entry.name))
            })?;
            let schema_frame = entry.schema_frame as usize;
            if schema_frame >= self.frames.len() {
                return Err(GifDbError::InvalidFormat(format!(
                    "schema frame {} is out of bounds for table {}",
                    entry.schema_frame, entry.name
                )));
            }
            self.frames[schema_frame] = schema.encode_frame()?;
        }

        GifCodec::write_carrier(&self.path, &self.carrier_bytes, &self.frames)
    }
}

/// Returns the current Unix timestamp truncated to `u32`.
pub fn current_timestamp() -> u32 {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    seconds.min(u32::MAX as u64) as u32
}

fn frame_at(frames: &[Vec<u8>], index: u32) -> Result<&[u8], GifDbError> {
    frames
        .get(index as usize)
        .map(Vec::as_slice)
        .ok_or_else(|| GifDbError::InvalidFormat(format!("frame index out of bounds: {index}")))
}

#[cfg(test)]
mod tests {
    use tempfile::{tempdir, NamedTempFile};

    use super::GifDb;
    use crate::format::header::DbHeader;
    use crate::format::schema::{ColumnDef, Schema};
    use crate::gif::codec::GifCodec;

    #[test]
    fn test_create_open_and_internal_accessors() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("db.gif");
        let mut db = GifDb::create(&path, Some("demo".to_string())).unwrap();
        db.create_table(
            "users".to_string(),
            vec![ColumnDef::parse_spec("id:u32").unwrap()],
        )
        .unwrap();

        assert_eq!(db.name(), "demo");
        assert!(db.frame(0).is_ok());
        assert!(db.frame(99).is_err());
        assert!(db.frame_mut(99).is_err());
        assert!(GifDb::open(&path).is_ok());

        db.schemas.clear();
        assert!(db.save().is_err());
    }

    #[test]
    fn test_create_rejects_existing_path_and_open_rejects_short_gif() {
        let file = NamedTempFile::new().unwrap();
        assert!(GifDb::create(file.path(), None).is_err());

        let directory = tempdir().unwrap();
        let path = directory.path().join("short.gif");
        let header = DbHeader::new("demo".to_string(), 1).encode_frame().unwrap();
        GifCodec::write_frames(&path, &[header]).unwrap();
        assert!(GifDb::open(&path).is_err());
    }

    #[test]
    fn test_create_initializes_existing_gif_carrier() {
        let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("fixtures")
            .join("heart-smoking-heart.gif");
        let directory = tempdir().unwrap();
        let path = directory.path().join("heart.gif");
        std::fs::copy(&fixture, &path).unwrap();

        let db = GifDb::create(&path, Some("heart".to_string())).unwrap();
        assert_eq!(db.name(), "heart");
        assert_eq!(GifDb::open(&path).unwrap().name(), "heart");
    }

    #[test]
    fn test_open_rejects_corrupted_header_counts_and_schema_mismatch() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("broken.gif");
        let mut db = GifDb::create(&path, Some("demo".to_string())).unwrap();
        db.create_table(
            "users".to_string(),
            vec![ColumnDef::parse_spec("id:u32").unwrap()],
        )
        .unwrap();

        let carrier = GifCodec::load_carrier(&path).unwrap();
        let mut frames = carrier.db_frames.unwrap();
        let mut header = DbHeader::decode_frame(&frames[0]).unwrap();
        header.total_frames += 1;
        frames[0] = header.encode_frame().unwrap();
        GifCodec::write_carrier(&path, &carrier.carrier_bytes, &frames).unwrap();
        assert!(GifDb::open(&path).is_err());

        let carrier = GifCodec::load_carrier(&path).unwrap();
        let mut frames = carrier.db_frames.unwrap();
        let mut header = DbHeader::decode_frame(&frames[0]).unwrap();
        header.total_frames = frames.len() as u32;
        header.table_count = 99;
        frames[0] = header.encode_frame().unwrap();
        GifCodec::write_carrier(&path, &carrier.carrier_bytes, &frames).unwrap();
        assert!(GifDb::open(&path).is_err());

        let carrier = GifCodec::load_carrier(&path).unwrap();
        let mut frames = carrier.db_frames.unwrap();
        let mut header = DbHeader::decode_frame(&frames[0]).unwrap();
        header.table_count = 1;
        frames[0] = header.encode_frame().unwrap();
        let mut schema = Schema::decode_frame(&frames[2]).unwrap();
        schema.table_name = "other".to_string();
        frames[2] = schema.encode_frame().unwrap();
        GifCodec::write_carrier(&path, &carrier.carrier_bytes, &frames).unwrap();
        assert!(GifDb::open(&path).is_err());
    }
}
