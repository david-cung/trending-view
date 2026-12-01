use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;
use ynh_domain::keywords::ExpandedKeyword;
use ynh_domain::time::now_ts;
use ynh_domain::{CampaignConfig, CampaignState};

use crate::{Result, StorageError};

#[derive(Debug, Clone, Serialize)]
pub struct CampaignRow {
    pub id: i64,
    pub uuid: String,
    pub name: String,
    pub provider: String,
    pub state: CampaignState,
    pub config: CampaignConfig,
    pub niche_slug: Option<String>,
    pub target_channels: i64,
    pub discovered_channels: i64,
    pub qualified_channels: i64,
    pub channels_with_video: i64,
    pub discovered_videos: i64,
    pub requests_ok: i64,
    pub requests_failed: i64,
    pub quota_units_used: i64,
    pub runtime_secs: i64,
    pub last_error: Option<String>,
    pub finish_reason: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
}

const SELECT: &str = "SELECT c.id, c.uuid, c.name, c.provider, c.state, c.config_json, n.slug,
    c.target_channels, c.discovered_channels, c.qualified_channels, c.channels_with_video,
    c.discovered_videos, c.requests_ok, c.requests_failed, c.quota_units_used, c.runtime_secs,
    c.last_error, c.finish_reason, c.created_at, c.updated_at, c.started_at, c.finished_at
    FROM campaigns c LEFT JOIN niches n ON n.id = c.niche_id";

fn conversion_error(
    col: usize,
    e: impl std::error::Error + Send + Sync + 'static,
) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(col, rusqlite::types::Type::Text, Box::new(e))
}

fn map_row(r: &Row<'_>) -> rusqlite::Result<CampaignRow> {
    let state: String = r.get(4)?;
    let config: String = r.get(5)?;
    Ok(CampaignRow {
        id: r.get(0)?,
        uuid: r.get(1)?,
        name: r.get(2)?,
        provider: r.get(3)?,
        // A corrupt row is an error, never a silent default: resuming with a
        // default config would spend quota on searches the user never asked for.
        state: CampaignState::parse(&state).ok_or_else(|| {
            conversion_error(
                4,
                StorageError::Invalid(format!("unknown campaign state {state}")),
            )
        })?,
        config: serde_json::from_str(&config).map_err(|e| conversion_error(5, e))?,
        niche_slug: r.get(6)?,
        target_channels: r.get(7)?,
        discovered_channels: r.get(8)?,
        qualified_channels: r.get(9)?,
        channels_with_video: r.get(10)?,
        discovered_videos: r.get(11)?,
        requests_ok: r.get(12)?,
        requests_failed: r.get(13)?,
        quota_units_used: r.get(14)?,
        runtime_secs: r.get(15)?,
        last_error: r.get(16)?,
        finish_reason: r.get(17)?,
        created_at: r.get(18)?,
        updated_at: r.get(19)?,
        started_at: r.get(20)?,
        finished_at: r.get(21)?,
    })
}

pub fn insert(
    conn: &Connection,
    uuid: &str,
    config: &CampaignConfig,
    provider: &str,
    keywords: &[ExpandedKeyword],
) -> Result<i64> {
    let niche_id: Option<i64> = match &config.niche_slug {
        Some(slug) => Some(
            crate::niches::niche_id(conn, slug)?
                .ok_or_else(|| StorageError::Invalid(format!("unknown niche {slug}")))?,
        ),
        None => None,
    };
    let now = now_ts();
    conn.execute(
        "INSERT INTO campaigns (uuid, name, provider, state, config_json, niche_id, target_channels, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
        params![
            uuid,
            config.name,
            provider,
            CampaignState::Created.as_str(),
            serde_json::to_string(config)?,
            niche_id,
            config.target_channels,
            now
        ],
    )?;
    let id = conn.last_insert_rowid();
    let mut stmt = conn.prepare_cached(
        "INSERT OR IGNORE INTO campaign_keywords (campaign_id, keyword, source) VALUES (?1, ?2, ?3)",
    )?;
    for k in keywords {
        stmt.execute(params![id, k.keyword, k.source.as_str()])?;
    }
    Ok(id)
}

pub fn get(conn: &Connection, id: i64) -> Result<CampaignRow> {
    conn.prepare_cached(&format!("{SELECT} WHERE c.id = ?1"))?
        .query_row([id], map_row)
        .optional()?
        .ok_or_else(|| StorageError::NotFound(format!("campaign {id}")))
}

pub fn qualified_channels(conn: &Connection, id: i64) -> Result<i64> {
    conn.prepare_cached("SELECT qualified_channels FROM campaigns WHERE id = ?1")?
        .query_row([id], |r| r.get(0))
        .optional()?
        .ok_or_else(|| StorageError::NotFound(format!("campaign {id}")))
}

