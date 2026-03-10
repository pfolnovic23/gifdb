//! `gifdb delete`

use std::path::PathBuf;

use crate::engine::db::{GifDb, GifDbError};

/// Tombstones rows that match a filter.
#[derive(Debug, clap::Args)]
pub struct DeleteArgs {
    /// Input GIF file.
    pub path: PathBuf,
    /// Target table.
    pub table: String,
    /// WHERE expression.
    #[arg(long = "where")]
    pub where_clause: String,
}

/// Runs the command.
pub fn run(args: DeleteArgs) -> Result<(), GifDbError> {
    let mut db = GifDb::open(&args.path)?;
    let deleted = db.delete_where(&args.table, &args.where_clause)?;
    println!("deleted {deleted} row(s)");
    Ok(())
}
