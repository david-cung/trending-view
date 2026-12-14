use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    /// yt-dlp sidecar. Key-free; default for discovery.
    #[default]
    YtDlp,
    /// Official YouTube Data API v3. Requires an API key.
    YoutubeDataApi,
    /// Deterministic mock data for demonstration and tests. Never real data.
    Mock,
}

impl ProviderKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ProviderKind::YtDlp => "yt_dlp",
            ProviderKind::YoutubeDataApi => "youtube_data_api_v3",
            ProviderKind::Mock => "mock",
        }
    }
}

/// User-configurable settings, persisted as JSON in `application_settings`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub provider: ProviderKind,
    /// Absolute path to a yt-dlp binary. Empty = auto-detect (bundled, PATH, common names).
    pub extractor_binary_path: String,
    /// Max concurrent provider requests across all campaigns.
    pub max_concurrent_requests: u32,
    /// Max jobs claimed into memory per campaign runner.
    pub max_pending_jobs: u32,
    /// Capacity of the bounded queue in front of the database writer.
    pub write_queue_capacity: u32,
    /// Records grouped into a single write transaction.
    pub db_batch_size: u32,
    /// Job-level retries for retryable provider errors. The provider itself
    /// never retries, so each attempt is exactly one (logged, charged) request.
    pub retry_attempts: u32,
    pub request_timeout_secs: u32,
    pub max_response_bytes: u64,
    pub requests_per_second: u32,
    pub daily_quota_units: u32,
    pub daily_search_calls: u32,
    /// SQLite page cache per connection, in MiB.
    pub sqlite_cache_mib: u32,
    pub read_connections: u32,
    /// Frontend: max rows kept in the query cache.
    pub frontend_cache_rows: u32,
    pub max_running_campaigns: u32,
    /// Re-fetch channel/video metadata older than this many days.
    pub refresh_after_days: u32,
    /// Provider data not refreshed within this window is considered stale and
    /// eligible for purge (YouTube API Services policies require refresh or
    /// deletion of most stored API data within 30 days).
    pub retention_days: u32,
    pub metrics_history_enabled: bool,
    pub provider_log_retention_days: u32,
    pub theme: String,
    pub language: String,
    pub export_include_descriptions: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        AppSettings {
            provider: ProviderKind::YtDlp,
            extractor_binary_path: String::new(),
            // Keep extractor concurrency low: each yt-dlp search is heavy.
            max_concurrent_requests: 2,
            max_pending_jobs: 1000,
            write_queue_capacity: 1000,
            db_batch_size: 250,
            retry_attempts: 3,
            // yt-dlp searches regularly need >60s on a cold network; API calls are faster.
            request_timeout_secs: 180,
            max_response_bytes: 8 * 1024 * 1024,
            requests_per_second: 5,
            daily_quota_units: 10_000,
            daily_search_calls: 100,
            sqlite_cache_mib: 16,
            read_connections: 3,
            frontend_cache_rows: 2000,
            max_running_campaigns: 2,
            refresh_after_days: 7,
            retention_days: 30,
            metrics_history_enabled: true,
            provider_log_retention_days: 14,
            theme: "dark".into(),
            language: "en".into(),
            export_include_descriptions: false,
        }
    }
}

impl AppSettings {
    /// Clamps every value to a safe range so a malformed IPC payload cannot
    /// configure unbounded resources.
    pub fn sanitized(mut self) -> Self {
        fn clamp(v: &mut u32, lo: u32, hi: u32) {
            *v = (*v).clamp(lo, hi);
        }
        clamp(&mut self.max_concurrent_requests, 1, 16);
        clamp(&mut self.max_pending_jobs, 1, 10_000);
        clamp(&mut self.write_queue_capacity, 16, 10_000);
        clamp(&mut self.db_batch_size, 1, 5_000);
        clamp(&mut self.retry_attempts, 0, 10);
        clamp(&mut self.request_timeout_secs, 2, 600);
        self.max_response_bytes = self.max_response_bytes.clamp(64 * 1024, 64 * 1024 * 1024);
        clamp(&mut self.requests_per_second, 1, 50);
        clamp(&mut self.daily_quota_units, 1, 10_000_000);
        clamp(&mut self.daily_search_calls, 1, 100_000);
        clamp(&mut self.sqlite_cache_mib, 1, 512);
        clamp(&mut self.read_connections, 1, 8);
        clamp(&mut self.frontend_cache_rows, 100, 50_000);
        clamp(&mut self.max_running_campaigns, 1, 8);
        clamp(&mut self.refresh_after_days, 1, 365);
        clamp(&mut self.retention_days, 1, 3650);
        clamp(&mut self.provider_log_retention_days, 1, 365);
        if !matches!(self.theme.as_str(), "dark" | "light") {
            self.theme = "dark".into();
        }
        if !matches!(self.language.as_str(), "en" | "vi") {
            self.language = "en".into();
        }
        if self.extractor_binary_path.len() > 1024 {
            self.extractor_binary_path.truncate(1024);
        }
        // Reject shell metacharacters / NUL — path is passed as a process argv element.
        if self
            .extractor_binary_path
            .chars()
            .any(|c| c == '\0' || c.is_control())
        {
            self.extractor_binary_path.clear();
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_out_of_range_values() {
        let s = AppSettings {
            max_concurrent_requests: 10_000,
            write_queue_capacity: 0,
            language: "fr".into(),
            ..Default::default()
        }
        .sanitized();
        assert_eq!(s.max_concurrent_requests, 16);
        assert_eq!(s.write_queue_capacity, 16);
        assert_eq!(s.language, "en");
    }

    #[test]
    fn partial_json_uses_defaults() {
        let s: AppSettings = serde_json::from_str(r#"{"provider":"youtube_data_api"}"#).unwrap();
        assert_eq!(s.provider, ProviderKind::YoutubeDataApi);
        assert_eq!(s.db_batch_size, 250);
    }
}
