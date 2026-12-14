use serde::Serialize;
use tauri::{Manager, State};
use tauri_plugin_opener::OpenerExt;
use ynh_domain::{is_allowed_external_url, AppSettings};
use ynh_engine::{ProviderInfo, RuntimeSnapshot};
use ynh_storage::analytics;
use ynh_storage::maintenance::{self, DbFileStats, ProviderLogRow, RequestStats, RetentionReport};

use super::save_dialog;
use crate::error::{CmdError, CmdResult};
use crate::state::{lock, AppState, BootConfig};
use crate::sysmon::ResourceUsage;

#[derive(Serialize)]
pub struct AppInfo {
    pub version: &'static str,
    pub database_path: String,
    pub default_database_path: String,
    pub schema_version: i64,
    pub platform: &'static str,
    pub settings: AppSettings,
    pub provider: ProviderInfo,
}

#[tauri::command(rename_all = "snake_case")]
pub async fn app_info(state: State<'_, AppState>) -> CmdResult<AppInfo> {
    tracing::debug!("app_info requested by the UI");
    let schema_version = state
        .engine
        .db()
        .read(ynh_storage::migrations::current_version)
        .await?;
    Ok(AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        database_path: state.db_path.display().to_string(),
        default_database_path: state.default_db_path.display().to_string(),
        schema_version,
        platform: std::env::consts::OS,
        settings: (*state.engine.settings()).clone(),
        provider: state.engine.provider_info(),
    })
}

#[tauri::command(rename_all = "snake_case")]
pub async fn dashboard_overview(state: State<'_, AppState>) -> CmdResult<analytics::Overview> {
    Ok(state.engine.db().read(analytics::overview).await?)
}

