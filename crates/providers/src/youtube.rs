//! Official YouTube Data API v3 provider.
//!
//! Each search.list call uses one unit of the separate Search Queries bucket.
//! Metadata list calls use the general quota bucket.
//! The API key is sent as the `key` query parameter and is never logged: reqwest
//! errors are stripped of their URL and the request URL is never formatted into
//! log messages.

use std::num::NonZeroU32;
use std::time::Duration;

use async_trait::async_trait;
use governor::{DefaultDirectRateLimiter, Quota, RateLimiter};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use ynh_domain::time::{parse_iso8601_duration, parse_rfc3339, to_rfc3339};
use ynh_domain::{flags, Channel, ContentType, DataSource, Playlist, Video};

use crate::circuit::CircuitBreaker;
use crate::{
    PlaylistEntry, ProviderCapabilities, ProviderConfig, ProviderError, QuotaStatus, SearchPage,
    SearchRequest, YoutubeProvider,
};

pub const PROVIDER_ID: &str = "youtube_data_api_v3";
pub const DEFAULT_BASE_URL: &str = "https://www.googleapis.com/youtube/v3";
const MAX_BATCH: usize = 50;

pub struct YoutubeDataApiProvider {
    cfg: ProviderConfig,
    api_key: String,
    limiter: DefaultDirectRateLimiter,
    breaker: CircuitBreaker,
}

impl YoutubeDataApiProvider {
    pub fn new(cfg: ProviderConfig) -> Result<Self, ProviderError> {
        let api_key = cfg
            .api_key
            .clone()
            .filter(|k| !k.trim().is_empty())
            .ok_or_else(|| {
                ProviderError::NotConfigured("YouTube Data API key is not set".into())
            })?;
        if api_key.len() > 256 || api_key.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(ProviderError::InvalidCredentials);
        }
        let rps = NonZeroU32::new(cfg.requests_per_second.max(1)).unwrap_or(NonZeroU32::MIN);
        Ok(YoutubeDataApiProvider {
            api_key,
            limiter: RateLimiter::direct(Quota::per_second(rps)),
            breaker: CircuitBreaker::new(5, Duration::from_secs(60)),
            cfg,
        })
    }

    /// Performs exactly one HTTP request. Retries belong to the persistent job
    /// queue, which backs off, counts attempts and logs every charged request;
    /// retrying here as well would multiply quota spend per job.
    async fn call<T: DeserializeOwned>(
        &self,
        endpoint: &str,
        params: &[(&str, String)],
        cost: u32,
    ) -> Result<T, ProviderError> {
        // Circuit before the rate limiter so an open breaker does not consume
        // a rate-limit slot (or wait on one) for a request that cannot run.
        let attempt = self
            .breaker
            .try_acquire()
            .ok_or(ProviderError::CircuitOpen)?;
        self.limiter.until_ready().await;
        // Reserve only once the request is admitted: a cancel while waiting on
        // the limiter must not spend local quota.
        let quota = if endpoint == "search" {
            &self.cfg.search_quota
        } else {
            &self.cfg.quota
        };
        quota.reserve(cost)?;
        let result = self.request_once(endpoint, params).await.and_then(|bytes| {
            serde_json::from_slice::<T>(&bytes)
                .map_err(|e| ProviderError::Malformed(truncate(&e.to_string(), 200)))
        });
        match result {
            Ok(value) => {
                attempt.success();
                Ok(value)
            }
            Err(err) => {
                if err.trips_breaker() {
                    attempt.failure();
                } else {
                    attempt.neutral();
                }
                if err == ProviderError::QuotaExhausted {
                    quota.mark_exhausted();
                }
                Err(err)
            }
        }
    }

    async fn request_once(
        &self,
        endpoint: &str,
        params: &[(&str, String)],
    ) -> Result<Vec<u8>, ProviderError> {
        let mut url = url::Url::parse(&format!(
            "{}/{}",
            self.cfg.base_url.trim_end_matches('/'),
            endpoint
        ))
        .map_err(|e| ProviderError::NotConfigured(format!("invalid base URL: {e}")))?;
        {
            let mut q = url.query_pairs_mut();
            for (k, v) in params {
                q.append_pair(k, v);
            }
            q.append_pair("key", &self.api_key);
        }
        let mut response = self
            .cfg
            .http
            .get(url)
            .timeout(self.cfg.request_timeout)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(classify_reqwest)?;
        let status = response.status();
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())
            .map(Duration::from_secs);
        let limit = self.cfg.max_response_bytes;
        if response.content_length().is_some_and(|len| len > limit) {
            return Err(ProviderError::ResponseTooLarge(limit));
        }
        let mut body = Vec::with_capacity(16 * 1024);
        while let Some(chunk) = response.chunk().await.map_err(classify_reqwest)? {
            if body.len() as u64 + chunk.len() as u64 > limit {
                return Err(ProviderError::ResponseTooLarge(limit));
            }
            body.extend_from_slice(&chunk);
        }
        if status.is_success() {
            return Ok(body);
        }
        Err(classify_error_response(status.as_u16(), &body, retry_after))
    }

    async fn search_raw(
        &self,
        request: &SearchRequest,
        kind: &str,
    ) -> Result<SearchResponse, ProviderError> {
        if request.query.trim().is_empty() {
            return Err(ProviderError::BadRequest("empty search query".into()));
        }
        let mut params: Vec<(&str, String)> = vec![
            ("part", "snippet".into()),
            ("type", kind.into()),
            ("q", request.query.clone()),
            ("maxResults", request.max_results.clamp(1, 50).to_string()),
        ];
        if let Some(v) = &request.region_code {
            params.push(("regionCode", v.clone()));
        }
        if let Some(v) = &request.relevance_language {
            params.push(("relevanceLanguage", v.clone()));
        }
        if let Some(v) = &request.order {
            params.push(("order", v.clone()));
        }
        if let Some(v) = &request.page_token {
            params.push(("pageToken", v.clone()));
        }
        if kind == "video" {
            if let Some(ts) = request.published_after.and_then(to_rfc3339) {
                params.push(("publishedAfter", ts));
            }
            if let Some(ts) = request.published_before.and_then(to_rfc3339) {
                params.push(("publishedBefore", ts));
            }
            if let Some(v) = &request.video_duration {
                params.push(("videoDuration", v.clone()));
            }
        }
        self.call("search", &params, 1).await
    }
}

