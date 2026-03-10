//! Read-side operations and inspection helpers.

use std::collections::HashSet;

use serde_json::Value;

use crate::engine::db::{GifDb, GifDbError};
use crate::engine::query::Query;
use crate::format::catalog::CatalogEntry;
use crate::format::data::{decode_data_triplet, decode_rows, DataFrameHeader};
use crate::format::frame::{classify_frame, Channel, FrameType};
use crate::format::header::DbHeader;
use crate::format::index::IndexFrame;
use crate::format::schema::Schema;
use crate::format::tomb::TombFrame;

/// One decoded page on a table scan path.
#[derive(Debug, Clone)]
pub(crate) struct PageRecord {
    pub(crate) frame_index: u32,
    pub(crate) header: DataFrameHeader,
    pub(crate) rows: Vec<Value>,
    pub(crate) tombstoned: bool,
}

/// Table metadata used by `inspect`.
#[derive(Debug, Clone)]
pub struct TableInspection {
    /// Stable table id.
    pub table_id: u32,
    /// Table name.
    pub name: String,
    /// Schema frame index.
    pub schema_frame: u32,
    /// First data frame index.
    pub first_data_frame: u32,
    /// Live row count from the catalog.
    pub row_count: u32,
    /// Rendered column specs.
    pub columns: Vec<String>,
}

/// One frame summary used by `inspect`.
#[derive(Debug, Clone)]
pub struct FrameInspection {
    /// Physical frame index.
    pub index: u32,
    /// Frame kind label.
    pub kind: String,
    /// Human-readable detail string.
    pub detail: String,
}

/// Aggregate output for `inspect`.
#[derive(Debug, Clone)]
pub struct InspectionReport {
    /// Parsed database header.
    pub header: DbHeader,
    /// Cataloged tables.
    pub tables: Vec<TableInspection>,
    /// One summary per physical frame.
    pub frames: Vec<FrameInspection>,
}

/// Aggregate output for `verify`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerificationReport {
    /// Total number of physical frames.
    pub frame_count: u32,
    /// Number of frames whose structure was validated.
    pub verified_frames: u32,
    /// Number of logical data pages validated.
    pub data_pages: u32,
    /// Number of tombstone frames.
    pub tombstones: u32,
}

impl GifDb {
    /// Lists all table names in catalog order.
    pub fn list_tables(&self) -> Vec<String> {
        self.catalog
            .entries
            .iter()
            .map(|entry| entry.name.clone())
            .collect()
    }

    /// Performs a full table scan and returns live rows.
    pub fn scan_table(&self, table: &str) -> Result<Vec<Value>, GifDbError> {
        let pages = self.scan_page_chain(table)?;
        Ok(pages
            .into_iter()
            .filter(|page| !page.tombstoned)
            .flat_map(|page| page.rows)
            .collect())
    }

    /// Performs a filtered scan using a `--where` expression.
    pub fn query_table(&self, table: &str, filter: &str) -> Result<Vec<Value>, GifDbError> {
        let schema = self.schema(table)?;
        let query = Query::parse(filter)?;
        let rows = self.scan_table(table)?;

        rows.into_iter()
            .filter_map(|row| {
                let matches = row
                    .as_object()
                    .ok_or_else(|| {
                        GifDbError::InvalidFormat("decoded row is not a json object".to_string())
                    })
                    .and_then(|object| query.matches(schema, object));
                match matches {
                    Ok(true) => Some(Ok(row)),
                    Ok(false) => None,
                    Err(error) => Some(Err(error)),
                }
            })
            .collect()
    }

