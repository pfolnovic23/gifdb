//! `gifdb create`

use std::path::PathBuf;

use crate::engine::db::{GifDb, GifDbError};

/// Creates a new database file.
#[derive(Debug, clap::Args)]
pub struct CreateArgs {
    /// Output GIF file.
    pub path: PathBuf,
    /// Optional database name stored in the header.
    #[arg(long)]
    pub name: Option<String>,
}

/// Runs the command.
pub fn run(args: CreateArgs) -> Result<(), GifDbError> {
    let db = GifDb::create(&args.path, args.name)?;
    println!("created {} ({})", args.path.display(), db.name());
    Ok(())
}
