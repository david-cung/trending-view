use std::path::Path;

use rusqlite::{params, Connection};
use serde::Serialize;
use ynh_domain::time::{now_ts, quota_day_start};

use crate::Result;

#[derive(Debug, Clone, Serialize)]
pub struct DbFileStats {
    pub db_bytes: u64,
    pub wal_bytes: u64,
    pub shm_bytes: u64,
    pub page_size: i64,
    pub page_count: i64,
    pub freelist_count: i64,
}

pub fn file_stats(conn: &Connection, path: &Path) -> Result<DbFileStats> {
    let size = |suffix: &str| -> u64 {
        let mut p = path.as_os_str().to_owned();
        p.push(suffix);
        std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0)
    };
    Ok(DbFileStats {
        db_bytes: size(""),
        wal_bytes: size("-wal"),
        shm_bytes: size("-shm"),
        page_size: conn.query_row("PRAGMA page_size", [], |r| r.get(0))?,
        page_count: conn.query_row("PRAGMA page_count", [], |r| r.get(0))?,
        freelist_count: conn.query_row("PRAGMA freelist_count", [], |r| r.get(0))?,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct ProviderLogRow {
    pub id: i64,
    pub campaign_id: Option<i64>,
    pub provider: String,
    pub operation: String,
    pub status: String,
    pub error_code: Option<String>,
    pub message: Option<String>,
    pub quota_cost: i64,
    pub item_count: Option<i64>,
    pub duration_ms: i64,
    pub created_at: i64,
}

#[allow(clippy::too_many_arguments)]
pub fn log_provider_call(
    conn: &Connection,
    campaign_id: Option<i64>,
    provider: &str,
    operation: &str,
    error: Option<(&str, &str)>,
    quota_cost: i64,
    item_count: Option<i64>,
    duration_ms: i64,
) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO provider_logs (campaign_id, provider, operation, status, error_code, message, quota_cost, item_count, duration_ms, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
    )?
    .execute(params![
        campaign_id,
        provider,
        operation,
        if error.is_some() { "error" } else { "ok" },
        error.map(|e| e.0),
        error.map(|e| e.1.chars().take(500).collect::<String>()),
        quota_cost,
        item_count,
        duration_ms,
        now_ts()
    ])?;
    Ok(())
}

pub fn recent_provider_logs(
    conn: &Connection,
    errors_only: bool,
    limit: u32,
) -> Result<Vec<ProviderLogRow>> {
    // Separate statements so the errors-only variant can use the partial index
    // `idx_provider_logs_errors` (a bound flag would hide the predicate).
    let sql = if errors_only {
        "SELECT id, campaign_id, provider, operation, status, error_code, message, quota_cost, item_count, duration_ms, created_at
         FROM provider_logs WHERE status = 'error' ORDER BY id DESC LIMIT ?1"
    } else {
        "SELECT id, campaign_id, provider, operation, status, error_code, message, quota_cost, item_count, duration_ms, created_at
         FROM provider_logs ORDER BY id DESC LIMIT ?1"
    };
    let mut stmt = conn.prepare_cached(sql)?;
    let rows = stmt.query_map([limit.min(500)], |r| {
        Ok(ProviderLogRow {
            id: r.get(0)?,
            campaign_id: r.get(1)?,
            provider: r.get(2)?,
            operation: r.get(3)?,
            status: r.get(4)?,
            error_code: r.get(5)?,
            message: r.get(6)?,
            quota_cost: r.get(7)?,
            item_count: r.get(8)?,
            duration_ms: r.get(9)?,
            created_at: r.get(10)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Quota units spent on the given provider since the start of the current quota day.
pub fn quota_used_today(conn: &Connection, provider: &str) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COALESCE(SUM(quota_cost), 0) FROM provider_logs
         WHERE provider = ?1 AND created_at >= ?2
           AND (provider <> 'youtube_data_api_v3' OR operation <> 'search')",
        params![provider, quota_day_start(now_ts())],
        |r| r.get(0),
    )?)
}

/// Count logged search calls independent of the cost recorded by older releases.
pub fn api_search_calls_today(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM provider_logs WHERE provider = 'youtube_data_api_v3'
         AND created_at >= ?1 AND operation = 'search' AND quota_cost > 0",
        [quota_day_start(now_ts())],
        |r| r.get(0),
    )?)
}

#[derive(Debug, Clone, Serialize)]
pub struct RequestStats {
    pub ok_last_minute: i64,
    pub errors_last_minute: i64,
    pub ok_last_hour: i64,
    pub errors_last_hour: i64,
    pub avg_latency_ms_last_hour: Option<f64>,
}

pub fn request_stats(conn: &Connection) -> Result<RequestStats> {
    let now = now_ts();
    conn.query_row(
        "SELECT
            COALESCE(SUM(status = 'ok' AND created_at >= ?1), 0),
            COALESCE(SUM(status = 'error' AND created_at >= ?1), 0),
            COALESCE(SUM(status = 'ok'), 0),
            COALESCE(SUM(status = 'error'), 0),
            AVG(duration_ms)
         FROM provider_logs WHERE created_at >= ?2",
        params![now - 60, now - 3600],
        |r| {
            Ok(RequestStats {
                ok_last_minute: r.get(0)?,
                errors_last_minute: r.get(1)?,
                ok_last_hour: r.get(2)?,
                errors_last_hour: r.get(3)?,
                avg_latency_ms_last_hour: r.get(4)?,
            })
        },
    )
    .map_err(Into::into)
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct RetentionReport {
    pub provider_logs_deleted: usize,
    pub channel_metrics_deleted: usize,
    pub video_metrics_deleted: usize,
    pub stale_channels_deleted: usize,
    pub stale_videos_deleted: usize,
}

/// Routine housekeeping: prune old logs and metric history.
pub fn prune_history(
    conn: &Connection,
    log_days: u32,
    metrics_days: u32,
) -> Result<RetentionReport> {
    let now = now_ts();
    Ok(RetentionReport {
        provider_logs_deleted: conn.execute(
            "DELETE FROM provider_logs WHERE created_at < ?1",
            [now - i64::from(log_days) * 86_400],
        )?,
        channel_metrics_deleted: conn.execute(
            "DELETE FROM channel_metrics WHERE observed_at < ?1",
            [now - i64::from(metrics_days) * 86_400],
        )?,
        video_metrics_deleted: conn.execute(
            "DELETE FROM video_metrics WHERE observed_at < ?1",
            [now - i64::from(metrics_days) * 86_400],
        )?,
        ..Default::default()
    })
}

/// Stale-row predicates matched to partial freshness indexes (one source each).
pub const STALE_API_CHANNELS_WHERE: &str =
    "source = 'youtube_data_api_v3' AND COALESCE(last_refreshed_at, first_discovered_at) < ?1";
pub const STALE_YTDLP_CHANNELS_WHERE: &str =
    "source = 'yt_dlp' AND COALESCE(last_refreshed_at, first_discovered_at) < ?1";
pub const STALE_API_VIDEOS_WHERE: &str = STALE_API_CHANNELS_WHERE;
pub const STALE_YTDLP_VIDEOS_WHERE: &str = STALE_YTDLP_CHANNELS_WHERE;

/// Back-compat alias used by tests that assert the Data API index plan.
pub const STALE_CHANNELS_WHERE: &str = STALE_API_CHANNELS_WHERE;
pub const STALE_VIDEOS_WHERE: &str = STALE_API_VIDEOS_WHERE;

pub const API_EXPIRY_INTERVAL_SECONDS: u64 = 6 * 3600;

/// Expires one bounded batch of public Data API data while preserving fresh video links.
/// A channel still referenced by a retained video becomes an ID-only stub.
pub fn expire_api_batch(conn: &Connection, retention_days: u32, now: i64) -> Result<usize> {
    // Sweep one maintenance interval ahead of the retention deadline.
    let cutoff =
        now - i64::from(retention_days.clamp(1, 30)) * 86_400 + API_EXPIRY_INTERVAL_SECONDS as i64;
    let expired_videos = conn.execute(
        &format!(
            "DELETE FROM videos WHERE id IN (
            SELECT id FROM videos WHERE {STALE_API_VIDEOS_WHERE} LIMIT 500)"
        ),
        [cutoff],
    )?;
    let orphaned_channels = conn.execute(
        &format!(
            "DELETE FROM channels WHERE id IN (
            SELECT id FROM channels WHERE {STALE_API_CHANNELS_WHERE}
              AND NOT EXISTS (SELECT 1 FROM videos WHERE channel_id = channels.id)
            LIMIT 250)"
        ),
        [cutoff],
    )?;
    let expired_metadata = conn.execute(
        &format!(
            "UPDATE channels SET title = youtube_id, handle = NULL, description = NULL,
            avatar_url = NULL, subscriber_count = NULL, view_count = NULL, video_count = NULL,
            declared_country = NULL, default_language = NULL, uploads_playlist_id = NULL,
            published_at = NULL, first_discovered_at = ?2, last_refreshed_at = NULL, flags = 0
            WHERE id IN (SELECT id FROM channels WHERE {STALE_API_CHANNELS_WHERE}
                AND EXISTS (SELECT 1 FROM videos v WHERE v.channel_id = channels.id
                    AND (v.source <> 'youtube_data_api_v3'
                         OR COALESCE(v.last_refreshed_at, v.first_discovered_at) >= ?1))
                LIMIT 250)"
        ),
        params![cutoff, now],
    )?;
    Ok(expired_videos + orphaned_channels + expired_metadata)
}

