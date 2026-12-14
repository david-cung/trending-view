//! Campaign runner: one Tokio task per running campaign.
//!
//! Memory is bounded by design: at most `max_concurrent_requests` jobs are
//! claimed into memory per campaign, each worker holds one provider response
//! (≤ `max_response_bytes`), and results flow through the bounded writer queue.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use ynh_domain::time::now_ts;
use ynh_domain::{quota_cost, CampaignConfig, CampaignState, DataSource, JobPayload, SearchKind};
use ynh_providers::{backoff_delay, ProviderError, SearchRequest, YoutubeProvider};
use ynh_storage::campaigns::{self, CounterDelta};
use ynh_storage::jobs::{self, ClaimedJob};
use ynh_storage::{maintenance, niches};

use crate::persist::{self, Outcome};
use crate::progress::{self, LiveRun};
use crate::{Result, RunnerHandle, Shared};

const PROGRESS_INTERVAL: Duration = Duration::from_secs(1);
const RUNTIME_FLUSH_INTERVAL: Duration = Duration::from_secs(30);
const CIRCUIT_RETRY_SECS: i64 = 30;

pub(crate) fn job_max_attempts(retry_attempts: u32) -> u32 {
    retry_attempts.max(1) + 1
}

#[derive(Debug, Clone)]
enum Halt {
    Pause,
    Stop,
    Shutdown,
    Quota(String),
    Fatal(String),
    Complete(String),
}

enum JobResult {
    Done,
    Halt(Halt),
}

#[derive(Clone)]
struct JobCtx {
    campaign_id: i64,
    config: Arc<CampaignConfig>,
    niche_id: Option<i64>,
    source: DataSource,
    provider: Arc<dyn YoutubeProvider>,
    provider_id: &'static str,
    fresh_after: i64,
    max_attempts: u32,
    metrics_enabled: bool,
}

pub(crate) fn schedule(shared: Arc<Shared>) -> Pin<Box<dyn Future<Output = ()> + Send>> {
    Box::pin(async move {
        if shared.closing.is_cancelled() {
            return;
        }
        let queued = match shared
            .db
            .read(|c| campaigns::ids_in_states(c, &[CampaignState::Queued]))
            .await
        {
            Ok(q) => q,
            Err(e) => {
                tracing::error!(error = %e, "failed to read queued campaigns");
                return;
            }
        };
        let max = shared.settings().max_running_campaigns as usize;
        for (id, _) in queued {
            let tokens = {
                let mut runners = shared.runners.lock().unwrap_or_else(|e| e.into_inner());
                if runners.len() >= max {
                    break;
                }
                if runners.contains_key(&id) {
                    continue;
                }
                let h = RunnerHandle {
                    pause: CancellationToken::new(),
                    stop: CancellationToken::new(),
                    shutdown: shared.closing.child_token(),
                };
                let t = (h.pause.clone(), h.stop.clone(), h.shutdown.clone());
                runners.insert(id, h);
                t
            };
            tokio::spawn(run(shared.clone(), id, tokens.0, tokens.1, tokens.2));
        }
    })
}

async fn run(
    shared: Arc<Shared>,
    id: i64,
    pause: CancellationToken,
    stop: CancellationToken,
    shutdown: CancellationToken,
) {
    // The orchestrator runs in its own task so a panic surfaces as a JoinError
    // here: the campaign is failed and its runner slot released instead of the
    // campaign staying registered as running forever.
    let inner = tokio::spawn({
        let shared = shared.clone();
        async move { run_inner(&shared, id, &pause, &stop, &shutdown).await }
    });
    let outcome = match inner.await {
        Ok(r) => r.map_err(|e| e.to_string()),
        Err(e) if e.is_panic() => Err("internal error: campaign runner panicked".into()),
        Err(e) => Err(format!("campaign runner aborted: {e}")),
    };
    if let Err(msg) = outcome {
        tracing::error!(campaign = id, error = %msg, "campaign runner failed");
        let m = msg.clone();
        let _ = shared
            .db
            .write(1, move |c| {
                jobs::reset_running(c, Some(id))?;
                campaigns::transition(c, id, CampaignState::Failed, Some(&m), None)
            })
            .await;
        shared
            .events
            .state_changed(id, CampaignState::Failed, Some(&msg));
    }
    shared
        .runners
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&id);
    tokio::spawn(schedule(shared.clone()));
}