#[tauri::command(rename_all = "snake_case")]
pub async fn get_settings(state: State<'_, AppState>) -> CmdResult<AppSettings> {
    Ok((*state.engine.settings()).clone())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn save_settings(
    state: State<'_, AppState>,
    settings: AppSettings,
) -> CmdResult<AppSettings> {
    if !matches!(settings.language.as_str(), "en" | "vi") {
        return Err(CmdError::invalid("unsupported UI language"));
    }
    if !matches!(settings.theme.as_str(), "dark" | "light") {
        return Err(CmdError::invalid("unsupported theme"));
    }
    Ok((*state.engine.save_settings(settings).await?).clone())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn provider_info(state: State<'_, AppState>) -> CmdResult<ProviderInfo> {
    Ok(state.engine.provider_info())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn set_api_key(state: State<'_, AppState>, api_key: String) -> CmdResult<ProviderInfo> {
    state.engine.set_api_key(&api_key).await?;
    Ok(state.engine.provider_info())
}

#[tauri::command(rename_all = "snake_case")]
pub async fn delete_api_key(state: State<'_, AppState>) -> CmdResult<ProviderInfo> {
    state.engine.delete_api_key().await?;
    Ok(state.engine.provider_info())
}

#[derive(Serialize)]
pub struct ConnectionTest {
    pub ok: bool,
    pub code: Option<&'static str>,
    pub message: String,
}

#[tauri::command(rename_all = "snake_case")]
pub async fn test_provider_connection(state: State<'_, AppState>) -> CmdResult<ConnectionTest> {
    Ok(match state.engine.test_connection().await {
        Ok(()) => ConnectionTest {
            ok: true,
            code: None,
            message: "Connection succeeded".into(),
        },
        Err(ynh_engine::EngineError::Provider(e)) => ConnectionTest {
            ok: false,
            code: Some(e.code()),
            message: e.to_string(),
        },
        Err(e) => return Err(e.into()),
    })
}

#[tauri::command(rename_all = "snake_case")]
pub async fn open_external(app: tauri::AppHandle, url: String) -> CmdResult<()> {
    if url.len() > 2048 || !is_allowed_external_url(&url) {
        return Err(CmdError::invalid("this link is not allowed"));
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|e| CmdError::internal(e.to_string()))
}

#[derive(Serialize)]
pub struct SystemSnapshot {
    /// `None` when process metrics are unavailable on this platform.
    pub resources: Option<ResourceUsage>,
    pub runtime: RuntimeSnapshot,
    pub requests: RequestStats,
    pub database: DbFileStats,
    pub uptime_secs: u64,
    pub quota: ynh_providers::QuotaStatus,
}

#[tauri::command(rename_all = "snake_case")]
pub async fn system_snapshot(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> CmdResult<SystemSnapshot> {
    let path = state.db_path.clone();
    let (requests, database) = state
        .engine
        .db()
        .read(move |c| {
            Ok((
                maintenance::request_stats(c)?,
                maintenance::file_stats(c, &path)?,
            ))
        })
        .await?;
    // Refreshing the process table walks every process on the system; keep it
    // off the async workers.
    let resources =
        tokio::task::spawn_blocking(move || lock(&app.state::<AppState>().monitor).sample())
            .await
            .map_err(|e| CmdError::internal(e.to_string()))?;
    Ok(SystemSnapshot {
        resources,
        runtime: state.engine.runtime_snapshot(),
        requests,
        database,
        uptime_secs: state.started_at.elapsed().as_secs(),
        quota: state.engine.quota_status(),
    })
}

#[tauri::command(rename_all = "snake_case")]
pub async fn provider_logs(
    state: State<'_, AppState>,
    errors_only: bool,
    limit: u32,
) -> CmdResult<Vec<ProviderLogRow>> {
    Ok(state
        .engine
        .db()
        .read(move |c| maintenance::recent_provider_logs(c, errors_only, limit.min(500)))
        .await?)
}

#[derive(Serialize)]
pub struct StaleCounts {
    pub retention_days: u32,
    pub channels: i64,
    pub videos: i64,
}

#[tauri::command(rename_all = "snake_case")]
pub async fn stale_data_counts(state: State<'_, AppState>) -> CmdResult<StaleCounts> {
    let days = state.engine.settings().retention_days;
    let (channels, videos) = state
        .engine
        .db()
        .read(move |c| maintenance::stale_counts(c, days))
        .await?;
    Ok(StaleCounts {
        retention_days: days,
        channels,
        videos,
    })
}

#[tauri::command(rename_all = "snake_case")]
pub async fn purge_stale_data(state: State<'_, AppState>) -> CmdResult<RetentionReport> {
    if state.engine.running_count() > 0 {
        return Err(CmdError {
            kind: "conflict",
            message: "pause running campaigns before purging data".into(),
        });
    }
    let days = state.engine.settings().retention_days;
    Ok(state
        .engine
        .db()
        .write(1000, move |c| maintenance::purge_stale(c, days))
        .await?)
}

#[derive(Serialize)]
pub struct PurgeDemoReport {
    pub channels_deleted: usize,
    pub videos_deleted: usize,
}

#[tauri::command(rename_all = "snake_case")]
pub async fn purge_demo_data(
    state: State<'_, AppState>,
    include_synthetic: bool,
) -> CmdResult<PurgeDemoReport> {
    if state.engine.running_count() > 0 {
        return Err(CmdError {
            kind: "conflict",
            message: "pause running campaigns before deleting demo data".into(),
        });
    }
    let (channels_deleted, videos_deleted) = state
        .engine
        .db()
        .write(1000, move |c| {
            maintenance::purge_demo_data(c, include_synthetic)
        })
        .await?;
    Ok(PurgeDemoReport {
        channels_deleted,
        videos_deleted,
    })
}

#[tauri::command(rename_all = "snake_case")]
pub async fn checkpoint_database(state: State<'_, AppState>) -> CmdResult<()> {
    Ok(state.engine.db().checkpoint().await?)
}

/// Picks a new database location (takes effect after restart). Returns the
/// configured path, or `None` when the dialog was cancelled.
#[tauri::command(rename_all = "snake_case")]
pub async fn choose_database_location(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> CmdResult<Option<String>> {
    let Some(path) = save_dialog(
        &app,
        "Database location",
        "youtube-niche-harvester.db",
        ("SQLite database", &["db", "sqlite"]),
    )
    .await?
    else {
        return Ok(None);
    };
    if !path.is_absolute() || path.parent().is_none_or(|p| !p.is_dir()) {
        return Err(CmdError::invalid("choose a file inside an existing folder"));
    }
    BootConfig {
        database_path: Some(path.clone()),
    }
    .save(&state.config_path)
    .map_err(|e| CmdError::internal(e.to_string()))?;
    Ok(Some(path.display().to_string()))
}

#[tauri::command(rename_all = "snake_case")]
pub async fn reset_database_location(state: State<'_, AppState>) -> CmdResult<String> {
    BootConfig::default()
        .save(&state.config_path)
        .map_err(|e| CmdError::internal(e.to_string()))?;
    Ok(state.default_db_path.display().to_string())
}
