//! Explorer queries: server-side filtering, database-side sorting and keyset
//! pagination. Page size is capped so IPC payloads stay small regardless of
//! dataset size.

use rusqlite::types::Value;
use rusqlite::{params_from_iter, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::{Result, StorageError};

pub const MAX_PAGE_SIZE: u32 = 500;
pub const MAX_ID_FILTER: usize = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cursor {
    pub key: i64,
    pub id: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Page<T> {
    pub rows: Vec<T>,
    pub next_cursor: Option<Cursor>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ChannelSort {
    #[default]
    Subscribers,
    Views,
    Published,
    Discovered,
    VideoViews,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct ChannelQuery {
    pub search: Option<String>,
    pub niche_slug: Option<String>,
    pub campaign_id: Option<i64>,
    /// Campaign link status filter (`qualified`, `discovered`, `filtered`,
    /// `unavailable`); `None` = all.
    pub campaign_status: Option<String>,
    pub country: Option<String>,
    pub language: Option<String>,
    pub min_subscribers: Option<i64>,
    pub max_subscribers: Option<i64>,
    pub min_video_views: Option<i64>,
    pub source: Option<String>,
    pub pinned_only: bool,
    pub watchlist_only: bool,
    pub include_hidden: bool,
    pub ids: Option<Vec<i64>>,
    pub sort: ChannelSort,
    pub ascending: bool,
    pub cursor: Option<Cursor>,
    pub limit: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct VideoBrief {
    pub id: i64,
    pub youtube_id: String,
    pub title: String,
    pub thumbnail_url: Option<String>,
    pub url: String,
    pub view_count: Option<i64>,
    pub like_count: Option<i64>,
    pub comment_count: Option<i64>,
    pub duration_seconds: Option<i64>,
    pub published_at: Option<i64>,
    pub content_type: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChannelRow {
    pub id: i64,
    pub youtube_id: String,
    pub title: String,
    pub handle: Option<String>,
    pub avatar_url: Option<String>,
    pub url: String,
    pub subscriber_count: Option<i64>,
    pub view_count: Option<i64>,
    pub video_count: Option<i64>,
    pub country: Option<String>,
    pub language: Option<String>,
    pub published_at: Option<i64>,
    pub first_discovered_at: i64,
    pub last_refreshed_at: Option<i64>,
    pub source: String,
    pub flags: u32,
    pub pinned: bool,
    pub hidden: bool,
    pub in_watchlist: bool,
    pub niches: Vec<String>,
    pub campaign_status: Option<String>,
    pub video: Option<VideoBrief>,
}

/// Builds an FTS5 MATCH expression from free text: each token is quoted (so user
/// input cannot inject FTS syntax) and the last token is a prefix match.
pub fn fts_query(input: &str) -> Option<String> {
    let tokens: Vec<String> = input
        .split_whitespace()
        .map(|t| t.replace('"', ""))
        .filter(|t| !t.is_empty())
        .take(8)
        .collect();
    if tokens.is_empty() {
        return None;
    }
    let last = tokens.len() - 1;
    Some(
        tokens
            .iter()
            .enumerate()
            .map(|(i, t)| {
                if i == last {
                    format!("\"{t}\"*")
                } else {
                    format!("\"{t}\"")
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
    )
}

const NICHE_TREE: &str = "(WITH RECURSIVE t(id) AS (SELECT id FROM niches WHERE slug = ? \
    UNION SELECT n.id FROM niches n JOIN t ON n.parent_id = t.id) SELECT id FROM t)";

fn ids_json(ids: &[i64]) -> Result<String> {
    if ids.len() > MAX_ID_FILTER {
        return Err(StorageError::Invalid(format!(
            "at most {MAX_ID_FILTER} ids per request"
        )));
    }
    Ok(serde_json::to_string(ids)?)
}

/// Match count above which a filter is "common" for a page of `limit` rows
/// out of the rows counted under `counter` in `row_counts`.
///
/// Driving a query from a filter's own index costs ∝ matches (plus a sort);
/// walking the sort index and testing the filter per row costs
/// ∝ limit × rows / matches. The crossover `sqrt(limit × rows / 10)` keeps
/// both bounded without relying on `sqlite_stat1`, whose sampled estimates
/// are poor for low-cardinality columns.
fn crossover(conn: &Connection, counter: &str, limit: u32) -> Result<i64> {
    let rows: i64 = conn
        .prepare_cached("SELECT COALESCE(SUM(n), 0) FROM row_counts WHERE name GLOB ?1")?
        .query_row([counter], |r| r.get(0))?;
    Ok(((f64::from(limit) * rows as f64 / 10.0).sqrt() as i64).max(1000))
}

/// `COUNT(*)` of `from_where` capped at `cap + 1` rows, so counting is bounded.
fn capped_count(conn: &Connection, from_where: &str, args: &[Value], cap: i64) -> Result<i64> {
    let params = args.iter().cloned().chain([Value::Integer(cap + 1)]);
    Ok(conn
        .prepare_cached(&format!(
            "SELECT COUNT(*) FROM (SELECT 1 FROM {from_where} LIMIT ?)"
        ))?
        .query_row(params_from_iter(params), |r| r.get(0))?)
}

/// Full-text filter for a sorted page. Rare terms drive from the FTS rowid
/// list; common terms are written `+id IN (…)` so SQLite walks the sort index
/// and probes the match set. (An EXISTS-per-row probe was measured ~100×
/// slower; a TEMP hit-table cannot run on read-only pooled readers.)
fn fts_filter(
    conn: &Connection,
    fts_table: &str,
    id_col: &str,
    counter: &str,
    match_expr: &str,
    limit: u32,
) -> Result<String> {
    let threshold = crossover(conn, counter, limit)?;
    let matches = capped_count(
        conn,
        &format!("{fts_table} WHERE {fts_table} MATCH ?"),
        &[Value::Text(match_expr.to_string())],
        threshold,
    )?;
    let prefix = if matches > threshold { "+" } else { "" };
    Ok(format!(
        " AND {prefix}{id_col} IN (SELECT rowid FROM {fts_table} WHERE {fts_table} MATCH ?)"
    ))
}

/// Country filter for a sorted channel page; same rarity crossover as FTS,
/// using `idx_channels_country_subs`. `unknown` matches channels without a
/// declared country.
fn country_filter(
    conn: &Connection,
    country: &str,
    limit: u32,
    args: &mut Vec<Value>,
) -> Result<String> {
    let threshold = crossover(conn, "channels:*", limit)?;
    if country == "unknown" {
        let n = capped_count(
            conn,
            "channels WHERE declared_country IS NULL",
            &[],
            threshold,
        )?;
        let prefix = if n > threshold { "+" } else { "" };
        return Ok(format!(" AND {prefix}c.declared_country IS NULL"));
    }
    let code = Value::Text(country.to_ascii_uppercase());
    let n = capped_count(
        conn,
        "channels WHERE declared_country = ?",
        std::slice::from_ref(&code),
        threshold,
    )?;
    args.push(code);
    let prefix = if n > threshold { "+" } else { "" };
    Ok(format!(" AND {prefix}c.declared_country = ?"))
}

fn page_limit(limit: u32) -> u32 {
    if limit == 0 {
        100
    } else {
        limit.min(MAX_PAGE_SIZE)
    }
}

fn keyset(
    sql: &mut String,
    args: &mut Vec<Value>,
    expr: &str,
    id_col: &str,
    ascending: bool,
    cursor: Option<Cursor>,
) {
    if let Some(c) = cursor {
        let (op, strict) = if ascending { (">=", ">") } else { ("<=", "<") };
        sql.push_str(&format!(
            " AND {expr} {op} ? AND ({expr} {strict} ? OR {id_col} {strict} ?)"
        ));
        args.push(Value::Integer(c.key));
        args.push(Value::Integer(c.key));
        args.push(Value::Integer(c.id));
    }
}

fn brief_from(r: &Row<'_>, start: usize) -> rusqlite::Result<Option<VideoBrief>> {
    let id: Option<i64> = r.get(start)?;
    let Some(id) = id else { return Ok(None) };
    let youtube_id: String = r.get(start + 1)?;
    Ok(Some(VideoBrief {
        id,
        url: ynh_domain::video_url(&youtube_id),
        youtube_id,
        title: r.get(start + 2)?,
        thumbnail_url: r.get(start + 3)?,
        view_count: r.get(start + 4)?,
        like_count: r.get(start + 5)?,
        comment_count: r.get(start + 6)?,
        duration_seconds: r.get(start + 7)?,
        published_at: r.get(start + 8)?,
        content_type: r.get(start + 9)?,
    }))
}

pub fn query_channels(conn: &Connection, q: &ChannelQuery) -> Result<Page<ChannelRow>> {
    let limit = page_limit(q.limit);
    let in_campaign = q.campaign_id.is_some();
    let sort_expr = match (q.sort, in_campaign) {
        (ChannelSort::Subscribers, _) => "COALESCE(c.subscriber_count, -1)",
        (ChannelSort::Views, _) => "COALESCE(c.view_count, -1)",
        (ChannelSort::Published, _) => "COALESCE(c.published_at, -1)",
        (ChannelSort::Discovered, false) => "c.first_discovered_at",
        (ChannelSort::Discovered, true) => "cc.discovered_at",
        (ChannelSort::VideoViews, false) => "COALESCE(c.top_video_views, -1)",
        (ChannelSort::VideoViews, true) => "COALESCE(cc.representative_views, -1)",
    };
    let (video_ref, status_expr) = if in_campaign {
        ("cc.representative_video_id", "cc.status")
    } else {
        ("c.top_video_id", "NULL")
    };
    let mut sql = format!(
        "SELECT c.id, c.youtube_id, c.title, c.handle, c.avatar_url, c.subscriber_count, c.view_count,
            c.video_count, c.declared_country, c.default_language, c.published_at, c.first_discovered_at,
            c.last_refreshed_at, c.source, c.flags, c.pinned, c.hidden,
            EXISTS(SELECT 1 FROM watchlists w WHERE w.kind = 'channel' AND w.entity_id = c.id),
            (SELECT group_concat(n.slug) FROM channel_niches cn JOIN niches n ON n.id = cn.niche_id WHERE cn.channel_id = c.id),
            {status_expr},
            v.id, v.youtube_id, v.title, v.thumbnail_url, v.view_count, v.like_count, v.comment_count,
            v.duration_seconds, v.published_at, v.content_type,
            {sort_expr}
         FROM "
    );
    let mut args: Vec<Value> = Vec::new();
    if let Some(cid) = q.campaign_id {
        sql.push_str("campaign_channels cc JOIN channels c ON c.id = cc.channel_id ");
        sql.push_str(&format!(
            "LEFT JOIN videos v ON v.id = {video_ref} WHERE cc.campaign_id = ?"
        ));
        args.push(Value::Integer(cid));
        if let Some(st) = &q.campaign_status {
            sql.push_str(" AND cc.status = ?");
            args.push(Value::Text(st.clone()));
        }
    } else {
        sql.push_str(&format!(
            "channels c LEFT JOIN videos v ON v.id = {video_ref} WHERE 1 = 1"
        ));
    }
    if !q.include_hidden {
        sql.push_str(" AND c.hidden = 0");
    }
    if let Some(m) = q.search.as_deref().and_then(fts_query) {
        sql.push_str(&fts_filter(
            conn,
            "channels_fts",
            "c.id",
            "channels:*",
            &m,
            limit,
        )?);
        args.push(Value::Text(m));
    }
    if let Some(slug) = &q.niche_slug {
        sql.push_str(&format!(
            " AND c.id IN (SELECT channel_id FROM channel_niches WHERE niche_id IN {NICHE_TREE})"
        ));
        args.push(Value::Text(slug.clone()));
    }
    if let Some(country) = &q.country {
        let filter = country_filter(conn, country, limit, &mut args)?;
        sql.push_str(&filter);
    }
    if let Some(lang) = &q.language {
        sql.push_str(" AND c.default_language = ?");
        args.push(Value::Text(lang.clone()));
    }
    // Written against the idx_channels_subs expression; hidden subscriber
    // counts (NULL → -1) never match a range filter.
    if q.min_subscribers.is_some() || q.max_subscribers.is_some() {
        sql.push_str(" AND COALESCE(c.subscriber_count, -1) BETWEEN ? AND ?");
        args.push(Value::Integer(q.min_subscribers.unwrap_or(0).max(0)));
        args.push(Value::Integer(q.max_subscribers.unwrap_or(i64::MAX)));
    }
    if let Some(v) = q.min_video_views {
        sql.push_str(" AND v.view_count >= ?");
        args.push(Value::Integer(v));
    }
    if let Some(s) = &q.source {
        sql.push_str(" AND c.source = ?");
        args.push(Value::Text(s.clone()));
    }
    if q.pinned_only {
        sql.push_str(" AND c.pinned = 1");
    }
    if q.watchlist_only {
        sql.push_str(" AND c.id IN (SELECT entity_id FROM watchlists WHERE kind = 'channel')");
    }
    if let Some(ids) = &q.ids {
        sql.push_str(" AND c.id IN (SELECT value FROM json_each(?))");
        args.push(Value::Text(ids_json(ids)?));
    }
    keyset(
        &mut sql,
        &mut args,
        sort_expr,
        "c.id",
        q.ascending,
        q.cursor,
    );
    let dir = if q.ascending { "ASC" } else { "DESC" };
    sql.push_str(&format!(" ORDER BY {sort_expr} {dir}, c.id {dir} LIMIT ?"));
    args.push(Value::Integer(i64::from(limit)));

    let mut stmt = conn.prepare_cached(&sql)?;
    let mut last_key = None;
    let rows: Vec<ChannelRow> = stmt
        .query_map(params_from_iter(args), |r| {
            let youtube_id: String = r.get(1)?;
            let niches: Option<String> = r.get(18)?;
            last_key = Some(r.get::<_, i64>(30)?);
            Ok(ChannelRow {
                id: r.get(0)?,
                url: ynh_domain::channel_url(&youtube_id),
                youtube_id,
                title: r.get(2)?,
                handle: r.get(3)?,
                avatar_url: r.get(4)?,
                subscriber_count: r.get(5)?,
                view_count: r.get(6)?,
                video_count: r.get(7)?,
                country: r.get(8)?,
                language: r.get(9)?,
                published_at: r.get(10)?,
                first_discovered_at: r.get(11)?,
                last_refreshed_at: r.get(12)?,
                source: r.get(13)?,
                flags: r.get(14)?,
                pinned: r.get(15)?,
                hidden: r.get(16)?,
                in_watchlist: r.get(17)?,
                niches: niches
                    .map(|s| s.split(',').map(String::from).collect())
                    .unwrap_or_default(),
                campaign_status: r.get(19)?,
                video: brief_from(r, 20)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let next_cursor = if rows.len() == limit as usize {
        rows.last()
            .zip(last_key)
            .map(|(row, key)| Cursor { key, id: row.id })
    } else {
        None
    };
    Ok(Page { rows, next_cursor })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VideoSort {
    #[default]
    Views,
    Likes,
    Comments,
    Published,
    Discovered,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct VideoQuery {
    pub search: Option<String>,
    pub channel_id: Option<i64>,
    pub campaign_id: Option<i64>,
    pub niche_slug: Option<String>,
    pub min_views: Option<i64>,
    pub max_views: Option<i64>,
    pub max_channel_subscribers: Option<i64>,
    pub content_type: Option<String>,
    pub published_after: Option<i64>,
    pub published_before: Option<i64>,
    pub min_duration: Option<i64>,
    pub max_duration: Option<i64>,
    pub source: Option<String>,
    #[serde(skip)]
    pub match_channel_source: bool,
    /// Require both an adult-life topic and a U.S. context in yt-dlp metadata.
    pub us_adult_only: bool,
    pub details_only: bool,
    pub pinned_only: bool,
    pub watchlist_only: bool,
    pub include_hidden: bool,
    pub ids: Option<Vec<i64>>,
    pub sort: VideoSort,
    pub ascending: bool,
    pub cursor: Option<Cursor>,
    pub limit: u32,
    /// When false (the IPC list default), `description` is not read from SQLite
    /// so page payloads stay small. Exports set this when the user opts in.
    pub include_descriptions: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChannelBrief {
    pub id: i64,
    pub youtube_id: String,
    pub title: String,
    pub handle: Option<String>,
    pub avatar_url: Option<String>,
    pub subscriber_count: Option<i64>,
    pub country: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UsAdultEvidence {
    pub adult_topic: String,
    pub us_context: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct VideoRow {
    pub id: i64,
    pub youtube_id: String,
    pub title: String,
    /// Omitted from JSON when null so list pages stay compact.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub thumbnail_url: Option<String>,
    pub url: String,
    pub view_count: Option<i64>,
    pub like_count: Option<i64>,
    pub comment_count: Option<i64>,
    pub duration_seconds: Option<i64>,
    pub published_at: Option<i64>,
    pub first_discovered_at: i64,
    pub last_refreshed_at: Option<i64>,
    pub content_type: String,
    pub source: String,
    pub flags: u32,
    pub pinned: bool,
    pub hidden: bool,
    pub in_watchlist: bool,
    pub channel: ChannelBrief,
    /// views / subscribers (derived; `None` if either input is unknown).
    pub views_per_subscriber: Option<f64>,
    /// (likes + comments) / views (derived; `None` if any input is unknown).
    pub engagement_rate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub us_adult_evidence: Option<UsAdultEvidence>,
}

// English topic phrases in the existing title/description FTS index. Require
// both kinds of evidence and exclude common preschool formats in the title.
const ADULT_TOPIC_MATCH: &str = r#"("office comedy" OR "office humor" OR "office politics"
    OR "workplace comedy" OR "workplace drama" OR "job interview" OR "performance review"
    OR "toxic boss" OR "work from home" OR "dating app" OR "first date" OR "rent increase"
    OR "paying rent" OR "roommate drama" OR "student loans" OR "student loan" OR "mortgage payment"
    OR "first apartment" OR "co parenting" OR "meeting the in laws"
    OR "retirement planning" OR "midlife crisis" OR "adulting" OR "cost of living")"#;
const US_CONTEXT_MATCH: &str = r#"("united states" OR "american workplace" OR "us workplace"
    OR "u s workplace" OR "american suburb" OR "american suburbs" OR "american office"
    OR "hoa meeting" OR "hoa board" OR "homeowners association" OR "401k" OR "401 k"
    OR "irs audit" OR "irs tax" OR "us taxes" OR "u s taxes" OR "fourth of july"
    OR "american thanksgiving" OR "dmv appointment")"#;
const PRESCHOOL_TITLE_MATCH: &str = r#"title : ("nursery rhyme" OR "nursery rhymes"
    OR "for toddlers" OR "preschool learning" OR "for preschoolers" OR "learn colors")"#;

const US_ADULT_EXCERPTS: &str = "
    (SELECT snippet(videos_fts, -1, '', '', '…', 12) FROM videos_fts
     WHERE rowid = page.id AND videos_fts MATCH ?),
    (SELECT snippet(videos_fts, -1, '', '', '…', 12) FROM videos_fts
     WHERE rowid = page.id AND videos_fts MATCH ?)";

pub fn query_videos(conn: &Connection, q: &VideoQuery) -> Result<Page<VideoRow>> {
    let limit = page_limit(q.limit);
    let sort_expr = match q.sort {
        VideoSort::Views => "COALESCE(v.view_count, -1)",
        VideoSort::Likes => "COALESCE(v.like_count, -1)",
        VideoSort::Comments => "COALESCE(v.comment_count, -1)",
        VideoSort::Published => "COALESCE(v.published_at, -1)",
        VideoSort::Discovered => "v.first_discovered_at",
    };
    let description_expr = if q.include_descriptions {
        "v.description"
    } else {
        "NULL"
    };
    // Only extract snippets for rows that make the final page. Applying them
    // before sorting would repeatedly read descriptions of discarded hits.
    let (page_prefix, empty_evidence) = if q.us_adult_only {
        ("WITH audience_page AS MATERIALIZED (", "")
    } else {
        ("", ", NULL, NULL")
    };
    let mut sql = format!(
        "{page_prefix}SELECT v.id, v.youtube_id, v.title, {description_expr}, v.thumbnail_url, v.view_count, v.like_count,
            v.comment_count, v.duration_seconds, v.published_at, v.first_discovered_at,
            v.last_refreshed_at, v.content_type, v.source, v.flags, v.pinned, v.hidden,
            EXISTS(SELECT 1 FROM watchlists w WHERE w.kind = 'video' AND w.entity_id = v.id),
            c.id, c.youtube_id, c.title, c.handle, c.avatar_url, c.subscriber_count, c.declared_country,
            {sort_expr} AS sort_key, c.source{empty_evidence}
         FROM "
    );
    let mut args: Vec<Value> = Vec::new();
    if let Some(cid) = q.campaign_id {
        sql.push_str(
            "campaign_videos cv JOIN videos v ON v.id = cv.video_id JOIN channels c ON c.id = v.channel_id WHERE cv.campaign_id = ?",
        );
        args.push(Value::Integer(cid));
    } else {
        sql.push_str("videos v JOIN channels c ON c.id = v.channel_id WHERE 1 = 1");
    }
    if !q.include_hidden {
        sql.push_str(" AND v.hidden = 0 AND c.hidden = 0");
    }
    if q.match_channel_source {
        sql.push_str(" AND c.source = v.source");
    }
    let mut search_match = q.search.as_deref().and_then(fts_query);
    if q.us_adult_only {
        // Unknown language can still have English topic phrases. Keep rows
        // with explicit non-English metadata out of this suggested audience.
        let language = "LOWER(REPLACE(COALESCE(NULLIF(TRIM(v.default_audio_language), ''),
            NULLIF(TRIM(v.default_language), ''), 'en'), '_', '-'))";
        sql.push_str(&format!(
            " AND v.source = 'yt_dlp' AND ({language} IN ('en', 'und') OR {language} LIKE 'en-%')"
        ));
        let audience_match =
            format!("({ADULT_TOPIC_MATCH} AND {US_CONTEXT_MATCH}) NOT {PRESCHOOL_TITLE_MATCH}");
        search_match = Some(match search_match {
            Some(text) => format!("({text}) AND ({audience_match})"),
            None => audience_match,
        });
    }
    if let Some(m) = search_match {
        sql.push_str(&fts_filter(
            conn,
            "videos_fts",
            "v.id",
            "videos",
            &m,
            limit,
        )?);
        args.push(Value::Text(m));
    }
    if let Some(id) = q.channel_id {
        sql.push_str(" AND v.channel_id = ?");
        args.push(Value::Integer(id));
    }
    if let Some(slug) = &q.niche_slug {
        sql.push_str(&format!(
            " AND v.channel_id IN (SELECT channel_id FROM channel_niches WHERE niche_id IN {NICHE_TREE})"
        ));
        args.push(Value::Text(slug.clone()));
    }
    for (cond, val) in [
        (" AND v.view_count >= ?", q.min_views),
        (" AND v.view_count <= ?", q.max_views),
        (" AND c.subscriber_count <= ?", q.max_channel_subscribers),
        (" AND v.published_at >= ?", q.published_after),
        (" AND v.published_at <= ?", q.published_before),
        (" AND v.duration_seconds >= ?", q.min_duration),
        (" AND v.duration_seconds <= ?", q.max_duration),
    ] {
        if let Some(v) = val {
            sql.push_str(cond);
            args.push(Value::Integer(v));
        }
    }
    if let Some(ct) = &q.content_type {
        sql.push_str(" AND v.content_type = ?");
        args.push(Value::Text(ct.clone()));
    }
    if let Some(s) = &q.source {
        sql.push_str(" AND v.source = ?");
        args.push(Value::Text(s.clone()));
    }
    if q.details_only {
        sql.push_str(" AND v.last_refreshed_at IS NOT NULL");
    }
    if q.pinned_only {
        sql.push_str(" AND v.pinned = 1");
    }
    if q.watchlist_only {
        sql.push_str(" AND v.id IN (SELECT entity_id FROM watchlists WHERE kind = 'video')");
    }
    if let Some(ids) = &q.ids {
        sql.push_str(" AND v.id IN (SELECT value FROM json_each(?))");
        args.push(Value::Text(ids_json(ids)?));
    }
    keyset(
        &mut sql,
        &mut args,
        sort_expr,
        "v.id",
        q.ascending,
        q.cursor,
    );
    let dir = if q.ascending { "ASC" } else { "DESC" };
    sql.push_str(&format!(" ORDER BY {sort_expr} {dir}, v.id {dir} LIMIT ?"));
    args.push(Value::Integer(i64::from(limit)));
    if q.us_adult_only {
        sql.push_str(&format!(
            ") SELECT page.*, {US_ADULT_EXCERPTS} FROM audience_page page
              ORDER BY page.sort_key {dir}, page.id {dir}"
        ));
        args.push(ADULT_TOPIC_MATCH.to_owned().into());
        args.push(US_CONTEXT_MATCH.to_owned().into());
    }

    let mut stmt = conn.prepare_cached(&sql)?;
    let mut last_key = None;
    let rows: Vec<VideoRow> = stmt
        .query_map(params_from_iter(args), |r| {
            last_key = Some(r.get::<_, i64>(25)?);
            map_video_row(r)
        })?
        .collect::<rusqlite::Result<_>>()?;
    let next_cursor = if rows.len() == limit as usize {
        rows.last()
            .zip(last_key)
            .map(|(row, key)| Cursor { key, id: row.id })
    } else {
        None
    };
    Ok(Page { rows, next_cursor })
}

fn map_video_row(r: &Row<'_>) -> rusqlite::Result<VideoRow> {
    let youtube_id: String = r.get(1)?;
    let views: Option<i64> = r.get(5)?;
    let likes: Option<i64> = r.get(6)?;
    let comments: Option<i64> = r.get(7)?;
    let subs: Option<i64> = r.get(23)?;
    let source: String = r.get(13)?;
    let channel_source: String = r.get(26)?;
    let api_video = source == "youtube_data_api_v3";
    let can_compare_to_channel = !api_video && source == channel_source;
    let adult_topic: Option<String> = r.get(27)?;
    let us_context: Option<String> = r.get(28)?;
    Ok(VideoRow {
        id: r.get(0)?,
        url: ynh_domain::video_url(&youtube_id),
        youtube_id,
        title: r.get(2)?,
        description: r.get(3)?,
        thumbnail_url: r.get(4)?,
        view_count: views,
        like_count: likes,
        comment_count: comments,
        duration_seconds: r.get(8)?,
        published_at: r.get(9)?,
        first_discovered_at: r.get(10)?,
        last_refreshed_at: r.get(11)?,
        content_type: r.get(12)?,
        source,
        flags: r.get(14)?,
        pinned: r.get(15)?,
        hidden: r.get(16)?,
        in_watchlist: r.get(17)?,
        channel: ChannelBrief {
            id: r.get(18)?,
            youtube_id: r.get(19)?,
            title: r.get(20)?,
            handle: r.get(21)?,
            avatar_url: r.get(22)?,
            subscriber_count: subs,
            country: r.get(24)?,
        },
        views_per_subscriber: if can_compare_to_channel {
            crate::analytics::ratio(views, subs)
        } else {
            None
        },
        engagement_rate: if api_video {
            None
        } else {
            crate::analytics::engagement_rate(views, likes, comments)
        },
        us_adult_evidence: adult_topic
            .zip(us_context)
            .map(|(adult_topic, us_context)| UsAdultEvidence {
                adult_topic: adult_topic.chars().take(180).collect(),
                us_context: us_context.chars().take(180).collect(),
            }),
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct MetricPoint {
    pub observed_at: i64,
    pub a: Option<i64>,
    pub b: Option<i64>,
    pub c: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChannelDetail {
    pub channel: ChannelRow,
    pub description: Option<String>,
    pub uploads_playlist_id: Option<String>,
    pub top_videos: Vec<VideoRow>,
    /// (observed_at, subscribers, views, video_count)
    pub history: Vec<MetricPoint>,
    pub campaigns: Vec<(i64, String, String)>,
}

pub fn channel_detail(conn: &Connection, id: i64) -> Result<ChannelDetail> {
    let page = query_channels(
        conn,
        &ChannelQuery {
            ids: Some(vec![id]),
            include_hidden: true,
            limit: 1,
            ..Default::default()
        },
    )?;
    let channel = page
        .rows
        .into_iter()
        .next()
        .ok_or_else(|| StorageError::NotFound(format!("channel {id}")))?;
    let (description, uploads): (Option<String>, Option<String>) = conn
        .query_row(
            "SELECT description, uploads_playlist_id FROM channels WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .unwrap_or((None, None));
    let top_videos = query_videos(
        conn,
        &VideoQuery {
            channel_id: Some(id),
            include_hidden: true,
            limit: 25,
            ..Default::default()
        },
    )?
    .rows;
    let mut stmt = conn.prepare_cached(
        "SELECT observed_at, subscriber_count, view_count, video_count FROM channel_metrics
         WHERE channel_id = ?1 AND EXISTS(SELECT 1 FROM channels c WHERE c.id = ?1 AND c.source <> 'youtube_data_api_v3')
         ORDER BY observed_at DESC LIMIT 365",
    )?;
    let mut history: Vec<MetricPoint> = stmt
        .query_map([id], |r| {
            Ok(MetricPoint {
                observed_at: r.get(0)?,
                a: r.get(1)?,
                b: r.get(2)?,
                c: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    history.reverse();
    let mut stmt = conn.prepare_cached(
        "SELECT ca.id, ca.name, cc.status FROM campaign_channels cc JOIN campaigns ca ON ca.id = cc.campaign_id
         WHERE cc.channel_id = ?1 ORDER BY ca.id DESC LIMIT 50",
    )?;
    let campaigns = stmt
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ChannelDetail {
        channel,
        description,
        uploads_playlist_id: uploads,
        top_videos,
        history,
        campaigns,
    })
}

pub fn video_history(conn: &Connection, video_id: i64) -> Result<Vec<MetricPoint>> {
    let mut stmt = conn.prepare_cached(
        "SELECT observed_at, view_count, like_count, comment_count FROM video_metrics
         WHERE video_id = ?1 AND EXISTS(SELECT 1 FROM videos v WHERE v.id = ?1 AND v.source <> 'youtube_data_api_v3')
         ORDER BY observed_at DESC LIMIT 365",
    )?;
    let mut rows: Vec<MetricPoint> = stmt
        .query_map([video_id], |r| {
            Ok(MetricPoint {
                observed_at: r.get(0)?,
                a: r.get(1)?,
                b: r.get(2)?,
                c: r.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    rows.reverse();
    Ok(rows)
}

/// `EXPLAIN QUERY PLAN` output for diagnostics and index-usage tests.
pub fn explain(conn: &Connection, sql: &str, args: &[Value]) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}"))?;
    let rows = stmt.query_map(params_from_iter(args.iter()), |r| r.get::<_, String>(3))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fts_query_quotes_tokens() {
        assert_eq!(fts_query("  "), None);
        assert_eq!(fts_query("poke"), Some("\"poke\"*".into()));
        assert_eq!(
            fts_query("a\" OR b NEAR"),
            Some("\"a\" \"OR\" \"b\" \"NEAR\"*".into())
        );
    }
}
