//! CLI argument parsing and command dispatch.

pub mod create;
pub mod delete;
pub mod get;
pub mod insert;
pub mod inspect;
pub mod scan;
pub mod table;
pub mod verify;

use crate::engine::db::GifDbError;

/// Top-level CLI definition.
#[derive(Debug, clap::Parser)]
#[command(
    name = "gifdb",
    version,
    about = "Query a database stored inside a GIF file"
)]
pub struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, clap::Subcommand)]
enum Command {
    Create(create::CreateArgs),
    Inspect(inspect::InspectArgs),
    Verify(verify::VerifyArgs),
    Table(table::TableArgs),
    Insert(insert::InsertArgs),
    Scan(scan::ScanArgs),
    Get(get::GetArgs),
    Delete(delete::DeleteArgs),
}

/// Executes one parsed CLI command.
pub fn run(cli: Cli) -> Result<(), GifDbError> {
    match cli.command {
        Command::Create(args) => create::run(args),
        Command::Inspect(args) => inspect::run(args),
        Command::Verify(args) => verify::run(args),
        Command::Table(args) => table::run(args),
        Command::Insert(args) => insert::run(args),
        Command::Scan(args) => scan::run(args),
        Command::Get(args) => get::run(args),
        Command::Delete(args) => delete::run(args),
    }
}
