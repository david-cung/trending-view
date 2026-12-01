//! Persists one job outcome atomically: normalized records, campaign links,
//! qualification, follow-up jobs, checkpoint, counters, provider log and job
//! completion all commit in the same transaction. Re-running a job after a
//! crash is therefore harmless (idempotent upserts + unique links).

use rusqlite::Connection;
use ynh_domain::{flags, CampaignConfig, Channel, DataSource, JobPayload, SearchKind, Video};
use ynh_providers::{PlaylistEntry, SearchPage};
use ynh_storage::campaigns::{self, CounterDelta};
use ynh_storage::{jobs, niches, records, Result};

pub(crate) const BATCH: usize = 50;

pub(crate) struct Ctx<'a> {
    pub campaign_id: i64,
    pub config: &'a CampaignConfig,
    pub niche_id: Option<i64>,
    pub source: DataSource,
    pub now: i64,
    pub fresh_after: i64,
    pub max_attempts: u32,
    pub metrics_enabled: bool,
}

pub(crate) enum Outcome {
    SearchVideos {
        keyword: String,
        page_index: u32,
        page: SearchPage<Video>,
    },
    SearchChannels {
        keyword: String,
        page_index: u32,
        page: SearchPage<Channel>,
    },
    Channels {
        requested: Vec<String>,
        items: Vec<Channel>,
    },
    Videos {
        requested: Vec<String>,
        items: Vec<Video>,
    },
    Uploads {
        channel_id: String,
        items: Vec<PlaylistEntry>,
    },
}

impl Outcome {
    pub fn len(&self) -> usize {
        match self {
            Outcome::SearchVideos { page, .. } => page.items.len(),
            Outcome::SearchChannels { page, .. } => page.items.len(),
            Outcome::Channels { items, .. } => items.len(),
            Outcome::Videos { items, .. } => items.len(),
            Outcome::Uploads { items, .. } => items.len(),
        }
    }
}

fn enqueue_batches(
    conn: &Connection,
    ctx: &Ctx<'_>,
    ids: Vec<String>,
    channels: bool,
) -> Result<()> {
    for chunk in ids.chunks(BATCH) {
        let payload = if channels {
            JobPayload::ChannelDetails {
                ids: chunk.to_vec(),
            }
        } else {
            JobPayload::VideoDetails {
                ids: chunk.to_vec(),
            }
        };
        jobs::enqueue(conn, ctx.campaign_id, &payload, ctx.max_attempts, ctx.now)?;
    }
    Ok(())
}

/// Updates the campaign status of a linked channel and keeps the qualified /
/// with-video counters consistent.
fn set_qualification(
    conn: &Connection,
    ctx: &Ctx<'_>,
    channel_id: i64,
    status: &str,
    d: &mut CounterDelta,
) -> Result<()> {
    let Some(prev) = campaigns::channel_status(conn, ctx.campaign_id, channel_id)? else {
        return Ok(());
    };
    if prev == status {
        return Ok(());
    }
    campaigns::set_channel_status(conn, ctx.campaign_id, channel_id, status)?;
    let has_rep = campaigns::has_representative(conn, ctx.campaign_id, channel_id)?;
    if status == "qualified" {
        d.qualified_channels += 1;
        if has_rep {
            d.channels_with_video += 1;
        }
        if let Some(n) = ctx.niche_id {
            niches::assign_channel(conn, channel_id, n, "campaign")?;
        }
    } else if prev == "qualified" {
        d.qualified_channels -= 1;
        if has_rep {
            d.channels_with_video -= 1;
        }
    }
    Ok(())
}

fn offer_rep(
    conn: &Connection,
    ctx: &Ctx<'_>,
    channel_id: i64,
    video_id: i64,
    views: Option<i64>,
    d: &mut CounterDelta,
) -> Result<()> {
    let first =
        campaigns::offer_representative(conn, ctx.campaign_id, channel_id, video_id, views)?;
    if first
        && campaigns::channel_status(conn, ctx.campaign_id, channel_id)?.as_deref()
            == Some("qualified")
    {
        d.channels_with_video += 1;
    }
    Ok(())
}

/// Evaluates a channel that already has fresh details in the database.
fn qualify_cached_channel(
    conn: &Connection,
    ctx: &Ctx<'_>,
    channel_id: i64,
    d: &mut CounterDelta,
) -> Result<()> {
    if let Some(ch) = records::load_channel(conn, channel_id)? {
        let status = if ctx.config.channel_matches(&ch) {
            "qualified"
        } else {
            "filtered"
        };
        set_qualification(conn, ctx, channel_id, status, d)?;
        if status == "qualified" {
            maybe_enqueue_uploads(conn, ctx, channel_id, &ch)?;
        }
    }
    Ok(())
}

