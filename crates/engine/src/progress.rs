use serde::Serialize;
use ynh_domain::CampaignState;
use ynh_providers::QuotaStatus;
use ynh_storage::{campaigns, jobs};

use crate::{Result, Shared};

/// Measured campaign progress. Every number comes from persisted counters or
/// live runner measurements; nothing is estimated or simulated.
#[derive(Debug, Clone, Serialize)]
pub struct CampaignProgress {
    pub campaign_id: i64,
    pub state: CampaignState,
    pub provider: String,
    pub target_channels: i64,
    pub discovered_channels: i64,
    pub qualified_channels: i64,
    pub channels_with_video: i64,
    pub discovered_videos: i64,
    /// qualified / target, capped at 100.
    pub completion_pct: f64,
    pub requests_ok: i64,
    pub requests_failed: i64,
    pub quota_units_used: i64,
    pub jobs: jobs::JobCounts,
    pub elapsed_secs: i64,
    /// Qualified channels per minute during the current run (None until measurable).
    pub channels_per_minute: Option<f64>,
    pub active_workers: usize,
    pub quota: QuotaStatus,
    pub last_error: Option<String>,
    pub finish_reason: Option<String>,
}

/// Live measurements a runner contributes to progress snapshots.
#[derive(Debug, Clone, Copy, Default)]
pub struct LiveRun {
    /// Wall-clock seconds of the current run (for rates).
    pub run_elapsed_secs: i64,
    /// Seconds of the current run not yet added to `runtime_secs`.
    pub unflushed_secs: i64,
    pub qualified_at_start: i64,
    pub active_workers: usize,
}

pub(crate) async fn load(
    shared: &Shared,
    id: i64,
    live: Option<LiveRun>,
) -> Result<CampaignProgress> {
    let (row, counts) = shared
        .db
        .read(move |c| Ok((campaigns::get(c, id)?, jobs::counts(c, id)?)))
        .await?;
    let (_, provider) = shared.provider();
    let live = live.unwrap_or_default();
    let run_minutes = live.run_elapsed_secs as f64 / 60.0;
    let channels_per_minute = (run_minutes >= 0.25)
        .then(|| (row.qualified_channels - live.qualified_at_start).max(0) as f64 / run_minutes);
    Ok(CampaignProgress {
        campaign_id: id,
        state: row.state,
        provider: row.provider,
        target_channels: row.target_channels,
        discovered_channels: row.discovered_channels,
        qualified_channels: row.qualified_channels,
        channels_with_video: row.channels_with_video,
        discovered_videos: row.discovered_videos,
        completion_pct: if row.target_channels > 0 {
            (row.qualified_channels as f64 / row.target_channels as f64 * 100.0).min(100.0)
        } else {
            0.0
        },
        requests_ok: row.requests_ok,
        requests_failed: row.requests_failed,
        quota_units_used: row.quota_units_used,
        jobs: counts,
        elapsed_secs: row.runtime_secs + live.unflushed_secs,
        channels_per_minute,
        active_workers: live.active_workers,
        quota: provider.quota_status(),
        last_error: row.last_error,
        finish_reason: row.finish_reason,
    })
}
