//! yt-dlp provider: key-free YouTube metadata via a supervised sidecar process.

mod process;

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;
use ynh_domain::{flags, Channel, ContentType, DataSource, Playlist, Video};

use crate::{
    PlaylistEntry, ProviderCapabilities, ProviderConfig, ProviderError, QuotaStatus, SearchPage,
    SearchRequest, YoutubeProvider,
};
use process::{resolve_binary, ProcessLimits, ProcessRunner};

pub const PROVIDER_ID: &str = "yt_dlp";
/// Soft cost per yt-dlp invocation against the local daily budget (not Google units).
const UNIT_COST: u32 = 1;

pub use process::resolve_binary as resolve_ytdlp_binary;

pub struct YtDlpProvider {
    runner: ProcessRunner,
    quota: Arc<crate::QuotaTracker>,
}

impl YtDlpProvider {
    pub fn new(cfg: &ProviderConfig) -> Result<Self, ProviderError> {
        let binary = resolve_binary(cfg.extractor_binary.as_ref().and_then(|p| p.to_str()))?;
        let limits = ProcessLimits {
            // Full video extract / flat search regularly exceeds 60–90s under load.
            timeout: cfg.request_timeout.max(std::time::Duration::from_secs(180)),
            max_stdout_bytes: cfg.max_response_bytes,
            max_processes: cfg.max_extractor_processes.clamp(1, 4) as usize,
        };
        Ok(YtDlpProvider {
            runner: ProcessRunner::new(binary, limits)?,
            quota: cfg.quota.clone(),
        })
    }

    fn admit(&self) -> Result<(), ProviderError> {
        self.quota.reserve(UNIT_COST)
    }
}

fn opt_i64(v: &Value, key: &str) -> Option<i64> {
    v.get(key).and_then(|x| {
        x.as_i64()
            .or_else(|| x.as_u64().map(|u| u as i64))
            .or_else(|| x.as_f64().map(|f| f as i64))
            .or_else(|| x.as_str().and_then(|s| s.parse().ok()))
    })
}

