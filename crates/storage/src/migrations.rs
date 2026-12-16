use rusqlite::{Connection, OptionalExtension};
use ynh_domain::time::now_ts;

use crate::{Result, StorageError};

/// Ordered, append-only list of migrations. Never edit a released migration;
/// add a new one instead.
pub const MIGRATIONS: &[(i64, &str, &str)] = &[
    (1, "init", include_str!("../../../migrations/0001_init.sql")),
    (
        2,
        "small_channel_hits",
        include_str!("../../../migrations/0002_small_channel_hits.sql"),
    ),
    (
        3,
        "row_counts",
        include_str!("../../../migrations/0003_row_counts.sql"),
    ),
    (
        4,
        "country_subs_index",
        include_str!("../../../migrations/0004_country_subs_index.sql"),
    ),
    (
        5,
        "niche_counts",
        include_str!("../../../migrations/0005_niche_counts.sql"),
    ),
    (
        6,
        "retention_indexes",
        include_str!("../../../migrations/0006_retention_indexes.sql"),
    ),
    (
        7,
        "provider_quota_index",
        include_str!("../../../migrations/0007_provider_quota_index.sql"),
    ),
    (
        8,
        "ytdlp_retention_indexes",
        include_str!("../../../migrations/0008_ytdlp_retention_indexes.sql"),
    ),
    (
        9,
        "analysis_sources",
        include_str!("../../../migrations/0009_analysis_sources.sql"),
    ),
    (
        10,
        "campaign_job_queries",
        include_str!("../../../migrations/0010_campaign_job_queries.sql"),
    ),
];

pub fn latest_version() -> i64 {
    MIGRATIONS.last().map(|m| m.0).unwrap_or(0)
}

pub fn current_version(conn: &Connection) -> Result<i64> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='schema_migrations')",
        [],
        |r| r.get(0),
    )?;
    if !exists {
        return Ok(0);
    }
    Ok(conn
        .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| {
            r.get::<_, Option<i64>>(0)
        })
        .optional()?
        .flatten()
        .unwrap_or(0))
}

/// Applies pending migrations, each in its own transaction. Refuses to open a
/// database created by a newer application version.
pub fn migrate(conn: &mut Connection) -> Result<Vec<i64>> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version    INTEGER PRIMARY KEY,
            name       TEXT NOT NULL,
            applied_at INTEGER NOT NULL
        );",
    )?;
    let current = current_version(conn)?;
    let latest = latest_version();
    if current > latest {
        return Err(StorageError::SchemaTooNew {
            found: current,
            supported: latest,
        });
    }
    let mut applied = Vec::new();
    for (version, name, sql) in MIGRATIONS.iter().filter(|m| m.0 > current) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.execute(
            "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
            rusqlite::params![version, name, now_ts()],
        )?;
        tx.commit()?;
        tracing::info!(version, name, "applied database migration");
        applied.push(*version);
    }
    Ok(applied)
}