fn evaluate_cached_video(
    conn: &Connection,
    ctx: &Ctx<'_>,
    video_id: i64,
    d: &mut CounterDelta,
) -> Result<()> {
    if let Some(v) = records::load_video(conn, video_id)? {
        let matches = ctx.config.video_matches(&v);
        campaigns::set_video_match(conn, ctx.campaign_id, video_id, matches)?;
        if matches {
            if let Some((cid, _)) = records::channel_freshness(conn, &v.channel_youtube_id, 0)? {
                offer_rep(conn, ctx, cid, video_id, v.view_count, d)?;
            }
        }
    }
    Ok(())
}

/// Channels found via channel search have no linked video; fetch a few uploads
/// so the campaign can show a representative video.
fn maybe_enqueue_uploads(
    conn: &Connection,
    ctx: &Ctx<'_>,
    channel_id: i64,
    ch: &Channel,
) -> Result<()> {
    if ctx.config.uploads_per_channel == 0
        || campaigns::has_representative(conn, ctx.campaign_id, channel_id)?
    {
        return Ok(());
    }
    let has_linked_video: bool = conn
        .prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM campaign_videos cv JOIN videos v ON v.id = cv.video_id
             WHERE cv.campaign_id = ?1 AND v.channel_id = ?2)",
        )?
        .query_row([ctx.campaign_id, channel_id], |r| r.get(0))?;
    if has_linked_video {
        return Ok(());
    }
    if let Some(playlist) = ch
        .uploads_playlist_id
        .clone()
        .or_else(|| ynh_domain::uploads_playlist_for(&ch.youtube_id))
    {
        jobs::enqueue(
            conn,
            ctx.campaign_id,
            &JobPayload::ChannelUploads {
                channel_id: ch.youtube_id.clone(),
                playlist_id: playlist,
            },
            ctx.max_attempts,
            ctx.now,
        )?;
    }
    Ok(())
}

/// Links a channel to the campaign and decides whether details must be fetched.
fn link_channel(
    conn: &Connection,
    ctx: &Ctx<'_>,
    youtube_id: &str,
    channel_id: i64,
    keyword: Option<&str>,
    need_details: &mut Vec<String>,
    d: &mut CounterDelta,
) -> Result<()> {
    if !campaigns::link_channel(conn, ctx.campaign_id, channel_id, keyword, ctx.now)? {
        return Ok(());
    }
    d.discovered_channels += 1;
    let fresh =
        records::channel_freshness(conn, youtube_id, ctx.fresh_after)?.is_some_and(|(_, f)| f);
    if fresh {
        qualify_cached_channel(conn, ctx, channel_id, d)?;
    } else if !need_details.iter().any(|x| x == youtube_id) {
        need_details.push(youtube_id.to_string());
    }
    Ok(())
}

fn next_page(
    conn: &Connection,
    ctx: &Ctx<'_>,
    keyword: &str,
    kind: SearchKind,
    page_index: u32,
    token: Option<&String>,
) -> Result<()> {
    campaigns::upsert_checkpoint(
        conn,
        ctx.campaign_id,
        keyword,
        kind.as_str(),
        token.map(String::as_str),
    )?;
    let Some(token) = token else { return Ok(()) };
    if page_index + 1 >= ctx.config.max_pages_per_keyword {
        return Ok(());
    }
    let qualified: i64 = conn
        .prepare_cached("SELECT qualified_channels FROM campaigns WHERE id = ?1")?
        .query_row([ctx.campaign_id], |r| r.get(0))?;
    if qualified >= i64::from(ctx.config.target_channels) {
        return Ok(());
    }
    jobs::enqueue(
        conn,
        ctx.campaign_id,
        &JobPayload::Search {
            keyword: keyword.to_string(),
            kind,
            page_token: Some(token.clone()),
            page_index: page_index + 1,
        },
        ctx.max_attempts,
        ctx.now,
    )?;
    Ok(())
}

