//! Persistent crawl job queue.
//!
//! Jobs are idempotent: `UNIQUE(campaign_id, job_key)` collapses duplicates, and
//! results are written in the same transaction that marks the job done, so a
//! crash can at worst re-run a job whose results were never committed.

use rusqlite::{params, Connection, Row};
use serde::Serialize;
use ynh_domain::time::now_ts;
use ynh_domain::{JobKind, JobPayload};

use crate::Result;

#[derive(Debug, Clone)]
pub struct ClaimedJob {
    pub id: i64,
    pub payload: JobPayload,
    pub attempts: i64,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
pub struct JobCounts {
    pub pending: i64,
    pub running: i64,
    pub done: i64,
    pub failed: i64,
    pub skipped: i64,
}

impl JobCounts {
    pub fn outstanding(&self) -> i64 {
        self.pending + self.running
    }
}

pub fn enqueue(
    conn: &Connection,
    campaign_id: i64,
    payload: &JobPayload,
    max_attempts: u32,
    now: i64,
) -> Result<bool> {
    let kind = payload.kind();
    Ok(conn
        .prepare_cached(
            "INSERT OR IGNORE INTO crawl_jobs (campaign_id, kind, job_key, payload, priority, max_attempts, next_run_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7, ?7)",
        )?
        .execute(params![
            campaign_id,
            kind.as_str(),
            payload.job_key(),
            serde_json::to_string(payload)?,
            kind.priority(),
            max_attempts.max(1),
            now
        ])?
        == 1)
}

/// Follows `idx_crawl_jobs_claim (campaign_id, status, priority, next_run_at, id)`
/// so a claim reads at most `limit` rows per priority instead of sorting every
/// due job of the campaign.
pub const CLAIM_SQL: &str = "SELECT id, payload, attempts FROM crawl_jobs
     WHERE campaign_id = ?1 AND status = 'pending' AND next_run_at <= ?2
       AND (?3 OR kind <> 'search')
     ORDER BY priority, next_run_at, id LIMIT ?4";

/// Atomically claims up to `limit` runnable jobs (must run on the writer).
pub fn claim(
    conn: &Connection,
    campaign_id: i64,
    limit: usize,
    include_search: bool,
) -> Result<Vec<ClaimedJob>> {
    if limit == 0 {
        return Ok(vec![]);
    }
    let now = now_ts();
    let mut stmt = conn.prepare_cached(CLAIM_SQL)?;
    let rows: Vec<(i64, String, i64)> = stmt
        .query_map(
            params![campaign_id, now, include_search, limit as i64],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?
        .collect::<rusqlite::Result<_>>()?;
    let mut mark = conn.prepare_cached(
        "UPDATE crawl_jobs SET status = 'running', updated_at = ?2 WHERE id = ?1",
    )?;
    let mut out = Vec::with_capacity(rows.len());
    for (id, payload, attempts) in rows {
        mark.execute(params![id, now])?;
        match serde_json::from_str::<JobPayload>(&payload) {
            Ok(payload) => out.push(ClaimedJob {
                id,
                payload,
                attempts,
            }),
            Err(e) => {
                conn.execute(
                    "UPDATE crawl_jobs SET status = 'failed', last_error = ?2 WHERE id = ?1",
                    params![id, format!("corrupt payload: {e}")],
                )?;
            }
        }
    }
    Ok(out)
}

pub fn complete(conn: &Connection, job_id: i64, result_count: i64) -> Result<()> {
    conn.prepare_cached(
        "UPDATE crawl_jobs SET status = 'done', result_count = ?2, last_error = NULL, updated_at = ?3 WHERE id = ?1",
    )?
    .execute(params![job_id, result_count, now_ts()])?;
    Ok(())
}

/// Records a failed attempt. Returns true if the job will be retried.
pub fn fail(conn: &Connection, job_id: i64, error: &str, retry_at: i64) -> Result<bool> {
    let (attempts, max): (i64, i64) = conn
        .prepare_cached("SELECT attempts + 1, max_attempts FROM crawl_jobs WHERE id = ?1")?
        .query_row([job_id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let retry = attempts < max;
    conn.prepare_cached(
        "UPDATE crawl_jobs SET attempts = ?2, status = ?3, last_error = ?4, next_run_at = ?5, updated_at = ?6 WHERE id = ?1",
    )?
    .execute(params![
        job_id,
        attempts,
        if retry { "pending" } else { "failed" },
        error.chars().take(500).collect::<String>(),
        retry_at,
        now_ts()
    ])?;
    Ok(retry)
}

/// Marks a job failed without further retries (non-retryable errors).
pub fn fail_permanently(conn: &Connection, job_id: i64, error: &str) -> Result<()> {
    conn.prepare_cached(
        "UPDATE crawl_jobs SET attempts = attempts + 1, status = 'failed', last_error = ?2, updated_at = ?3 WHERE id = ?1",
    )?
    .execute(params![job_id, error.chars().take(500).collect::<String>(), now_ts()])?;
    Ok(())
}

/// Returns a running job to the queue without consuming an attempt (pause,
/// stop, quota exhaustion, circuit open).
pub fn release(conn: &Connection, job_id: i64, run_at: i64) -> Result<()> {
    conn.prepare_cached(
        "UPDATE crawl_jobs SET status = 'pending', next_run_at = ?2, updated_at = ?3 WHERE id = ?1 AND status = 'running'",
    )?
    .execute(params![job_id, run_at, now_ts()])?;
    Ok(())
}

/// Crash recovery: anything left `running` was interrupted.
pub fn reset_running(conn: &Connection, campaign_id: Option<i64>) -> Result<usize> {
    Ok(match campaign_id {
        Some(id) => conn.execute(
            "UPDATE crawl_jobs SET status = 'pending' WHERE status = 'running' AND campaign_id = ?1",
            [id],
        )?,
        None => conn.execute("UPDATE crawl_jobs SET status = 'pending' WHERE status = 'running'", [])?,
    })
}

pub fn retry_failed(conn: &Connection, campaign_id: i64) -> Result<usize> {
    Ok(conn.execute(
        "UPDATE crawl_jobs SET status = 'pending', attempts = 0, next_run_at = ?2, updated_at = ?2
         WHERE campaign_id = ?1 AND status = 'failed'",
        params![campaign_id, now_ts()],
    )?)
}

pub fn skip_pending(conn: &Connection, campaign_id: i64, kind: Option<JobKind>) -> Result<usize> {
    Ok(match kind {
        Some(k) => conn.execute(
            "UPDATE crawl_jobs SET status = 'skipped', updated_at = ?3 WHERE campaign_id = ?1 AND status = 'pending' AND kind = ?2",
            params![campaign_id, k.as_str(), now_ts()],
        )?,
        None => conn.execute(
            "UPDATE crawl_jobs SET status = 'skipped', updated_at = ?2 WHERE campaign_id = ?1 AND status = 'pending'",
            params![campaign_id, now_ts()],
        )?,
    })
}

const COUNTS_SQL: &str = "SELECT status, job_count FROM campaign_job_counts WHERE campaign_id = ?1";

pub fn counts(conn: &Connection, campaign_id: i64) -> Result<JobCounts> {
    let mut c = JobCounts::default();
    let mut stmt = conn.prepare_cached(COUNTS_SQL)?;
    let rows = stmt.query_map([campaign_id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
    })?;
    for row in rows {
        let (status, n) = row?;
        match status.as_str() {
            "pending" => c.pending = n,
            "running" => c.running = n,
            "done" => c.done = n,
            "failed" => c.failed = n,
            "skipped" => c.skipped = n,
            _ => {}
        }
    }
    Ok(c)
}

/// Earliest `next_run_at` among pending jobs (used to sleep until a backoff expires).
pub fn next_due(conn: &Connection, campaign_id: i64, include_search: bool) -> Result<Option<i64>> {
    Ok(conn
        .prepare_cached(
            "SELECT MIN(next_run_at) FROM crawl_jobs WHERE campaign_id = ?1 AND status = 'pending' AND (?2 OR kind <> 'search')",
        )?
        .query_row(params![campaign_id, include_search], |r| r.get(0))?)
}

#[derive(Debug, Clone, Serialize)]
pub struct JobRow {
    pub id: i64,
    pub kind: String,
    pub status: String,
    pub attempts: i64,
    pub max_attempts: i64,
    pub last_error: Option<String>,
    pub result_count: Option<i64>,
    pub summary: String,
    pub updated_at: i64,
}

// The filtered and unfiltered forms each seek in their own recent-jobs index.
const RECENT_JOBS_SQL: &str =
    "SELECT id, kind, status, attempts, max_attempts, last_error, result_count, payload, updated_at
     FROM crawl_jobs WHERE campaign_id = ?1 ORDER BY updated_at DESC, id DESC LIMIT ?2";
const RECENT_JOBS_BY_STATUS_SQL: &str =
    "SELECT id, kind, status, attempts, max_attempts, last_error, result_count, payload, updated_at
     FROM crawl_jobs WHERE campaign_id = ?1 AND status = ?2 ORDER BY updated_at DESC, id DESC LIMIT ?3";

pub fn list(
    conn: &Connection,
    campaign_id: i64,
    status: Option<&str>,
    limit: u32,
) -> Result<Vec<JobRow>> {
    let limit = limit.min(500);
    let mut stmt = conn.prepare_cached(match status {
        Some(_) => RECENT_JOBS_BY_STATUS_SQL,
        None => RECENT_JOBS_SQL,
    })?;
    let rows = match status {
        Some(status) => stmt.query(params![campaign_id, status, limit])?,
        None => stmt.query(params![campaign_id, limit])?,
    };
    Ok(rows.mapped(map_job_row).collect::<rusqlite::Result<_>>()?)
}

fn map_job_row(r: &Row<'_>) -> rusqlite::Result<JobRow> {
    let payload: String = r.get(7)?;
    let summary = match serde_json::from_str::<JobPayload>(&payload) {
        Ok(JobPayload::Search {
            keyword,
            kind,
            page_index,
            ..
        }) => {
            format!(
                "{} search \"{keyword}\" page {}",
                kind.as_str(),
                page_index + 1
            )
        }
        Ok(JobPayload::ChannelDetails { ids }) => format!("{} channel(s)", ids.len()),
        Ok(JobPayload::VideoDetails { ids }) => format!("{} video(s)", ids.len()),
        Ok(JobPayload::ChannelUploads { channel_id, .. }) => format!("uploads of {channel_id}"),
        Err(_) => "corrupt payload".into(),
    };
    Ok(JobRow {
        id: r.get(0)?,
        kind: r.get(1)?,
        status: r.get(2)?,
        attempts: r.get(3)?,
        max_attempts: r.get(4)?,
        last_error: r.get(5)?,
        result_count: r.get(6)?,
        summary,
        updated_at: r.get(8)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{migrations, query::explain};
    use rusqlite::types::Value;

    #[test]
    fn job_queries_follow_status_changes_after_an_upgrade() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        for (_, _, sql) in migrations::MIGRATIONS.iter().filter(|(v, _, _)| *v <= 9) {
            conn.execute_batch(sql).unwrap();
        }
        conn.execute_batch(
            "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, name TEXT NOT NULL, applied_at INTEGER NOT NULL);
             INSERT INTO schema_migrations VALUES (9, 'analysis_sources', 0);
             INSERT INTO campaigns (id, uuid, name, provider, state, config_json, target_channels, created_at, updated_at)
             VALUES (1, 'a', '[MOCK] a', 'mock', 'PAUSED', '{}', 1, 0, 0),
                    (2, 'b', '[MOCK] b', 'mock', 'PAUSED', '{}', 1, 0, 0);
             INSERT INTO crawl_jobs (id, campaign_id, kind, job_key, payload, status, priority, max_attempts, next_run_at, created_at, updated_at)
             VALUES (1, 1, 'video_details', 'a', '{}', 'running', 1, 2, 0, 0, 10),
                    (2, 1, 'video_details', 'b', '{}', 'failed', 1, 2, 0, 0, 10),
                    (3, 2, 'video_details', 'a', '{}', 'done', 1, 2, 0, 0, 10);",
        )
        .unwrap();

        assert!(migrations::migrate(&mut conn).unwrap().contains(&10));
        assert_eq!(counts(&conn, 1).unwrap().running, 1);
        assert_eq!(counts(&conn, 1).unwrap().failed, 1);
        assert_eq!(list(&conn, 1, None, 1).unwrap()[0].id, 2);
        assert_eq!(list(&conn, 1, Some("running"), 1).unwrap()[0].id, 1);

        let tx = conn.transaction().unwrap();
        reset_running(&tx, None).unwrap();
        retry_failed(&tx, 1).unwrap();
        assert_eq!(counts(&tx, 1).unwrap().pending, 2);
        tx.rollback().unwrap();
        assert_eq!(counts(&conn, 1).unwrap().running, 1);

        complete(&conn, 1, 4).unwrap();
        assert_eq!(counts(&conn, 1).unwrap().done, 1);
        conn.execute("DELETE FROM crawl_jobs WHERE id = 2", [])
            .unwrap();
        assert_eq!(counts(&conn, 1).unwrap().failed, 0);
        conn.execute("DELETE FROM campaigns WHERE id = 1", [])
            .unwrap();
        assert_eq!(counts(&conn, 1).unwrap(), JobCounts::default());
        assert_eq!(counts(&conn, 2).unwrap().done, 1);

        let payload = JobPayload::VideoDetails {
            ids: vec!["aaaaaaaaaaa".into()],
        };
        assert!(enqueue(&conn, 2, &payload, 2, 10).unwrap());
        assert!(!enqueue(&conn, 2, &payload, 2, 10).unwrap());
        let other_payload = JobPayload::VideoDetails {
            ids: vec!["bbbbbbbbbbb".into()],
        };
        assert!(enqueue(&conn, 2, &other_payload, 2, 10).unwrap());
        assert_eq!(counts(&conn, 2).unwrap().pending, 2);
    }

    #[test]
    fn job_queries_seek_without_sorting_the_campaign_history() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrations::migrate(&mut conn).unwrap();
        for (sql, args, lookup) in [
            (
                COUNTS_SQL,
                vec![Value::Integer(1)],
                "SEARCH campaign_job_counts USING PRIMARY KEY",
            ),
            (
                RECENT_JOBS_SQL,
                vec![Value::Integer(1), Value::Integer(20)],
                "idx_crawl_jobs_recent",
            ),
            (
                RECENT_JOBS_BY_STATUS_SQL,
                vec![
                    Value::Integer(1),
                    Value::Text("done".into()),
                    Value::Integer(20),
                ],
                "idx_crawl_jobs_status_recent",
            ),
        ] {
            let plan = explain(&conn, sql, &args).unwrap().join("\n");
            assert!(plan.contains(lookup), "{plan}");
            assert!(!plan.contains("TEMP B-TREE"), "{plan}");
        }
    }
}