/// Counts provider data not refreshed within the retention window.
pub fn stale_counts(conn: &Connection, retention_days: u32) -> Result<(i64, i64)> {
    let cutoff = now_ts() - i64::from(retention_days) * 86_400;
    let count = |table: &str, filter: &str| -> Result<i64> {
        Ok(conn
            .prepare_cached(&format!("SELECT COUNT(*) FROM {table} WHERE {filter}"))?
            .query_row([cutoff], |r| r.get(0))?)
    };
    Ok((
        count("channels", STALE_API_CHANNELS_WHERE)?
            + count("channels", STALE_YTDLP_CHANNELS_WHERE)?,
        count("videos", STALE_API_VIDEOS_WHERE)? + count("videos", STALE_YTDLP_VIDEOS_WHERE)?,
    ))
}

/// Deletes API / yt-dlp data that has not been refreshed within the retention
/// window. User-initiated (Settings → Data retention).
pub fn purge_stale(conn: &Connection, retention_days: u32) -> Result<RetentionReport> {
    let cutoff = now_ts() - i64::from(retention_days) * 86_400;
    let videos = conn.execute(
        &format!("DELETE FROM videos WHERE {STALE_API_VIDEOS_WHERE}"),
        [cutoff],
    )? + conn.execute(
        &format!("DELETE FROM videos WHERE {STALE_YTDLP_VIDEOS_WHERE}"),
        [cutoff],
    )?;
    let channels = conn.execute(
        &format!("DELETE FROM channels WHERE {STALE_API_CHANNELS_WHERE}"),
        [cutoff],
    )? + conn.execute(
        &format!("DELETE FROM channels WHERE {STALE_YTDLP_CHANNELS_WHERE}"),
        [cutoff],
    )?;
    crate::watchlist::prune_orphans(conn)?;
    Ok(RetentionReport {
        stale_channels_deleted: channels,
        stale_videos_deleted: videos,
        ..Default::default()
    })
}

