//! Application services and the campaign engine.
//!
//! ```text
//! Engine (application services)
//!   └─ per-campaign runner task (orchestrator)
//!        ├─ claims jobs from the persistent queue (SQLite)
//!        ├─ bounded worker tasks (global semaphore = max concurrent requests)
//!        │    └─ provider call → normalized records
//!        └─ results → bounded writer queue → single DB writer (one transaction per job)
//! ```

mod persist;
pub mod progress;
mod runner;
pub mod secrets;
mod unconfigured;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use serde::Serialize;
use thiserror::Error;
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use ynh_domain::keywords;
use ynh_domain::time::now_ts;
use ynh_domain::{AppSettings, CampaignConfig, CampaignState, JobPayload, ProviderKind};
use ynh_providers::{
    ProviderCapabilities, ProviderConfig, ProviderError, ProviderRegistry, QuotaStatus,
    QuotaTracker, YoutubeProvider,
};
use ynh_storage::campaigns::CampaignRow;
use ynh_storage::{
    campaigns, jobs, maintenance, niches, settings as settings_repo, Database, StorageError,
};

pub use progress::CampaignProgress;
pub use secrets::{MemorySecretStore, SecretStore};

#[derive(Debug, Error)]
pub enum EngineError {
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error(transparent)]
    Provider(#[from] ProviderError),
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Conflict(String),
    #[error("credential store error: {0}")]
    Secrets(String),
}

pub type Result<T, E = EngineError> = std::result::Result<T, E>;

/// Receives engine events. Implementations must be cheap and non-blocking; the
/// engine already throttles progress events (≤ 1/s per campaign).
pub trait EventSink: Send + Sync + 'static {
    fn progress(&self, progress: &CampaignProgress);
    fn state_changed(&self, campaign_id: i64, state: CampaignState, message: Option<&str>);
}

pub struct NoopSink;
impl EventSink for NoopSink {
    fn progress(&self, _: &CampaignProgress) {}
    fn state_changed(&self, _: i64, _: CampaignState, _: Option<&str>) {}
}

