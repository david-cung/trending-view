use std::sync::Arc;

use async_trait::async_trait;
use ynh_domain::{Channel, Playlist, Video};
use ynh_providers::{
    PlaylistEntry, ProviderCapabilities, ProviderError, QuotaStatus, QuotaTracker, SearchPage,
    SearchRequest, YoutubeProvider,
};

pub const PROVIDER_ID: &str = "unconfigured";

/// Stand-in used when the selected provider cannot be constructed (e.g. missing
/// API key). Every call fails with `NotConfigured`, which fails campaigns
/// with an actionable message instead of silently using other data.
pub struct Unconfigured {
    quota: Arc<QuotaTracker>,
    reason: String,
}

impl Unconfigured {
    pub fn new(quota: Arc<QuotaTracker>, reason: &str) -> Self {
        Unconfigured {
            quota,
            reason: reason.to_string(),
        }
    }

    fn err<T>(&self) -> Result<T, ProviderError> {
        Err(ProviderError::NotConfigured(self.reason.clone()))
    }
}

#[async_trait]
impl YoutubeProvider for Unconfigured {
    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            id: PROVIDER_ID,
            display_name: "Not configured",
            real_data: false,
            max_batch_size: 0,
            max_page_size: 0,
            supports_region_filter: false,
            supports_language_filter: false,
            supports_channel_search: false,
            supports_statistics: false,
            allows_metric_history: false,
            policy_note: "Configure a provider in Settings.",
        }
    }

    fn quota_status(&self) -> QuotaStatus {
        self.quota.status()
    }

    async fn search_videos(&self, _: &SearchRequest) -> Result<SearchPage<Video>, ProviderError> {
        self.err()
    }

    async fn search_channels(
        &self,
        _: &SearchRequest,
    ) -> Result<SearchPage<Channel>, ProviderError> {
        self.err()
    }

    async fn get_channels(&self, _: &[String]) -> Result<Vec<Channel>, ProviderError> {
        self.err()
    }

    async fn get_videos(&self, _: &[String]) -> Result<Vec<Video>, ProviderError> {
        self.err()
    }

    async fn get_playlist_items(
        &self,
        _: &str,
        _: Option<&str>,
        _: u32,
    ) -> Result<SearchPage<PlaylistEntry>, ProviderError> {
        self.err()
    }

    async fn get_channel_playlists(
        &self,
        _: &str,
        _: Option<&str>,
    ) -> Result<SearchPage<Playlist>, ProviderError> {
        self.err()
    }

    async fn check_connection(&self) -> Result<(), ProviderError> {
        self.err()
    }
}
