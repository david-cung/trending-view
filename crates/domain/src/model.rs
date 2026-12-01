use serde::{Deserialize, Serialize};

/// Origin of a stored record. The UI must always be able to tell real data
/// collected from YouTube apart from deterministic mock or synthetic data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataSource {
    /// Official YouTube Data API v3.
    YoutubeDataApi,
    /// yt-dlp sidecar (key-free public metadata extraction).
    YtDlp,
    /// Deterministic mock provider (demonstration / testing only).
    Mock,
    /// Synthetic benchmark dataset generator.
    Synthetic,
}

impl DataSource {
    pub fn as_str(self) -> &'static str {
        match self {
            DataSource::YoutubeDataApi => "youtube_data_api_v3",
            DataSource::YtDlp => "yt_dlp",
            DataSource::Mock => "mock",
            DataSource::Synthetic => "synthetic",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "youtube_data_api_v3" => Some(DataSource::YoutubeDataApi),
            "yt_dlp" => Some(DataSource::YtDlp),
            "mock" => Some(DataSource::Mock),
            "synthetic" => Some(DataSource::Synthetic),
            _ => None,
        }
    }

    pub fn is_real(self) -> bool {
        matches!(self, DataSource::YoutubeDataApi | DataSource::YtDlp)
    }
}

/// Bit flags describing *why* a value may be missing. Missing values themselves
/// are always stored as SQL NULL, never as zero.
pub mod flags {
    /// Full metadata was fetched (as opposed to a stub built from a search snippet).
    pub const DETAILS_FETCHED: u32 = 1;
    /// The channel owner hides the subscriber count.
    pub const SUBSCRIBERS_HIDDEN: u32 = 1 << 1;
    /// The like count is not public for this video.
    pub const LIKES_HIDDEN: u32 = 1 << 2;
    /// Comments are disabled or the count is not public.
    pub const COMMENTS_UNAVAILABLE: u32 = 1 << 3;
    /// Country value was self-declared by the channel owner.
    pub const COUNTRY_SELF_DECLARED: u32 = 1 << 4;
    /// The provider reported that the entity no longer exists or is not accessible.
    pub const UNAVAILABLE: u32 = 1 << 5;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channel {
    pub youtube_id: String,
    pub title: String,
    pub handle: Option<String>,
    pub description: Option<String>,
    pub avatar_url: Option<String>,
    pub subscriber_count: Option<i64>,
    pub view_count: Option<i64>,
    pub video_count: Option<i64>,
    /// Self-declared country code (ISO 3166-1 alpha-2). Not the search region.
    pub country: Option<String>,
    pub default_language: Option<String>,
    pub uploads_playlist_id: Option<String>,
    pub published_at: Option<i64>,
    pub flags: u32,
    pub source: DataSource,
}

impl Channel {
    pub fn stub(
        youtube_id: impl Into<String>,
        title: impl Into<String>,
        source: DataSource,
    ) -> Self {
        Channel {
            youtube_id: youtube_id.into(),
            title: title.into(),
            handle: None,
            description: None,
            avatar_url: None,
            subscriber_count: None,
            view_count: None,
            video_count: None,
            country: None,
            default_language: None,
            uploads_playlist_id: None,
            published_at: None,
            flags: 0,
            source,
        }
    }

    pub fn has_details(&self) -> bool {
        self.flags & flags::DETAILS_FETCHED != 0
    }