fn opt_str(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(|x| x.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn parse_yyyymmdd(s: &str) -> Option<i64> {
    if s.len() != 8 {
        return None;
    }
    let y: i32 = s[0..4].parse().ok()?;
    let m: u32 = s[4..6].parse().ok()?;
    let d: u32 = s[6..8].parse().ok()?;
    let date = chrono::NaiveDate::from_ymd_opt(y, m, d)?;
    Some(date.and_hms_opt(0, 0, 0)?.and_utc().timestamp())
}

fn upload_date_ts(v: &Value) -> Option<i64> {
    opt_str(v, "upload_date")
        .and_then(|s| parse_yyyymmdd(&s))
        .or_else(|| opt_i64(v, "timestamp"))
}

fn thumbnail(v: &Value) -> Option<String> {
    if let Some(t) = opt_str(v, "thumbnail") {
        return Some(t);
    }
    v.get("thumbnails")
        .and_then(|t| t.as_array())
        .and_then(|arr| arr.last())
        .and_then(|t| opt_str(t, "url"))
}

fn video_from_json(v: &Value) -> Option<Video> {
    let id = opt_str(v, "id").filter(|s| ynh_domain::is_valid_video_id(s))?;
    let channel_id = opt_str(v, "channel_id")
        .or_else(|| opt_str(v, "uploader_id"))
        .filter(|s| ynh_domain::is_valid_channel_id(s))?;
    let title = opt_str(v, "title").unwrap_or_else(|| id.clone());
    let duration = opt_i64(v, "duration");
    let live = opt_str(v, "live_status");
    let mut flags = flags::DETAILS_FETCHED;
    let like = opt_i64(v, "like_count");
    if like.is_none() {
        flags |= flags::LIKES_HIDDEN;
    }
    let comments = opt_i64(v, "comment_count");
    if comments.is_none() {
        flags |= flags::COMMENTS_UNAVAILABLE;
    }
    Some(Video {
        youtube_id: id,
        channel_youtube_id: channel_id,
        channel_title: opt_str(v, "channel").or_else(|| opt_str(v, "uploader")),
        title,
        description: opt_str(v, "description"),
        thumbnail_url: thumbnail(v),
        duration_seconds: duration,
        view_count: opt_i64(v, "view_count"),
        like_count: like,
        comment_count: comments,
        published_at: upload_date_ts(v),
        content_type: ContentType::classify(live.as_deref(), duration),
        default_language: opt_str(v, "language"),
        default_audio_language: None,
        category_id: None,
        flags,
        source: DataSource::YtDlp,
    })
}

fn channel_from_playlist_json(v: &Value) -> Option<Channel> {
    let id = opt_str(v, "channel_id")
        .or_else(|| opt_str(v, "id").filter(|s| ynh_domain::is_valid_channel_id(s)))
        .or_else(|| opt_str(v, "uploader_id").filter(|s| ynh_domain::is_valid_channel_id(s)))?;
    let title = opt_str(v, "channel")
        .or_else(|| opt_str(v, "uploader"))
        .or_else(|| opt_str(v, "title").map(|t| t.trim_end_matches(" - Videos").to_string()))
        .unwrap_or_else(|| id.clone());
    let subs = opt_i64(v, "channel_follower_count");
    let mut flags = flags::DETAILS_FETCHED;
    if subs.is_none() {
        flags |= flags::SUBSCRIBERS_HIDDEN;
    }
    Some(Channel {
        youtube_id: id.clone(),
        title,
        handle: None,
        description: opt_str(v, "description"),
        avatar_url: thumbnail(v),
        subscriber_count: subs,
        view_count: None,
        video_count: opt_i64(v, "playlist_count"),
        country: None,
        default_language: None,
        uploads_playlist_id: ynh_domain::uploads_playlist_for(&id),
        published_at: None,
        flags,
        source: DataSource::YtDlp,
    })
}

fn channel_stub_from_search_entry(v: &Value) -> Option<Channel> {
    let id = opt_str(v, "id")
        .or_else(|| opt_str(v, "channel_id"))
        .filter(|s| ynh_domain::is_valid_channel_id(s))?;
    let title = opt_str(v, "title")
        .or_else(|| opt_str(v, "channel"))
        .unwrap_or_else(|| id.clone());
    let subs = opt_i64(v, "channel_follower_count");
    let mut flags = 0;
    if subs.is_none() {
        flags |= flags::SUBSCRIBERS_HIDDEN;
    } else {
        flags |= flags::DETAILS_FETCHED;
    }
    Some(Channel {
        youtube_id: id.clone(),
        title,
        handle: None,
        description: None,
        avatar_url: thumbnail(v),
        subscriber_count: subs,
        view_count: None,
        video_count: None,
        country: None,
        default_language: None,
        uploads_playlist_id: ynh_domain::uploads_playlist_for(&id),
        published_at: None,
        flags,
        source: DataSource::YtDlp,
    })
}

fn playlist_entry(v: &Value) -> Option<PlaylistEntry> {
    let id = opt_str(v, "id").filter(|s| ynh_domain::is_valid_video_id(s))?;
    Some(PlaylistEntry {
        video_id: id,
        title: opt_str(v, "title"),
        thumbnail_url: thumbnail(v),
        published_at: upload_date_ts(v),
    })
}

fn search_window(req: &SearchRequest) -> (u32, u32, Option<String>) {
    let page_size = req.max_results.clamp(1, 8);
    let start: u32 = req
        .page_token
        .as_deref()
        .and_then(|t| t.parse().ok())
        .unwrap_or(1)
        .max(1);
    let end = start.saturating_add(page_size).saturating_sub(1);
    let next = Some((end + 1).to_string());
    (start, end, next)
}

fn encode_query(q: &str) -> String {
    url::form_urlencoded::byte_serialize(q.as_bytes()).collect()
}

#[async_trait]
impl YoutubeProvider for YtDlpProvider {
    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            id: PROVIDER_ID,
            display_name: "yt-dlp (key-free)",
            real_data: true,
            max_batch_size: 10,
            // Small pages: each result needs a metadata extract (~2–8s each after flat discovery).
            max_page_size: 8,
            supports_region_filter: false,
            supports_language_filter: false,
            supports_channel_search: true,
            supports_statistics: true,
            allows_metric_history: true,
            policy_note: "Uses yt-dlp against publicly reachable YouTube pages. No Google API key. Respect rate limits; stop on access denial. Not a complete census of YouTube.",
        }
    }

    fn quota_status(&self) -> QuotaStatus {
        self.quota.status()
    }

    async fn search_videos(
        &self,
        request: &SearchRequest,
    ) -> Result<SearchPage<Video>, ProviderError> {
        // Two-phase: flat search for ids (cheap), then one multi-URL --print enrich.
        // A single `ytsearchN:… --print %()j` was timing out (30s) under concurrent load.
        let (start, end, next) = search_window(request);
        let target = format!("ytsearch{end}:{}", request.query);
        let start_s = start.to_string();
        let end_s = end.to_string();
        self.admit()?;
        let flat = self
            .runner
            .run_bytes(&[
                "--skip-download",
                "--no-warnings",
                "--flat-playlist",
                "-J",
                "--socket-timeout",
                "30",
                "--playlist-start",
                &start_s,
                "--playlist-end",
                &end_s,
                &target,
            ])
            .await?;
        let root: Value = serde_json::from_slice(&flat)
            .map_err(|e| ProviderError::Malformed(format!("flat search JSON: {e}")))?;
        let mut ids = Vec::new();
        if let Some(entries) = root.get("entries").and_then(|e| e.as_array()) {
            for e in entries {
                if let Some(id) = opt_str(e, "id").filter(|s| ynh_domain::is_valid_video_id(s)) {
                    ids.push(id);
                }
            }
        }
        if ids.is_empty() {
            return Ok(SearchPage {
                items: Vec::new(),
                next_page_token: next,
                total_results_estimate: None,
            });
        }

        let urls: Vec<String> = ids
            .iter()
            .map(|id| format!("https://www.youtube.com/watch?v={id}"))
            .collect();
        let mut args: Vec<String> = vec![
            "--skip-download".into(),
            "--no-warnings".into(),
            "--ignore-no-formats-error".into(),
            "--socket-timeout".into(),
            "30".into(),
            "--print".into(),
            "%()j".into(),
        ];
        args.extend(urls);
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        self.admit()?;
        let lines = self.runner.run_json_lines(&arg_refs).await?;
        let mut items = Vec::with_capacity(lines.len());
        for v in lines {
            if let Some(video) = video_from_json(&v) {
                items.push(video);
            }
        }
        Ok(SearchPage {
            items,
            next_page_token: next,
            total_results_estimate: None,
        })
    }

    async fn search_channels(
        &self,
        request: &SearchRequest,
    ) -> Result<SearchPage<Channel>, ProviderError> {
        let (start, end, next) = search_window(request);
        let q = encode_query(&request.query);
        let url = format!("https://www.youtube.com/results?search_query={q}&sp=EgIQAg%3D%3D");
        let start_s = start.to_string();
        let end_s = end.to_string();
        self.admit()?;
        let bytes = self
            .runner
            .run_bytes(&[
                "--skip-download",
                "--no-warnings",
                "--flat-playlist",
                "-J",
                "--playlist-start",
                &start_s,
                "--playlist-end",
                &end_s,
                &url,
            ])
            .await?;
        let root: Value = serde_json::from_slice(&bytes)
            .map_err(|e| ProviderError::Malformed(format!("channel search JSON: {e}")))?;
        let mut items = Vec::new();
        if let Some(entries) = root.get("entries").and_then(|e| e.as_array()) {
            for e in entries {
                if let Some(ch) = channel_stub_from_search_entry(e) {
                    items.push(ch);
                }
            }
        }
        Ok(SearchPage {
            items,
            next_page_token: next,
            total_results_estimate: None,
        })
    }

    async fn get_channels(&self, ids: &[String]) -> Result<Vec<Channel>, ProviderError> {
        let mut out = Vec::with_capacity(ids.len());
        for id in ids.iter().take(self.capabilities().max_batch_size as usize) {
            if !ynh_domain::is_valid_channel_id(id) {
                continue;
            }
            let url = format!("https://www.youtube.com/channel/{id}");
            self.admit()?;
            match self
                .runner
                .run_bytes(&[
                    "--skip-download",
                    "--no-warnings",
                    "--flat-playlist",
                    "-J",
                    "--playlist-end",
                    "1",
                    &url,
                ])
                .await
            {
                Ok(bytes) => {
                    if let Ok(root) = serde_json::from_slice::<Value>(&bytes) {
                        if let Some(ch) = channel_from_playlist_json(&root) {
                            out.push(ch);
                        }
                    }
                }
                Err(ProviderError::NotFound) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(out)
    }

    async fn get_videos(&self, ids: &[String]) -> Result<Vec<Video>, ProviderError> {
        let mut out = Vec::with_capacity(ids.len());
        for id in ids.iter().take(self.capabilities().max_batch_size as usize) {
            if !ynh_domain::is_valid_video_id(id) {
                continue;
            }
            let url = format!("https://www.youtube.com/watch?v={id}");
            self.admit()?;
            match self
                .runner
                .run_json_lines(&[
                    "--skip-download",
                    "--no-warnings",
                    "--ignore-no-formats-error",
                    "--socket-timeout",
                    "20",
                    "--print",
                    "%()j",
                    &url,
                ])
                .await
            {
                Ok(lines) => {
                    if let Some(v) = lines.first().and_then(video_from_json) {
                        out.push(v);
                    }
                }
                Err(ProviderError::NotFound) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(out)
    }

    async fn get_playlist_items(
        &self,
        playlist_id: &str,
        page_token: Option<&str>,
        max_results: u32,
    ) -> Result<SearchPage<PlaylistEntry>, ProviderError> {
        let start: u32 = page_token.and_then(|t| t.parse().ok()).unwrap_or(1).max(1);
        let page = max_results.clamp(1, 50);
        let end = start.saturating_add(page).saturating_sub(1);
        let url = if let Some(rest) = playlist_id.strip_prefix("UU") {
            format!("https://www.youtube.com/channel/UC{rest}/videos")
        } else if playlist_id.starts_with("UC") && ynh_domain::is_valid_channel_id(playlist_id) {
            format!("https://www.youtube.com/channel/{playlist_id}/videos")
        } else {
            format!("https://www.youtube.com/playlist?list={playlist_id}")
        };
        let start_s = start.to_string();
        let end_s = end.to_string();
        self.admit()?;
        let bytes = self
            .runner
            .run_bytes(&[
                "--skip-download",
                "--no-warnings",
                "--flat-playlist",
                "-J",
                "--playlist-start",
                &start_s,
                "--playlist-end",
                &end_s,
                &url,
            ])
            .await?;
        let root: Value = serde_json::from_slice(&bytes)
            .map_err(|e| ProviderError::Malformed(format!("playlist JSON: {e}")))?;
        let mut items = Vec::new();
        if let Some(entries) = root.get("entries").and_then(|e| e.as_array()) {
            for e in entries {
                if let Some(item) = playlist_entry(e) {
                    items.push(item);
                }
            }
        }
        Ok(SearchPage {
            items,
            next_page_token: Some((end + 1).to_string()),
            total_results_estimate: opt_i64(&root, "playlist_count"),
        })
    }

    async fn get_channel_playlists(
        &self,
        _channel_id: &str,
        _page_token: Option<&str>,
    ) -> Result<SearchPage<Playlist>, ProviderError> {
        Err(ProviderError::Unsupported(
            "yt-dlp provider does not list channel playlists; uploads use /videos".into(),
        ))
    }

    async fn check_connection(&self) -> Result<(), ProviderError> {
        self.admit()?;
        let out = self
            .runner
            .run_bytes(&[
                "--skip-download",
                "--no-warnings",
                "--flat-playlist",
                "-J",
                "--socket-timeout",
                "15",
                "ytsearch1:NASA",
            ])
            .await?;
        let result: Value = serde_json::from_slice(&out)
            .map_err(|_| ProviderError::Malformed("YouTube check returned invalid JSON".into()))?;
        let has_video = result
            .get("entries")
            .and_then(Value::as_array)
            .is_some_and(|entries| {
                entries.iter().any(|entry| {
                    entry
                        .get("id")
                        .and_then(Value::as_str)
                        .is_some_and(ynh_domain::is_valid_video_id)
                })
            });
        if has_video {
            Ok(())
        } else {
            Err(ProviderError::Malformed(
                "YouTube check returned no video".into(),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_print_json_video() {
        let v = json!({
            "id": "O7LUJ0ZCPFg",
            "channel_id": "UCeevOkOum6Oj44lVZQdzaCg",
            "channel": "FlygonHG",
            "title": "Test",
            "view_count": 100,
            "duration": 120,
            "upload_date": "20261130",
            "channel_follower_count": 456000,
            "like_count": 10,
            "comment_count": 2,
            "thumbnail": "https://i.ytimg.com/vi/O7LUJ0ZCPFg/hqdefault.jpg"
        });
        let video = video_from_json(&v).unwrap();
        assert_eq!(video.youtube_id, "O7LUJ0ZCPFg");
        assert_eq!(video.channel_youtube_id, "UCeevOkOum6Oj44lVZQdzaCg");
        assert_eq!(video.view_count, Some(100));
        assert_eq!(video.source, DataSource::YtDlp);
    }

    #[test]
    fn rejects_incomplete_flat_search_entry() {
        let v = json!({"id": "O7LUJ0ZCPFg", "title": "x", "duration": 10});
        assert!(video_from_json(&v).is_none());
    }
}