fn classify_reqwest(err: reqwest::Error) -> ProviderError {
    if err.is_timeout() {
        ProviderError::Timeout
    } else {
        ProviderError::Transient(truncate(&err.without_url().to_string(), 200))
    }
}

fn truncate(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

#[derive(Deserialize)]
struct ErrorEnvelope {
    error: Option<ErrorBody>,
}

#[derive(Deserialize)]
struct ErrorBody {
    message: Option<String>,
    #[serde(default)]
    errors: Vec<ErrorItem>,
}

#[derive(Deserialize)]
struct ErrorItem {
    reason: Option<String>,
}

pub(crate) fn classify_error_response(
    status: u16,
    body: &[u8],
    retry_after: Option<Duration>,
) -> ProviderError {
    let parsed = serde_json::from_slice::<ErrorEnvelope>(body)
        .ok()
        .and_then(|e| e.error);
    let message = parsed
        .as_ref()
        .and_then(|e| e.message.clone())
        .map(|m| truncate(&m, 300))
        .unwrap_or_else(|| format!("HTTP {status}"));
    let reasons: Vec<String> = parsed
        .map(|e| e.errors.into_iter().filter_map(|i| i.reason).collect())
        .unwrap_or_default();
    let has = |r: &str| reasons.iter().any(|x| x == r);
    match status {
        400 if has("keyInvalid") || message.contains("API key not valid") => {
            ProviderError::InvalidCredentials
        }
        400 => ProviderError::BadRequest(message),
        401 => ProviderError::InvalidCredentials,
        403 if has("quotaExceeded") || has("dailyLimitExceeded") => ProviderError::QuotaExhausted,
        403 if has("rateLimitExceeded") || has("userRateLimitExceeded") => {
            ProviderError::RateLimited { retry_after }
        }
        403 if has("keyExpired") || has("keyInvalid") => ProviderError::InvalidCredentials,
        403 => ProviderError::Forbidden(message),
        404 => ProviderError::NotFound,
        429 => ProviderError::RateLimited { retry_after },
        500..=599 => ProviderError::Transient(message),
        _ => ProviderError::BadRequest(message),
    }
}

// ---- Wire types (all optional; the API omits fields freely) ----

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct SearchResponse {
    next_page_token: Option<String>,
    page_info: Option<PageInfo>,
    items: Vec<SearchItem>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct PageInfo {
    total_results: Option<i64>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct SearchItem {
    id: Option<SearchId>,
    snippet: Option<Snippet>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct SearchId {
    video_id: Option<String>,
    channel_id: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Snippet {
    published_at: Option<String>,
    channel_id: Option<String>,
    title: Option<String>,
    description: Option<String>,
    thumbnails: Option<Thumbnails>,
    channel_title: Option<String>,
    live_broadcast_content: Option<String>,
    custom_url: Option<String>,
    country: Option<String>,
    default_language: Option<String>,
    default_audio_language: Option<String>,
    category_id: Option<String>,
    video_owner_channel_id: Option<String>,
    resource_id: Option<ResourceId>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ResourceId {
    video_id: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Thumbnails {
    default: Option<Thumb>,
    medium: Option<Thumb>,
    high: Option<Thumb>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Thumb {
    url: Option<String>,
}

impl Thumbnails {
    fn best(&self) -> Option<String> {
        [&self.medium, &self.default, &self.high]
            .into_iter()
            .flatten()
            .find_map(|t| t.url.clone())
            .filter(|u| u.starts_with("https://"))
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ListResponse<T> {
    #[serde(rename = "nextPageToken")]
    next_page_token: Option<String>,
    #[serde(rename = "pageInfo")]
    page_info: Option<PageInfo>,
    items: Vec<T>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ChannelItem {
    id: Option<String>,
    snippet: Option<Snippet>,
    statistics: Option<ChannelStatistics>,
    content_details: Option<ChannelContentDetails>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ChannelStatistics {
    view_count: Option<String>,
    subscriber_count: Option<String>,
    hidden_subscriber_count: Option<bool>,
    video_count: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ChannelContentDetails {
    related_playlists: Option<RelatedPlaylists>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RelatedPlaylists {
    uploads: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct VideoItem {
    id: Option<String>,
    snippet: Option<Snippet>,
    statistics: Option<VideoStatistics>,
    content_details: Option<VideoContentDetails>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct VideoStatistics {
    view_count: Option<String>,
    like_count: Option<String>,
    comment_count: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct VideoContentDetails {
    duration: Option<String>,
    video_id: Option<String>,
    video_published_at: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct PlaylistItemResource {
    snippet: Option<Snippet>,
    content_details: Option<VideoContentDetails>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct PlaylistResource {
    id: Option<String>,
    snippet: Option<Snippet>,
    content_details: Option<PlaylistContentDetails>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct PlaylistContentDetails {
    item_count: Option<i64>,
}

fn parse_count(v: &Option<String>) -> Option<i64> {
    v.as_deref()
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|n| *n >= 0)
}

/// Decodes the HTML entities the search endpoint embeds in titles.
pub(crate) fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        let Some(end) = rest[..rest.len().min(12)].find(';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            e if e.starts_with("#x") || e.starts_with("#X") => u32::from_str_radix(&e[2..], 16)
                .ok()
                .and_then(char::from_u32),
            e if e.starts_with('#') => e[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn clean_text(v: Option<String>, max_chars: usize) -> Option<String> {
    v.map(|s| decode_entities(&s))
        .map(|s| s.chars().take(max_chars).collect::<String>())
        .filter(|s| !s.trim().is_empty())
}

fn normalize_country(v: Option<String>) -> Option<String> {
    v.map(|c| c.trim().to_ascii_uppercase())
        .filter(|c| c.len() == 2 && c.bytes().all(|b| b.is_ascii_uppercase()))
}

fn normalize_search_video(item: SearchItem) -> Option<Video> {
    let id = item
        .id?
        .video_id
        .filter(|i| ynh_domain::is_valid_video_id(i))?;
    let snippet = item.snippet.unwrap_or_default();
    let channel_id = snippet
        .channel_id
        .filter(|c| ynh_domain::is_valid_channel_id(c))?;
    let content_type = match snippet.live_broadcast_content.as_deref() {
        Some("live") => ContentType::Live,
        Some("upcoming") => ContentType::Upcoming,
        _ => ContentType::Unknown,
    };
    Some(Video {
        youtube_id: id,
        channel_youtube_id: channel_id,
        channel_title: clean_text(snippet.channel_title, 200),
        title: clean_text(snippet.title, 300).unwrap_or_default(),
        description: clean_text(snippet.description, 5000),
        thumbnail_url: snippet.thumbnails.as_ref().and_then(Thumbnails::best),
        duration_seconds: None,
        view_count: None,
        like_count: None,
        comment_count: None,
        published_at: snippet.published_at.as_deref().and_then(parse_rfc3339),
        content_type,
        default_language: None,
        default_audio_language: None,
        category_id: None,
        flags: 0,
        source: DataSource::YoutubeDataApi,
    })
}

fn normalize_search_channel(item: SearchItem) -> Option<Channel> {
    let snippet = item.snippet.unwrap_or_default();
    let id = item
        .id
        .and_then(|i| i.channel_id)
        .or(snippet.channel_id.clone())
        .filter(|c| ynh_domain::is_valid_channel_id(c))?;
    let mut ch = Channel::stub(
        id,
        clean_text(snippet.title, 200).unwrap_or_default(),
        DataSource::YoutubeDataApi,
    );
    ch.description = clean_text(snippet.description, 5000);
    ch.avatar_url = snippet.thumbnails.as_ref().and_then(Thumbnails::best);
    ch.published_at = snippet.published_at.as_deref().and_then(parse_rfc3339);
    Some(ch)
}

fn normalize_channel(item: ChannelItem) -> Option<Channel> {
    let id = item.id.filter(|c| ynh_domain::is_valid_channel_id(c))?;
    let snippet = item.snippet.unwrap_or_default();
    let stats = item.statistics.unwrap_or_default();
    let mut ch = Channel::stub(
        id,
        clean_text(snippet.title, 200).unwrap_or_default(),
        DataSource::YoutubeDataApi,
    );
    ch.flags |= flags::DETAILS_FETCHED;
    ch.handle = clean_text(snippet.custom_url, 100);
    ch.description = clean_text(snippet.description, 5000);
    ch.avatar_url = snippet.thumbnails.as_ref().and_then(Thumbnails::best);
    ch.published_at = snippet.published_at.as_deref().and_then(parse_rfc3339);
    ch.country = normalize_country(snippet.country);
    if ch.country.is_some() {
        ch.flags |= flags::COUNTRY_SELF_DECLARED;
    }
    ch.default_language = clean_text(snippet.default_language, 16);
    ch.view_count = parse_count(&stats.view_count);
    ch.video_count = parse_count(&stats.video_count);
    if stats.hidden_subscriber_count == Some(true) {
        ch.flags |= flags::SUBSCRIBERS_HIDDEN;
    } else {
        ch.subscriber_count = parse_count(&stats.subscriber_count);
    }
    ch.uploads_playlist_id = item
        .content_details
        .and_then(|c| c.related_playlists)
        .and_then(|r| r.uploads);
    Some(ch)
}

fn normalize_video(item: VideoItem) -> Option<Video> {
    let id = item.id.filter(|i| ynh_domain::is_valid_video_id(i))?;
    let snippet = item.snippet.unwrap_or_default();
    let channel_id = snippet
        .channel_id
        .clone()
        .filter(|c| ynh_domain::is_valid_channel_id(c))?;
    let stats = item.statistics;
    let duration = item
        .content_details
        .and_then(|c| c.duration)
        .as_deref()
        .and_then(parse_iso8601_duration);
    let mut flags_v = flags::DETAILS_FETCHED;
    let (views, likes, comments) = match &stats {
        Some(s) => (
            parse_count(&s.view_count),
            parse_count(&s.like_count),
            parse_count(&s.comment_count),
        ),
        None => (None, None, None),
    };
    if likes.is_none() {
        flags_v |= flags::LIKES_HIDDEN;
    }
    if comments.is_none() {
        flags_v |= flags::COMMENTS_UNAVAILABLE;
    }
    Some(Video {
        youtube_id: id,
        channel_youtube_id: channel_id,
        channel_title: clean_text(snippet.channel_title, 200),
        title: clean_text(snippet.title, 300).unwrap_or_default(),
        description: clean_text(snippet.description, 5000),
        thumbnail_url: snippet.thumbnails.as_ref().and_then(Thumbnails::best),
        duration_seconds: duration,
        view_count: views,
        like_count: likes,
        comment_count: comments,
        published_at: snippet.published_at.as_deref().and_then(parse_rfc3339),
        content_type: ContentType::classify(snippet.live_broadcast_content.as_deref(), duration),
        default_language: clean_text(snippet.default_language, 16),
        default_audio_language: clean_text(snippet.default_audio_language, 16),
        category_id: clean_text(snippet.category_id, 8),
        flags: flags_v,
        source: DataSource::YoutubeDataApi,
    })
}

fn valid_ids(ids: &[String], check: fn(&str) -> bool) -> Vec<&str> {
    let mut v: Vec<&str> = ids
        .iter()
        .map(String::as_str)
        .filter(|i| check(i))
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

#[async_trait]
impl YoutubeProvider for YoutubeDataApiProvider {
    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            id: PROVIDER_ID,
            display_name: "YouTube Data API v3 (official)",
            real_data: true,
            max_batch_size: MAX_BATCH as u32,
            max_page_size: 50,
            supports_region_filter: true,
            supports_language_filter: true,
            supports_channel_search: true,
            supports_statistics: true,
            allows_metric_history: false,
            policy_note: "Displays current API metadata and statistics. Stored API records expire \
                within 30 days. Subject to the YouTube API Services Developer Policies.",
        }
    }

    fn quota_status(&self) -> QuotaStatus {
        let mut status = self.cfg.quota.status();
        let search = self.cfg.search_quota.status();
        status.search = Some(crate::SearchQuota {
            used_calls: search.used_units,
            daily_limit: search.daily_limit,
            exhausted: search.exhausted,
        });
        status
    }

    async fn search_videos(
        &self,
        request: &SearchRequest,
    ) -> Result<SearchPage<Video>, ProviderError> {
        let raw = self.search_raw(request, "video").await?;
        Ok(SearchPage {
            total_results_estimate: raw.page_info.and_then(|p| p.total_results),
            next_page_token: raw.next_page_token,
            items: raw
                .items
                .into_iter()
                .filter_map(normalize_search_video)
                .collect(),
        })
    }

    async fn search_channels(
        &self,
        request: &SearchRequest,
    ) -> Result<SearchPage<Channel>, ProviderError> {
        let raw = self.search_raw(request, "channel").await?;
        Ok(SearchPage {
            total_results_estimate: raw.page_info.and_then(|p| p.total_results),
            next_page_token: raw.next_page_token,
            items: raw
                .items
                .into_iter()
                .filter_map(normalize_search_channel)
                .collect(),
        })
    }

    async fn get_channels(&self, ids: &[String]) -> Result<Vec<Channel>, ProviderError> {
        let ids = valid_ids(ids, ynh_domain::is_valid_channel_id);
        let mut out = Vec::with_capacity(ids.len());
        for chunk in ids.chunks(MAX_BATCH) {
            let params = [
                ("part", "snippet,statistics,contentDetails".to_string()),
                ("id", chunk.join(",")),
                ("maxResults", MAX_BATCH.to_string()),
            ];
            let resp: ListResponse<ChannelItem> = self.call("channels", &params, 1).await?;
            out.extend(resp.items.into_iter().filter_map(normalize_channel));
        }
        Ok(out)
    }

    async fn get_videos(&self, ids: &[String]) -> Result<Vec<Video>, ProviderError> {
        let ids = valid_ids(ids, ynh_domain::is_valid_video_id);
        let mut out = Vec::with_capacity(ids.len());
        for chunk in ids.chunks(MAX_BATCH) {
            let params = [
                ("part", "snippet,statistics,contentDetails".to_string()),
                ("id", chunk.join(",")),
                ("maxResults", MAX_BATCH.to_string()),
            ];
            let resp: ListResponse<VideoItem> = self.call("videos", &params, 1).await?;
            out.extend(resp.items.into_iter().filter_map(normalize_video));
        }
        Ok(out)
    }

    async fn get_playlist_items(
        &self,
        playlist_id: &str,
        page_token: Option<&str>,
        max_results: u32,
    ) -> Result<SearchPage<PlaylistEntry>, ProviderError> {
        if playlist_id.is_empty()
            || playlist_id.len() > 64
            || !playlist_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(ProviderError::BadRequest("invalid playlist id".into()));
        }
        let mut params = vec![
            ("part", "snippet,contentDetails".to_string()),
            ("playlistId", playlist_id.to_string()),
            ("maxResults", max_results.clamp(1, 50).to_string()),
        ];
        if let Some(t) = page_token {
            params.push(("pageToken", t.to_string()));
        }
        let resp: ListResponse<PlaylistItemResource> =
            self.call("playlistItems", &params, 1).await?;
        let items = resp
            .items
            .into_iter()
            .filter_map(|it| {
                let snippet = it.snippet.unwrap_or_default();
                let details = it.content_details.unwrap_or_default();
                let video_id = details
                    .video_id
                    .or(snippet.resource_id.and_then(|r| r.video_id))
                    .filter(|v| ynh_domain::is_valid_video_id(v))?;
                Some(PlaylistEntry {
                    video_id,
                    title: clean_text(snippet.title, 300),
                    thumbnail_url: snippet.thumbnails.as_ref().and_then(Thumbnails::best),
                    published_at: details
                        .video_published_at
                        .as_deref()
                        .and_then(parse_rfc3339),
                })
            })
            .collect();
        Ok(SearchPage {
            items,
            next_page_token: resp.next_page_token,
            total_results_estimate: resp.page_info.and_then(|p| p.total_results),
        })
    }

    async fn get_channel_playlists(
        &self,
        channel_id: &str,
        page_token: Option<&str>,
    ) -> Result<SearchPage<Playlist>, ProviderError> {
        if !ynh_domain::is_valid_channel_id(channel_id) {
            return Err(ProviderError::BadRequest("invalid channel id".into()));
        }
        let mut params = vec![
            ("part", "snippet,contentDetails".to_string()),
            ("channelId", channel_id.to_string()),
            ("maxResults", "50".to_string()),
        ];
        if let Some(t) = page_token {
            params.push(("pageToken", t.to_string()));
        }
        let resp: ListResponse<PlaylistResource> = self.call("playlists", &params, 1).await?;
        let items = resp
            .items
            .into_iter()
            .filter_map(|p| {
                let snippet = p.snippet.unwrap_or_default();
                Some(Playlist {
                    youtube_id: p.id?,
                    channel_youtube_id: snippet
                        .channel_id
                        .unwrap_or_else(|| channel_id.to_string()),
                    title: clean_text(snippet.title, 300).unwrap_or_default(),
                    item_count: p.content_details.and_then(|c| c.item_count),
                })
            })
            .collect();
        Ok(SearchPage {
            items,
            next_page_token: resp.next_page_token,
            total_results_estimate: resp.page_info.and_then(|p| p.total_results),
        })
    }

    async fn check_connection(&self) -> Result<(), ProviderError> {
        let params = [
            ("part", "id".to_string()),
            ("id", "jNQXAC9IVRw".to_string()),
        ];
        let response: serde_json::Value = self.call("videos", &params, 1).await?;
        if response
            .pointer("/items/0/id")
            .and_then(serde_json::Value::as_str)
            == Some("jNQXAC9IVRw")
        {
            Ok(())
        } else {
            Err(ProviderError::Malformed(
                "YouTube check returned no video metadata".into(),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_entities() {
        assert_eq!(
            decode_entities("Tom &amp; Jerry&#39;s &quot;x&quot;"),
            "Tom & Jerry's \"x\""
        );
        assert_eq!(
            decode_entities("a & b &unknown; &#x41;"),
            "a & b &unknown; A"
        );
    }

    #[test]
    fn classifies_errors() {
        let quota =
            br#"{"error":{"code":403,"message":"quota","errors":[{"reason":"quotaExceeded"}]}}"#;
        assert_eq!(
            classify_error_response(403, quota, None),
            ProviderError::QuotaExhausted
        );
        let key = br#"{"error":{"code":400,"message":"API key not valid. Please pass a valid API key.","errors":[{"reason":"badRequest"}]}}"#;
        assert_eq!(
            classify_error_response(400, key, None),
            ProviderError::InvalidCredentials
        );
        assert!(matches!(
            classify_error_response(503, b"<html>", None),
            ProviderError::Transient(_)
        ));
        assert!(matches!(
            classify_error_response(429, b"", Some(Duration::from_secs(2))),
            ProviderError::RateLimited {
                retry_after: Some(_)
            }
        ));
    }

    #[test]
    fn normalizes_channel_with_hidden_subscribers() {
        let json = r#"{"id":"UC_x5XG1OV2P6uZZ5FSM9Ttw","snippet":{"title":"Google &amp; Co","customUrl":"@google","country":"us","publishedAt":"2007-08-23T00:34:43Z"},
            "statistics":{"viewCount":"100","hiddenSubscriberCount":true,"videoCount":"5"},
            "contentDetails":{"relatedPlaylists":{"uploads":"UU_x5XG1OV2P6uZZ5FSM9Ttw"}}}"#;
        let item: ChannelItem = serde_json::from_str(json).unwrap();
        let ch = normalize_channel(item).unwrap();
        assert_eq!(ch.title, "Google & Co");
        assert_eq!(ch.subscriber_count, None);
        assert!(ch.flags & flags::SUBSCRIBERS_HIDDEN != 0);
        assert_eq!(ch.view_count, Some(100));
        assert_eq!(ch.country.as_deref(), Some("US"));
        assert!(ch.has_details());
    }

    #[test]
    fn normalizes_video_missing_statistics() {
        let json = r#"{"id":"dQw4w9WgXcQ","snippet":{"channelId":"UC_x5XG1OV2P6uZZ5FSM9Ttw","title":"t","liveBroadcastContent":"none"},
            "contentDetails":{"duration":"PT2M"},"statistics":{"viewCount":"42"}}"#;
        let item: VideoItem = serde_json::from_str(json).unwrap();
        let v = normalize_video(item).unwrap();
        assert_eq!(v.view_count, Some(42));
        assert_eq!(v.like_count, None);
        assert_eq!(v.comment_count, None);
        assert!(v.flags & flags::LIKES_HIDDEN != 0);
        assert_eq!(v.content_type, ContentType::ShortForm);
        assert_eq!(v.duration_seconds, Some(120));
    }

    #[test]
    fn rejects_malformed_ids() {
        let json = r#"{"id":"bad id","snippet":{"channelId":"UC_x5XG1OV2P6uZZ5FSM9Ttw"}}"#;
        let item: VideoItem = serde_json::from_str(json).unwrap();
        assert!(normalize_video(item).is_none());
    }
}
