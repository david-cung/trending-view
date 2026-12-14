//! Idempotent upserts for channels, videos and metric observations.
//!
//! Uniqueness constraints (`youtube_id UNIQUE`) are the single source of truth for
//! deduplication; no in-memory ID sets are kept.

use rusqlite::{params, Connection, OptionalExtension};
use ynh_domain::{Channel, DataSource, Video};

use crate::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Upserted {
    pub id: i64,
    pub inserted: bool,
}

/// Inserts or updates a channel.
///
/// Full records (details fetched) overwrite statistics. Stubs (from search
/// snippets) only create the row if missing and never erase known data.
pub fn upsert_channel(conn: &Connection, ch: &Channel, now: i64) -> Result<Upserted> {
    let refreshed = ch.has_details().then_some(now);
    let inserted = conn
        .prepare_cached(
            "INSERT INTO channels (youtube_id, title, handle, description, avatar_url, subscriber_count,
                view_count, video_count, declared_country, default_language, uploads_playlist_id,
                published_at, first_discovered_at, last_refreshed_at, source, flags)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
             ON CONFLICT(youtube_id) DO NOTHING",
        )?
        .execute(params![
            ch.youtube_id,
            ch.title,
            ch.handle,
            ch.description,
            ch.avatar_url,
            ch.subscriber_count,
            ch.view_count,
            ch.video_count,
            ch.country,
            ch.default_language,
            ch.uploads_playlist_id,
            ch.published_at,
            now,
            refreshed,
            ch.source.as_str(),
            ch.flags,
        ])?
        == 1;
    if inserted {
        return Ok(Upserted {
            id: conn.last_insert_rowid(),
            inserted: true,
        });
    }
    let id: i64 = if ch.has_details() {
        conn.prepare_cached(
            "UPDATE channels SET title = ?2, handle = ?3, description = ?4,
                avatar_url = COALESCE(?5, CASE WHEN source = ?14 THEN avatar_url END), subscriber_count = ?6, view_count = ?7,
                video_count = ?8, declared_country = ?9, default_language = ?10,
                uploads_playlist_id = COALESCE(?11, CASE WHEN source = ?14 THEN uploads_playlist_id END),
                published_at = COALESCE(?12, CASE WHEN source = ?14 THEN published_at END), last_refreshed_at = ?13,
                source = ?14, flags = ?15
             WHERE youtube_id = ?1 RETURNING id",
        )?
        .query_row(
            params![
                ch.youtube_id,
                ch.title,
                ch.handle,
                ch.description,
                ch.avatar_url,
                ch.subscriber_count,
                ch.view_count,
                ch.video_count,
                ch.country,
                ch.default_language,
                ch.uploads_playlist_id,
                ch.published_at,
                now,
                ch.source.as_str(),
                ch.flags,
            ],
            |r| r.get(0),
        )?
    } else {
        conn.prepare_cached(
            "UPDATE channels SET avatar_url = COALESCE(avatar_url, CASE WHEN source = ?4 THEN ?2 END),
                published_at = COALESCE(published_at, CASE WHEN source = ?4 THEN ?3 END)
             WHERE youtube_id = ?1 RETURNING id",
        )?
        .query_row(
            params![ch.youtube_id, ch.avatar_url, ch.published_at, ch.source.as_str()],
            |r| r.get(0),
        )?
    };
    Ok(Upserted {
        id,
        inserted: false,
    })
}

