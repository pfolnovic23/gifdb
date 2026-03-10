//! `gifdb inspect`

use std::path::PathBuf;

use crate::engine::db::{GifDb, GifDbError};

/// Prints database metadata and frame summaries.
#[derive(Debug, clap::Args)]
pub struct InspectArgs {
    /// Input GIF file.
    pub path: PathBuf,
}

/// Runs the command.
pub fn run(args: InspectArgs) -> Result<(), GifDbError> {
    let db = GifDb::open(&args.path)?;
    let report = db.inspect()?;

    println!("Database: {}", report.header.name);
    println!("Version: {}", report.header.format_version);
    println!("Frames: {}", report.header.total_frames);
    println!("Tables: {}", report.header.table_count);
    println!();
    println!("Tables:");
    if report.tables.is_empty() {
        println!("(none)");
    } else {
        for table in &report.tables {
            println!(
                "- {} (id={}, schema={}, first_data={}, rows={})",
                table.name,
                table.table_id,
                table.schema_frame,
                table.first_data_frame,
                table.row_count
            );
            println!("  columns: {}", table.columns.join(", "));
        }
    }
    println!();
    println!("Frames:");
    for frame in &report.frames {
        println!("- {} {} {}", frame.index, frame.kind, frame.detail);
    }

    Ok(())
}
