//! Campaign engine integration tests against the deterministic mock provider.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use ynh_domain::{AppSettings, CampaignConfig, CampaignState, ProviderKind, SearchKind};
use ynh_engine::{CampaignProgress, Engine, EngineDeps, EventSink, MemorySecretStore};
use ynh_providers::mock::{MockOptions, MockProvider};
use ynh_providers::{ProviderRegistry, QuotaTracker};
use ynh_storage::{jobs, Database, DbOptions};

#[derive(Default)]
struct Recorder {
    states: Mutex<Vec<(i64, CampaignState)>>,
    progress: Mutex<u64>,
}

impl EventSink for Recorder {
    fn progress(&self, _: &CampaignProgress) {
        *self.progress.lock().unwrap() += 1;
    }
    fn state_changed(&self, id: i64, state: CampaignState, _: Option<&str>) {
        self.states.lock().unwrap().push((id, state));
    }
}

struct Harness {
    engine: Arc<Engine>,
    events: Arc<Recorder>,
    path: std::path::PathBuf,
    /// Dropped last so the engine releases the database file first.
    _dir: tempfile::TempDir,
}

async fn harness_at(dir: tempfile::TempDir, opts: MockOptions, settings: AppSettings) -> Harness {
    let path = dir.path().join("engine.db");
    let db = Database::open(&path, DbOptions::default()).unwrap();
    let s = settings.clone();
    db.write(1, move |c| ynh_storage::settings::save_app_settings(c, &s))
        .await
        .unwrap();
    let events = Arc::new(Recorder::default());
    let provider = Arc::new(MockProvider::new(
        opts,
        Arc::new(QuotaTracker::new(1_000_000, 0)),
    ));
    let engine = Engine::with_provider(
        EngineDeps {
            db,
            events: events.clone(),
            secrets: Arc::new(MemorySecretStore::default()),
            http: reqwest::Client::new(),
            registry: ProviderRegistry::default(),
            youtube_base_url: None,
        },
        provider,
    )
    .await
    .unwrap();
    Harness {
        engine,
        events,
        path,
        _dir: dir,
    }
}

async fn harness(opts: MockOptions) -> Harness {
    harness_at(tempfile::tempdir().unwrap(), opts, mock_settings()).await
}

fn mock_settings() -> AppSettings {
    AppSettings {
        provider: ProviderKind::Mock,
        ..Default::default()
    }
}

fn fast(max_pages: u32) -> MockOptions {
    MockOptions {
        latency: Duration::ZERO,
        max_pages,
        ..Default::default()
    }
}

fn config(target: u32, keywords: &[&str]) -> CampaignConfig {
    CampaignConfig {
        name: "test".into(),
        seed_keywords: keywords.iter().map(|s| s.to_string()).collect(),
        keyword_strategy: ynh_domain::KeywordStrategy::Manual,
        target_channels: target,
        max_pages_per_keyword: 3,
        ..Default::default()
    }
}

#[tokio::test]
async fn an_unconfigured_provider_leaves_the_campaign_in_draft() {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(dir.path().join("unconfigured.db"), DbOptions::default()).unwrap();
    db.write(1, |c| {
        ynh_storage::settings::save_app_settings(
            c,
            &AppSettings {
                provider: ProviderKind::YoutubeDataApi,
                ..Default::default()
            },
        )
    })
    .await
    .unwrap();
    let engine = Engine::new(EngineDeps {
        db,
        events: Arc::new(Recorder::default()),
        secrets: Arc::new(MemorySecretStore::default()),
        http: reqwest::Client::new(),
        registry: ProviderRegistry::default(),
        youtube_base_url: None,
    })
    .await
    .unwrap();
    let draft = engine.create_campaign(config(5, &["test"])).await.unwrap();
    assert!(matches!(
        engine.start_campaign(draft.id).await,
        Err(ynh_engine::EngineError::Provider(
            ynh_providers::ProviderError::NotConfigured(_)
        ))
    ));
    assert_eq!(
        engine.get_campaign(draft.id).await.unwrap().state,
        CampaignState::Created
    );
    assert_eq!(engine.running_count(), 0);
}