pub fn list(conn: &Connection, limit: u32) -> Result<Vec<CampaignRow>> {
    let mut stmt = conn.prepare_cached(&format!("{SELECT} ORDER BY c.id DESC LIMIT ?1"))?;
    let rows = stmt.query_map([limit.min(1000)], map_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn ids_in_states(
    conn: &Connection,
    states: &[CampaignState],
) -> Result<Vec<(i64, CampaignState)>> {
    let mut out = Vec::new();
    let mut stmt = conn.prepare_cached("SELECT id FROM campaigns WHERE state = ?1 ORDER BY id")?;
    for s in states {
        for id in stmt.query_map([s.as_str()], |r| r.get::<_, i64>(0))? {
            out.push((id?, *s));
        }
    }
    Ok(out)
}

pub fn state(conn: &Connection, id: i64) -> Result<CampaignState> {
    let s: String = conn
        .prepare_cached("SELECT state FROM campaigns WHERE id = ?1")?
        .query_row([id], |r| r.get(0))
        .optional()?
        .ok_or_else(|| StorageError::NotFound(format!("campaign {id}")))?;
    CampaignState::parse(&s).ok_or_else(|| StorageError::Invalid(format!("bad state {s}")))
}

/// Validated state transition. Returns the previous state.
pub fn transition(
    conn: &Connection,
    id: i64,
    to: CampaignState,
    last_error: Option<&str>,
    finish_reason: Option<&str>,
) -> Result<CampaignState> {
    let from = state(conn, id)?;
    ynh_domain::check_transition(from, to).map_err(|e| StorageError::Invalid(e.to_string()))?;
    let now = now_ts();
    let terminal = matches!(
        to,
        CampaignState::Completed | CampaignState::Stopped | CampaignState::Failed
    );
    conn.prepare_cached(
        "UPDATE campaigns SET state = ?2, updated_at = ?3,
            last_error = CASE WHEN ?4 IS NOT NULL THEN ?4 WHEN ?2 IN ('QUEUED', 'RUNNING') THEN NULL ELSE last_error END,
            finish_reason = COALESCE(?5, CASE WHEN ?2 IN ('QUEUED', 'RUNNING') THEN NULL ELSE finish_reason END),
            started_at = CASE WHEN ?2 = 'RUNNING' AND started_at IS NULL THEN ?3 ELSE started_at END,
            finished_at = CASE WHEN ?6 THEN ?3 WHEN ?2 IN ('QUEUED', 'RUNNING') THEN NULL ELSE finished_at END
         WHERE id = ?1",
    )?
    .execute(params![id, to.as_str(), now, last_error, finish_reason, terminal])?;
    Ok(from)
}

#[derive(Debug, Default, Clone, Copy)]
pub struct CounterDelta {
    pub discovered_channels: i64,
    pub qualified_channels: i64,
    pub channels_with_video: i64,
    pub discovered_videos: i64,
    pub requests_ok: i64,
    pub requests_failed: i64,
    pub quota_units: i64,
}

pub fn add_counters(conn: &Connection, id: i64, d: &CounterDelta) -> Result<()> {
    conn.prepare_cached(
        "UPDATE campaigns SET
            discovered_channels = discovered_channels + ?2,
            qualified_channels = qualified_channels + ?3,
            channels_with_video = channels_with_video + ?4,
            discovered_videos = discovered_videos + ?5,
            requests_ok = requests_ok + ?6,
            requests_failed = requests_failed + ?7,
            quota_units_used = quota_units_used + ?8,
            updated_at = ?9
         WHERE id = ?1",
    )?
    .execute(params![
        id,
        d.discovered_channels,
        d.qualified_channels,
        d.channels_with_video,
        d.discovered_videos,
        d.requests_ok,
        d.requests_failed,
        d.quota_units,
        now_ts()
    ])?;
    Ok(())
}

pub fn add_runtime(conn: &Connection, id: i64, secs: i64) -> Result<()> {
    conn.prepare_cached("UPDATE campaigns SET runtime_secs = runtime_secs + ?2 WHERE id = ?1")?
        .execute(params![id, secs.max(0)])?;
    Ok(())
}

pub fn delete(conn: &Connection, id: i64) -> Result<()> {
    let st = state(conn, id)?;
    if st.is_active() {
        return Err(StorageError::Invalid(
            "stop the campaign before deleting it".into(),
        ));
    }
    conn.execute("DELETE FROM campaigns WHERE id = ?1", [id])?;
    Ok(())
}

pub fn keywords(conn: &Connection, id: i64) -> Result<Vec<(String, String)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT keyword, source FROM campaign_keywords WHERE campaign_id = ?1 ORDER BY id",
    )?;
    let rows = stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Links a channel to a campaign. Returns true only for a *new* link, which is
/// what campaign "discovered" counters are based on.
pub fn link_channel(
    conn: &Connection,
    campaign_id: i64,
    channel_id: i64,
    via: Option<&str>,
    now: i64,
) -> Result<bool> {
    Ok(conn
        .prepare_cached(
            "INSERT OR IGNORE INTO campaign_channels (campaign_id, channel_id, discovered_via, discovered_at)
             VALUES (?1, ?2, ?3, ?4)",
        )?
        .execute(params![campaign_id, channel_id, via, now])?
        == 1)
}

pub fn link_video(
    conn: &Connection,
    campaign_id: i64,
    video_id: i64,
    keyword: Option<&str>,
    now: i64,
) -> Result<bool> {
    Ok(conn
        .prepare_cached(
            "INSERT OR IGNORE INTO campaign_videos (campaign_id, video_id, keyword, discovered_at)
             VALUES (?1, ?2, ?3, ?4)",
        )?
        .execute(params![campaign_id, video_id, keyword, now])?
        == 1)
}

pub fn channel_status(
    conn: &Connection,
    campaign_id: i64,
    channel_id: i64,
) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached(
            "SELECT status FROM campaign_channels WHERE campaign_id = ?1 AND channel_id = ?2",
        )?
        .query_row(params![campaign_id, channel_id], |r| r.get(0))
        .optional()?)
}

