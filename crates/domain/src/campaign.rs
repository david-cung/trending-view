use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::model::{Channel, ContentType, Video};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CampaignState {
    Created,
    Queued,
    Running,
    Pausing,
    Paused,
    Stopping,
    Stopped,
    Completed,
    Failed,
    QuotaExhausted,
}

impl CampaignState {
    pub const ALL: [CampaignState; 10] = [
        CampaignState::Created,
        CampaignState::Queued,
        CampaignState::Running,
        CampaignState::Pausing,
        CampaignState::Paused,
        CampaignState::Stopping,
        CampaignState::Stopped,
        CampaignState::Completed,
        CampaignState::Failed,
        CampaignState::QuotaExhausted,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            CampaignState::Created => "CREATED",
            CampaignState::Queued => "QUEUED",
            CampaignState::Running => "RUNNING",
            CampaignState::Pausing => "PAUSING",
            CampaignState::Paused => "PAUSED",
            CampaignState::Stopping => "STOPPING",
            CampaignState::Stopped => "STOPPED",
            CampaignState::Completed => "COMPLETED",
            CampaignState::Failed => "FAILED",
            CampaignState::QuotaExhausted => "QUOTA_EXHAUSTED",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.as_str() == value)
    }

    /// States in which a runner may be active.
    pub fn is_active(self) -> bool {
        matches!(
            self,
            CampaignState::Queued
                | CampaignState::Running
                | CampaignState::Pausing
                | CampaignState::Stopping
        )
    }

    /// States from which `start`/`resume` is permitted. A completed campaign may be
    /// restarted (e.g. after retrying failed jobs); it completes again if no work remains.
    pub fn can_start(self) -> bool {
        matches!(
            self,
            CampaignState::Created
                | CampaignState::Paused
                | CampaignState::Failed
                | CampaignState::QuotaExhausted
                | CampaignState::Stopped
                | CampaignState::Completed
        )
    }

    pub fn can_transition_to(self, next: CampaignState) -> bool {
        use CampaignState::*;
        match (self, next) {
            (a, b) if a == b => false,
            (s, Queued) => s.can_start(),
            (Queued, Running) => true,
            (Queued, Paused | Stopped) => true,
            (Running, Pausing | Stopping | Completed | Failed | QuotaExhausted) => true,
            (Pausing, Paused | Stopping | Failed | QuotaExhausted | Completed) => true,
            (Stopping, Stopped | Failed) => true,
            (Created | Paused | Failed | QuotaExhausted, Stopped) => true,
            // Crash recovery / shutdown: an interrupted active campaign becomes PAUSED.
            (Running | Stopping, Paused) => true,
            _ => false,
        }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
#[error("invalid campaign state transition from {from:?} to {to:?}")]
pub struct InvalidTransition {
    pub from: CampaignState,
    pub to: CampaignState,
}

pub fn check_transition(from: CampaignState, to: CampaignState) -> Result<(), InvalidTransition> {
    if from.can_transition_to(to) {
        Ok(())
    } else {
        Err(InvalidTransition { from, to })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SearchKind {
    #[default]
    Video,
    Channel,
}

impl SearchKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SearchKind::Video => "video",
            SearchKind::Channel => "channel",
        }
    }
}

/// Content-type preference for a discovery campaign.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ContentFilter {
    #[default]
    Any,
    /// Regular (long-form) uploads only.
    LongForm,
    /// Short-form uploads only (duration heuristic).
    ShortForm,
    Live,
}