async fn run_inner(
    shared: &Arc<Shared>,
    id: i64,
    pause: &CancellationToken,
    stop: &CancellationToken,
    shutdown: &CancellationToken,
) -> Result<()> {
    shared
        .db
        .write(1, move |c| {
            campaigns::transition(c, id, CampaignState::Running, None, None)
        })
        .await?;
    shared
        .events
        .state_changed(id, CampaignState::Running, None);

    let campaign = shared.db.read(move |c| campaigns::get(c, id)).await?;
    let niche_id = match campaign.niche_slug.clone() {
        Some(slug) => shared.db.read(move |c| niches::niche_id(c, &slug)).await?,
        None => None,
    };
    let settings = shared.settings();
    let (_, provider) = shared.provider();
    let caps = provider.capabilities();
    let ctx = JobCtx {
        campaign_id: id,
        config: Arc::new(campaign.config.clone()),
        niche_id,
        source: match caps.id {
            ynh_providers::mock::PROVIDER_ID => DataSource::Mock,
            ynh_providers::ytdlp::PROVIDER_ID => DataSource::YtDlp,
            _ => DataSource::YoutubeDataApi,
        },
        provider_id: caps.id,
        provider,
        fresh_after: now_ts() - i64::from(settings.refresh_after_days) * 86_400,
        max_attempts: job_max_attempts(settings.retry_attempts),
        metrics_enabled: settings.metrics_history_enabled && caps.allows_metric_history,
    };
    let max_inflight = settings
        .max_concurrent_requests
        .min(settings.max_pending_jobs)
        .max(1) as usize;
    let target = campaign.target_channels;
    let runtime_limit = campaign
        .config
        .max_runtime_minutes
        .map(|m| i64::from(m) * 60);
    let runtime_before = campaign.runtime_secs;

    let run_started = Instant::now();
    let mut last_flush = Instant::now();
    let mut last_progress = Instant::now() - PROGRESS_INTERVAL;
    let mut inflight: JoinSet<JobResult> = JoinSet::new();
    let mut halt: Option<Halt> = None;

    loop {
        while let Some(res) = inflight.try_join_next() {
            absorb(res, &mut halt);
        }
        if halt.is_none() {
            if shutdown.is_cancelled() {
                halt = Some(Halt::Shutdown);
            } else if stop.is_cancelled() {
                halt = Some(Halt::Stop);
            } else if pause.is_cancelled() {
                halt = Some(Halt::Pause);
            } else if runtime_limit.is_some_and(|limit| {
                runtime_before + run_started.elapsed().as_secs() as i64 >= limit
            }) {
                halt = Some(Halt::Complete("maximum runtime reached".into()));
            }
        }

        if halt.is_some() {
            if inflight.is_empty() {
                break;
            }
            if let Some(res) = inflight.join_next().await {
                absorb(res, &mut halt);
            }
            continue;
        }

        let qualified = shared
            .db
            .read(move |c| campaigns::qualified_channels(c, id))
            .await?;
        let target_reached = qualified >= target;
        let free = max_inflight.saturating_sub(inflight.len());
        if free > 0 {
            let claimed = shared
                .db
                .write(1, move |c| jobs::claim(c, id, free, !target_reached))
                .await?;
            let mut iter = claimed.into_iter();
            while let Some(job) = iter.next() {
                let slots = shared.slots.clone();
                let permit = tokio::select! {
                    p = slots.acquire_owned() => p.ok(),
                    _ = stop.cancelled() => None,
                    _ = pause.cancelled() => None,
                    _ = shutdown.cancelled() => None,
                };
                let Some(permit) = permit else {
                    let ids: Vec<i64> = std::iter::once(job.id).chain(iter.map(|j| j.id)).collect();
                    let now = now_ts();
                    shared
                        .db
                        .write(1, move |c| {
                            for j in ids {
                                jobs::release(c, j, now)?;
                            }
                            Ok(())
                        })
                        .await?;
                    break;
                };
                let shared2 = shared.clone();
                let ctx2 = ctx.clone();
                let stop2 = stop.clone();
                let shutdown2 = shutdown.clone();
                inflight.spawn(async move {
                    let _permit = permit;
                    execute(shared2, ctx2, job, stop2, shutdown2).await
                });
            }
        }

        let mut wait = Duration::from_millis(250);
        if inflight.is_empty() {
            let next_due = shared
                .db
                .read(move |c| jobs::next_due(c, id, !target_reached))
                .await?;
            match next_due {
                None => {
                    halt = Some(Halt::Complete(if target_reached {
                        "target channel count reached".into()
                    } else {
                        "all keywords and result pages processed".into()
                    }));
                    continue;
                }
                Some(due) => {
                    let secs = (due - now_ts()).clamp(0, 1);
                    wait = Duration::from_millis(200).max(Duration::from_secs(secs as u64));
                }
            }
        }

        tokio::select! {
            Some(res) = inflight.join_next(), if !inflight.is_empty() => absorb(res, &mut halt),
            _ = tokio::time::sleep(wait) => {}
            _ = pause.cancelled(), if !pause.is_cancelled() => {}
            _ = stop.cancelled(), if !stop.is_cancelled() => {}
            _ = shutdown.cancelled(), if !shutdown.is_cancelled() => {}
        }

        if last_flush.elapsed() >= RUNTIME_FLUSH_INTERVAL {
            let secs = last_flush.elapsed().as_secs() as i64;
            shared
                .db
                .write(1, move |c| campaigns::add_runtime(c, id, secs))
                .await?;
            last_flush += Duration::from_secs(secs as u64);
        }
        if last_progress.elapsed() >= PROGRESS_INTERVAL {
            last_progress = Instant::now();
            emit_progress(
                shared,
                id,
                &run_started,
                &last_flush,
                campaign.qualified_channels,
            )
            .await;
        }
    }

    let secs = last_flush.elapsed().as_secs() as i64;
    let halt = halt.unwrap_or(Halt::Pause);
    let (desired, message, reason): (CampaignState, Option<String>, Option<String>) = match &halt {
        Halt::Pause => (CampaignState::Paused, None, None),
        Halt::Stop => (CampaignState::Stopped, None, None),
        Halt::Shutdown => (
            CampaignState::Paused,
            Some("Paused because the application was closed. Resume to continue.".into()),
            None,
        ),
        Halt::Quota(m) => (CampaignState::QuotaExhausted, Some(m.clone()), None),
        Halt::Fatal(m) => (CampaignState::Failed, Some(m.clone()), None),
        Halt::Complete(r) => (CampaignState::Completed, None, Some(r.clone())),
    };
    let is_complete = matches!(halt, Halt::Complete(_));
    let final_state = shared
        .db
        .write(1, move |c| {
            campaigns::add_runtime(c, id, secs)?;
            jobs::reset_running(c, Some(id))?;
            if is_complete {
                jobs::skip_pending(c, id, None)?;
            }
            let current = campaigns::state(c, id)?;
            let to = if current.can_transition_to(desired) {
                desired
            } else if current == CampaignState::Stopping {
                CampaignState::Stopped
            } else {
                CampaignState::Paused
            };
            campaigns::transition(c, id, to, message.as_deref(), reason.as_deref())?;
            Ok(to)
        })
        .await?;
    let msg = match &halt {
        Halt::Quota(m) | Halt::Fatal(m) => Some(m.as_str()),
        Halt::Complete(r) => Some(r.as_str()),
        _ => None,
    };
    shared.events.state_changed(id, final_state, msg);
    if let Ok(p) = progress::load(shared, id, None).await {
        shared.events.progress(&p);
    }
    Ok(())
}

