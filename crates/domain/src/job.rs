use serde::{Deserialize, Serialize};

use crate::campaign::SearchKind;

/// Persistent crawl job payload. Stored as JSON in `crawl_jobs.payload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum JobPayload {
    Search {
        keyword: String,
        kind: SearchKind,
        page_token: Option<String>,
        page_index: u32,
    },
    ChannelDetails {
        ids: Vec<String>,
    },
    VideoDetails {
        ids: Vec<String>,
    },
    ChannelUploads {
        channel_id: String,
        playlist_id: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    Search,
    ChannelDetails,
    VideoDetails,
    ChannelUploads,
}

impl JobKind {
    pub fn as_str(self) -> &'static str {
        match self {
            JobKind::Search => "search",
            JobKind::ChannelDetails => "channel_details",
            JobKind::VideoDetails => "video_details",
            JobKind::ChannelUploads => "channel_uploads",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "search" => Some(JobKind::Search),
            "channel_details" => Some(JobKind::ChannelDetails),
            "video_details" => Some(JobKind::VideoDetails),
            "channel_uploads" => Some(JobKind::ChannelUploads),
            _ => None,
        }
    }

    /// Lower runs first. Cheap metadata jobs drain before expensive searches so
    /// that discovered channels are qualified before more quota is spent.
    pub fn priority(self) -> i64 {
        match self {
            JobKind::ChannelDetails => 10,
            JobKind::VideoDetails => 20,
            JobKind::ChannelUploads => 30,
            JobKind::Search => 50,
        }
    }
}

impl JobPayload {
    pub fn kind(&self) -> JobKind {
        match self {
            JobPayload::Search { .. } => JobKind::Search,
            JobPayload::ChannelDetails { .. } => JobKind::ChannelDetails,
            JobPayload::VideoDetails { .. } => JobKind::VideoDetails,
            JobPayload::ChannelUploads { .. } => JobKind::ChannelUploads,
        }
    }

    /// Idempotency key, unique per campaign. Two jobs with identical normalized
    /// parameters collapse into one row (`UNIQUE(campaign_id, job_key)`).
    pub fn job_key(&self) -> String {
        match self {
            JobPayload::Search {
                keyword,
                kind,
                page_token,
                ..
            } => format!(
                "search:{}:{}:{}",
                kind.as_str(),
                crate::keywords::normalize(keyword),
                page_token.as_deref().unwrap_or("-")
            ),
            JobPayload::ChannelDetails { ids } => format!("channels:{}", stable_hash_ids(ids)),
            JobPayload::VideoDetails { ids } => format!("videos:{}", stable_hash_ids(ids)),
            JobPayload::ChannelUploads { channel_id, .. } => format!("uploads:{channel_id}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Pending,
    Running,
    Done,
    Failed,
    Skipped,
}

impl JobStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            JobStatus::Pending => "pending",
            JobStatus::Running => "running",
            JobStatus::Done => "done",
            JobStatus::Failed => "failed",
            JobStatus::Skipped => "skipped",
        }
    }
}

/// FNV-1a over the sorted IDs. Deterministic across runs and platforms.
fn stable_hash_ids(ids: &[String]) -> String {
    let mut sorted: Vec<&str> = ids.iter().map(String::as_str).collect();
    sorted.sort_unstable();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for id in sorted {
        for b in id.bytes().chain(std::iter::once(b',')) {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

/// Quota cost (YouTube Data API v3 units) of each job type.
pub fn quota_cost(kind: JobKind) -> u32 {
    match kind {
        JobKind::Search => 100,
        JobKind::ChannelDetails | JobKind::VideoDetails | JobKind::ChannelUploads => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_keys_are_order_independent_and_normalized() {
        let a = JobPayload::ChannelDetails {
            ids: vec!["b".into(), "a".into()],
        };
        let b = JobPayload::ChannelDetails {
            ids: vec!["a".into(), "b".into()],
        };
        assert_eq!(a.job_key(), b.job_key());
        let s1 = JobPayload::Search {
            keyword: "Pokemon  Cards".into(),
            kind: SearchKind::Video,
            page_token: None,
            page_index: 0,
        };
        let s2 = JobPayload::Search {
            keyword: "pokemon cards".into(),
            kind: SearchKind::Video,
            page_token: None,
            page_index: 0,
        };
        assert_eq!(s1.job_key(), s2.job_key());
        let json = serde_json::to_string(&s1).unwrap();
        assert_eq!(serde_json::from_str::<JobPayload>(&json).unwrap(), s1);
    }
}
