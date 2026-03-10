//! `gifdb get`

use std::path::PathBuf;

use crate::engine::db::{GifDb, GifDbError};

/// Returns rows that match a filter.
#[derive(Debug, clap::Args)]
pub struct GetArgs {
    /// Input GIF file.
    pub path: PathBuf,
    /// Target table.
    pub table: String,
    /// WHERE expression.
    #[arg(long = "where")]
    pub where_clause: String,
}

/// Runs the command.
pub fn run(args: GetArgs) -> Result<(), GifDbError> {
    let db = GifDb::open(&args.path)?;
    for row in db.query_table(&args.table, &args.where_clause)? {
        println!("{}", serde_json::to_string(&row)?);
    }
    Ok(())
}