async fn wait_for(
    engine: &Engine,
    id: i64,
    states: &[CampaignState],
    timeout: Duration,
) -> CampaignState {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let s = engine.get_campaign(id).await.unwrap().state;
        if states.contains(&s) && engine.running_count() == 0 {
            return s;
        }
        if tokio::time::Instant::now() > deadline {
            panic!("timed out waiting for {states:?}; current state {s:?}");
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn scalar(db: &Database, sql: &'static str, id: i64) -> i64 {
    db.read(move |c| Ok(c.query_row(sql, [id], |r| r.get(0))?))
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn campaign_runs_to_completion_with_consistent_counters() {
    let h = harness(fast(2)).await;
    let c = h
        .engine
        .create_campaign(config(10_000, &["pokemon cards", "pokemon go"]))
        .await
        .unwrap();
    assert_eq!(c.state, CampaignState::Created);
    h.engine.start_campaign(c.id).await.unwrap();
    let state = wait_for(
        &h.engine,
        c.id,
        &[CampaignState::Completed],
        Duration::from_secs(30),
    )
    .await;
    assert_eq!(state, CampaignState::Completed);

    let row = h.engine.get_campaign(c.id).await.unwrap();
    let db = h.engine.db();
    let linked = scalar(
        db,
        "SELECT COUNT(*) FROM campaign_channels WHERE campaign_id = ?1",
        c.id,
    )
    .await;
    let qualified = scalar(
        db,
        "SELECT COUNT(*) FROM campaign_channels WHERE campaign_id = ?1 AND status = 'qualified'",
        c.id,
    )
    .await;
    let with_video = scalar(
        db,
        "SELECT COUNT(*) FROM campaign_channels WHERE campaign_id = ?1 AND status = 'qualified' AND representative_video_id IS NOT NULL",
        c.id,
    )
    .await;
    let videos = scalar(
        db,
        "SELECT COUNT(*) FROM campaign_videos WHERE campaign_id = ?1",
        c.id,
    )
    .await;
    assert!(linked > 0);
    assert_eq!(
        row.discovered_channels, linked,
        "discovered counter counts unique channels only"
    );
    assert_eq!(row.qualified_channels, qualified);
    assert_eq!(row.channels_with_video, with_video);
    assert_eq!(row.discovered_videos, videos);
    assert_eq!(qualified, linked, "no filters: every channel qualifies");
    // 2 keywords x 2 pages of search + detail jobs, all done.
    let counts = db.read(move |cn| jobs::counts(cn, c.id)).await.unwrap();
    assert_eq!(counts.pending + counts.running + counts.failed, 0);
    assert!(counts.done >= 4);
    assert_eq!(
        row.finish_reason.as_deref(),
        Some("all keywords and result pages processed")
    );
    // Every stored record from this run is labelled as mock data.
    let non_mock = scalar(
        db,
        "SELECT COUNT(*) FROM channels WHERE source <> 'mock' AND ?1 > 0",
        1,
    )
    .await;
    assert_eq!(non_mock, 0);
    assert!(*h.events.progress.lock().unwrap() > 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn duplicates_are_not_counted_twice() {
    let h = harness(fast(1)).await;
    // Same first word => overlapping mock channel pool.
    let a = h
        .engine
        .create_campaign(config(10_000, &["history rome"]))
        .await
        .unwrap();
    h.engine.start_campaign(a.id).await.unwrap();
    wait_for(
        &h.engine,
        a.id,
        &[CampaignState::Completed],
        Duration::from_secs(30),
    )
    .await;
    let b = h
        .engine
        .create_campaign(config(10_000, &["history rome", "history greece"]))
        .await
        .unwrap();
    h.engine.start_campaign(b.id).await.unwrap();
    wait_for(
        &h.engine,
        b.id,
        &[CampaignState::Completed],
        Duration::from_secs(30),
    )
    .await;

    let db = h.engine.db();
    let global = scalar(db, "SELECT COUNT(*) FROM channels WHERE ?1 > 0", 1).await;
    let a_row = h.engine.get_campaign(a.id).await.unwrap();
    let b_row = h.engine.get_campaign(b.id).await.unwrap();
    assert!(
        global < a_row.discovered_channels + b_row.discovered_channels,
        "overlap is deduplicated globally"
    );
    let dup_ids = scalar(
        db,
        "SELECT COUNT(*) - COUNT(DISTINCT youtube_id) FROM channels WHERE ?1 > 0",
        1,
    )
    .await;
    assert_eq!(dup_ids, 0);
    // Second campaign reuses fresh channel details instead of refetching them all.
    let b_detail_jobs = scalar(
        db,
        "SELECT COUNT(*) FROM crawl_jobs WHERE campaign_id = ?1 AND kind = 'channel_details'",
        b.id,
    )
    .await;
    assert!(b_detail_jobs <= 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn target_reached_stops_searching() {
    let h = harness(fast(5)).await;
    let c = h
        .engine
        .create_campaign(config(5, &["gaming", "speedrun", "retro games"]))
        .await
        .unwrap();
    h.engine.start_campaign(c.id).await.unwrap();
    wait_for(
        &h.engine,
        c.id,
        &[CampaignState::Completed],
        Duration::from_secs(30),
    )
    .await;
    let row = h.engine.get_campaign(c.id).await.unwrap();
    assert!(row.qualified_channels >= 5);
    assert_eq!(
        row.finish_reason.as_deref(),
        Some("target channel count reached")
    );
    let skipped = scalar(
        h.engine.db(),
        "SELECT COUNT(*) FROM crawl_jobs WHERE campaign_id = ?1 AND status = 'skipped'",
        c.id,
    )
    .await;
    assert!(
        skipped > 0,
        "remaining searches are skipped instead of spending quota"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn subscriber_filters_are_enforced() {
    let h = harness(fast(1)).await;
    let mut cfg = config(10_000, &["science"]);
    cfg.min_subscribers = Some(1000);
    cfg.max_subscribers = Some(500_000);
    let c = h.engine.create_campaign(cfg).await.unwrap();
    h.engine.start_campaign(c.id).await.unwrap();
    wait_for(
        &h.engine,
        c.id,
        &[CampaignState::Completed],
        Duration::from_secs(30),
    )
    .await;
    let db = h.engine.db();
    let violations = scalar(
        db,
        "SELECT COUNT(*) FROM campaign_channels cc JOIN channels ch ON ch.id = cc.channel_id
         WHERE cc.campaign_id = ?1 AND cc.status = 'qualified'
           AND (ch.subscriber_count IS NULL OR ch.subscriber_count < 1000 OR ch.subscriber_count > 500000)",
        c.id,
    )
    .await;
    assert_eq!(violations, 0);
    let filtered = scalar(
        db,
        "SELECT COUNT(*) FROM campaign_channels WHERE campaign_id = ?1 AND status = 'filtered'",
        c.id,
    )
    .await;
    assert!(filtered > 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn channel_search_fetches_uploads_for_representative_videos() {
    let h = harness(fast(1)).await;
    let mut cfg = config(10_000, &["travel"]);
    cfg.search_kinds = vec![SearchKind::Channel];
    let c = h.engine.create_campaign(cfg).await.unwrap();
    h.engine.start_campaign(c.id).await.unwrap();
    wait_for(
        &h.engine,
        c.id,
        &[CampaignState::Completed],
        Duration::from_secs(30),
    )
    .await;
    let row = h.engine.get_campaign(c.id).await.unwrap();
    assert!(row.qualified_channels > 0);
    assert_eq!(row.channels_with_video, row.qualified_channels);
    let uploads = scalar(
        h.engine.db(),
        "SELECT COUNT(*) FROM crawl_jobs WHERE campaign_id = ?1 AND kind = 'channel_uploads'",
        c.id,
    )
    .await;
    assert!(uploads > 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pause_resume_and_stop() {
    let opts = MockOptions {
        latency: Duration::from_millis(60),
        max_pages: 4,
        ..Default::default()
    };
    let h = harness(opts).await;
    let c = h
        .engine
        .create_campaign(config(10_000, &["a b", "c d", "e f", "g h"]))
        .await
        .unwrap();
    h.engine.start_campaign(c.id).await.unwrap();
    tokio::time::sleep(Duration::from_millis(250)).await;
    h.engine.pause_campaign(c.id).await.unwrap();
    let s = wait_for(
        &h.engine,
        c.id,
        &[CampaignState::Paused],
        Duration::from_secs(10),
    )
    .await;
    assert_eq!(s, CampaignState::Paused);
    let db = h.engine.db();
    let counts = db.read(move |cn| jobs::counts(cn, c.id)).await.unwrap();
    assert_eq!(counts.running, 0, "no job left running after pause");
    assert!(counts.pending > 0, "work remains for resume");
    let before = h
        .engine
        .get_campaign(c.id)
        .await
        .unwrap()
        .discovered_channels;

    h.engine.start_campaign(c.id).await.unwrap();
    tokio::time::sleep(Duration::from_millis(250)).await;
    h.engine.stop_campaign(c.id).await.unwrap();
    let s = wait_for(
        &h.engine,
        c.id,
        &[CampaignState::Stopped],
        Duration::from_secs(10),
    )
    .await;
    assert_eq!(s, CampaignState::Stopped);
    let counts = db.read(move |cn| jobs::counts(cn, c.id)).await.unwrap();
    assert_eq!(counts.running, 0, "cancelled jobs return to the queue");
    assert!(
        h.engine
            .get_campaign(c.id)
            .await
            .unwrap()
            .discovered_channels
            >= before
    );

    // A stopped campaign can be resumed and finishes.
    h.engine.start_campaign(c.id).await.unwrap();
    let s = wait_for(
        &h.engine,
        c.id,
        &[CampaignState::Completed],
        Duration::from_secs(60),
    )
    .await;
    assert_eq!(s, CampaignState::Completed);
    let states: Vec<CampaignState> = h
        .events
        .states
        .lock()
        .unwrap()
        .iter()
        .map(|s| s.1)
        .collect();
    for expected in [
        CampaignState::Pausing,
        CampaignState::Paused,
        CampaignState::Stopping,
        CampaignState::Stopped,
    ] {
        assert!(
            states.contains(&expected),
            "missing {expected:?} in {states:?}"
        );
    }
    // Durable quota accounting only includes requests that produced an
    // outcome; cancelled waits are not invented as spend. Log and counter agree.
    let logged = scalar(
        db,
        "SELECT COALESCE(SUM(quota_cost), 0) FROM provider_logs WHERE campaign_id = ?1",
        c.id,
    )
    .await;
    let counted = h.engine.get_campaign(c.id).await.unwrap().quota_units_used;
    assert_eq!(logged, counted);
    let cancelled = scalar(
        db,
        "SELECT COUNT(*) FROM provider_logs WHERE campaign_id = ?1 AND error_code = 'cancelled'",
        c.id,
    )
    .await;
    assert_eq!(cancelled, 0, "cancels must not invent provider log spend");
}

/// Wraps the mock provider and records the peak number of concurrent calls.
struct Counting {
    inner: MockProvider,
    now: std::sync::atomic::AtomicUsize,
    peak: std::sync::atomic::AtomicUsize,
}

impl Counting {
    async fn track<T>(&self, f: impl std::future::Future<Output = T>) -> T {
        use std::sync::atomic::Ordering::SeqCst;
        let n = self.now.fetch_add(1, SeqCst) + 1;
        self.peak.fetch_max(n, SeqCst);
        let out = f.await;
        self.now.fetch_sub(1, SeqCst);
        out
    }
}

#[async_trait::async_trait]
impl ynh_providers::YoutubeProvider for Counting {
    fn capabilities(&self) -> ynh_providers::ProviderCapabilities {
        self.inner.capabilities()
    }
    fn quota_status(&self) -> ynh_providers::QuotaStatus {
        self.inner.quota_status()
    }
    async fn search_videos(
        &self,
        r: &ynh_providers::SearchRequest,
    ) -> Result<ynh_providers::SearchPage<ynh_domain::Video>, ynh_providers::ProviderError> {
        self.track(self.inner.search_videos(r)).await
    }
    async fn search_channels(
        &self,
        r: &ynh_providers::SearchRequest,
    ) -> Result<ynh_providers::SearchPage<ynh_domain::Channel>, ynh_providers::ProviderError> {
        self.track(self.inner.search_channels(r)).await
    }
    async fn get_channels(
        &self,
        ids: &[String],
    ) -> Result<Vec<ynh_domain::Channel>, ynh_providers::ProviderError> {
        self.track(self.inner.get_channels(ids)).await
    }
    async fn get_videos(
        &self,
        ids: &[String],
    ) -> Result<Vec<ynh_domain::Video>, ynh_providers::ProviderError> {
        self.track(self.inner.get_videos(ids)).await
    }
    async fn get_playlist_items(
        &self,
        id: &str,
        token: Option<&str>,
        max: u32,
    ) -> Result<ynh_providers::SearchPage<ynh_providers::PlaylistEntry>, ynh_providers::ProviderError>
    {
        self.track(self.inner.get_playlist_items(id, token, max))
            .await
    }
    async fn get_channel_playlists(
        &self,
        id: &str,
        token: Option<&str>,
    ) -> Result<ynh_providers::SearchPage<ynh_domain::Playlist>, ynh_providers::ProviderError> {
        self.track(self.inner.get_channel_playlists(id, token))
            .await
    }
    async fn check_connection(&self) -> Result<(), ynh_providers::ProviderError> {
        self.inner.check_connection().await
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn shrinking_request_slots_takes_effect_while_running() {
    use std::sync::atomic::Ordering::SeqCst;
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(dir.path().join("engine.db"), DbOptions::default()).unwrap();
    let settings = AppSettings {
        max_concurrent_requests: 8,
        ..mock_settings()
    };
    let s = settings.clone();
    db.write(1, move |c| ynh_storage::settings::save_app_settings(c, &s))
        .await
        .unwrap();
    let provider = Arc::new(Counting {
        inner: MockProvider::new(
            MockOptions {
                latency: Duration::from_millis(40),
                max_pages: 4,
                ..Default::default()
            },
            Arc::new(QuotaTracker::new(1_000_000, 0)),
        ),
        now: Default::default(),
        peak: Default::default(),
    });
    let engine = Engine::with_provider(
        EngineDeps {
            db,
            events: Arc::new(Recorder::default()),
            secrets: Arc::new(MemorySecretStore::default()),
            http: reqwest::Client::new(),
            registry: ProviderRegistry::default(),
            youtube_base_url: None,
        },
        provider.clone(),
    )
    .await
    .unwrap();
    // Two campaigns share the global limit; each alone claims at most 8 jobs,
    // so only together can they exceed the limit while it is being resized.
    let mut ids = Vec::new();
    for prefix in ["topic", "subject"] {
        let keywords: Vec<String> = (0..24).map(|i| format!("{prefix} {i}")).collect();
        let refs: Vec<&str> = keywords.iter().map(String::as_str).collect();
        let c = engine
            .create_campaign(config(1_000_000, &refs))
            .await
            .unwrap();
        engine.start_campaign(c.id).await.unwrap();
        ids.push(c.id);
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        provider.peak.load(SeqCst) > 2,
        "campaigns used the wide limit"
    );

    provider.peak.store(provider.now.load(SeqCst), SeqCst);
    engine
        .save_settings(AppSettings {
            max_concurrent_requests: 2,
            ..settings
        })
        .await
        .unwrap();
    // Requests admitted under the old limit finish within one latency period;
    // nothing new may start alongside them.
    tokio::time::sleep(Duration::from_millis(200)).await;
    let transition_peak = provider.peak.load(SeqCst);
    assert!(
        transition_peak <= 8,
        "{transition_peak} concurrent requests while draining the old limit of 8"
    );
    provider.peak.store(0, SeqCst);
    tokio::time::sleep(Duration::from_millis(600)).await;
    let peak = provider.peak.load(SeqCst);
    for id in &ids {
        let _ = engine.stop_campaign(*id).await;
    }
    for id in ids {
        wait_for(
            &engine,
            id,
            &[CampaignState::Stopped, CampaignState::Completed],
            Duration::from_secs(10),
        )
        .await;
    }
    assert!(peak >= 1, "work continued after shrinking");
    assert!(
        peak <= 2,
        "observed {peak} concurrent requests with a limit of 2"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn switching_provider_reloads_that_providers_quota() {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(dir.path().join("engine.db"), DbOptions::default()).unwrap();
    let s = mock_settings();
    db.write(1, move |c| {
        ynh_storage::settings::save_app_settings(c, &s)?;
        ynh_storage::maintenance::log_provider_call(
            c, None, "mock", "search", None, 9_000, None, 1,
        )?;
        ynh_storage::maintenance::log_provider_call(
            c,
            None,
            "youtube_data_api_v3",
            "search",
            None,
            100,
            None,
            1,
        )
    })
    .await
    .unwrap();
    let engine = Engine::new(EngineDeps {
        db,
        events: Arc::new(Recorder::default()),
        secrets: Arc::new(MemorySecretStore::default()),
        http: reqwest::Client::new(),
        registry: ProviderRegistry::default(),
        youtube_base_url: None,
    })
    .await
    .unwrap();
    assert_eq!(engine.quota_status().used_units, 9_000);
    let real = AppSettings {
        provider: ProviderKind::YoutubeDataApi,
        ..mock_settings()
    };
    engine.save_settings(real).await.unwrap();
    assert_eq!(
        engine.quota_status().used_units,
        0,
        "neither mock usage nor legacy search units count against general API quota"
    );
    assert!(!engine.provider_info().has_api_key);
    engine.set_api_key("AIzaTestKeyForUnitTests").await.unwrap();
    assert!(engine.provider_info().has_api_key);
    assert!(engine.provider_info().configured);
    assert_eq!(engine.quota_status().search.unwrap().used_calls, 1);
    engine.save_settings(mock_settings()).await.unwrap();
    assert_eq!(engine.quota_status().used_units, 9_000);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn quota_exhaustion_pauses_without_consuming_attempts() {
    let opts = MockOptions {
        latency: Duration::ZERO,
        quota_exhaust_after_calls: Some(3),
        ..Default::default()
    };
    let h = harness(opts).await;
    let c = h
        .engine
        .create_campaign(config(10_000, &["finance", "investing"]))
        .await
        .unwrap();
    h.engine.start_campaign(c.id).await.unwrap();
    let s = wait_for(
        &h.engine,
        c.id,
        &[CampaignState::QuotaExhausted],
        Duration::from_secs(10),
    )
    .await;
    assert_eq!(s, CampaignState::QuotaExhausted);
    let row = h.engine.get_campaign(c.id).await.unwrap();
    assert!(row.last_error.unwrap().contains("quota"));
    let db = h.engine.db();
    let failed = scalar(
        db,
        "SELECT COUNT(*) FROM crawl_jobs WHERE campaign_id = ?1 AND status = 'failed'",
        c.id,
    )
    .await;
    assert_eq!(failed, 0, "quota errors do not burn job attempts");
    let pending = scalar(db, "SELECT COUNT(*) FROM crawl_jobs WHERE campaign_id = ?1 AND status = 'pending' AND attempts = 0", c.id).await;
    assert!(pending > 0);
    let logged = scalar(db, "SELECT COUNT(*) FROM provider_logs WHERE campaign_id = ?1 AND error_code = 'quota_exhausted'", c.id).await;
    assert!(logged >= 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn transient_failures_are_retried_with_bounded_attempts() {
    let opts = MockOptions {
        latency: Duration::ZERO,
        fail_first_calls: 2,
        max_pages: 1,
        ..Default::default()
    };
    let settings = AppSettings {
        max_concurrent_requests: 1,
        retry_attempts: 3,
        ..mock_settings()
    };
    let h = harness_at(tempfile::tempdir().unwrap(), opts, settings).await;
    let c = h
        .engine
        .create_campaign(config(10_000, &["philosophy"]))
        .await
        .unwrap();
    // Make backoff immediate so the test does not wait minutes.
    h.engine.start_campaign(c.id).await.unwrap();
    let db = h.engine.db().clone();
    for _ in 0..200 {
        db.write(1, move |cn| {
            cn.execute("UPDATE crawl_jobs SET next_run_at = 0 WHERE campaign_id = ?1 AND status = 'pending'", [c.id])?;
            Ok(())
        })
        .await
        .unwrap();
        if h.engine.get_campaign(c.id).await.unwrap().state == CampaignState::Completed {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let s = wait_for(
        &h.engine,
        c.id,
        &[CampaignState::Completed],
        Duration::from_secs(10),
    )
    .await;
    assert_eq!(s, CampaignState::Completed);
    let row = h.engine.get_campaign(c.id).await.unwrap();
    assert_eq!(row.requests_failed, 2);
    let retried = scalar(
        &db,
        "SELECT MAX(attempts) FROM crawl_jobs WHERE campaign_id = ?1",
        c.id,
    )
    .await;
    assert_eq!(retried, 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn crash_recovery_resumes_interrupted_campaign() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("engine.db");
    let campaign_id;
    {
        // Simulate a crash mid-run: leave a RUNNING campaign with running jobs.
        let db = Database::open(&path, DbOptions::default()).unwrap();
        let s = mock_settings();
        db.write(1, move |c| ynh_storage::settings::save_app_settings(c, &s))
            .await
            .unwrap();
        let events = Arc::new(Recorder::default());
        let engine = Engine::with_provider(
            EngineDeps {
                db: db.clone(),
                events,
                secrets: Arc::new(MemorySecretStore::default()),
                http: reqwest::Client::new(),
                registry: ProviderRegistry::default(),
                youtube_base_url: None,
            },
            Arc::new(MockProvider::new(
                fast(2),
                Arc::new(QuotaTracker::new(1_000_000, 0)),
            )),
        )
        .await
        .unwrap();
        let c = engine
            .create_campaign(config(10_000, &["mystery"]))
            .await
            .unwrap();
        campaign_id = c.id;
        let id = c.id;
        db.write(1, move |cn| {
            cn.execute("UPDATE campaigns SET state = 'RUNNING' WHERE id = ?1", [id])?;
            cn.execute(
                "UPDATE crawl_jobs SET status = 'running' WHERE campaign_id = ?1",
                [id],
            )?;
            Ok(())
        })
        .await
        .unwrap();
        // Drop the engine first so Drop cancels the maintenance task; then close.
        drop(engine);
        db.close().await;
    }
    // "Restart" the application.
    let db = Database::open(&path, DbOptions::default()).unwrap();
    let engine = Engine::with_provider(
        EngineDeps {
            db,
            events: Arc::new(Recorder::default()),
            secrets: Arc::new(MemorySecretStore::default()),
            http: reqwest::Client::new(),
            registry: ProviderRegistry::default(),
            youtube_base_url: None,
        },
        Arc::new(MockProvider::new(
            fast(2),
            Arc::new(QuotaTracker::new(1_000_000, 0)),
        )),
    )
    .await
    .unwrap();
    let row = engine.get_campaign(campaign_id).await.unwrap();
    assert_eq!(row.state, CampaignState::Paused);
    assert!(row.last_error.unwrap().contains("Interrupted"));
    let running = scalar(
        engine.db(),
        "SELECT COUNT(*) FROM crawl_jobs WHERE campaign_id = ?1 AND status = 'running'",
        campaign_id,
    )
    .await;
    assert_eq!(running, 0);
    engine.start_campaign(campaign_id).await.unwrap();
    let s = wait_for(
        &engine,
        campaign_id,
        &[CampaignState::Completed],
        Duration::from_secs(30),
    )
    .await;
    assert_eq!(s, CampaignState::Completed);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn shutdown_pauses_running_campaigns() {
    let opts = MockOptions {
        latency: Duration::from_millis(100),
        ..Default::default()
    };
    let h = harness(opts).await;
    let c = h
        .engine
        .create_campaign(config(10_000, &["food", "street food", "recipes"]))
        .await
        .unwrap();
    h.engine.start_campaign(c.id).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    h.engine.shutdown().await;
    assert_eq!(h.engine.running_count(), 0);
    let db = Database::open(&h.path, DbOptions::default()).unwrap();
    let state: String = db
        .read(move |cn| {
            Ok(
                cn.query_row("SELECT state FROM campaigns WHERE id = ?1", [c.id], |r| {
                    r.get(0)
                })?,
            )
        })
        .await
        .unwrap();
    assert_eq!(state, "PAUSED");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lifecycle_guards() {
    let h = harness(fast(1)).await;
    let c = h
        .engine
        .create_campaign(config(10, &["chess"]))
        .await
        .unwrap();
    assert!(
        h.engine.pause_campaign(c.id).await.is_err(),
        "cannot pause a CREATED campaign"
    );
    let dup = h.engine.duplicate_campaign(c.id).await.unwrap();
    assert_ne!(dup.id, c.id);
    assert_eq!(dup.config.seed_keywords, c.config.seed_keywords);
    h.engine.delete_campaign(dup.id).await.unwrap();
    assert!(h.engine.get_campaign(dup.id).await.is_err());
    assert!(h
        .engine
        .create_campaign(CampaignConfig::default())
        .await
        .is_err());
}