pub fn set_channel_status(
    conn: &Connection,
    campaign_id: i64,
    channel_id: i64,
    status: &str,
) -> Result<()> {
    conn.prepare_cached(
        "UPDATE campaign_channels SET status = ?3 WHERE campaign_id = ?1 AND channel_id = ?2",
    )?
    .execute(params![campaign_id, channel_id, status])?;
    Ok(())
}

pub fn set_video_match(
    conn: &Connection,
    campaign_id: i64,
    video_id: i64,
    matches: bool,
) -> Result<()> {
    conn.prepare_cached(
        "UPDATE campaign_videos SET matches_filters = ?3 WHERE campaign_id = ?1 AND video_id = ?2",
    )?
    .execute(params![campaign_id, video_id, matches])?;
    Ok(())
}

/// Sets the representative video if it has more views than the current one.
/// Returns true if the channel had no representative video before.
pub fn offer_representative(
    conn: &Connection,
    campaign_id: i64,
    channel_id: i64,
    video_id: i64,
    views: Option<i64>,
) -> Result<bool> {
    let current: Option<Option<i64>> = conn
        .prepare_cached(
            "SELECT representative_video_id FROM campaign_channels WHERE campaign_id = ?1 AND channel_id = ?2",
        )?
        .query_row(params![campaign_id, channel_id], |r| r.get(0))
        .optional()?;
    let Some(current) = current else {
        return Ok(false);
    };
    conn.prepare_cached(
        "UPDATE campaign_channels SET representative_video_id = ?3, representative_views = ?4
         WHERE campaign_id = ?1 AND channel_id = ?2
           AND (representative_video_id IS NULL OR representative_video_id = ?3
                OR COALESCE(representative_views, -1) < COALESCE(?4, -1))",
    )?
    .execute(params![campaign_id, channel_id, video_id, views])?;
    Ok(current.is_none())
}

pub fn has_representative(conn: &Connection, campaign_id: i64, channel_id: i64) -> Result<bool> {
    Ok(conn
        .prepare_cached(
            "SELECT representative_video_id IS NOT NULL FROM campaign_channels WHERE campaign_id = ?1 AND channel_id = ?2",
        )?
        .query_row(params![campaign_id, channel_id], |r| r.get(0))
        .optional()?
        .unwrap_or(false))
}

pub fn upsert_checkpoint(
    conn: &Connection,
    campaign_id: i64,
    keyword: &str,
    kind: &str,
    next_page_token: Option<&str>,
) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO crawl_checkpoints (campaign_id, keyword, search_kind, next_page_token, pages_fetched, exhausted, updated_at)
         VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6)
         ON CONFLICT(campaign_id, keyword, search_kind) DO UPDATE SET
            next_page_token = excluded.next_page_token,
            pages_fetched = pages_fetched + 1,
            exhausted = excluded.exhausted,
            updated_at = excluded.updated_at",
    )?
    .execute(params![
        campaign_id,
        keyword,
        kind,
        next_page_token,
        next_page_token.is_none(),
        now_ts()
    ])?;
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct CheckpointRow {
    pub keyword: String,
    pub search_kind: String,
    pub pages_fetched: i64,
    pub exhausted: bool,
    pub has_next_page: bool,
    pub updated_at: i64,
}

pub fn checkpoints(conn: &Connection, campaign_id: i64) -> Result<Vec<CheckpointRow>> {
    let mut stmt = conn.prepare_cached(
        "SELECT keyword, search_kind, pages_fetched, exhausted, next_page_token IS NOT NULL, updated_at
         FROM crawl_checkpoints WHERE campaign_id = ?1 ORDER BY keyword",
    )?;
    let rows = stmt.query_map([campaign_id], |r| {
        Ok(CheckpointRow {
            keyword: r.get(0)?,
            search_kind: r.get(1)?,
            pages_fetched: r.get(2)?,
            exhausted: r.get(3)?,
            has_next_page: r.get(4)?,
            updated_at: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
