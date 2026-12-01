use tauri::State;
use ynh_storage::query::{
    self, ChannelDetail, ChannelQuery, ChannelRow, MetricPoint, Page, VideoQuery, VideoRow,
};
use ynh_storage::records::{self, FlagColumn};
use ynh_storage::watchlist;

use super::{check_id, check_text, check_token};
use crate::error::{CmdError, CmdResult};
use crate::state::AppState;

pub(crate) fn validate_channel_query(q: &ChannelQuery) -> CmdResult<()> {
    check_text("search", &q.search)?;
    check_token("niche", &q.niche_slug)?;
    check_token("country", &q.country)?;
    check_token("language", &q.language)?;
    check_token("source", &q.source)?;
    check_token("campaign_status", &q.campaign_status)?;
    Ok(())
}

pub(crate) fn validate_video_query(q: &VideoQuery) -> CmdResult<()> {
    check_text("search", &q.search)?;
    check_token("niche", &q.niche_slug)?;
    check_token("content_type", &q.content_type)?;
    check_token("source", &q.source)?;
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn query_channels(
    state: State<'_, AppState>,
    query: ChannelQuery,
) -> CmdResult<Page<ChannelRow>> {
    validate_channel_query(&query)?;
    Ok(state
        .engine
        .db()
        .read(move |c| query::query_channels(c, &query))
        .await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn query_videos(
    state: State<'_, AppState>,
    query: VideoQuery,
) -> CmdResult<Page<VideoRow>> {
    validate_video_query(&query)?;
    Ok(state
        .engine
        .db()
        .read(move |c| query::query_videos(c, &query))
        .await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn channel_detail(state: State<'_, AppState>, id: i64) -> CmdResult<ChannelDetail> {
    let id = check_id(id)?;
    Ok(state
        .engine
        .db()
        .read(move |c| query::channel_detail(c, id))
        .await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn video_history(state: State<'_, AppState>, id: i64) -> CmdResult<Vec<MetricPoint>> {
    let id = check_id(id)?;
    Ok(state
        .engine
        .db()
        .read(move |c| query::video_history(c, id))
        .await?)
}

fn flag_column(flag: &str) -> CmdResult<FlagColumn> {
    match flag {
        "pinned" => Ok(FlagColumn::Pinned),
        "hidden" => Ok(FlagColumn::Hidden),
        _ => Err(CmdError::invalid("unknown flag")),
    }
}

fn entity_kind(kind: &str) -> CmdResult<&'static str> {
    match kind {
        "channel" => Ok("channel"),
        "video" => Ok("video"),
        _ => Err(CmdError::invalid("unknown entity kind")),
    }
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_flag(
    state: State<'_, AppState>,
    kind: String,
    id: i64,
    flag: String,
    value: bool,
) -> CmdResult<()> {
    let id = check_id(id)?;
    let column = flag_column(&flag)?;
    let kind = entity_kind(&kind)?;
    Ok(state
        .engine
        .db()
        .write(1, move |c| {
            if kind == "channel" {
                records::set_channel_flag(c, id, column, value)
            } else {
                records::set_video_flag(c, id, column, value)
            }
        })
        .await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_watchlist(
    state: State<'_, AppState>,
    kind: String,
    id: i64,
    watched: bool,
    note: Option<String>,
) -> CmdResult<()> {
    let id = check_id(id)?;
    let kind = entity_kind(&kind)?;
    if note.as_ref().is_some_and(|n| n.chars().count() > 1000) {
        return Err(CmdError::invalid("note is too long"));
    }
    Ok(state
        .engine
        .db()
        .write(1, move |c| {
            if watched {
                watchlist::add(c, kind, id, note.as_deref())
            } else {
                watchlist::remove(c, kind, id)
            }
        })
        .await?)
}
