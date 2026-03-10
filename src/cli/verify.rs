//! `gifdb verify`

use std::path::PathBuf;

use crate::engine::db::{GifDb, GifDbError};

/// Verifies frame checksums and structure.
#[derive(Debug, clap::Args)]
pub struct VerifyArgs {
    /// Input GIF file.
    pub path: PathBuf,
}

/// Runs the command.
pub fn run(args: VerifyArgs) -> Result<(), GifDbError> {
    let db = GifDb::open(&args.path)?;
    let report = db.verify()?;
    println!(
        "verified {} frames ({} logical data pages, {} tombstones)",
        report.verified_frames, report.data_pages, report.tombstones
    );
    Ok(())
}
