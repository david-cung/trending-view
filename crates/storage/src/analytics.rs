//! Analytics over the locally collected sample, using SQL plus plain Rust.
//!
//! Every metric here describes *the data stored locally* — a sampled discovery
//! set, not a census of YouTube. Formulas and limitations are documented in
//! `docs/analytics.md`. None of these scores predict future performance.

use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, Connection};
use serde::{Deserialize, Serialize};

use crate::query::{
    query_channels, query_videos, ChannelQuery, ChannelSort, VideoQuery, VideoRow, VideoSort,
};
use crate::Result;

/// views / subscribers. `None` when either is unknown or subscribers is zero.
pub fn ratio(views: Option<i64>, subs: Option<i64>) -> Option<f64> {
    match (views, subs) {
        (Some(v), Some(s)) if s > 0 => Some(v as f64 / s as f64),
        _ => None,
    }
}

/// (likes + comments) / views. `None` if any input is unknown or views is zero.
pub fn engagement_rate(
    views: Option<i64>,
    likes: Option<i64>,
    comments: Option<i64>,
) -> Option<f64> {
    match (views, likes, comments) {
        (Some(v), Some(l), Some(c)) if v > 0 => Some((l + c) as f64 / v as f64),
        _ => None,
    }
}

/// Lifetime average views per hour since publication. This is NOT current
/// velocity; see [`observed_velocity`].
pub fn lifetime_views_per_hour(
    views: Option<i64>,
    published_at: Option<i64>,
    now: i64,
) -> Option<f64> {
    match (views, published_at) {
        (Some(v), Some(p)) if now - p >= 3600 => Some(v as f64 / ((now - p) as f64 / 3600.0)),
        _ => None,
    }
}

/// Views gained per hour between the two most recent observations at least one
/// hour apart. Requires multiple timestamped snapshots.
pub fn observed_velocity(points: &[(i64, Option<i64>)]) -> Option<f64> {
    let known: Vec<(i64, i64)> = points
        .iter()
        .filter_map(|(t, v)| v.map(|v| (*t, v)))
        .collect();
    let (t1, v1) = *known.last()?;
    let (t0, v0) = known
        .iter()
        .rev()
        .skip(1)
        .find(|(t, _)| t1 - t >= 3600)
        .copied()?;
    Some((v1 - v0) as f64 / ((t1 - t0) as f64 / 3600.0))
}

/// Outlier score: video views / median views of the channel's other known
/// videos. Requires at least 3 reference videos.
pub fn outlier_score(views: i64, reference: &[i64]) -> Option<f64> {
    if reference.len() < 3 {
        return None;
    }
    let m = median(reference)?;
    (m > 0.0).then(|| views as f64 / m)
}