/// Live counters for the system monitor.
#[derive(Debug, Default)]
pub struct RuntimeMetrics {
    pub active_workers: AtomicUsize,
    pub requests_ok: AtomicU64,
    pub requests_failed: AtomicU64,
    pub jobs_completed: AtomicU64,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuntimeSnapshot {
    pub active_workers: usize,
    pub max_workers: u32,
    pub running_campaigns: usize,
    pub requests_ok: u64,
    pub requests_failed: u64,
    pub jobs_completed: u64,
    pub writer: ynh_storage::WriterStats,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProviderInfo {
    pub kind: ProviderKind,
    pub capabilities: ProviderCapabilities,
    pub quota: QuotaStatus,
    pub has_api_key: bool,
    pub configured: bool,
}

/// How often retention pruning runs while the app stays open.
const MAINTENANCE_INTERVAL: Duration =
    Duration::from_secs(maintenance::API_EXPIRY_INTERVAL_SECONDS);

#[derive(Clone)]
pub(crate) struct RunnerHandle {
    pub pause: CancellationToken,
    pub stop: CancellationToken,
    pub shutdown: CancellationToken,
}

pub(crate) struct Shared {
    pub db: Database,
    pub events: Arc<dyn EventSink>,
    pub settings: RwLock<Arc<AppSettings>>,
    pub provider: RwLock<(ProviderKind, Arc<dyn YoutubeProvider>)>,
    /// Global request slots. Resized in place (never replaced) so permits held
    /// by in-flight requests still count against the new limit.
    pub slots: Arc<Semaphore>,
    pub runners: Mutex<HashMap<i64, RunnerHandle>>,
    pub metrics: Arc<RuntimeMetrics>,
    pub quota: Arc<QuotaTracker>,
    search_quota: Arc<QuotaTracker>,
    pub closing: CancellationToken,
}

impl Shared {
    pub fn settings(&self) -> Arc<AppSettings> {
        self.settings
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn provider(&self) -> (ProviderKind, Arc<dyn YoutubeProvider>) {
        let p = self.provider.read().unwrap_or_else(|e| e.into_inner());
        (p.0, p.1.clone())
    }

    /// Changes the number of global request slots from `from` to `to`.
    /// Shrinking waits (in the background) for in-flight requests to return
    /// their permits, then retires them.
    fn resize_slots(&self, from: u32, to: u32) {
        if to > from {
            self.slots.add_permits((to - from) as usize);
        } else if from > to {
            let slots = self.slots.clone();
            tokio::spawn(async move {
                if let Ok(p) = slots.acquire_many_owned(from - to).await {
                    p.forget();
                }
            });
        }
    }
}

pub struct EngineDeps {
    pub db: Database,
    pub events: Arc<dyn EventSink>,
    pub secrets: Arc<dyn SecretStore>,
    pub http: reqwest::Client,
    pub registry: ProviderRegistry,
    /// Overrides the YouTube API base URL (tests only).
    pub youtube_base_url: Option<String>,
}

pub struct Engine {
    shared: Arc<Shared>,
    secrets: Arc<dyn SecretStore>,
    /// Cached so status queries never touch the OS keychain, which can block
    /// (or prompt the user) and must stay off async worker threads.
    has_api_key: AtomicBool,
    /// Serializes settings saves: slot resizing is computed from the previous value.
    settings_lock: tokio::sync::Mutex<()>,
    http: reqwest::Client,
    registry: ProviderRegistry,
    youtube_base_url: String,
    /// Test hook: a fixed provider that bypasses the registry.
    fixed_provider: Option<Arc<dyn YoutubeProvider>>,
}

impl Engine {
    pub async fn new(deps: EngineDeps) -> Result<Arc<Engine>> {
        Self::build(deps, None).await
    }

    /// Builds an engine whose provider is fixed (used by integration tests).
    pub async fn with_provider(
        deps: EngineDeps,
        provider: Arc<dyn YoutubeProvider>,
    ) -> Result<Arc<Engine>> {
        Self::build(deps, Some(provider)).await
    }

    async fn build(
        deps: EngineDeps,
        fixed: Option<Arc<dyn YoutubeProvider>>,
    ) -> Result<Arc<Engine>> {
        let settings = deps.db.read(settings_repo::load_app_settings).await?;
        let provider_id = settings.provider.as_str();
        let used = deps
            .db
            .read(move |c| maintenance::quota_used_today(c, provider_id))
            .await?;
        let quota = Arc::new(QuotaTracker::new(
            u64::from(settings.daily_quota_units),
            used.max(0) as u64,
        ));
        let search_used = deps.db.read(maintenance::api_search_calls_today).await?;
        let search_quota = Arc::new(QuotaTracker::new(
            u64::from(settings.daily_search_calls),
            search_used.max(0) as u64,
        ));
        let placeholder: Arc<dyn YoutubeProvider> = Arc::new(unconfigured::Unconfigured::new(
            quota.clone(),
            "initializing",
        ));
        let shared = Arc::new(Shared {
            db: deps.db,
            events: deps.events,
            slots: Arc::new(Semaphore::new(settings.max_concurrent_requests as usize)),
            provider: RwLock::new((settings.provider, placeholder)),
            settings: RwLock::new(Arc::new(settings)),
            runners: Mutex::new(HashMap::new()),
            metrics: Arc::new(RuntimeMetrics::default()),
            quota,
            search_quota,
            closing: CancellationToken::new(),
        });
        let engine = Arc::new(Engine {
            shared,
            secrets: deps.secrets,
            has_api_key: AtomicBool::new(false),
            settings_lock: tokio::sync::Mutex::new(()),
            http: deps.http,
            registry: deps.registry,
            youtube_base_url: deps
                .youtube_base_url
                .unwrap_or_else(|| ynh_providers::youtube::DEFAULT_BASE_URL.to_string()),
            fixed_provider: fixed,
        });
        engine.rebuild_provider().await;
        engine.recover().await?;
        tokio::spawn(maintenance_loop(engine.shared.clone()));
        Ok(engine)
    }

    pub fn db(&self) -> &Database {
        &self.shared.db
    }

    pub fn settings(&self) -> Arc<AppSettings> {
        self.shared.settings()
    }

    /// Runs a credential-store operation on the blocking pool.
    async fn with_secrets<T: Send + 'static>(
        &self,
        f: impl FnOnce(&dyn SecretStore) -> std::result::Result<T, String> + Send + 'static,
    ) -> Result<T> {
        let secrets = self.secrets.clone();
        tokio::task::spawn_blocking(move || f(secrets.as_ref()))
            .await
            .map_err(|e| EngineError::Secrets(e.to_string()))?
            .map_err(EngineError::Secrets)
    }

    async fn rebuild_provider(&self) {
        let key_name = ProviderKind::YoutubeDataApi.as_str();
        let api_key = match self.with_secrets(move |s| s.get(key_name)).await {
            Ok(k) => k,
            Err(e) => {
                tracing::warn!(error = %e, "credential store unavailable");
                None
            }
        };
        self.has_api_key.store(api_key.is_some(), Ordering::Relaxed);
        let settings = self.shared.settings();
        let kind = settings.provider;
        let provider: Arc<dyn YoutubeProvider> = if let Some(p) = &self.fixed_provider {
            p.clone()
        } else {
            let extractor_binary = {
                let p = settings.extractor_binary_path.trim();
                if p.is_empty() {
                    None
                } else {
                    Some(std::path::PathBuf::from(p))
                }
            };
            let cfg = ProviderConfig {
                http: self.http.clone(),
                api_key: api_key.filter(|_| kind == ProviderKind::YoutubeDataApi),
                base_url: self.youtube_base_url.clone(),
                request_timeout: Duration::from_secs(u64::from(settings.request_timeout_secs)),
                max_response_bytes: settings.max_response_bytes,
                requests_per_second: settings.requests_per_second,
                quota: self.shared.quota.clone(),
                search_quota: self.shared.search_quota.clone(),
                extractor_binary,
                max_extractor_processes: settings.max_concurrent_requests,
            };
            match self.registry.create(kind.as_str(), &cfg) {
                Ok(p) => p,
                Err(e) => Arc::new(unconfigured::Unconfigured::new(
                    self.shared.quota.clone(),
                    &e.to_string(),
                )),
            }
        };
        *self
            .shared
            .provider
            .write()
            .unwrap_or_else(|e| e.into_inner()) = (kind, provider);
    }

    /// Crash recovery: interrupted jobs return to the queue and interrupted
    /// campaigns become PAUSED so the user can resume them explicitly.
    async fn recover(&self) -> Result<()> {
        let recovered = self
            .shared
            .db
            .write(1, |c| {
                let reset = jobs::reset_running(c, None)?;
                let active = campaigns::ids_in_states(
                    c,
                    &[CampaignState::Queued, CampaignState::Running, CampaignState::Pausing, CampaignState::Stopping],
                )?;
                for (id, state) in &active {
                    let to = match state {
                        CampaignState::Stopping => CampaignState::Stopped,
                        _ => CampaignState::Paused,
                    };
                    if *state == CampaignState::Pausing {
                        campaigns::transition(c, *id, CampaignState::Paused, None, None)?;
                    } else {
                        campaigns::transition(
                            c,
                            *id,
                            to,
                            Some("Interrupted: the application closed while this campaign was active. Resume to continue."),
                            None,
                        )?;
                    }
                }
                Ok((reset, active.len()))
            })
            .await?;
        if recovered.0 > 0 || recovered.1 > 0 {
            tracing::info!(
                jobs = recovered.0,
                campaigns = recovered.1,
                "recovered interrupted work"
            );
        }
        Ok(())
    }

    // ---------------- Settings & provider ----------------

    pub async fn save_settings(&self, new: AppSettings) -> Result<Arc<AppSettings>> {
        let _serialized = self.settings_lock.lock().await;
        let new = new.sanitized();
        let old = self.shared.settings();
        if new.provider != old.provider && self.running_count() > 0 {
            return Err(EngineError::Conflict(
                "pause or stop running campaigns before switching provider".into(),
            ));
        }
        let to_save = new.clone();
        self.shared
            .db
            .write(1, move |c| settings_repo::save_app_settings(c, &to_save))
            .await?;
        self.shared
            .resize_slots(old.max_concurrent_requests, new.max_concurrent_requests);
        self.shared
            .quota
            .set_limit(u64::from(new.daily_quota_units));
        self.shared
            .search_quota
            .set_limit(u64::from(new.daily_search_calls));
        if new.provider != old.provider {
            // Quota is per provider; mock usage must not exhaust the real API's budget.
            let id = new.provider.as_str();
            let used = self
                .shared
                .db
                .read(move |c| maintenance::quota_used_today(c, id))
                .await?;
            self.shared.quota.reset(used.max(0) as u64);
        }
        let arc = Arc::new(new);
        *self
            .shared
            .settings
            .write()
            .unwrap_or_else(|e| e.into_inner()) = arc.clone();
        self.rebuild_provider().await;
        Ok(arc)
    }

    pub async fn set_api_key(&self, key: &str) -> Result<()> {
        let key = key.trim();
        if key.is_empty()
            || key.len() > 256
            || key.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(EngineError::Invalid("API key format is invalid".into()));
        }
        let key = key.to_string();
        self.with_secrets(move |s| s.set(ProviderKind::YoutubeDataApi.as_str(), &key))
            .await?;
        self.rebuild_provider().await;
        Ok(())
    }

    pub async fn delete_api_key(&self) -> Result<()> {
        self.with_secrets(|s| s.delete(ProviderKind::YoutubeDataApi.as_str()))
            .await?;
        self.rebuild_provider().await;
        Ok(())
    }

    pub fn quota_status(&self) -> QuotaStatus {
        self.shared.provider().1.quota_status()
    }

    pub fn provider_info(&self) -> ProviderInfo {
        let (kind, p) = self.shared.provider();
        let caps = p.capabilities();
        ProviderInfo {
            kind,
            configured: caps.id != unconfigured::PROVIDER_ID,
            capabilities: caps,
            quota: p.quota_status(),
            has_api_key: self.has_api_key.load(Ordering::Relaxed),
        }
    }

    pub async fn test_connection(&self) -> Result<()> {
        let (_, p) = self.shared.provider();
        p.check_connection().await?;
        Ok(())
    }

    // ---------------- Campaign lifecycle ----------------

    pub async fn create_campaign(&self, config: CampaignConfig) -> Result<CampaignRow> {
        let config = config
            .validate()
            .map_err(|e| EngineError::Invalid(e.to_string()))?;
        let niche = match &config.niche_slug {
            Some(slug) => {
                let s = slug.clone();
                Some(
                    self.shared
                        .db
                        .read(move |c| niches::get_definition(c, &s))
                        .await?
                        .ok_or_else(|| EngineError::Invalid(format!("unknown niche {slug}")))?,
                )
            }
            None => None,
        };
        let expanded = keywords::expand(&config, niche.as_ref());
        if expanded.is_empty() {
            return Err(EngineError::Invalid(
                "no keywords: add seed keywords or choose a niche with dictionary keywords".into(),
            ));
        }
        let (kind, _) = self.shared.provider();
        let max_attempts = runner::job_max_attempts(self.shared.settings().retry_attempts);
        let uuid = uuid::Uuid::new_v4().to_string();
        let id = self
            .shared
            .db
            .write(expanded.len(), move |c| {
                let id = campaigns::insert(c, &uuid, &config, kind.as_str(), &expanded)?;
                let now = now_ts();
                for k in &expanded {
                    for search_kind in &config.search_kinds {
                        jobs::enqueue(
                            c,
                            id,
                            &JobPayload::Search {
                                keyword: k.keyword.clone(),
                                kind: *search_kind,
                                page_token: None,
                                page_index: 0,
                            },
                            max_attempts,
                            now,
                        )?;
                    }
                }
                Ok(id)
            })
            .await?;
        self.get_campaign(id).await
    }

    pub async fn get_campaign(&self, id: i64) -> Result<CampaignRow> {
        Ok(self.shared.db.read(move |c| campaigns::get(c, id)).await?)
    }

    pub async fn list_campaigns(&self) -> Result<Vec<CampaignRow>> {
        Ok(self.shared.db.read(|c| campaigns::list(c, 500)).await?)
    }

    pub async fn start_campaign(self: &Arc<Self>, id: i64) -> Result<()> {
        let campaign = self.get_campaign(id).await?;
        let (kind, provider) = self.shared.provider();
        if campaign.provider != kind.as_str() {
            return Err(EngineError::Conflict(format!(
                "this campaign was created with the '{}' provider; switch the provider in Settings to resume it",
                campaign.provider
            )));
        }
        if !campaign.state.can_start() {
            return Err(EngineError::Conflict(format!(
                "cannot start a campaign in state {}",
                campaign.state.as_str()
            )));
        }
        if provider.capabilities().id == unconfigured::PROVIDER_ID {
            provider.check_connection().await?;
        }
        self.shared
            .db
            .write(1, move |c| {
                jobs::reset_running(c, Some(id))?;
                campaigns::transition(c, id, CampaignState::Queued, None, None)
            })
            .await?;
        self.shared
            .events
            .state_changed(id, CampaignState::Queued, None);
        self.schedule().await;
        Ok(())
    }

    pub async fn pause_campaign(&self, id: i64) -> Result<()> {
        let state = self.get_campaign(id).await?.state;
        match state {
            CampaignState::Running => {
                self.shared
                    .db
                    .write(1, move |c| {
                        campaigns::transition(c, id, CampaignState::Pausing, None, None)
                    })
                    .await?;
                self.shared
                    .events
                    .state_changed(id, CampaignState::Pausing, None);
                if let Some(h) = self.runner(id) {
                    h.pause.cancel();
                }
                Ok(())
            }
            CampaignState::Queued => self.transition_now(id, CampaignState::Paused, None).await,
            other => Err(EngineError::Conflict(format!(
                "cannot pause a campaign in state {}",
                other.as_str()
            ))),
        }
    }

    pub async fn stop_campaign(&self, id: i64) -> Result<()> {
        let state = self.get_campaign(id).await?.state;
        match state {
            CampaignState::Running | CampaignState::Pausing => {
                self.shared
                    .db
                    .write(1, move |c| {
                        campaigns::transition(c, id, CampaignState::Stopping, None, None)
                    })
                    .await?;
                self.shared
                    .events
                    .state_changed(id, CampaignState::Stopping, None);
                if let Some(h) = self.runner(id) {
                    h.stop.cancel();
                }
                Ok(())
            }
            CampaignState::Queued
            | CampaignState::Created
            | CampaignState::Paused
            | CampaignState::Failed
            | CampaignState::QuotaExhausted => {
                self.transition_now(id, CampaignState::Stopped, None).await
            }
            other => Err(EngineError::Conflict(format!(
                "cannot stop a campaign in state {}",
                other.as_str()
            ))),
        }
    }

    async fn transition_now(
        &self,
        id: i64,
        to: CampaignState,
        msg: Option<&'static str>,
    ) -> Result<()> {
        self.shared
            .db
            .write(1, move |c| campaigns::transition(c, id, to, msg, None))
            .await?;
        self.shared.events.state_changed(id, to, msg);
        Ok(())
    }

    pub async fn retry_failed_jobs(&self, id: i64) -> Result<usize> {
        Ok(self
            .shared
            .db
            .write(1, move |c| jobs::retry_failed(c, id))
            .await?)
    }

    pub async fn duplicate_campaign(&self, id: i64) -> Result<CampaignRow> {
        let mut config = self.get_campaign(id).await?.config;
        config.name = format!("{} (copy)", config.name)
            .chars()
            .take(120)
            .collect();
        self.create_campaign(config).await
    }

    pub async fn delete_campaign(&self, id: i64) -> Result<()> {
        if self.runner(id).is_some() {
            return Err(EngineError::Conflict(
                "stop the campaign before deleting it".into(),
            ));
        }
        Ok(self
            .shared
            .db
            .write(1, move |c| campaigns::delete(c, id))
            .await?)
    }

    pub async fn campaign_progress(&self, id: i64) -> Result<CampaignProgress> {
        progress::load(&self.shared, id, None).await
    }

    fn runner(&self, id: i64) -> Option<RunnerHandle> {
        self.shared
            .runners
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&id)
            .cloned()
    }

