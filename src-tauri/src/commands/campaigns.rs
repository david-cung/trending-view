use serde::Serialize;
use tauri::State;
use ynh_domain::{keywords, CampaignConfig};
use ynh_engine::CampaignProgress;
use ynh_storage::campaigns::{self, CampaignRow, CheckpointRow};
use ynh_storage::jobs::{self, JobRow};
use ynh_storage::niches;

use super::check_id;
use crate::error::{CmdError, CmdResult};
use crate::state::AppState;

#[tauri::command(rename_all = "snake_case")]
pub async fn list_campaigns(state: State<'_, AppState>) -> CmdResult<Vec<CampaignRow>> {
    Ok(state.engine.list_campaigns().await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_campaign(state: State<'_, AppState>, id: i64) -> CmdResult<CampaignRow> {
    Ok(state.engine.get_campaign(check_id(id)?).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn create_campaign(
    state: State<'_, AppState>,
    config: CampaignConfig,
) -> CmdResult<CampaignRow> {
    Ok(state.engine.create_campaign(config).await?)
}

#[derive(Serialize)]
pub struct KeywordPreview {
    pub keyword: String,
    pub source: String,
}

/// Shows the keywords a campaign would search, without creating it.
#[tauri::command(rename_all = "snake_case")]
pub async fn preview_keywords(
    state: State<'_, AppState>,
    config: CampaignConfig,
) -> CmdResult<Vec<KeywordPreview>> {
    let config = config
        .validate()
        .map_err(|e| CmdError::invalid(e.to_string()))?;
    let niche = match config.niche_slug.clone() {
        Some(slug) => {
            state
                .engine
                .db()
                .read(move |c| niches::get_definition(c, &slug))
                .await?
        }
        None => None,
    };
    Ok(keywords::expand(&config, niche.as_ref())
        .into_iter()
        .map(|k| KeywordPreview {
            keyword: k.keyword,
            source: k.source.as_str().to_string(),
        })
        .collect())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn start_campaign(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    Ok(state.engine.start_campaign(check_id(id)?).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn pause_campaign(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    Ok(state.engine.pause_campaign(check_id(id)?).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn stop_campaign(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    Ok(state.engine.stop_campaign(check_id(id)?).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn retry_failed_jobs(state: State<'_, AppState>, id: i64) -> CmdResult<usize> {
    Ok(state.engine.retry_failed_jobs(check_id(id)?).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn duplicate_campaign(state: State<'_, AppState>, id: i64) -> CmdResult<CampaignRow> {
    Ok(state.engine.duplicate_campaign(check_id(id)?).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_campaign(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    Ok(state.engine.delete_campaign(check_id(id)?).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn campaign_progress(state: State<'_, AppState>, id: i64) -> CmdResult<CampaignProgress> {
    Ok(state.engine.campaign_progress(check_id(id)?).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn campaign_jobs(
    state: State<'_, AppState>,
    id: i64,
    status: Option<String>,
    limit: u32,
) -> CmdResult<Vec<JobRow>> {
    let id = check_id(id)?;
    if let Some(s) = &status {
        if !matches!(
            s.as_str(),
            "pending" | "running" | "done" | "failed" | "skipped"
        ) {
            return Err(CmdError::invalid("unknown job status"));
        }
    }
    Ok(state
        .engine
        .db()
        .read(move |c| jobs::list(c, id, status.as_deref(), limit.clamp(1, 500)))
        .await?)
}

#[derive(Serialize)]
pub struct CampaignKeywords {
    pub keywords: Vec<KeywordPreview>,
    pub checkpoints: Vec<CheckpointRow>,
}

#[tauri::command(rename_all = "snake_case")]
pub async fn campaign_keywords(state: State<'_, AppState>, id: i64) -> CmdResult<CampaignKeywords> {
    let id = check_id(id)?;
    let (kw, checkpoints) = state
        .engine
        .db()
        .read(move |c| Ok((campaigns::keywords(c, id)?, campaigns::checkpoints(c, id)?)))
        .await?;
    Ok(CampaignKeywords {
        keywords: kw
            .into_iter()
            .map(|(keyword, source)| KeywordPreview { keyword, source })
            .collect(),
        checkpoints,
    })
}