    pub fn url(&self) -> String {
        channel_url(&self.youtube_id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentType {
    /// Regular upload.
    Video,
    /// Short-form upload. The Data API has no "is Short" field, so this is a
    /// heuristic based on duration (<= 180 s). See docs/provider-design.md.
    ShortForm,
    Live,
    Upcoming,
    Unknown,
}

impl ContentType {
    pub fn as_str(self) -> &'static str {
        match self {
            ContentType::Video => "video",
            ContentType::ShortForm => "short_form",
            ContentType::Live => "live",
            ContentType::Upcoming => "upcoming",
            ContentType::Unknown => "unknown",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "video" => ContentType::Video,
            "short_form" => ContentType::ShortForm,
            "live" => ContentType::Live,
            "upcoming" => ContentType::Upcoming,
            _ => ContentType::Unknown,
        }
    }

    pub const SHORT_FORM_MAX_SECONDS: i64 = 180;

    pub fn classify(live_broadcast: Option<&str>, duration_seconds: Option<i64>) -> Self {
        match live_broadcast {
            Some("live") => return ContentType::Live,
            Some("upcoming") => return ContentType::Upcoming,
            _ => {}
        }
        match duration_seconds {
            Some(0) | None => ContentType::Unknown,
            Some(d) if d <= Self::SHORT_FORM_MAX_SECONDS => ContentType::ShortForm,
            Some(_) => ContentType::Video,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Video {
    pub youtube_id: String,
    pub channel_youtube_id: String,
    /// Channel title as reported alongside the video (used to create channel stubs).
    pub channel_title: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub thumbnail_url: Option<String>,
    pub duration_seconds: Option<i64>,
    pub view_count: Option<i64>,
    pub like_count: Option<i64>,
    pub comment_count: Option<i64>,
    pub published_at: Option<i64>,
    pub content_type: ContentType,
    pub default_language: Option<String>,
    pub default_audio_language: Option<String>,
    pub category_id: Option<String>,
    pub flags: u32,
    pub source: DataSource,
}

impl Video {
    pub fn has_details(&self) -> bool {
        self.flags & flags::DETAILS_FETCHED != 0
    }

    pub fn url(&self) -> String {
        video_url(&self.youtube_id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Playlist {
    pub youtube_id: String,
    pub channel_youtube_id: String,
    pub title: String,
    pub item_count: Option<i64>,
}

pub fn channel_url(youtube_id: &str) -> String {
    format!("https://www.youtube.com/channel/{youtube_id}")
}

pub fn video_url(youtube_id: &str) -> String {
    format!("https://www.youtube.com/watch?v={youtube_id}")
}

/// YouTube channel IDs are 24 characters starting with `UC`.
pub fn is_valid_channel_id(id: &str) -> bool {
    id.len() == 24 && id.starts_with("UC") && id.bytes().all(is_id_byte)
}

/// YouTube video IDs are 11 URL-safe base64 characters.
pub fn is_valid_video_id(id: &str) -> bool {
    id.len() == 11 && id.bytes().all(is_id_byte)
}

fn is_id_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_'
}

/// Uploads playlist for a channel: `UC...` -> `UU...`.
pub fn uploads_playlist_for(channel_id: &str) -> Option<String> {
    channel_id
        .strip_prefix("UC")
        .map(|rest| format!("UU{rest}"))
}

/// Validated filter for links that may be opened in the user's browser.
pub fn is_allowed_external_url(url: &str) -> bool {
    const ALLOWED: &[&str] = &[
        "https://www.youtube.com/",
        "https://youtube.com/",
        "https://youtu.be/",
        "https://console.cloud.google.com/",
        "https://developers.google.com/youtube/",
        "https://support.google.com/youtube/",
    ];
    url.len() <= 2048
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
        && ALLOWED.iter().any(|prefix| url.starts_with(prefix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_content_type() {
        assert_eq!(
            ContentType::classify(Some("live"), Some(0)),
            ContentType::Live
        );
        assert_eq!(
            ContentType::classify(Some("none"), Some(59)),
            ContentType::ShortForm
        );
        assert_eq!(
            ContentType::classify(Some("none"), Some(600)),
            ContentType::Video
        );
        assert_eq!(ContentType::classify(None, None), ContentType::Unknown);
    }

    #[test]
    fn validates_ids_and_urls() {
        assert!(is_valid_channel_id("UC_x5XG1OV2P6uZZ5FSM9Ttw"));
        assert!(!is_valid_channel_id("UC_x5XG1OV2P6uZZ5FSM9Tt"));
        assert!(is_valid_video_id("dQw4w9WgXcQ"));
        assert!(!is_valid_video_id("dQw4w9WgXc'"));
        assert_eq!(
            uploads_playlist_for("UC_x5XG1OV2P6uZZ5FSM9Ttw").as_deref(),
            Some("UU_x5XG1OV2P6uZZ5FSM9Ttw")
        );
        assert!(is_allowed_external_url(
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
        ));
        assert!(!is_allowed_external_url(
            "https://evil.example/https://www.youtube.com/"
        ));
        assert!(!is_allowed_external_url("javascript:alert(1)"));
        assert!(!is_allowed_external_url("https://www.youtube.com/ x"));
    }
}