    pub fn running_count(&self) -> usize {
        self.shared
            .runners
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len()
    }

    /// Starts runners for QUEUED campaigns while capacity allows.
    pub(crate) async fn schedule(self: &Arc<Self>) {
        runner::schedule(self.shared.clone()).await;
    }

    pub fn runtime_snapshot(&self) -> RuntimeSnapshot {
        let m = &self.shared.metrics;
        RuntimeSnapshot {
            active_workers: m.active_workers.load(Ordering::Relaxed),
            max_workers: self.shared.settings().max_concurrent_requests,
            running_campaigns: self.running_count(),
            requests_ok: m.requests_ok.load(Ordering::Relaxed),
            requests_failed: m.requests_failed.load(Ordering::Relaxed),
            jobs_completed: m.jobs_completed.load(Ordering::Relaxed),
            writer: self.shared.db.writer_stats(),
        }
    }

    /// Graceful shutdown: in-flight requests are cancelled, their jobs return to
    /// the queue, running campaigns become PAUSED, then the writer flushes.
    pub async fn shutdown(&self) {
        self.shared.closing.cancel();
        let handles: Vec<CancellationToken> = self
            .shared
            .runners
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .map(|h| h.shutdown.clone())
            .collect();
        for h in &handles {
            h.cancel();
        }
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
        while self.running_count() > 0 && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        self.shared.db.close().await;
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // The maintenance task and any runners hold `Arc<Shared>`. Without this
        // cancel they keep the database (and its writer thread) alive after the
        // last `Engine` handle is dropped — a process-wide leak across tests
        // and after a forgotten shutdown.
        self.shared.closing.cancel();
    }
}