    /// Builds a human-readable structural report.
    pub fn inspect(&self) -> Result<InspectionReport, GifDbError> {
        let tables = self
            .catalog
            .entries
            .iter()
            .map(|entry| {
                let schema = self.schema(&entry.name)?;
                Ok(TableInspection {
                    table_id: entry.table_id,
                    name: entry.name.clone(),
                    schema_frame: entry.schema_frame,
                    first_data_frame: entry.first_data_frame,
                    row_count: entry.row_count,
                    columns: schema
                        .columns
                        .iter()
                        .map(|column| column.render())
                        .collect(),
                })
            })
            .collect::<Result<Vec<_>, GifDbError>>()?;

        let mut frames = Vec::with_capacity(self.frames.len());
        for (index, frame) in self.frames.iter().enumerate() {
            let index = index as u32;
            if index == 0 {
                frames.push(FrameInspection {
                    index,
                    kind: "HEADER".to_string(),
                    detail: format!(
                        "name={} version={} tables={} frames={}",
                        self.header.name,
                        self.header.format_version,
                        self.header.table_count,
                        self.header.total_frames
                    ),
                });
                continue;
            }

            match classify_frame(frame)? {
                FrameType::Catalog => frames.push(FrameInspection {
                    index,
                    kind: "CATALOG".to_string(),
                    detail: format!("entries={}", self.catalog.entries.len()),
                }),
                FrameType::Schema => {
                    let schema = Schema::decode_frame(frame)?;
                    frames.push(FrameInspection {
                        index,
                        kind: "SCHEMA".to_string(),
                        detail: format!(
                            "table={} columns={}",
                            schema.table_name,
                            schema.columns.len()
                        ),
                    });
                }
                FrameType::Data => {
                    let header = DataFrameHeader::decode(frame)?;
                    let table_name = self
                        .catalog
                        .get_by_id(header.table_id)
                        .map_or("<unknown>", |entry| entry.name.as_str());
                    frames.push(FrameInspection {
                        index,
                        kind: format!("DATA/{}", header.channel.label()),
                        detail: format!(
                            "table={} table_id={} page_id={} rows={} next={}",
                            table_name,
                            header.table_id,
                            header.page_id,
                            header.row_count,
                            header.next_page_frame
                        ),
                    });
                }
                FrameType::Index => {
                    let index_frame = IndexFrame::decode_frame(frame)?;
                    frames.push(FrameInspection {
                        index,
                        kind: "INDEX".to_string(),
                        detail: format!(
                            "table_id={} column={} entries={}",
                            index_frame.table_id,
                            index_frame.column_index,
                            index_frame.entries.len()
                        ),
                    });
                }
                FrameType::Tomb => {
                    let tomb = TombFrame::decode_frame(frame)?;
                    frames.push(FrameInspection {
                        index,
                        kind: "TOMB".to_string(),
                        detail: format!(
                            "table_id={} page_id={} deleted_at={}",
                            tomb.table_id, tomb.page_id, tomb.deleted_at
                        ),
                    });
                }
                FrameType::Header => {
                    frames.push(FrameInspection {
                        index,
                        kind: "HEADER".to_string(),
                        detail: "unexpected nested header frame".to_string(),
                    });
                }
            }
        }

        Ok(InspectionReport {
            header: self.header.clone(),
            tables,
            frames,
        })
    }

    /// Validates all stored frame payloads and checksums.
    pub fn verify(&self) -> Result<VerificationReport, GifDbError> {
        let mut verified_frames = 0_u32;
        let mut data_pages = 0_u32;
        let mut tombstones = 0_u32;

        DbHeader::decode_frame(self.frame(0)?)?;
        verified_frames += 1;
        crate::format::catalog::Catalog::decode_frame(self.frame(1)?)?;
        verified_frames += 1;

        for index in 2..self.frames.len() as u32 {
            let frame = self.frame(index)?;
            match classify_frame(frame)? {
                FrameType::Catalog => {
                    crate::format::catalog::Catalog::decode_frame(frame)?;
                    verified_frames += 1;
                }
                FrameType::Schema => {
                    Schema::decode_frame(frame)?;
                    verified_frames += 1;
                }
                FrameType::Data => {
                    let header = DataFrameHeader::decode(frame)?;
                    if header.channel == Channel::R {
                        let green = self.frame(index + 1)?;
                        let blue = self.frame(index + 2)?;
                        decode_data_triplet(frame, green, blue)?;
                        data_pages += 1;
                    }
                    verified_frames += 1;
                }
                FrameType::Index => {
                    IndexFrame::decode_frame(frame)?;
                    verified_frames += 1;
                }
                FrameType::Tomb => {
                    TombFrame::decode_frame(frame)?;
                    tombstones += 1;
                    verified_frames += 1;
                }
                FrameType::Header => {
                    return Err(GifDbError::InvalidFormat(format!(
                        "unexpected header frame at index {index}"
                    )));
                }
            }
        }

        Ok(VerificationReport {
            frame_count: self.frames.len() as u32,
            verified_frames,
            data_pages,
            tombstones,
        })
    }

    pub(crate) fn scan_page_chain(&self, table: &str) -> Result<Vec<PageRecord>, GifDbError> {
        let entry = self.table_entry(table)?.clone();
        let schema = self.schema(table)?;
        let tombstones = self.tombstones_for_table(entry.table_id)?;
        walk_page_chain(self, &entry, schema, &tombstones)
    }

    pub(crate) fn tombstones_for_table(&self, table_id: u32) -> Result<HashSet<u32>, GifDbError> {
        let mut tombstones = HashSet::new();

        for index in 2..self.frames.len() as u32 {
            let frame = self.frame(index)?;
            if classify_frame(frame)? == FrameType::Tomb {
                let tomb = TombFrame::decode_frame(frame)?;
                if tomb.table_id == table_id {
                    tombstones.insert(tomb.page_id);
                }
            }
        }

        Ok(tombstones)
    }
}

