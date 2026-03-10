//! Write-side database operations.

use serde_json::Value;

use crate::engine::db::{current_timestamp, GifDb, GifDbError};
use crate::engine::query::Query;
use crate::format::catalog::CatalogEntry;
use crate::format::data::{encode_data_triplet, encode_rows, DataFrameHeader};
use crate::format::frame::{classify_frame, FrameType};
use crate::format::schema::{ColumnDef, Schema};
use crate::format::tomb::TombFrame;

impl GifDb {
    /// Creates a new table and persists the updated database.
    pub fn create_table(
        &mut self,
        table_name: String,
        columns: Vec<ColumnDef>,
    ) -> Result<(), GifDbError> {
        if self.catalog.get(&table_name).is_some() {
            return Err(GifDbError::TableExists(table_name));
        }
        if columns.is_empty() {
            return Err(GifDbError::Schema(
                "table must contain at least one column".to_string(),
            ));
        }

        let mut seen = std::collections::HashSet::new();
        for column in &columns {
            if !seen.insert(column.name.clone()) {
                return Err(GifDbError::Schema(format!(
                    "duplicate column name: {}",
                    column.name
                )));
            }
        }

        let table_id = self.catalog.next_table_id();
        let schema = Schema {
            table_name: table_name.clone(),
            columns,
        };
        let encoded_schema = schema.encode_frame()?;
        let schema_frame = self.append_frame(encoded_schema);

        self.catalog.entries.push(CatalogEntry {
            table_id,
            name: table_name.clone(),
            schema_frame,
            first_data_frame: 0,
            row_count: 0,
        });
        self.schemas.insert(table_name, schema);
        self.save()
    }

    /// Drops a table from the catalog. Existing historical frames are left orphaned.
    pub fn drop_table(&mut self, table_name: &str) -> Result<(), GifDbError> {
        let entry_count_before = self.catalog.entries.len();
        self.catalog
            .entries
            .retain(|entry| entry.name != table_name);
        if self.catalog.entries.len() == entry_count_before {
            return Err(GifDbError::TableNotFound(table_name.to_string()));
        }
        self.schemas.remove(table_name);
        self.save()
    }

    /// Inserts one JSON object into a table.
    pub fn insert_json_value(&mut self, table_name: &str, value: &Value) -> Result<(), GifDbError> {
        let row = value.as_object().ok_or_else(|| {
            GifDbError::InvalidInput("insert payload must be a json object".to_string())
        })?;
        let schema = self.schema(table_name)?.clone();
        let entry = self.table_entry(table_name)?.clone();
        let payload = encode_rows(&schema, std::slice::from_ref(row))?;
        let page_id = self.next_page_id(entry.table_id)?;
        let new_page_frame = self.frames.len() as u32;
        let triplet = encode_data_triplet(entry.table_id, page_id, 1, 0, &payload)?;

        if entry.first_data_frame == 0 {
            self.table_entry_mut(table_name)?.first_data_frame = new_page_frame;
        } else if let Some(last_page) = self.scan_page_chain(table_name)?.last() {
            self.update_next_page_pointer(last_page.frame_index, new_page_frame)?;
        }

        for frame in triplet {
            self.append_frame(frame);
        }
        self.table_entry_mut(table_name)?.row_count += 1;
        self.save()
    }

    /// Deletes rows matching the filter by appending tombstone frames.
    pub fn delete_where(&mut self, table_name: &str, filter: &str) -> Result<usize, GifDbError> {
        let schema = self.schema(table_name)?.clone();
        let query = Query::parse(filter)?;
        let entry = self.table_entry(table_name)?.clone();
        let pages = self.scan_page_chain(table_name)?;

        let mut page_ids = Vec::new();
        let mut deleted_rows = 0_usize;

        for page in pages {
            if page.tombstoned {
                continue;
            }

            let matches = page
                .rows
                .iter()
                .map(|row| {
                    row.as_object()
                        .ok_or_else(|| {
                            GifDbError::InvalidFormat(
                                "decoded row is not a json object".to_string(),
                            )
                        })
                        .and_then(|object| query.matches(&schema, object))
                })
                .collect::<Result<Vec<_>, GifDbError>>()?;
            let matched_rows = matches.into_iter().filter(|matched| *matched).count();
            if matched_rows == 0 {
                continue;
            }
            if matched_rows != page.rows.len() {
                return Err(GifDbError::InvalidInput(
                    "delete would require partial page rewrite; current engine only tombstones full pages"
                        .to_string(),
                ));
            }

            page_ids.push(page.header.page_id);
            deleted_rows += matched_rows;
        }

        if page_ids.is_empty() {
            return Ok(0);
        }

        let timestamp = current_timestamp();
        for page_id in page_ids {
            self.append_frame(
                TombFrame {
                    page_id,
                    table_id: entry.table_id,
                    deleted_at: timestamp,
                }
                .encode_frame(),
            );
        }

        let entry = self.table_entry_mut(table_name)?;
        entry.row_count = entry.row_count.saturating_sub(deleted_rows as u32);
        self.save()?;
        Ok(deleted_rows)
    }