async fn prune_history(shared: &Shared) {
    let s = shared.settings();
    let (log_days, metric_days) = (s.provider_log_retention_days, s.retention_days.max(30));
    match shared
        .db
        .write(1, move |c| {
            maintenance::prune_history(c, log_days, metric_days)
        })
        .await
    {
        Ok(r) => tracing::debug!(
            provider_logs = r.provider_logs_deleted,
            channel_metrics = r.channel_metrics_deleted,
            video_metrics = r.video_metrics_deleted,
            "history pruned"
        ),
        Err(e) => tracing::warn!(error = %e, "history pruning failed"),
    }
}

/// Keeps provider logs and metric history inside their retention windows for
/// sessions that stay open for days (pruning at startup alone let them grow).
async fn maintenance_loop(shared: Arc<Shared>) {
    let mut tick = tokio::time::interval(MAINTENANCE_INTERVAL);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = shared.closing.cancelled() => return,
            _ = tick.tick() => {
                prune_history(&shared).await;
                let days = shared.settings().retention_days;
                while !shared.closing.is_cancelled() {
                    match shared.db.write(500, move |c| {
                        maintenance::expire_api_batch(c, days, ynh_domain::time::now_ts())
                    }).await {
                        Ok(0) => break,
                        Ok(_) => tokio::task::yield_now().await,
                        Err(error) => {
                            tracing::warn!(%error, "API data expiration failed");
                            break;
                        }
                    }
                }
                if let Err(error) = shared.db.write(1, |c| {
                    ynh_storage::watchlist::prune_orphans(c).map(|_| ())
                }).await {
                    tracing::warn!(%error, "Could not prune orphaned watchlist entries");
                }
            },
        }
    }
}