fn absorb(res: std::result::Result<JobResult, tokio::task::JoinError>, halt: &mut Option<Halt>) {
    match res {
        Ok(JobResult::Done) => {}
        Ok(JobResult::Halt(h)) => {
            if halt.is_none() {
                *halt = Some(h);
            }
        }
        Err(e) => tracing::error!(error = %e, "worker task panicked"),
    }
}

async fn emit_progress(
    shared: &Arc<Shared>,
    id: i64,
    run_started: &Instant,
    last_flush: &Instant,
    qualified_at_start: i64,
) {
    let live = LiveRun {
        run_elapsed_secs: run_started.elapsed().as_secs() as i64,
        unflushed_secs: last_flush.elapsed().as_secs() as i64,
        qualified_at_start,
        active_workers: shared.metrics.active_workers.load(Ordering::Relaxed),
    };
    match progress::load(shared, id, Some(live)).await {
        Ok(p) => shared.events.progress(&p),
        Err(e) => tracing::warn!(error = %e, "progress snapshot failed"),
    }
}

struct WorkerGuard<'a>(&'a std::sync::atomic::AtomicUsize);
impl Drop for WorkerGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

async fn call(ctx: &JobCtx, payload: &JobPayload) -> std::result::Result<Outcome, ProviderError> {
    let cfg = &ctx.config;
    match payload {
        JobPayload::Search {
            keyword,
            kind,
            page_token,
            page_index,
        } => {
            let page = ctx.provider.capabilities().max_page_size.clamp(1, 50);
            let req = SearchRequest {
                query: keyword.clone(),
                region_code: cfg.region_code.clone(),
                relevance_language: cfg.language.clone(),
                published_after: cfg.published_after,
                published_before: cfg.published_before,
                video_duration: cfg.duration_bucket().map(String::from),
                order: Some("relevance".into()),
                page_token: page_token.clone(),
                max_results: page,
            };
            match kind {
                SearchKind::Video => Ok(Outcome::SearchVideos {
                    keyword: keyword.clone(),
                    page_index: *page_index,
                    page: ctx.provider.search_videos(&req).await?,
                }),
                SearchKind::Channel => Ok(Outcome::SearchChannels {
                    keyword: keyword.clone(),
                    page_index: *page_index,
                    page: ctx.provider.search_channels(&req).await?,
                }),
            }
        }
        JobPayload::ChannelDetails { ids } => Ok(Outcome::Channels {
            requested: ids.clone(),
            items: ctx.provider.get_channels(ids).await?,
        }),
        JobPayload::VideoDetails { ids } => Ok(Outcome::Videos {
            requested: ids.clone(),
            items: ctx.provider.get_videos(ids).await?,
        }),
        JobPayload::ChannelUploads {
            channel_id,
            playlist_id,
        } => {
            let items = match ctx
                .provider
                .get_playlist_items(playlist_id, None, cfg.uploads_per_channel.max(1))
                .await
            {
                Ok(page) => page.items,
                // Channels without public uploads have no uploads playlist.
                Err(ProviderError::NotFound) => vec![],
                Err(e) => return Err(e),
            };
            Ok(Outcome::Uploads {
                channel_id: channel_id.clone(),
                items,
            })
        }
    }
}