impl ContentFilter {
    pub fn accepts(self, content_type: ContentType) -> bool {
        match self {
            ContentFilter::Any => true,
            ContentFilter::LongForm => content_type == ContentType::Video,
            ContentFilter::ShortForm => content_type == ContentType::ShortForm,
            ContentFilter::Live => {
                matches!(content_type, ContentType::Live | ContentType::Upcoming)
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum KeywordStrategy {
    /// Only the user's seed keywords.
    Manual,
    /// Seed keywords plus the selected niche dictionary.
    #[default]
    NicheDictionary,
    /// Dictionary plus seed x modifier combinations.
    Combinations,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CampaignConfig {
    pub name: String,
    /// Search region (`regionCode`). This is *not* the channel's country.
    pub region_code: Option<String>,
    /// Relevance language (`relevanceLanguage`), ISO 639-1.
    pub language: Option<String>,
    pub niche_slug: Option<String>,
    pub seed_keywords: Vec<String>,
    pub keyword_strategy: KeywordStrategy,
    pub max_keywords: u32,
    pub search_kinds: Vec<SearchKind>,
    pub target_channels: u32,
    pub min_subscribers: Option<i64>,
    pub max_subscribers: Option<i64>,
    pub min_video_views: Option<i64>,
    pub min_duration_seconds: Option<i64>,
    pub max_duration_seconds: Option<i64>,
    pub published_after: Option<i64>,
    pub published_before: Option<i64>,
    pub content_filter: ContentFilter,
    pub max_runtime_minutes: Option<u32>,
    pub max_pages_per_keyword: u32,
    pub uploads_per_channel: u32,
}

impl Default for CampaignConfig {
    fn default() -> Self {
        CampaignConfig {
            name: String::new(),
            region_code: None,
            language: None,
            niche_slug: None,
            seed_keywords: Vec::new(),
            keyword_strategy: KeywordStrategy::NicheDictionary,
            max_keywords: 20,
            search_kinds: vec![SearchKind::Video],
            target_channels: 100,
            min_subscribers: None,
            max_subscribers: None,
            min_video_views: None,
            min_duration_seconds: None,
            max_duration_seconds: None,
            published_after: None,
            published_before: None,
            content_filter: ContentFilter::Any,
            max_runtime_minutes: None,
            max_pages_per_keyword: 3,
            uploads_per_channel: 5,
        }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ConfigError {
    #[error("{0}")]
    Invalid(String),
}

impl CampaignConfig {
    pub const MAX_TARGET: u32 = 1_000_000;
    pub const MAX_SEED_KEYWORDS: usize = 200;
    pub const MAX_KEYWORD_LEN: usize = 120;

    /// Validates and normalizes user input coming over IPC.
    pub fn validate(mut self) -> Result<Self, ConfigError> {
        let bad = |msg: &str| Err(ConfigError::Invalid(msg.to_string()));
        self.name = self.name.trim().chars().take(120).collect();
        if let Some(rc) = &self.region_code {
            let rc = rc.trim().to_ascii_uppercase();
            if rc.is_empty() {
                self.region_code = None;
            } else if rc.len() != 2 || !rc.bytes().all(|b| b.is_ascii_uppercase()) {
                return bad("region code must be a two-letter ISO 3166-1 code");
            } else {
                self.region_code = Some(rc);
            }
        }
        if let Some(lang) = &self.language {
            let lang = lang.trim().to_ascii_lowercase();
            if lang.is_empty() {
                self.language = None;
            } else if !(2..=8).contains(&lang.len())
                || !lang.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
            {
                return bad("language must be an ISO 639-1 code");
            } else {
                self.language = Some(lang);
            }
        }
        if let Some(slug) = &self.niche_slug {
            if slug.trim().is_empty() {
                self.niche_slug = None;
            } else if slug.len() > 64
                || !slug
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            {
                return bad("invalid niche identifier");
            }
        }
        if self.seed_keywords.len() > Self::MAX_SEED_KEYWORDS {
            return bad("too many seed keywords (max 200)");
        }
        let mut seeds = Vec::with_capacity(self.seed_keywords.len());
        for kw in &self.seed_keywords {
            let norm = crate::keywords::normalize(kw);
            if norm.is_empty() {
                continue;
            }
            if norm.chars().count() > Self::MAX_KEYWORD_LEN {
                return bad("keyword too long (max 120 characters)");
            }
            if !seeds.contains(&norm) {
                seeds.push(norm);
            }
        }
        self.seed_keywords = seeds;
        if self.seed_keywords.is_empty() && self.niche_slug.is_none() {
            return bad("provide at least one seed keyword or select a niche");
        }
        if self.target_channels == 0 || self.target_channels > Self::MAX_TARGET {
            return bad("target channels must be between 1 and 1,000,000");
        }
        if self.max_keywords == 0 || self.max_keywords > 500 {
            return bad("max keywords must be between 1 and 500");
        }
        if self.max_pages_per_keyword == 0 || self.max_pages_per_keyword > 20 {
            return bad("pages per keyword must be between 1 and 20");
        }
        if self.uploads_per_channel > 50 {
            return bad("uploads per channel must be at most 50");
        }
        for v in [
            self.min_subscribers,
            self.max_subscribers,
            self.min_video_views,
            self.min_duration_seconds,
            self.max_duration_seconds,
        ]
        .into_iter()
        .flatten()
        {
            if v < 0 {
                return bad("numeric filters must not be negative");
            }
        }
        if let (Some(a), Some(b)) = (self.min_subscribers, self.max_subscribers) {
            if a > b {
                return bad("minimum subscribers exceeds maximum subscribers");
            }
        }
        if let (Some(a), Some(b)) = (self.min_duration_seconds, self.max_duration_seconds) {
            if a > b {
                return bad("minimum duration exceeds maximum duration");
            }
        }
        if let (Some(a), Some(b)) = (self.published_after, self.published_before) {
            if a >= b {
                return bad("publication date range is empty");
            }
        }
        if let Some(m) = self.max_runtime_minutes {
            if m == 0 || m > 7 * 24 * 60 {
                return bad("max runtime must be between 1 minute and 7 days");
            }
        }
        self.search_kinds.dedup();
        if self.search_kinds.is_empty() {
            self.search_kinds = vec![SearchKind::Video];
        }
        if self.name.is_empty() {
            self.name = match (&self.niche_slug, self.seed_keywords.first()) {
                (Some(n), _) => format!("{n} discovery"),
                (None, Some(k)) => format!("{k} discovery"),
                _ => "Discovery campaign".to_string(),
            };
        }
        Ok(self)
    }

    /// Whether channel-level filters accept the channel. Channels with an unknown
    /// subscriber count fail any subscriber bound because the bound cannot be verified.
    pub fn channel_matches(&self, channel: &Channel) -> bool {
        if self.min_subscribers.is_none() && self.max_subscribers.is_none() {
            return true;
        }
        match channel.subscriber_count {
            None => false,
            Some(s) => {
                self.min_subscribers.is_none_or(|min| s >= min)
                    && self.max_subscribers.is_none_or(|max| s <= max)
            }
        }
    }

    /// Whether video-level filters accept the video (requires fetched details).
    pub fn video_matches(&self, video: &Video) -> bool {
        if !self.content_filter.accepts(video.content_type) {
            return false;
        }
        if let Some(min) = self.min_video_views {
            if video.view_count.is_none_or(|v| v < min) {
                return false;
            }
        }
        if self.min_duration_seconds.is_some() || self.max_duration_seconds.is_some() {
            let Some(d) = video.duration_seconds else {
                return false;
            };
            if self.min_duration_seconds.is_some_and(|min| d < min)
                || self.max_duration_seconds.is_some_and(|max| d > max)
            {
                return false;
            }
        }
        if let Some(p) = video.published_at {
            if self.published_after.is_some_and(|a| p < a)
                || self.published_before.is_some_and(|b| p > b)
            {
                return false;
            }
        }
        true
    }

    /// YouTube `videoDuration` bucket that is a superset of the configured range.
    pub fn duration_bucket(&self) -> Option<&'static str> {
        const SHORT_MAX: i64 = 4 * 60;
        const MEDIUM_MAX: i64 = 20 * 60;
        let min = self.min_duration_seconds.unwrap_or(0);
        let max = self.max_duration_seconds;
        match max {
            Some(max) if max < SHORT_MAX => Some("short"),
            Some(max) if min >= SHORT_MAX && max <= MEDIUM_MAX => Some("medium"),
            None if min > MEDIUM_MAX => Some("long"),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::DataSource;

    #[test]
    fn state_machine() {
        use CampaignState::*;
        assert!(Created.can_transition_to(Queued));
        assert!(Queued.can_transition_to(Running));
        assert!(Running.can_transition_to(Pausing));
        assert!(Pausing.can_transition_to(Paused));
        assert!(Paused.can_transition_to(Queued));
        assert!(QuotaExhausted.can_transition_to(Queued));
        assert!(Completed.can_transition_to(Queued));
        assert!(Paused.can_transition_to(Stopped));
        assert!(!Completed.can_transition_to(Stopped));
        assert!(!Created.can_transition_to(Running));
        assert!(!Running.can_transition_to(Running));
        assert!(check_transition(Stopped, Running).is_err());
        for s in CampaignState::ALL {
            assert_eq!(CampaignState::parse(s.as_str()), Some(s));
        }
    }

    #[test]
    fn validates_config() {
        let cfg = CampaignConfig {
            seed_keywords: vec![
                "  Pokemon   Cards ".into(),
                "pokemon cards".into(),
                "".into(),
            ],
            region_code: Some("us".into()),
            ..Default::default()
        }
        .validate()
        .unwrap();
        assert_eq!(cfg.seed_keywords, vec!["pokemon cards"]);
        assert_eq!(cfg.region_code.as_deref(), Some("US"));
        assert!(!cfg.name.is_empty());

        assert!(CampaignConfig::default().validate().is_err());
        let bad = CampaignConfig {
            seed_keywords: vec!["x".into()],
            min_subscribers: Some(10),
            max_subscribers: Some(5),
            ..Default::default()
        };
        assert!(bad.validate().is_err());
        let bad_region = CampaignConfig {
            seed_keywords: vec!["x".into()],
            region_code: Some("USA".into()),
            ..Default::default()
        };
        assert!(bad_region.validate().is_err());
    }

    #[test]
    fn filters_treat_missing_as_unknown() {
        let cfg = CampaignConfig {
            min_subscribers: Some(1000),
            ..Default::default()
        };
        let mut ch = Channel::stub("UCxxxxxxxxxxxxxxxxxxxxxx", "x", DataSource::Mock);
        assert!(!cfg.channel_matches(&ch));
        ch.subscriber_count = Some(1000);
        assert!(cfg.channel_matches(&ch));
        assert!(CampaignConfig::default().channel_matches(&Channel::stub(
            "UCxxxxxxxxxxxxxxxxxxxxxx",
            "x",
            DataSource::Mock
        )));
    }

    #[test]
    fn duration_bucket() {
        let mut cfg = CampaignConfig {
            max_duration_seconds: Some(60),
            ..Default::default()
        };
        assert_eq!(cfg.duration_bucket(), Some("short"));
        cfg.min_duration_seconds = Some(300);
        cfg.max_duration_seconds = Some(900);
        assert_eq!(cfg.duration_bucket(), Some("medium"));
        cfg.min_duration_seconds = Some(1500);
        cfg.max_duration_seconds = None;
        assert_eq!(cfg.duration_bucket(), Some("long"));
        cfg.min_duration_seconds = Some(100);
        assert_eq!(cfg.duration_bucket(), None);
    }
}