fn walk_page_chain(
    db: &GifDb,
    entry: &CatalogEntry,
    schema: &Schema,
    tombstones: &HashSet<u32>,
) -> Result<Vec<PageRecord>, GifDbError> {
    let mut pages = Vec::new();
    let mut current = entry.first_data_frame;
    let mut visited = HashSet::new();

    while current != 0 {
        if !visited.insert(current) {
            return Err(GifDbError::InvalidFormat(format!(
                "detected loop in page chain for table {}",
                entry.name
            )));
        }

        let red = db.frame(current)?;
        let green = db.frame(current + 1)?;
        let blue = db.frame(current + 2)?;
        let (header, payload) = decode_data_triplet(red, green, blue)?;
        if header.table_id != entry.table_id {
            return Err(GifDbError::InvalidFormat(format!(
                "data frame {} belongs to table id {}, expected {}",
                current, header.table_id, entry.table_id
            )));
        }
        let rows = decode_rows(schema, &payload, header.row_count)?;
        let tombstoned = tombstones.contains(&header.page_id);
        pages.push(PageRecord {
            frame_index: current,
            header,
            rows,
            tombstoned,
        });
        current = header.next_page_frame;
    }

    Ok(pages)
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::GifDb;
    use crate::format::index::{IndexEntry, IndexFrame};
    use crate::format::schema::ColumnDef;
    use crate::format::tomb::TombFrame;
    use serde_json::json;

    fn make_db() -> (tempfile::TempDir, std::path::PathBuf, GifDb) {
        let directory = tempdir().unwrap();
        let path = directory.path().join("reader.gif");
        let mut db = GifDb::create(&path, None).unwrap();
        db.create_table(
            "users".to_string(),
            vec![
                ColumnDef::parse_spec("id:u32").unwrap(),
                ColumnDef::parse_spec("name:str").unwrap(),
            ],
        )
        .unwrap();
        (directory, path, db)
    }

    #[test]
    fn test_inspect_and_verify_cover_index_and_tomb_frames() {
        let (_directory, _path, mut db) = make_db();
        db.insert_json_value("users", &json!({"id": 1, "name": "Pavel"}))
            .unwrap();

        let entry = db.table_entry("users").unwrap().clone();
        db.append_frame(
            IndexFrame {
                table_id: entry.table_id,
                column_index: 0,
                entries: vec![IndexEntry {
                    key_bytes: 1_u32.to_le_bytes().to_vec(),
                    frame_index: entry.first_data_frame,
                }],
            }
            .encode_frame()
            .unwrap(),
        );
        db.append_frame(
            TombFrame {
                page_id: 0,
                table_id: entry.table_id,
                deleted_at: 5,
            }
            .encode_frame(),
        );
        db.save().unwrap();

        let report = db.inspect().unwrap();
        assert!(report.frames.iter().any(|frame| frame.kind == "INDEX"));
        assert!(report.frames.iter().any(|frame| frame.kind == "TOMB"));

        let verify = db.verify().unwrap();
        assert_eq!(verify.data_pages, 1);
        assert_eq!(verify.tombstones, 1);
    }

    #[test]
    fn test_scan_page_chain_detects_loop_and_table_mismatch() {
        let (_directory, _path, mut db) = make_db();
        db.insert_json_value("users", &json!({"id": 1, "name": "Pavel"}))
            .unwrap();
        db.insert_json_value("users", &json!({"id": 2, "name": "Ana"}))
            .unwrap();

        let first_frame = db.table_entry("users").unwrap().first_data_frame;
        db.frame_mut(first_frame).unwrap()[20..24].copy_from_slice(&first_frame.to_le_bytes());
        db.frame_mut(first_frame + 1).unwrap()[20..24].copy_from_slice(&first_frame.to_le_bytes());
        db.frame_mut(first_frame + 2).unwrap()[20..24].copy_from_slice(&first_frame.to_le_bytes());
        assert!(db.scan_page_chain("users").is_err());

        let (_directory, _path, mut db) = make_db();
        db.insert_json_value("users", &json!({"id": 1, "name": "Pavel"}))
            .unwrap();
        let first_frame = db.table_entry("users").unwrap().first_data_frame;
        let wrong_table_id = db.table_entry("users").unwrap().table_id + 1;
        for offset in 0..3_u32 {
            db.frame_mut(first_frame + offset).unwrap()[8..12]
                .copy_from_slice(&wrong_table_id.to_le_bytes());
        }
        assert!(db.scan_page_chain("users").is_err());
    }

    #[test]
    fn test_verify_rejects_unexpected_header_frame() {
        let (_directory, _path, mut db) = make_db();
        let extra_header = db.header.encode_frame().unwrap();
        db.append_frame(extra_header);
        db.save().unwrap();
        assert!(db.verify().is_err());
    }
}
