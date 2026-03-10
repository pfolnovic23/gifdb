//! `gifdb insert`

use std::path::PathBuf;

use crate::engine::db::{GifDb, GifDbError};

/// Inserts one JSON row into a table.
#[derive(Debug, clap::Args)]
pub struct InsertArgs {
    /// Input GIF file.
    pub path: PathBuf,
    /// Target table.
    pub table: String,
    /// JSON object payload.
    pub json: String,
}

/// Runs the command.
pub fn run(args: InsertArgs) -> Result<(), GifDbError> {
    let value: serde_json::Value = serde_json::from_str(&args.json)?;
    let mut db = GifDb::open(&args.path)?;
    db.insert_json_value(&args.table, &value)?;
    println!("inserted into {}", args.table);
    Ok(())
}