/// Removes mock data and campaigns, with optional removal of benchmark rows.
pub fn purge_demo_data(conn: &Connection, include_synthetic: bool) -> Result<(usize, usize)> {
    conn.execute("DELETE FROM campaigns WHERE provider = 'mock'", [])?;
    let sources = [
        "mock",
        if include_synthetic {
            "synthetic"
        } else {
            "mock"
        },
    ];
    let v = conn.execute("DELETE FROM videos WHERE source IN (?1, ?2)", sources)?;
    // Keep the channel reference if a video from another source still needs it.
    conn.execute(
        "UPDATE channels SET title = youtube_id, handle = NULL, description = NULL,
            avatar_url = NULL, subscriber_count = NULL, view_count = NULL, video_count = NULL,
            declared_country = NULL, default_language = NULL, uploads_playlist_id = NULL,
            published_at = NULL, last_refreshed_at = NULL, flags = 0,
            (source, first_discovered_at) = (
                SELECT v.source, v.first_discovered_at FROM videos v
                WHERE v.channel_id = channels.id ORDER BY v.id LIMIT 1)
         WHERE source IN (?1, ?2) AND EXISTS (SELECT 1 FROM videos WHERE channel_id = channels.id)",
        sources,
    )?;
    let c = conn.execute("DELETE FROM channels WHERE source IN (?1, ?2)", sources)?;
    crate::watchlist::prune_orphans(conn)?;
    Ok((c, v))
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportHistoryRow {
    pub id: i64,
    pub format: String,
    pub scope: String,
    pub path: String,
    pub row_count: i64,
    pub status: String,
    pub error: Option<String>,
    pub created_at: i64,
    pub finished_at: Option<i64>,
}

pub fn export_started(conn: &Connection, format: &str, scope: &str, path: &str) -> Result<i64> {
    conn.execute(
        "INSERT INTO export_history (format, scope, path, status, created_at) VALUES (?1, ?2, ?3, 'running', ?4)",
        params![format, scope, path, now_ts()],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn export_finished(
    conn: &Connection,
    id: i64,
    rows: i64,
    status: &str,
    error: Option<&str>,
) -> Result<()> {
    conn.execute(
        "UPDATE export_history SET row_count = ?2, status = ?3, error = ?4, finished_at = ?5 WHERE id = ?1",
        params![id, rows, status, error, now_ts()],
    )?;
    Ok(())
}

pub fn export_history(conn: &Connection, limit: u32) -> Result<Vec<ExportHistoryRow>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, format, scope, path, row_count, status, error, created_at, finished_at
         FROM export_history ORDER BY id DESC LIMIT ?1",
    )?;
    let rows = stmt.query_map([limit.min(200)], |r| {
        Ok(ExportHistoryRow {
            id: r.get(0)?,
            format: r.get(1)?,
            scope: r.get(2)?,
            path: r.get(3)?,
            row_count: r.get(4)?,
            status: r.get(5)?,
            error: r.get(6)?,
            created_at: r.get(7)?,
            finished_at: r.get(8)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