pub fn median(values: &[i64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut v = values.to_vec();
    v.sort_unstable();
    let mid = v.len() / 2;
    Some(if v.len().is_multiple_of(2) {
        (v[mid - 1] as f64 + v[mid] as f64) / 2.0
    } else {
        v[mid] as f64
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct Overview {
    pub channels: i64,
    pub channels_with_details: i64,
    pub videos: i64,
    pub campaigns: i64,
    pub running_campaigns: i64,
    pub real_channels: i64,
    pub mock_channels: i64,
    pub synthetic_channels: i64,
    pub watchlist: i64,
    pub last_discovery_at: Option<i64>,
}

pub fn overview(conn: &Connection) -> Result<Overview> {
    let count = |sql: &str| -> Result<i64> { Ok(conn.query_row(sql, [], |r| r.get(0))?) };
    // Channel and video totals come from trigger-maintained counters
    // (migration 0003) so the overview does not scan multi-million-row tables.
    let mut by_source = (0, 0, 0);
    let (mut videos, mut with_details) = (0, 0);
    let mut stmt = conn.prepare_cached("SELECT name, n FROM row_counts")?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
        let (name, n) = row?;
        match name.as_str() {
            "videos" => videos = n,
            "channels_with_details" => with_details = n,
            "channels:youtube_data_api_v3" | "channels:yt_dlp" => by_source.0 += n,
            "channels:mock" => by_source.1 += n,
            other if other.starts_with("channels:") => by_source.2 += n,
            _ => {}
        }
    }
    Ok(Overview {
        channels: by_source.0 + by_source.1 + by_source.2,
        channels_with_details: with_details,
        videos,
        campaigns: count("SELECT COUNT(*) FROM campaigns")?,
        running_campaigns: count(
            "SELECT COUNT(*) FROM campaigns WHERE state IN ('QUEUED','RUNNING','PAUSING','STOPPING')",
        )?,
        real_channels: by_source.0,
        mock_channels: by_source.1,
        synthetic_channels: by_source.2,
        watchlist: count("SELECT COUNT(*) FROM watchlists")?,
        last_discovery_at: conn.query_row("SELECT MAX(first_discovered_at) FROM channels", [], |r| r.get(0))?,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct Bucket {
    pub key: String,
    pub count: i64,
}

/// Market charts are computed over at most this many channels: the most
/// recently discovered ones, globally or within the selected niche. This
/// keeps them sub-second on multi-million-row databases; the response says
/// when the result is a sample.
pub const DIST_SAMPLE: i64 = 50_000;

/// Reports run on a single eligible source, including an explicit benchmark scope.
#[derive(Clone, Copy)]
pub enum AnalysisSource {
    Extracted,
    Synthetic,
}

impl AnalysisSource {
    fn as_str(self) -> &'static str {
        match self {
            Self::Extracted => "yt_dlp",
            Self::Synthetic => "synthetic",
        }
    }
}

/// A chart result together with how much of the data it covers.
#[derive(Debug, Clone, Serialize)]
pub struct Sampled<T> {
    pub items: Vec<T>,
    /// Channels the result was computed from (≤ [`DIST_SAMPLE`]).
    pub sample_size: i64,
    /// All channels in scope (globally or in the niche).
    pub population: i64,
}

/// Channel sample CTE (`s(id)`) plus its argument and population.
fn channel_sample(
    conn: &Connection,
    niche: Option<&str>,
    source: AnalysisSource,
) -> Result<(String, Vec<Value>, i64)> {
    let source = source.as_str();
    Ok(match niche {
        Some(slug) => {
            let population: i64 = conn
                .prepare_cached(
                    "SELECT COALESCE((SELECT rc.n FROM row_counts rc JOIN niches n
                        ON rc.name = 'niche-source:' || n.id || ':' || ?2 WHERE n.slug = ?1), 0)",
                )?
                .query_row([slug, source], |r| r.get(0))?;
            (
                "s(id) AS (SELECT cn.channel_id FROM channel_niches cn JOIN channels c ON c.id = cn.channel_id
                    WHERE cn.niche_id = (SELECT id FROM niches WHERE slug = ?) AND c.source = ?
                    ORDER BY cn.channel_id DESC LIMIT ?)"
                    .into(),
                vec![slug.to_string().into(), source.to_string().into(), DIST_SAMPLE.into()],
                population,
            )
        }
        None => {
            let population: i64 = conn
                .prepare_cached(
                    "SELECT COALESCE((SELECT n FROM row_counts WHERE name = 'channels:' || ?1), 0)",
                )?
                .query_row([source], |r| r.get(0))?;
            (
                "s(id) AS (SELECT id FROM channels WHERE source = ? ORDER BY id DESC LIMIT ?)"
                    .into(),
                vec![source.to_string().into(), DIST_SAMPLE.into()],
                population,
            )
        }
    })
}

pub fn country_distribution(
    conn: &Connection,
    niche: Option<&str>,
    limit: u32,
    source: AnalysisSource,
) -> Result<Sampled<Bucket>> {
    distribution(
        conn,
        "COALESCE(c.declared_country, 'unknown')",
        niche,
        limit,
        source,
    )
}

pub fn language_distribution(
    conn: &Connection,
    niche: Option<&str>,
    limit: u32,
    source: AnalysisSource,
) -> Result<Sampled<Bucket>> {
    distribution(
        conn,
        "COALESCE(c.default_language, 'unknown')",
        niche,
        limit,
        source,
    )
}

fn distribution(
    conn: &Connection,
    expr: &str,
    niche: Option<&str>,
    limit: u32,
    source: AnalysisSource,
) -> Result<Sampled<Bucket>> {
    let (cte, mut args, population) = channel_sample(conn, niche, source)?;
    let sql = format!(
        "WITH {cte} SELECT {expr} AS k, COUNT(*) FROM s JOIN channels c ON c.id = s.id
         WHERE c.hidden = 0 GROUP BY k ORDER BY 2 DESC LIMIT ?"
    );
    args.push(Value::Integer(i64::from(limit.clamp(1, 200))));
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map(params_from_iter(args), |r| {
        Ok(Bucket {
            key: r.get(0)?,
            count: r.get(1)?,
        })
    })?;
    Ok(Sampled {
        items: rows.collect::<rusqlite::Result<_>>()?,
        sample_size: population.min(DIST_SAMPLE),
        population,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct NicheStat {
    pub slug: String,
    pub name: String,
    pub name_vi: Option<String>,
    pub color: Option<String>,
    /// Channels assigned to the niche (exact, includes hidden channels).
    pub channels: i64,
}

/// Channels per niche from the trigger-maintained counters (migration 0005).
pub fn niche_distribution(conn: &Connection, source: AnalysisSource) -> Result<Vec<NicheStat>> {
    let mut stmt = conn.prepare_cached(
        "SELECT n.slug, n.name, n.name_vi, n.color,
            COALESCE((SELECT rc.n FROM row_counts rc WHERE rc.name = 'niche-source:' || n.id || ':' || ?1), 0) AS channels
         FROM niches n
         ORDER BY channels DESC, n.sort_order",
    )?;
    let rows = stmt.query_map([source.as_str()], |r| {
        Ok(NicheStat {
            slug: r.get(0)?,
            name: r.get(1)?,
            name_vi: r.get(2)?,
            color: r.get(3)?,
            channels: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Heuristic, sample-based niche indicators. See docs/analytics.md.
#[derive(Debug, Clone, Serialize)]
pub struct NicheInsight {
    pub slug: String,
    pub sample_channels: i64,
    pub sample_videos: i64,
    pub median_video_views: Option<f64>,
    pub median_views_per_subscriber: Option<f64>,
    pub median_engagement_rate: Option<f64>,
    /// Share of small channels (known subs ≤ 10k) whose best known video has
    /// ≥ 10× their subscriber count in views.
    pub small_channel_breakout_rate: Option<f64>,
    /// Share of channels with ≥ 1M subscribers (0–100). Higher = more established
    /// competition in the sample.
    pub competition_score: Option<f64>,
    /// breakout_rate × (1 − big-channel share) × 100. A relative heuristic for
    /// comparing niches within this database only.
    pub opportunity_score: Option<f64>,
    pub uploads_last_30d: i64,
    pub uploads_last_90d: i64,
}

pub const INSIGHT_SAMPLE: i64 = 5000;

pub fn niche_insight(
    conn: &Connection,
    slug: &str,
    now: i64,
    source: AnalysisSource,
) -> Result<NicheInsight> {
    let niche_filter = "c.id IN (SELECT channel_id FROM channel_niches cn JOIN niches n ON n.id = cn.niche_id WHERE n.slug = ?1)";
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT c.subscriber_count, tv.view_count FROM channels c
         LEFT JOIN videos tv ON tv.id = c.top_video_id AND tv.source = ?3 AND tv.hidden = 0
         WHERE c.hidden = 0 AND c.source = ?3 AND {niche_filter} ORDER BY c.id DESC LIMIT ?2"
    ))?;
    let channels: Vec<(Option<i64>, Option<i64>)> = stmt
        .query_map(params![slug, INSIGHT_SAMPLE, source.as_str()], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT v.view_count, v.like_count, v.comment_count, c.subscriber_count, v.published_at
         FROM videos v JOIN channels c ON c.id = v.channel_id
         WHERE v.last_refreshed_at IS NOT NULL AND v.hidden = 0 AND c.hidden = 0
            AND v.source = ?3 AND c.source = ?3 AND {niche_filter}
         ORDER BY v.id DESC LIMIT ?2"
    ))?;
    // (views, likes, comments, channel subscribers, published_at)
    type VideoSample = (
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<i64>,
    );
    let videos: Vec<VideoSample> = stmt
        .query_map(params![slug, INSIGHT_SAMPLE, source.as_str()], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<rusqlite::Result<_>>()?;

    let views: Vec<i64> = videos.iter().filter_map(|v| v.0).collect();
    let ratios: Vec<i64> = videos
        .iter()
        .filter_map(|v| ratio(v.0, v.3))
        .map(|r| (r * 1000.0) as i64)
        .collect();
    let engagement: Vec<i64> = videos
        .iter()
        .filter_map(|v| engagement_rate(v.0, v.1, v.2))
        .map(|r| (r * 1_000_000.0) as i64)
        .collect();
    let known_subs: Vec<i64> = channels.iter().filter_map(|c| c.0).collect();
    let small: Vec<&(Option<i64>, Option<i64>)> = channels
        .iter()
        .filter(|c| c.0.is_some_and(|s| s <= 10_000))
        .collect();
    let breakout = if small.is_empty() {
        None
    } else {
        let hits = small
            .iter()
            .filter(|c| match (c.0, c.1) {
                (Some(s), Some(v)) => v >= 10 * s.max(1),
                _ => false,
            })
            .count();
        Some(hits as f64 / small.len() as f64)
    };
    let big_share = if known_subs.is_empty() {
        None
    } else {
        Some(
            known_subs.iter().filter(|s| **s >= 1_000_000).count() as f64 / known_subs.len() as f64,
        )
    };
    let uploads_since = |days: i64| {
        videos
            .iter()
            .filter(|v| v.4.is_some_and(|p| p >= now - days * 86_400))
            .count() as i64
    };
    Ok(NicheInsight {
        slug: slug.to_string(),
        sample_channels: channels.len() as i64,
        sample_videos: videos.len() as i64,
        median_video_views: median(&views),
        median_views_per_subscriber: median(&ratios).map(|m| m / 1000.0),
        median_engagement_rate: median(&engagement).map(|m| m / 1_000_000.0),
        small_channel_breakout_rate: breakout,
        competition_score: big_share.map(|s| s * 100.0),
        opportunity_score: match (breakout, big_share) {
            (Some(b), Some(s)) => Some(b * (1.0 - s) * 100.0),
            _ => None,
        },
        uploads_last_30d: uploads_since(30),
        uploads_last_90d: uploads_since(90),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TopMetric {
    Views,
    Likes,
    Comments,
    Recent,
}

pub fn top_videos(
    conn: &Connection,
    metric: TopMetric,
    niche: Option<String>,
    campaign_id: Option<i64>,
    limit: u32,
    source: AnalysisSource,
) -> Result<Vec<VideoRow>> {
    let sort = match metric {
        TopMetric::Views => VideoSort::Views,
        TopMetric::Likes => VideoSort::Likes,
        TopMetric::Comments => VideoSort::Comments,
        TopMetric::Recent => VideoSort::Published,
    };
    Ok(query_videos(
        conn,
        &VideoQuery {
            niche_slug: niche,
            campaign_id,
            sort,
            details_only: true,
            source: Some(source.as_str().into()),
            match_channel_source: true,
            limit: limit.min(100),
            ..Default::default()
        },
    )?
    .rows)
}

pub fn top_channels(
    conn: &Connection,
    by_views: bool,
    niche: Option<String>,
    limit: u32,
    source: AnalysisSource,
) -> Result<Vec<crate::query::ChannelRow>> {
    Ok(query_channels(
        conn,
        &ChannelQuery {
            niche_slug: niche,
            source: Some(source.as_str().into()),
            sort: if by_views {
                ChannelSort::Views
            } else {
                ChannelSort::Subscribers
            },
            limit: limit.min(100),
            ..Default::default()
        },
    )?
    .rows)
}

/// Small channels with high-view videos, ranked by views/subscriber.
pub fn small_channel_hits(
    conn: &Connection,
    max_subscribers: i64,
    min_views: i64,
    niche: Option<&str>,
    limit: u32,
    source: AnalysisSource,
) -> Result<Vec<VideoRow>> {
    // Walks idx_channels_top_ratio in descending order and stops after `limit`
    // matches; one entry per channel (its most-viewed known video).
    let mut sql = String::from(
        "SELECT v.id FROM channels c JOIN videos v ON v.id = c.top_video_id
         WHERE c.top_video_views >= ?1 AND c.subscriber_count <= ?2 AND c.subscriber_count > 0
           AND v.hidden = 0 AND c.hidden = 0 AND v.source = ?3 AND c.source = ?3",
    );
    let mut args = vec![
        min_views.into(),
        max_subscribers.into(),
        source.as_str().to_string().into(),
    ];
    if let Some(slug) = niche {
        sql.push_str(" AND c.id IN (SELECT channel_id FROM channel_niches cn JOIN niches n ON n.id = cn.niche_id WHERE n.slug = ?4)");
        args.push(Value::Text(slug.into()));
    }
    sql.push_str(&format!(
        " ORDER BY CAST(c.top_video_views AS REAL) / c.subscriber_count DESC LIMIT {}",
        limit.clamp(1, 200)
    ));
    let ids: Vec<i64> = conn
        .prepare_cached(&sql)?
        .query_map(params_from_iter(args), |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let mut rows = query_videos(
        conn,
        &VideoQuery {
            ids: Some(ids.clone()),
            limit: ids.len() as u32,
            ..Default::default()
        },
    )?
    .rows;
    rows.sort_by(|a, b| {
        b.views_per_subscriber
            .partial_cmp(&a.views_per_subscriber)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(rows)
}

#[derive(Debug, Clone, Serialize)]
pub struct TimeBucket {
    pub period: String,
    pub videos: i64,
    pub total_views: Option<i64>,
}

/// Videos per calendar week (SQLite `%W`: Monday-start week of the year, not
/// ISO 8601) by publication date over the last `weeks` weeks, for one channel
/// (exact) or for the channel sample of [`channel_sample`].
pub fn publication_frequency(
    conn: &Connection,
    niche: Option<&str>,
    channel_id: Option<i64>,
    weeks: u32,
    now: i64,
    source: AnalysisSource,
) -> Result<Sampled<TimeBucket>> {
    let since = now - i64::from(weeks.clamp(1, 520)) * 7 * 86_400;
    let select =
        "SELECT strftime('%Y-W%W', v.published_at, 'unixepoch') AS p, COUNT(*), SUM(v.view_count)";
    let (sql, mut args, sample_size, population) = match channel_id {
        Some(id) => (
            format!("{select} FROM videos v JOIN channels c ON c.id = v.channel_id
                     WHERE v.channel_id = ? AND v.published_at >= ? AND c.source = v.source AND c.hidden = 0"),
            vec![Value::Integer(id)],
            1,
            1,
        ),
        None => {
            let (cte, args, population) = channel_sample(conn, niche, source)?;
            (
                format!(
                    "WITH {cte} {select} FROM s JOIN channels c ON c.id = s.id
                     JOIN videos v ON v.channel_id = s.id
                     WHERE v.published_at >= ? AND c.hidden = 0"
                ),
                args,
                population.min(DIST_SAMPLE),
                population,
            )
        }
    };
    args.push(Value::Integer(since));
    args.push(source.as_str().to_string().into());
    let sql = format!("{sql} AND v.source = ? AND v.hidden = 0 GROUP BY p ORDER BY p");
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map(params_from_iter(args), |r| {
        Ok(TimeBucket {
            period: r.get(0)?,
            videos: r.get(1)?,
            total_views: r.get(2)?,
        })
    })?;
    Ok(Sampled {
        items: rows.collect::<rusqlite::Result<_>>()?,
        sample_size,
        population,
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct SubscriberBand {
    pub band: String,
    pub channels: i64,
}

pub fn subscriber_bands(
    conn: &Connection,
    niche: Option<&str>,
    source: AnalysisSource,
) -> Result<Sampled<SubscriberBand>> {
    let (cte, args, population) = channel_sample(conn, niche, source)?;
    let sql = format!(
        "WITH {cte} SELECT CASE
            WHEN c.subscriber_count IS NULL THEN 'unknown'
            WHEN c.subscriber_count < 1000 THEN '<1K'
            WHEN c.subscriber_count < 10000 THEN '1K-10K'
            WHEN c.subscriber_count < 100000 THEN '10K-100K'
            WHEN c.subscriber_count < 1000000 THEN '100K-1M'
            ELSE '1M+' END AS band, COUNT(*)
         FROM s JOIN channels c ON c.id = s.id WHERE c.hidden = 0 GROUP BY band"
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let order = ["<1K", "1K-10K", "10K-100K", "100K-1M", "1M+", "unknown"];
    let mut rows: Vec<SubscriberBand> = stmt
        .query_map(params_from_iter(args), |r| {
            Ok(SubscriberBand {
                band: r.get(0)?,
                channels: r.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    rows.sort_by_key(|b| order.iter().position(|o| *o == b.band).unwrap_or(99));
    Ok(Sampled {
        items: rows,
        sample_size: population.min(DIST_SAMPLE),
        population,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derived_metrics_handle_missing_inputs() {
        assert_eq!(ratio(Some(100), Some(10)), Some(10.0));
        assert_eq!(ratio(Some(100), None), None);
        assert_eq!(ratio(Some(100), Some(0)), None);
        assert_eq!(engagement_rate(Some(100), Some(5), Some(5)), Some(0.1));
        assert_eq!(engagement_rate(Some(100), None, Some(5)), None);
        assert_eq!(
            lifetime_views_per_hour(Some(7200), Some(0), 7200),
            Some(3600.0)
        );
        assert_eq!(median(&[3, 1, 2]), Some(2.0));
        assert_eq!(median(&[4, 1, 2, 3]), Some(2.5));
        assert_eq!(outlier_score(100, &[10, 10]), None);
        assert_eq!(outlier_score(100, &[10, 10, 10]), Some(10.0));
    }

    #[test]
    fn velocity_requires_two_observations() {
        assert_eq!(observed_velocity(&[(0, Some(100))]), None);
        assert_eq!(
            observed_velocity(&[(0, Some(100)), (1800, Some(150))]),
            None
        );
        assert_eq!(
            observed_velocity(&[(0, Some(100)), (3600, Some(200)), (7200, Some(400))]),
            Some(200.0)
        );
    }
}