/// Inserts or updates a video, creating a channel stub when the channel is unknown.
pub fn upsert_video(conn: &Connection, v: &Video, now: i64) -> Result<Upserted> {
    let channel_id = channel_id_or_stub(conn, v, now)?;
    let refreshed = v.has_details().then_some(now);
    let inserted = conn
        .prepare_cached(
            "INSERT INTO videos (youtube_id, channel_id, title, description, thumbnail_url,
                duration_seconds, view_count, like_count, comment_count, published_at,
                first_discovered_at, last_refreshed_at, content_type, default_language,
                default_audio_language, category_id, source, flags)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)
             ON CONFLICT(youtube_id) DO NOTHING",
        )?
        .execute(params![
            v.youtube_id,
            channel_id,
            v.title,
            v.description,
            v.thumbnail_url,
            v.duration_seconds,
            v.view_count,
            v.like_count,
            v.comment_count,
            v.published_at,
            now,
            refreshed,
            v.content_type.as_str(),
            v.default_language,
            v.default_audio_language,
            v.category_id,
            v.source.as_str(),
            v.flags,
        ])?
        == 1;
    let id = if inserted {
        conn.last_insert_rowid()
    } else if v.has_details() {
        conn.prepare_cached(
            "UPDATE videos SET channel_id = ?2, title = ?3, description = ?4,
                thumbnail_url = COALESCE(?5, CASE WHEN source = ?16 THEN thumbnail_url END), duration_seconds = ?6,
                view_count = ?7, like_count = ?8, comment_count = ?9,
                published_at = COALESCE(?10, CASE WHEN source = ?16 THEN published_at END), last_refreshed_at = ?11,
                content_type = ?12, default_language = ?13, default_audio_language = ?14,
                category_id = ?15, source = ?16, flags = ?17
             WHERE youtube_id = ?1 RETURNING id",
        )?
        .query_row(
            params![
                v.youtube_id,
                channel_id,
                v.title,
                v.description,
                v.thumbnail_url,
                v.duration_seconds,
                v.view_count,
                v.like_count,
                v.comment_count,
                v.published_at,
                now,
                v.content_type.as_str(),
                v.default_language,
                v.default_audio_language,
                v.category_id,
                v.source.as_str(),
                v.flags,
            ],
            |r| r.get(0),
        )?
    } else {
        conn.prepare_cached(
            "UPDATE videos SET thumbnail_url = COALESCE(thumbnail_url, CASE WHEN source = ?3 THEN ?2 END) WHERE youtube_id = ?1 RETURNING id",
        )?
        .query_row(params![v.youtube_id, v.thumbnail_url, v.source.as_str()], |r| r.get(0))?
    };
    if v.has_details() {
        if let Some(views) = v.view_count {
            conn.prepare_cached(
                "UPDATE channels SET top_video_id = ?1, top_video_views = ?2
                 WHERE id = ?3 AND (top_video_id IS NULL OR top_video_id = ?1 OR COALESCE(top_video_views, -1) < ?2)",
            )?
            .execute(params![id, views, channel_id])?;
        }
    }
    Ok(Upserted { id, inserted })
}

fn channel_id_or_stub(conn: &Connection, v: &Video, now: i64) -> Result<i64> {
    let existing: Option<i64> = conn
        .prepare_cached("SELECT id FROM channels WHERE youtube_id = ?1")?
        .query_row([&v.channel_youtube_id], |r| r.get(0))
        .optional()?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let stub = Channel::stub(
        v.channel_youtube_id.clone(),
        v.channel_title.clone().unwrap_or_default(),
        v.source,
    );
    Ok(upsert_channel(conn, &stub, now)?.id)
}

