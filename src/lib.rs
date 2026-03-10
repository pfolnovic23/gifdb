//! Library entry point for gifdb.

pub mod cli;
pub mod engine;
pub mod format;
pub mod gif;

pub use engine::db::{GifDb, GifDbError};
