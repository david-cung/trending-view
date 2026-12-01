use rusqlite::{params, Connection};
use ynh_domain::time::now_ts;

use crate::{Result, StorageError};

pub fn add(conn: &Connection, kind: &str, entity_id: i64, note: Option<&str>) -> Result<()> {
    check_kind(kind)?;
    let table = if kind == "channel" {
        "channels"
    } else {
        "videos"
    };
    let exists: bool = conn.query_row(
        &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE id = ?1)"),
        [entity_id],
        |r| r.get(0),
    )?;
    if !exists {
        return Err(StorageError::NotFound(format!("{kind} {entity_id}")));
    }
    conn.execute(
        "INSERT INTO watchlists (kind, entity_id, note, added_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(kind, entity_id) DO UPDATE SET note = COALESCE(excluded.note, note)",
        params![
            kind,
            entity_id,
            note.map(|n| n.chars().take(500).collect::<String>()),
            now_ts()
        ],
    )?;
    Ok(())
}

pub fn remove(conn: &Connection, kind: &str, entity_id: i64) -> Result<()> {
    check_kind(kind)?;
    conn.execute(
        "DELETE FROM watchlists WHERE kind = ?1 AND entity_id = ?2",
        params![kind, entity_id],
    )?;
    Ok(())
}

/// Removes watchlist rows whose entity no longer exists (no FK across kinds).
pub fn prune_orphans(conn: &Connection) -> Result<usize> {
    Ok(conn.execute(
        "DELETE FROM watchlists WHERE (kind = 'channel' AND entity_id NOT IN (SELECT id FROM channels))
            OR (kind = 'video' AND entity_id NOT IN (SELECT id FROM videos))",
        [],
    )?)
}

fn check_kind(kind: &str) -> Result<()> {
    if matches!(kind, "channel" | "video") {
        Ok(())
    } else {
        Err(StorageError::Invalid(format!(
            "unknown watchlist kind {kind}"
        )))
    }
}
