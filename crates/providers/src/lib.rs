//! Provider layer: every external data-source call goes through [`YoutubeProvider`].
//!
//! Implementations:
//! - [`ytdlp::YtDlpProvider`]: key-free yt-dlp sidecar (default).
//! - [`youtube::YoutubeDataApiProvider`]: official YouTube Data API v3 (optional).
//! - [`mock::MockProvider`]: deterministic demonstration / test data.
//!
//! New sources are added through [`ProviderRegistry`].

pub mod circuit;
pub mod mock;
pub mod quota;
pub mod youtube;
pub mod ytdlp;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde::Serialize;
use thiserror::Error;
use ynh_domain::{Channel, Playlist, Video};

pub use quota::{QuotaStatus, QuotaTracker, SearchQuota};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchRequest {
    pub query: String,
    /// `regionCode`: biases results to a region. Not the channel's country.
    pub region_code: Option<String>,
    /// `relevanceLanguage`: biases results; does not guarantee language.
    pub relevance_language: Option<String>,
    pub published_after: Option<i64>,
    pub published_before: Option<i64>,
    /// `short` | `medium` | `long` (video search only).
    pub video_duration: Option<String>,
    /// `relevance` | `viewCount` | `date` | `rating`.
    pub order: Option<String>,
    pub page_token: Option<String>,
    pub max_results: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchPage<T> {
    pub items: Vec<T>,
    pub next_page_token: Option<String>,
    /// Provider-reported estimate; the Data API caps and approximates this value.
    pub total_results_estimate: Option<i64>,
}

/// Uploads/playlist page entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistEntry {
    pub video_id: String,
    pub title: Option<String>,
    pub thumbnail_url: Option<String>,
    pub published_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProviderCapabilities {
    pub id: &'static str,
    pub display_name: &'static str,
    pub real_data: bool,
    pub max_batch_size: u32,
    pub max_page_size: u32,
    pub supports_region_filter: bool,
    pub supports_language_filter: bool,
    pub supports_channel_search: bool,
    pub supports_statistics: bool,
    /// Whether historical snapshots/derived metrics are permitted by this source's
    /// terms. Displayed to users together with a policy note.
    pub allows_metric_history: bool,
    pub policy_note: &'static str,
}

#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum ProviderError {
    #[error("API quota exhausted")]
    QuotaExhausted,
    #[error("rate limited by provider")]
    RateLimited { retry_after: Option<Duration> },
    #[error("invalid or missing API credentials")]
    InvalidCredentials,
    #[error("access forbidden: {0}")]
    Forbidden(String),
    #[error("not found")]
    NotFound,
    #[error("bad request: {0}")]
    BadRequest(String),
    #[error("transient provider error: {0}")]
    Transient(String),
    #[error("request timed out")]
    Timeout,
    #[error("circuit breaker open; provider temporarily disabled")]
    CircuitOpen,
    #[error("malformed provider response: {0}")]
    Malformed(String),
    #[error("provider response exceeded {0} bytes")]
    ResponseTooLarge(u64),
    #[error("provider not configured: {0}")]
    NotConfigured(String),
    #[error("extractor unavailable: {0}")]
    ExtractorUnavailable(String),
    #[error("access denied: {0}")]
    AccessDenied(String),
    #[error("unsupported by provider: {0}")]
    Unsupported(String),
}

impl ProviderError {
    /// Errors that are worth retrying (with backoff) by the job queue.
    pub fn is_retryable(&self) -> bool {
        matches!(
            self,
            ProviderError::RateLimited { .. }
                | ProviderError::Transient(_)
                | ProviderError::Timeout
        )
    }

    /// Errors that count as provider-health failures for the circuit breaker.
    pub fn trips_breaker(&self) -> bool {
        matches!(
            self,
            ProviderError::Transient(_) | ProviderError::Timeout | ProviderError::Malformed(_)
        )
    }

    /// Errors that mean the whole campaign must halt (not just this job).
    pub fn is_fatal_for_campaign(&self) -> bool {
        matches!(
            self,
            ProviderError::QuotaExhausted
                | ProviderError::InvalidCredentials
                | ProviderError::NotConfigured(_)
                | ProviderError::ExtractorUnavailable(_)
                | ProviderError::AccessDenied(_)
        )
    }

    pub fn code(&self) -> &'static str {
        match self {
            ProviderError::QuotaExhausted => "quota_exhausted",
            ProviderError::RateLimited { .. } => "rate_limited",
            ProviderError::InvalidCredentials => "invalid_credentials",
            ProviderError::Forbidden(_) => "forbidden",
            ProviderError::NotFound => "not_found",
            ProviderError::BadRequest(_) => "bad_request",
            ProviderError::Transient(_) => "transient",
            ProviderError::Timeout => "timeout",
            ProviderError::CircuitOpen => "circuit_open",
            ProviderError::Malformed(_) => "malformed",
            ProviderError::ResponseTooLarge(_) => "response_too_large",
            ProviderError::NotConfigured(_) => "not_configured",
            ProviderError::ExtractorUnavailable(_) => "extractor_unavailable",
            ProviderError::AccessDenied(_) => "access_denied",
            ProviderError::Unsupported(_) => "unsupported",
        }
    }
}

/// Abstraction over an authorized YouTube metadata source.
///
/// Object-safe via `async_trait` so the engine can hold `Arc<dyn YoutubeProvider>`.
#[async_trait]
pub trait YoutubeProvider: Send + Sync {
    fn capabilities(&self) -> ProviderCapabilities;