async fn execute(
    shared: Arc<Shared>,
    ctx: JobCtx,
    job: ClaimedJob,
    stop: CancellationToken,
    shutdown: CancellationToken,
) -> JobResult {
    shared
        .metrics
        .active_workers
        .fetch_add(1, Ordering::Relaxed);
    let _guard = WorkerGuard(&shared.metrics.active_workers);
    let kind = job.payload.kind();
    let cost = if ctx.provider_id == ynh_providers::youtube::PROVIDER_ID {
        1
    } else {
        i64::from(quota_cost(kind))
    };
    let started = Instant::now();
    let result = tokio::select! {
        r = call(&ctx, &job.payload) => Some(r),
        _ = stop.cancelled() => None,
        _ = shutdown.cancelled() => None,
    };
    let duration_ms = started.elapsed().as_millis() as i64;
    let campaign_id = ctx.campaign_id;
    let job_id = job.id;

    let Some(result) = result else {
        // Cancelled before the provider future finished. Do not invent quota
        // spend here: many cancels happen while waiting on the rate limiter or
        // mock latency, before any HTTP request is admitted. Units the provider
        // already reserved stay in the in-memory tracker for this session;
        // durable logs only record requests that produced an outcome.
        let now = now_ts();
        let _ = shared
            .db
            .write(1, move |c| jobs::release(c, job_id, now))
            .await;
        return JobResult::Done;
    };

    match result {
        Ok(outcome) => {
            let weight = outcome.len().max(1);
            let items = outcome.len() as i64;
            let ctx2 = ctx.clone();
            let write = shared
                .db
                .write(weight, move |c| {
                    let pctx = persist::Ctx {
                        campaign_id,
                        config: &ctx2.config,
                        niche_id: ctx2.niche_id,
                        source: ctx2.source,
                        now: now_ts(),
                        fresh_after: ctx2.fresh_after,
                        max_attempts: ctx2.max_attempts,
                        metrics_enabled: ctx2.metrics_enabled,
                    };
                    let mut d = persist::persist(c, &pctx, &outcome)?;
                    d.requests_ok += 1;
                    d.quota_units += cost;
                    campaigns::add_counters(c, campaign_id, &d)?;
                    jobs::complete(c, job_id, items)?;
                    maintenance::log_provider_call(
                        c,
                        Some(campaign_id),
                        ctx2.provider_id,
                        kind.as_str(),
                        None,
                        cost,
                        Some(items),
                        duration_ms,
                    )?;
                    Ok(())
                })
                .await;
            shared.metrics.requests_ok.fetch_add(1, Ordering::Relaxed);
            match write {
                Ok(()) => {
                    shared
                        .metrics
                        .jobs_completed
                        .fetch_add(1, Ordering::Relaxed);
                    JobResult::Done
                }
                Err(e) => {
                    tracing::error!(campaign = campaign_id, job = job_id, error = %e, "failed to persist job results");
                    let msg = format!("persist failed: {e}");
                    let retry_at = now_ts() + 30;
                    match shared
                        .db
                        .write(1, move |c| jobs::fail(c, job_id, &msg, retry_at))
                        .await
                    {
                        Ok(_) => JobResult::Done,
                        Err(e) => JobResult::Halt(Halt::Fatal(format!("database error: {e}"))),
                    }
                }
            }
        }
        Err(err) => {
            shared
                .metrics
                .requests_failed
                .fetch_add(1, Ordering::Relaxed);
            tracing::warn!(campaign = campaign_id, job = job_id, kind = kind.as_str(), error = %err, "job failed");
            let code = err.code();
            let message = err.to_string();
            let attempts = job.attempts;
            let provider_id = ctx.provider_id;
            let halt = match &err {
                ProviderError::QuotaExhausted => Some(Halt::Quota(
                    "Daily API quota exhausted. The quota resets at midnight Pacific Time; resume the campaign then."
                        .into(),
                )),
                ProviderError::InvalidCredentials => Some(Halt::Fatal(
                    "The API key was rejected. Update it in Settings and resume.".into(),
                )),
                ProviderError::NotConfigured(m) => Some(Halt::Fatal(format!("Provider not configured: {m}"))),
                _ => None,
            };
            let release_only =
                err.is_fatal_for_campaign() || matches!(err, ProviderError::CircuitOpen);
            let retry_after = match &err {
                ProviderError::RateLimited { retry_after } => *retry_after,
                _ => None,
            };
            let permanent = matches!(
                err,
                ProviderError::BadRequest(_)
                    | ProviderError::Forbidden(_)
                    | ProviderError::ResponseTooLarge(_)
            );
            let charged = if matches!(
                err,
                ProviderError::QuotaExhausted
                    | ProviderError::CircuitOpen
                    | ProviderError::NotConfigured(_)
            ) {
                0
            } else {
                cost
            };
            let write = shared
                .db
                .write(1, move |c| {
                    let now = now_ts();
                    if release_only {
                        let run_at = if code == "circuit_open" {
                            now + CIRCUIT_RETRY_SECS
                        } else {
                            now
                        };
                        jobs::release(c, job_id, run_at)?;
                    } else if permanent {
                        jobs::fail_permanently(c, job_id, &message)?;
                    } else {
                        let delay = backoff_delay(
                            attempts.max(0) as u32,
                            Duration::from_secs(5),
                            Duration::from_secs(600),
                        )
                        .max(
                            retry_after
                                .unwrap_or_default()
                                .min(Duration::from_secs(3600)),
                        );
                        jobs::fail(c, job_id, &message, now + delay.as_secs() as i64)?;
                    }
                    campaigns::add_counters(
                        c,
                        campaign_id,
                        &CounterDelta {
                            requests_failed: 1,
                            quota_units: charged,
                            ..Default::default()
                        },
                    )?;
                    maintenance::log_provider_call(
                        c,
                        Some(campaign_id),
                        provider_id,
                        kind.as_str(),
                        Some((code, &message)),
                        charged,
                        None,
                        duration_ms,
                    )?;
                    Ok(())
                })
                .await;
            if let Err(e) = write {
                return JobResult::Halt(Halt::Fatal(format!("database error: {e}")));
            }
            match halt {
                Some(h) => JobResult::Halt(h),
                None => JobResult::Done,
            }
        }
    }
}
