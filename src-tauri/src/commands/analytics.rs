use tauri::State;
use ynh_domain::time::now_ts;
use ynh_storage::analytics::{
    self, AnalysisSource, Bucket, NicheInsight, NicheStat, Sampled, SubscriberBand, TimeBucket,
    TopMetric,
};
use ynh_storage::query::{ChannelRow, VideoRow};

use super::{check_id, check_token};
use crate::error::CmdResult;
use crate::state::AppState;

const MARKET_SOURCE: AnalysisSource = AnalysisSource::Extracted;

#[tauri::command(rename_all = "snake_case")]
pub async fn niche_distribution(state: State<'_, AppState>) -> CmdResult<Vec<NicheStat>> {
    Ok(state
        .engine
        .db()
        .read(|c| analytics::niche_distribution(c, MARKET_SOURCE))
        .await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn niche_insight(state: State<'_, AppState>, slug: String) -> CmdResult<NicheInsight> {
    check_token("niche", &Some(slug.clone()))?;
    Ok(state
        .engine
        .db()
        .read(move |c| analytics::niche_insight(c, &slug, now_ts(), MARKET_SOURCE))
        .await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn country_distribution(
    state: State<'_, AppState>,
    niche: Option<String>,
    limit: u32,
) -> CmdResult<Sampled<Bucket>> {
    check_token("niche", &niche)?;
    Ok(state
        .engine
        .db()
        .read(move |c| analytics::country_distribution(c, niche.as_deref(), limit, MARKET_SOURCE))
        .await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn language_distribution(
    state: State<'_, AppState>,
    niche: Option<String>,
    limit: u32,
) -> CmdResult<Sampled<Bucket>> {
    check_token("niche", &niche)?;
    Ok(state
        .engine
        .db()
        .read(move |c| analytics::language_distribution(c, niche.as_deref(), limit, MARKET_SOURCE))
        .await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn subscriber_bands(
    state: State<'_, AppState>,
    niche: Option<String>,
) -> CmdResult<Sampled<SubscriberBand>> {
    check_token("niche", &niche)?;
    Ok(state
        .engine
        .db()
        .read(move |c| analytics::subscriber_bands(c, niche.as_deref(), MARKET_SOURCE))
        .await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn top_videos(
    state: State<'_, AppState>,
    metric: TopMetric,
    niche: Option<String>,
    campaign_id: Option<i64>,
    limit: u32,
) -> CmdResult<Vec<VideoRow>> {
    check_token("niche", &niche)?;
    if let Some(id) = campaign_id {
        check_id(id)?;
    }
    Ok(state
        .engine
        .db()
        .read(move |c| analytics::top_videos(c, metric, niche, campaign_id, limit, MARKET_SOURCE))
        .await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn top_channels(
    state: State<'_, AppState>,
    by_views: bool,
    niche: Option<String>,
    limit: u32,
) -> CmdResult<Vec<ChannelRow>> {
    check_token("niche", &niche)?;
    Ok(state
        .engine
        .db()
        .read(move |c| analytics::top_channels(c, by_views, niche, limit, MARKET_SOURCE))
        .await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn small_channel_hits(
    state: State<'_, AppState>,
    max_subscribers: i64,
    min_views: i64,
    niche: Option<String>,
    limit: u32,
) -> CmdResult<Vec<VideoRow>> {
    check_token("niche", &niche)?;
    let max_subscribers = max_subscribers.clamp(1, 10_000_000_000);
    let min_views = min_views.max(0);
    Ok(state
        .engine
        .db()
        .read(move |c| {
            analytics::small_channel_hits(
                c,
                max_subscribers,
                min_views,
                niche.as_deref(),
                limit,
                MARKET_SOURCE,
            )
        })
        .await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn publication_frequency(
    state: State<'_, AppState>,
    niche: Option<String>,
    channel_id: Option<i64>,
    weeks: u32,
) -> CmdResult<Sampled<TimeBucket>> {
    check_token("niche", &niche)?;
    if let Some(id) = channel_id {
        check_id(id)?;
    }
    Ok(state
        .engine
        .db()
        .read(move |c| {
            analytics::publication_frequency(
                c,
                niche.as_deref(),
                channel_id,
                weeks,
                now_ts(),
                MARKET_SOURCE,
            )
        })
        .await?)
}