pub(crate) fn persist(conn: &Connection, ctx: &Ctx<'_>, outcome: &Outcome) -> Result<CounterDelta> {
    let mut d = CounterDelta::default();
    match outcome {
        Outcome::SearchVideos {
            keyword,
            page_index,
            page,
        } => {
            let mut need_channels = Vec::new();
            let mut need_videos = Vec::new();
            for v in &page.items {
                let up = records::upsert_video(conn, v, ctx.now)?;
                if campaigns::link_video(conn, ctx.campaign_id, up.id, Some(keyword), ctx.now)? {
                    d.discovered_videos += 1;
                    let fresh = records::video_freshness(conn, &v.youtube_id, ctx.fresh_after)?
                        .is_some_and(|(_, f)| f);
                    if fresh {
                        evaluate_cached_video(conn, ctx, up.id, &mut d)?;
                    } else {
                        need_videos.push(v.youtube_id.clone());
                    }
                }
                if let Some((cid, _)) = records::channel_freshness(conn, &v.channel_youtube_id, 0)?
                {
                    link_channel(
                        conn,
                        ctx,
                        &v.channel_youtube_id,
                        cid,
                        Some(keyword),
                        &mut need_channels,
                        &mut d,
                    )?;
                }
            }
            enqueue_batches(conn, ctx, need_channels, true)?;
            enqueue_batches(conn, ctx, need_videos, false)?;
            next_page(
                conn,
                ctx,
                keyword,
                SearchKind::Video,
                *page_index,
                page.next_page_token.as_ref(),
            )?;
        }
        Outcome::SearchChannels {
            keyword,
            page_index,
            page,
        } => {
            let mut need_channels = Vec::new();
            for ch in &page.items {
                let up = records::upsert_channel(conn, ch, ctx.now)?;
                link_channel(
                    conn,
                    ctx,
                    &ch.youtube_id,
                    up.id,
                    Some(keyword),
                    &mut need_channels,
                    &mut d,
                )?;
            }
            enqueue_batches(conn, ctx, need_channels, true)?;
            next_page(
                conn,
                ctx,
                keyword,
                SearchKind::Channel,
                *page_index,
                page.next_page_token.as_ref(),
            )?;
        }
        Outcome::Channels { requested, items } => {
            for ch in items {
                let up = records::upsert_channel(conn, ch, ctx.now)?;
                if ctx.metrics_enabled {
                    records::record_channel_metrics(conn, up.id, ch, ctx.now)?;
                }
                let status = if ctx.config.channel_matches(ch) {
                    "qualified"
                } else {
                    "filtered"
                };
                set_qualification(conn, ctx, up.id, status, &mut d)?;
                if status == "qualified" {
                    maybe_enqueue_uploads(conn, ctx, up.id, ch)?;
                }
            }
            for missing in requested
                .iter()
                .filter(|id| !items.iter().any(|c| &c.youtube_id == *id))
            {
                if let Some((cid, _)) = records::channel_freshness(conn, missing, 0)? {
                    conn.prepare_cached("UPDATE channels SET flags = flags | ?2 WHERE id = ?1")?
                        .execute([cid, i64::from(flags::UNAVAILABLE)])?;
                    set_qualification(conn, ctx, cid, "unavailable", &mut d)?;
                }
            }
        }
        Outcome::Videos { requested, items } => {
            for v in items {
                let up = records::upsert_video(conn, v, ctx.now)?;
                if ctx.metrics_enabled {
                    records::record_video_metrics(conn, up.id, v, ctx.now)?;
                }
                let matches = ctx.config.video_matches(v);
                campaigns::set_video_match(conn, ctx.campaign_id, up.id, matches)?;
                if matches {
                    if let Some((cid, _)) =
                        records::channel_freshness(conn, &v.channel_youtube_id, 0)?
                    {
                        offer_rep(conn, ctx, cid, up.id, v.view_count, &mut d)?;
                    }
                }
            }
            for missing in requested
                .iter()
                .filter(|id| !items.iter().any(|v| &v.youtube_id == *id))
            {
                conn.prepare_cached("UPDATE videos SET flags = flags | ?2 WHERE youtube_id = ?1")?
                    .execute(rusqlite::params![missing, flags::UNAVAILABLE])?;
            }
        }
        Outcome::Uploads { channel_id, items } => {
            let mut need_videos = Vec::new();
            for e in items {
                let stub = Video {
                    youtube_id: e.video_id.clone(),
                    channel_youtube_id: channel_id.clone(),
                    channel_title: None,
                    title: e.title.clone().unwrap_or_default(),
                    description: None,
                    thumbnail_url: e.thumbnail_url.clone(),
                    duration_seconds: None,
                    view_count: None,
                    like_count: None,
                    comment_count: None,
                    published_at: e.published_at,
                    content_type: ynh_domain::ContentType::Unknown,
                    default_language: None,
                    default_audio_language: None,
                    category_id: None,
                    flags: 0,
                    source: ctx.source,
                };
                let up = records::upsert_video(conn, &stub, ctx.now)?;
                if campaigns::link_video(conn, ctx.campaign_id, up.id, None, ctx.now)? {
                    d.discovered_videos += 1;
                    let fresh = records::video_freshness(conn, &e.video_id, ctx.fresh_after)?
                        .is_some_and(|(_, f)| f);
                    if fresh {
                        evaluate_cached_video(conn, ctx, up.id, &mut d)?;
                    } else {
                        need_videos.push(e.video_id.clone());
                    }
                }
            }
            enqueue_batches(conn, ctx, need_videos, false)?;
        }
    }
    Ok(d)
}
