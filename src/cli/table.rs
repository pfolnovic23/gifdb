//! `gifdb table ...`

use std::path::PathBuf;

use crate::engine::db::{GifDb, GifDbError};
use crate::format::schema::ColumnDef;

/// Table-management commands.
#[derive(Debug, clap::Args)]
pub struct TableArgs {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, clap::Subcommand)]
enum Command {
    Create(CreateArgs),
    List(ListArgs),
    Drop(DropArgs),
}

/// Creates a table.
#[derive(Debug, clap::Args)]
pub struct CreateArgs {
    /// Input GIF file.
    pub path: PathBuf,
    /// Table name.
    pub table: String,
    /// Column definitions in `name:type` format.
    #[arg(required = true)]
    pub columns: Vec<String>,
}

/// Lists tables.
#[derive(Debug, clap::Args)]
pub struct ListArgs {
    /// Input GIF file.
    pub path: PathBuf,
}

/// Drops a table.
#[derive(Debug, clap::Args)]
pub struct DropArgs {
    /// Input GIF file.
    pub path: PathBuf,
    /// Table name.
    pub table: String,
}

/// Runs the command.
pub fn run(args: TableArgs) -> Result<(), GifDbError> {
    match args.command {
        Command::Create(args) => create(args),
        Command::List(args) => list(args),
        Command::Drop(args) => drop_table(args),
    }
}

fn create(args: CreateArgs) -> Result<(), GifDbError> {
    let mut db = GifDb::open(&args.path)?;
    let columns = args
        .columns
        .iter()
        .map(|spec| ColumnDef::parse_spec(spec))
        .collect::<Result<Vec<_>, GifDbError>>()?;
    db.create_table(args.table.clone(), columns)?;
    println!("created table {}", args.table);
    Ok(())
}

fn list(args: ListArgs) -> Result<(), GifDbError> {
    let db = GifDb::open(&args.path)?;
    for table in db.list_tables() {
        println!("{table}");
    }
    Ok(())
}

fn drop_table(args: DropArgs) -> Result<(), GifDbError> {
    let mut db = GifDb::open(&args.path)?;
    db.drop_table(&args.table)?;
    println!("dropped table {}", args.table);
    Ok(())
}