    fn quota_status(&self) -> QuotaStatus;

    async fn search_videos(
        &self,
        request: &SearchRequest,
    ) -> Result<SearchPage<Video>, ProviderError>;

    async fn search_channels(
        &self,
        request: &SearchRequest,
    ) -> Result<SearchPage<Channel>, ProviderError>;

    /// Batch lookup. Missing IDs (deleted/private) are simply absent from the result.
    async fn get_channels(&self, ids: &[String]) -> Result<Vec<Channel>, ProviderError>;

    async fn get_videos(&self, ids: &[String]) -> Result<Vec<Video>, ProviderError>;

    async fn get_playlist_items(
        &self,
        playlist_id: &str,
        page_token: Option<&str>,
        max_results: u32,
    ) -> Result<SearchPage<PlaylistEntry>, ProviderError>;

    async fn get_channel_playlists(
        &self,
        channel_id: &str,
        page_token: Option<&str>,
    ) -> Result<SearchPage<Playlist>, ProviderError>;

    /// Cheap request used by the settings screen to verify credentials.
    async fn check_connection(&self) -> Result<(), ProviderError>;
}

/// Construction parameters shared by all providers.
#[derive(Clone)]
pub struct ProviderConfig {
    pub http: reqwest::Client,
    pub api_key: Option<String>,
    pub base_url: String,
    /// Per-request deadline (applied to each request, so settings changes take
    /// effect without rebuilding the shared HTTP client).
    pub request_timeout: Duration,
    pub max_response_bytes: u64,
    pub requests_per_second: u32,
    pub quota: Arc<QuotaTracker>,
    pub search_quota: Arc<QuotaTracker>,
    /// Optional absolute path to yt-dlp (empty / None = auto-detect).
    pub extractor_binary: Option<PathBuf>,
    /// Max concurrent yt-dlp child processes.
    pub max_extractor_processes: u32,
}

impl std::fmt::Debug for ProviderConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderConfig")
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .field("base_url", &self.base_url)
            .field("request_timeout", &self.request_timeout)
            .field("extractor_binary", &self.extractor_binary)
            .finish_non_exhaustive()
    }
}

pub type ProviderFactory =
    Box<dyn Fn(&ProviderConfig) -> Result<Arc<dyn YoutubeProvider>, ProviderError> + Send + Sync>;

/// Registry of provider constructors, keyed by provider id.
pub struct ProviderRegistry {
    factories: BTreeMap<&'static str, ProviderFactory>,
}

impl Default for ProviderRegistry {
    fn default() -> Self {
        let mut r = ProviderRegistry {
            factories: BTreeMap::new(),
        };
        r.register(
            ytdlp::PROVIDER_ID,
            Box::new(|cfg| {
                Ok(Arc::new(ytdlp::YtDlpProvider::new(cfg)?) as Arc<dyn YoutubeProvider>)
            }),
        );
        r.register(
            youtube::PROVIDER_ID,
            Box::new(|cfg| {
                Ok(Arc::new(youtube::YoutubeDataApiProvider::new(cfg.clone())?)
                    as Arc<dyn YoutubeProvider>)
            }),
        );
        r.register(
            mock::PROVIDER_ID,
            Box::new(|cfg| {
                Ok(Arc::new(mock::MockProvider::new(
                    mock::MockOptions::default(),
                    cfg.quota.clone(),
                )) as Arc<dyn YoutubeProvider>)
            }),
        );
        r
    }
}

impl ProviderRegistry {
    pub fn register(&mut self, id: &'static str, factory: ProviderFactory) {
        self.factories.insert(id, factory);
    }

    pub fn ids(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.factories.keys().copied()
    }

    pub fn create(
        &self,
        id: &str,
        config: &ProviderConfig,
    ) -> Result<Arc<dyn YoutubeProvider>, ProviderError> {
        let factory = self
            .factories
            .get(id)
            .ok_or_else(|| ProviderError::NotConfigured(format!("unknown provider {id}")))?;
        factory(config)
    }
}

/// Bounded exponential backoff with deterministic jitter derived from the clock.
pub fn backoff_delay(attempt: u32, base: Duration, cap: Duration) -> Duration {
    let exp = base.saturating_mul(1u32 << attempt.min(16));
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let jitter = Duration::from_millis(u64::from(nanos % 250));
    exp.saturating_add(jitter).min(cap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_is_bounded() {
        let cap = Duration::from_secs(5);
        assert!(backoff_delay(0, Duration::from_millis(100), cap) < Duration::from_millis(400));
        assert_eq!(backoff_delay(30, Duration::from_millis(100), cap), cap);
    }

    #[test]
    fn error_classification() {
        assert!(ProviderError::Timeout.is_retryable());
        assert!(!ProviderError::QuotaExhausted.is_retryable());
        assert!(ProviderError::QuotaExhausted.is_fatal_for_campaign());
        assert!(!ProviderError::NotFound.trips_breaker());
    }

    #[test]
    fn registry_contains_builtin_providers() {
        let r = ProviderRegistry::default();
        let ids: Vec<_> = r.ids().collect();
        assert!(ids.contains(&"mock"));
        assert!(ids.contains(&"youtube_data_api_v3"));
        assert!(ids.contains(&"yt_dlp"));
    }
}
