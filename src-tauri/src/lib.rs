//! Tauri shell: wires the engine, storage and providers to the WebView through a
//! narrow, validated IPC surface.

mod commands;
mod error;
mod events;
mod secrets;
mod state;
mod sysmon;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::{Manager, RunEvent};
use ynh_engine::{Engine, EngineDeps};
use ynh_providers::ProviderRegistry;
use ynh_storage::{Database, DbOptions};

use crate::state::{AppState, BootConfig};

const DB_FILE: &str = "youtube-niche-harvester.db";

static SHUTDOWN_STARTED: AtomicBool = AtomicBool::new(false);

fn init_tracing() {
    use tracing_subscriber::EnvFilter;
    let filter = EnvFilter::try_from_env("YNH_LOG").unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}

fn db_options(s: &ynh_domain::AppSettings) -> DbOptions {
    DbOptions {
        cache_mib: s.sqlite_cache_mib,
        read_connections: s.read_connections,
        write_queue_capacity: s.write_queue_capacity as usize,
        batch_weight: s.db_batch_size as usize,
    }
}

/// Opens the database, then reopens it if stored settings call for different
/// connection options (cache size, reader count, queue capacity).
async fn open_database(path: &Path) -> Result<Database, Box<dyn std::error::Error>> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let defaults = DbOptions::default();
    let db = Database::open(path, defaults.clone())?;
    let settings = db.read(ynh_storage::settings::load_app_settings).await?;
    let wanted = db_options(&settings);
    if wanted == defaults {
        return Ok(db);
    }
    db.close().await;
    Ok(Database::open(path, wanted)?)
}

fn http_client(timeout_secs: u32) -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(u64::from(timeout_secs)))
        .connect_timeout(Duration::from_secs(10))
        .pool_max_idle_per_host(8)
        .user_agent(concat!("YouTubeNicheHarvester/", env!("CARGO_PKG_VERSION")))
        .https_only(cfg!(not(debug_assertions)))
        .build()
        .unwrap_or_default()
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let data_dir = app.path().app_data_dir()?;
    let config_path = app.path().app_config_dir()?.join("config.json");
    let default_db_path = data_dir.join(DB_FILE);
    let db_path: PathBuf = BootConfig::load(&config_path)
        .database_path
        .unwrap_or_else(|| default_db_path.clone());
    tracing::info!(path = %db_path.display(), "opening database");

    let handle = app.handle().clone();
    let engine = tauri::async_runtime::block_on(async {
        let db = open_database(&db_path).await?;
        let settings = db.read(ynh_storage::settings::load_app_settings).await?;
        let deps = EngineDeps {
            db,
            events: Arc::new(events::TauriSink(handle)),
            secrets: Arc::new(secrets::OsKeyring),
            http: http_client(settings.request_timeout_secs),
            registry: ProviderRegistry::default(),
            youtube_base_url: None,
        };
        Ok::<_, Box<dyn std::error::Error>>(Engine::new(deps).await?)
    })?;

    app.manage(AppState {
        engine,
        db_path,
        config_path,
        default_db_path,
        exports: Mutex::new(Default::default()),
        monitor: Mutex::new(sysmon::Monitor::new()),
        started_at: std::time::Instant::now(),
    });
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    init_tracing();
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            setup(app).map_err(|e| {
                tracing::error!(error = %e, "startup failed");
                e
            })
        })
        .invoke_handler(tauri::generate_handler![
            commands::app::app_info,
            commands::app::dashboard_overview,
            commands::app::get_settings,
            commands::app::save_settings,
            commands::app::provider_info,
            commands::app::set_api_key,
            commands::app::delete_api_key,
            commands::app::test_provider_connection,
            commands::app::open_external,
            commands::app::system_snapshot,
            commands::app::provider_logs,
            commands::app::stale_data_counts,
            commands::app::purge_stale_data,
            commands::app::purge_demo_data,
            commands::app::checkpoint_database,
            commands::app::choose_database_location,
            commands::app::reset_database_location,
            commands::campaigns::list_campaigns,
            commands::campaigns::get_campaign,
            commands::campaigns::create_campaign,
            commands::campaigns::preview_keywords,
            commands::campaigns::start_campaign,
            commands::campaigns::pause_campaign,
            commands::campaigns::stop_campaign,
            commands::campaigns::retry_failed_jobs,
            commands::campaigns::duplicate_campaign,
            commands::campaigns::delete_campaign,
            commands::campaigns::campaign_progress,
            commands::campaigns::campaign_jobs,
            commands::campaigns::campaign_keywords,
            commands::data::query_channels,
            commands::data::query_videos,
            commands::data::channel_detail,
            commands::data::video_history,
            commands::data::set_flag,
            commands::data::set_watchlist,
            commands::niches::list_niches,
            commands::niches::get_niche,
            commands::niches::save_niche,
            commands::niches::delete_niche,
            commands::niches::export_niches,
            commands::niches::import_niches,
            commands::analytics::niche_distribution,
            commands::analytics::niche_insight,
            commands::analytics::country_distribution,
            commands::analytics::language_distribution,
            commands::analytics::subscriber_bands,
            commands::analytics::top_videos,
            commands::analytics::top_channels,
            commands::analytics::small_channel_hits,
            commands::analytics::publication_frequency,
            commands::export::start_export,
            commands::export::cancel_export,
            commands::export::export_history,
        ])
        .build(tauri::generate_context!())
        .expect("failed to build application");

    app.run(|handle, event| match event {
        RunEvent::ExitRequested { api, .. } => {
            // Pause running campaigns and flush the writer before exiting.
            if !SHUTDOWN_STARTED.swap(true, Ordering::SeqCst) {
                api.prevent_exit();
                let handle = handle.clone();
                tauri::async_runtime::spawn(async move {
                    shutdown(&handle).await;
                    handle.exit(0);
                });
            }
        }
        // macOS "Quit" (app menu, Dock, Apple Events) terminates the event loop
        // without ExitRequested; shut down synchronously before the process ends.
        RunEvent::Exit if !SHUTDOWN_STARTED.swap(true, Ordering::SeqCst) => {
            tauri::async_runtime::block_on(shutdown(handle));
        }
        _ => {}
    });
}

async fn shutdown(handle: &tauri::AppHandle) {
    if let Some(state) = handle.try_state::<AppState>() {
        for flag in state::lock(&state.exports).values() {
            flag.store(true, Ordering::Relaxed);
        }
        state.engine.shutdown().await;
    }
}