    fn next_page_id(&self, table_id: u32) -> Result<u32, GifDbError> {
        let mut max_page_id: Option<u32> = None;

        for index in 2..self.frames.len() as u32 {
            let frame = self.frame(index)?;
            if classify_frame(frame)? != FrameType::Data {
                continue;
            }
            let header = DataFrameHeader::decode(frame)?;
            if header.table_id == table_id && header.channel == crate::format::frame::Channel::R {
                max_page_id =
                    Some(max_page_id.map_or(header.page_id, |current| current.max(header.page_id)));
            }
        }

        Ok(max_page_id.map_or(0, |page_id| page_id + 1))
    }

    fn update_next_page_pointer(
        &mut self,
        page_frame_index: u32,
        next_page_frame: u32,
    ) -> Result<(), GifDbError> {
        for offset in 0..3_u32 {
            let frame = self.frame_mut(page_frame_index + offset)?;
            if frame.len() < 24 {
                return Err(GifDbError::InvalidFormat(format!(
                    "data frame {} is truncated",
                    page_frame_index + offset
                )));
            }
            frame[20..24].copy_from_slice(&next_page_frame.to_le_bytes());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::GifDb;
    use crate::format::data::{encode_data_triplet, encode_rows};
    use crate::format::schema::ColumnDef;
    use serde_json::json;

    fn make_db() -> GifDb {
        let directory = tempdir().unwrap();
        let path = directory.path().join("writer.gif");
        let mut db = GifDb::create(&path, None).unwrap();
        db.create_table(
            "users".to_string(),
            vec![
                ColumnDef::parse_spec("id:u32").unwrap(),
                ColumnDef::parse_spec("name:str").unwrap(),
            ],
        )
        .unwrap();
        std::mem::forget(directory);
        db
    }

    #[test]
    fn test_create_table_and_drop_table_reject_invalid_inputs() {
        let mut db = make_db();
        assert!(db
            .create_table(
                "users".to_string(),
                vec![ColumnDef::parse_spec("id:u32").unwrap()]
            )
            .is_err());
        assert!(db.create_table("empty".to_string(), vec![]).is_err());
        assert!(db
            .create_table(
                "dup".to_string(),
                vec![
                    ColumnDef::parse_spec("id:u32").unwrap(),
                    ColumnDef::parse_spec("id:str").unwrap(),
                ],
            )
            .is_err());
        assert!(db.drop_table("missing").is_err());
    }

    #[test]
    fn test_insert_and_delete_edge_cases() {
        let mut db = make_db();
        assert!(db.insert_json_value("users", &json!(["bad"])).is_err());

        db.insert_json_value("users", &json!({"id": 1, "name": "Pavel"}))
            .unwrap();
        assert_eq!(db.delete_where("users", "id=9").unwrap(), 0);
    }

    #[test]
    fn test_delete_rejects_partial_page_rewrite() {
        let mut db = make_db();
        let schema = db.schema("users").unwrap().clone();
        let entry = db.table_entry("users").unwrap().clone();
        let rows = vec![
            json!({"id": 1, "name": "Pavel"})
                .as_object()
                .unwrap()
                .clone(),
            json!({"id": 2, "name": "Ana"}).as_object().unwrap().clone(),
        ];
        let payload = encode_rows(&schema, &rows).unwrap();
        let new_page_frame = db.frames.len() as u32;
        let triplet = encode_data_triplet(entry.table_id, 0, 2, 0, &payload).unwrap();
        for frame in triplet {
            db.append_frame(frame);
        }
        let entry_mut = db.table_entry_mut("users").unwrap();
        entry_mut.first_data_frame = new_page_frame;
        entry_mut.row_count = 2;
        db.save().unwrap();

        assert!(db.delete_where("users", "id=1").is_err());
    }

    #[test]
    fn test_update_next_page_pointer_rejects_truncated_frame() {
        let mut db = make_db();
        let index = db.append_frame(vec![0_u8; 10]);
        assert!(db.update_next_page_pointer(index, 99).is_err());
    }
}
