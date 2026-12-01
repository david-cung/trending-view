//! SQLite persistence.
//!
//! - One dedicated writer thread owns the only write connection. Writes are sent
//!   over a bounded queue (backpressure) and group-committed: several queued
//!   operations share one transaction, each isolated by a savepoint.
//! - A small pool of read-only connections serves queries on Tokio's blocking pool,
//!   so synchronous SQLite calls never run on async worker threads.
//! - WAL mode, foreign keys, prepared statement cache, FTS5, keyset pagination.

pub mod analytics;
pub mod campaigns;
pub mod db;
pub mod jobs;
pub mod maintenance;
pub mod migrations;
pub mod niches;
pub mod query;
pub mod records;
pub mod settings;
pub mod synthetic;
pub mod watchlist;

pub use db::{Database, DbOptions, WriterStats};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("database writer is not running")]
    WriterClosed,
    #[error("write transaction failed to commit: {0}")]
    Commit(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("invalid input: {0}")]
    Invalid(String),
    #[error(
        "database schema version {found} is newer than this application supports ({supported})"
    )]
    SchemaTooNew { found: i64, supported: i64 },
    #[error("background task failed: {0}")]
    Task(String),
}

pub type Result<T, E = StorageError> = std::result::Result<T, E>;
