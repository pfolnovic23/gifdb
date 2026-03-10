//! `gifdb scan`

use std::path::PathBuf;

use crate::engine::db::{GifDb, GifDbError};

/// Scans all live rows in a table.
#[derive(Debug, clap::Args)]
pub struct ScanArgs {
    /// Input GIF file.
    pub path: PathBuf,
    /// Target table.
    pub table: String,
}

/// Runs the command.
pub fn run(args: ScanArgs) -> Result<(), GifDbError> {
    let db = GifDb::open(&args.path)?;
    for row in db.scan_table(&args.table)? {
        println!("{}", serde_json::to_string(&row)?);
    }
    Ok(())
}