pub fn record_channel_metrics(
    conn: &Connection,
    channel_id: i64,
    ch: &Channel,
    now: i64,
) -> Result<()> {
    if ch.source == DataSource::YoutubeDataApi
        || (ch.subscriber_count.is_none() && ch.view_count.is_none() && ch.video_count.is_none())
    {
        return Ok(());
    }
    conn.prepare_cached(
        "INSERT OR REPLACE INTO channel_metrics (channel_id, observed_at, subscriber_count, view_count, video_count)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?
    .execute(params![channel_id, now, ch.subscriber_count, ch.view_count, ch.video_count])?;
    Ok(())
}

pub fn record_video_metrics(conn: &Connection, video_id: i64, v: &Video, now: i64) -> Result<()> {
    if v.source == DataSource::YoutubeDataApi
        || (v.view_count.is_none() && v.like_count.is_none() && v.comment_count.is_none())
    {
        return Ok(());
    }
    conn.prepare_cached(
        "INSERT OR REPLACE INTO video_metrics (video_id, observed_at, view_count, like_count, comment_count)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    )?
    .execute(params![video_id, now, v.view_count, v.like_count, v.comment_count])?;
    Ok(())
}

/// Channel internal id + whether fresh details exist (refreshed after `fresh_after`).
pub fn channel_freshness(
    conn: &Connection,
    youtube_id: &str,
    fresh_after: i64,
) -> Result<Option<(i64, bool)>> {
    Ok(conn
        .prepare_cached(
            "SELECT id, COALESCE(last_refreshed_at, 0) >= ?2 FROM channels WHERE youtube_id = ?1",
        )?
        .query_row(params![youtube_id, fresh_after], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?)
}

pub fn video_freshness(
    conn: &Connection,
    youtube_id: &str,
    fresh_after: i64,
) -> Result<Option<(i64, bool)>> {
    Ok(conn
        .prepare_cached(
            "SELECT id, COALESCE(last_refreshed_at, 0) >= ?2 FROM videos WHERE youtube_id = ?1",
        )?
        .query_row(params![youtube_id, fresh_after], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?)
}

/// Loads a stored channel as a domain object (used to evaluate campaign filters
/// against cached details).
pub fn load_channel(conn: &Connection, id: i64) -> Result<Option<Channel>> {
    Ok(conn
        .prepare_cached(
            "SELECT youtube_id, title, handle, description, avatar_url, subscriber_count, view_count,
                video_count, declared_country, default_language, uploads_playlist_id, published_at,
                flags, source
             FROM channels WHERE id = ?1",
        )?
        .query_row([id], |r| {
            Ok(Channel {
                youtube_id: r.get(0)?,
                title: r.get(1)?,
                handle: r.get(2)?,
                description: r.get(3)?,
                avatar_url: r.get(4)?,
                subscriber_count: r.get(5)?,
                view_count: r.get(6)?,
                video_count: r.get(7)?,
                country: r.get(8)?,
                default_language: r.get(9)?,
                uploads_playlist_id: r.get(10)?,
                published_at: r.get(11)?,
                flags: r.get(12)?,
                source: ynh_domain::DataSource::parse(&r.get::<_, String>(13)?)
                    .unwrap_or(ynh_domain::DataSource::Mock),
            })
        })
        .optional()?)
}

pub fn load_video(conn: &Connection, id: i64) -> Result<Option<Video>> {
    Ok(conn
        .prepare_cached(
            "SELECT v.youtube_id, c.youtube_id, c.title, v.title, v.description, v.thumbnail_url,
                v.duration_seconds, v.view_count, v.like_count, v.comment_count, v.published_at,
                v.content_type, v.default_language, v.default_audio_language, v.category_id,
                v.flags, v.source
             FROM videos v JOIN channels c ON c.id = v.channel_id WHERE v.id = ?1",
        )?
        .query_row([id], |r| {
            Ok(Video {
                youtube_id: r.get(0)?,
                channel_youtube_id: r.get(1)?,
                channel_title: r.get(2)?,
                title: r.get(3)?,
                description: r.get(4)?,
                thumbnail_url: r.get(5)?,
                duration_seconds: r.get(6)?,
                view_count: r.get(7)?,
                like_count: r.get(8)?,
                comment_count: r.get(9)?,
                published_at: r.get(10)?,
                content_type: ynh_domain::ContentType::parse(&r.get::<_, String>(11)?),
                default_language: r.get(12)?,
                default_audio_language: r.get(13)?,
                category_id: r.get(14)?,
                flags: r.get(15)?,
                source: ynh_domain::DataSource::parse(&r.get::<_, String>(16)?)
                    .unwrap_or(ynh_domain::DataSource::Mock),
            })
        })
        .optional()?)
}

pub fn set_channel_flag(conn: &Connection, id: i64, column: FlagColumn, value: bool) -> Result<()> {
    let sql = match column {
        FlagColumn::Pinned => "UPDATE channels SET pinned = ?2 WHERE id = ?1",
        FlagColumn::Hidden => "UPDATE channels SET hidden = ?2 WHERE id = ?1",
    };
    conn.execute(sql, params![id, value])?;
    Ok(())
}

pub fn set_video_flag(conn: &Connection, id: i64, column: FlagColumn, value: bool) -> Result<()> {
    let sql = match column {
        FlagColumn::Pinned => "UPDATE videos SET pinned = ?2 WHERE id = ?1",
        FlagColumn::Hidden => "UPDATE videos SET hidden = ?2 WHERE id = ?1",
    };
    conn.execute(sql, params![id, value])?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlagColumn {
    Pinned,
    Hidden,
}
