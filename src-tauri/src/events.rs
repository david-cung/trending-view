use serde::Serialize;
use tauri::{AppHandle, Emitter};
use ynh_domain::CampaignState;
use ynh_engine::{CampaignProgress, EventSink};

pub const CAMPAIGN_PROGRESS: &str = "campaign-progress";
pub const CAMPAIGN_STATE: &str = "campaign-state";
pub const EXPORT_PROGRESS: &str = "export-progress";

#[derive(Clone, Serialize)]
struct StateEvent<'a> {
    campaign_id: i64,
    state: CampaignState,
    message: Option<&'a str>,
}

#[derive(Clone, Serialize)]
pub struct ExportProgress {
    pub export_id: i64,
    pub rows: u64,
    pub status: &'static str,
    pub path: String,
    pub error: Option<String>,
}

/// Forwards engine events to the WebView. Emission is fire-and-forget; the
/// engine throttles progress to at most one event per second per campaign.
pub struct TauriSink(pub AppHandle);

impl EventSink for TauriSink {
    fn progress(&self, progress: &CampaignProgress) {
        if let Err(e) = self.0.emit(CAMPAIGN_PROGRESS, progress) {
            tracing::debug!(error = %e, "progress event dropped");
        }
    }

    fn state_changed(&self, campaign_id: i64, state: CampaignState, message: Option<&str>) {
        let ev = StateEvent {
            campaign_id,
            state,
            message,
        };
        if let Err(e) = self.0.emit(CAMPAIGN_STATE, ev) {
            tracing::debug!(error = %e, "state event dropped");
        }
    }
}
