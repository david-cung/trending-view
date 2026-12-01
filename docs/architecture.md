# Architecture

## Process model

```
┌──────────────────────────── desktop app process (Rust) ───────────────────────────┐
│ Tauri shell (src-tauri)                                                            │
│   IPC commands ── validate input ── Engine (crates/engine)                         │
│   events: campaign-progress, campaign-state, export-progress                       │
│   OsKeyring (SecretStore)   sysinfo Monitor   native file dialogs                  │
│                                                                                    │
│ Engine                                                                             │
│   ├─ ProviderRegistry ─ YoutubeDataApiProvider (reqwest, rustls) │ MockProvider     │
│   │     QuotaTracker (per active provider)  CircuitBreaker  GCRA rate limiter      │
│   ├─ per-campaign runner task ── global Semaphore(max_concurrent_requests)         │
│   │     claim jobs → one provider request → persist (one transaction per job)     │
│   ├─ maintenance task (retention pruning every 6 h)                                │
│   └─ Database (crates/storage)                                                     │
│         single writer thread  ← bounded mpsc (write_queue_capacity), group commit  │
│         read pool (read_connections, read-only, spawn_blocking)                    │
│         dedicated reader per export                                                │
└────────────────────────────────────────────────────────────────────────────────────┘
          ▲ IPC (JSON, snake_case)                     │ events
┌─────────┴──────────────── WebView (WKWebView / WebView2 / WebKitGTK) ──────────────┐
│ React 19 · TanStack Query (cache) · TanStack Table + Virtual · Zustand (UI state)   │
│ ECharts (tree-shaken) · i18n en/vi                                                 │
└────────────────────────────────────────────────────────────────────────────────────┘
```

There is no server process. All state lives in one SQLite file in the app data
directory (`youtube-niche-harvester.db`); its location can be changed in
Settings (stored in `config.json` in the app config directory and applied on
restart).

## Crates

| Crate | Responsibility | Depends on |
| --- | --- | --- |
| `ynh-domain` | Models (`Channel`, `Video`), campaign state machine, job payloads, niche taxonomy (27 built-in niches, en/vi), keyword generation, settings with clamping, time helpers | — |
| `ynh-providers` | `YoutubeProvider` trait; YouTube Data API v3 client; deterministic mock; quota tracker; circuit breaker; backoff | domain |
| `ynh-storage` | SQLite: migrations, writer/reader pool, records upsert, job queue, campaigns, keyset queries, FTS, analytics, maintenance, synthetic data + `ynh-bench` | domain |
| `ynh-engine` | Application services used by IPC: campaign lifecycle, runners, persistence of job results, progress throttling, recovery, `SecretStore` trait | domain, providers, storage |
| `ynh-export` | Streaming CSV/JSON/XLSX from keyset pages | storage |
| `youtube-niche-harvester` (src-tauri) | IPC commands, events, OS keychain, system monitor, dialogs, boot config | all |

Business logic is not in the Tauri crate: commands validate input, call the
engine/storage, and map errors to `{kind, message}`.

## Campaign lifecycle

States (`ynh_domain::CampaignState`):

```
CREATED ──start──▶ QUEUED ──▶ RUNNING ──▶ COMPLETED
                     │          │  ├─pause──▶ PAUSING ──▶ PAUSED ──start──▶ QUEUED
                     │          │  ├─stop───▶ STOPPING ─▶ STOPPED
                     │          │  ├─quota──▶ QUOTA_EXHAUSTED ──start (next quota day)──▶ QUEUED
                     │          │  └─error──▶ FAILED ──start/retry──▶ QUEUED
                     └─(slots full: waits in QUEUED; max_running_campaigns)
```

Transitions are checked by `CampaignState::can_transition_to`; illegal ones are
rejected with a `conflict` error. On startup `Engine::recover` returns every
`running` job to `pending` and moves interrupted RUNNING/STOPPING campaigns to
PAUSED, so the user resumes explicitly.

### Job pipeline

1. **Keywords** are generated once at start (`ynh_domain::keywords`): manual
   seeds, seeds + niche dictionary, or seeds × modifiers, de-duplicated and capped
   at `max_keywords`.
2. **Search jobs** (`search.list`, 100 units) per keyword × kind × page, chained
   through the stored `nextPageToken` checkpoint (`crawl_checkpoints`), up to
   `max_pages_per_keyword`.
3. **Detail jobs** batch up to 50 ids (`channels.list` / `videos.list`, 1 unit).
4. **Upload jobs** (`playlistItems.list`, 1 unit) fetch recent uploads of
   qualified channels (`uploads_per_channel`).
5. **Qualification** applies subscriber/view/duration/date/content filters to
   detailed records; the campaign completes when `target_channels` qualify, the
   queue drains, or `max_runtime_minutes` elapses.

Each job's results, follow-up jobs, checkpoint, counters, provider log entry and
the job's own completion are committed in **one transaction**
(`engine/src/persist.rs`). Jobs have `UNIQUE(campaign_id, job_key)` and records
are upserted, so re-running a job after a crash is harmless.

### Bounded resources

| Resource | Bound |
| --- | --- |
| In-flight provider requests | global semaphore `max_concurrent_requests` (1–16), resized in place when settings change (shrinking retires permits as in-flight requests return them, so the old and new limits never add up) + GCRA rate limiter (`governor`) at `requests_per_second` |
| Requests per job attempt | exactly 1 (the provider never retries; the job queue retries up to `retry_attempts` times) |
| Jobs in memory per campaign | ≤ min(`max_concurrent_requests`, `max_pending_jobs`), claimed on demand; the queue itself lives in SQLite |
| Response size | `max_response_bytes` (streamed with a running limit) |
| Pending writes | bounded channel `write_queue_capacity`; senders await (backpressure) |
| Write transaction size | `batch_weight` (≈ records) per group commit |
| SQLite memory | `cache_size` per connection × (1 writer + `read_connections` + exports); `mmap_size = 0`; `temp_store = FILE` (large sorts spill to disk) |
| Market charts | ≤ 50 000 channels per chart (most recently discovered), labelled when sampled |
| IPC page size | ≤ 500 rows (`MAX_PAGE_SIZE`), ≤ 10 000 ids per filter |
| Frontend rows | infinite query pages of 200, capped at `frontend_cache_rows` (default 2000); beyond that the UI asks to refine filters or export |
| Progress events | throttled per campaign (state changes always delivered) |
| Exports | ≤ 2 concurrent, counted from the moment the save dialog opens (slot reserved under a lock, released on cancel/error), 500-row keyset pages, cancellable |
| Provider logs, metric history | pruned at startup and every 6 h to `provider_log_retention_days` / `max(retention_days, 30)` |

## Concurrency and failure model

| Concern | Rule | Where |
| --- | --- | --- |
| Blocking work | SQLite reads run on `spawn_blocking` behind a semaphore (`read_connections`); writes on the dedicated writer thread; OS keychain calls and the process-table refresh of the system monitor on `spawn_blocking`. Async workers never block on I/O. | `storage/src/db.rs`, `engine/src/lib.rs` (`with_secrets`), `commands/app.rs` |
| Write backpressure | `Database::write` awaits a slot in the bounded writer queue; producers slow down instead of buffering. | `db.rs` |
| Write failures | each op runs in its own savepoint. A failed or **panicking** op is rolled back alone and its caller gets the real error (`Task("write operation panicked")`, `Commit(..)` for a failed `BEGIN`/`SAVEPOINT`), never a misleading `WriterClosed`. | `db.rs::run_batch` |
| Runner failure | the orchestrator runs in its own task; a panic or error fails the campaign with a message and always deregisters the runner, so delete/provider switch are not blocked by a ghost "running" campaign. | `engine/src/runner.rs::run` |
| Cancellation | pause lets in-flight requests finish; stop/shutdown cancel them. Cancelled jobs return to `pending` without consuming an attempt. Durable quota is recorded only for requests that produced an outcome; units already reserved in the session tracker stay reserved. | `runner.rs::execute` |
| Settings changes | serialized by a mutex (slot resizing depends on the previous value). Request timeout and rate/quota limits apply immediately; database connection options apply on restart. | `Engine::save_settings` |
| Corrupt rows | an unparsable campaign state/config is a storage error, never a silent default (a default config would spend quota on searches nobody configured). | `storage/src/campaigns.rs` |

## Review findings

Defects found by architecture/performance reviews and fixed in the code
(each has a regression test where practical):

### First pass (2026-12-01)

| Finding | Impact | Fix | Test |
| --- | --- | --- | --- |
| Circuit-breaker trial slot was never released when the trial request was cancelled or rejected by the local quota check | provider refused every request (`CircuitOpen`) until restart/settings change | RAII `Attempt` releases the slot on drop | `circuit::tests::abandoned_trial_releases_the_slot` |
| Retries in both the provider and the job queue | up to 16 HTTP requests per failing job (1 600 units per search page); logged quota lower than real spend | provider makes one request per call; the job queue owns retries and honours `Retry-After` | `transient_error_costs_one_request_and_is_left_to_the_job_queue`, `breaker_stops_calling_a_failing_provider` |
| Mock and real providers shared one quota estimate | after demo campaigns the real API was considered exhausted | tracker reloaded from `provider_logs` for the new provider on switch | `switching_provider_reloads_that_providers_quota` |
| Keychain read on every `provider_info`/`system_snapshot` call, on async workers | Tokio workers blocked by Security framework calls (or an OS prompt) once per second while the monitor is open | cached flag; keychain calls on the blocking pool | `switching_provider_reloads_that_providers_quota` |
| Concurrency limit changes replaced the semaphore | old in-flight permits + new permits ran at once (observed 10 requests with limits 8 → 2) | resize the one semaphore in place | `shrinking_request_slots_takes_effect_while_running` |
| A panicking runner was never removed from the runner map | campaign stuck "running": delete and provider switch refused forever | runner body in its own task; `JoinError` fails the campaign | — (covered by design; panics are not injectable without test hooks) |
| A panicking write closure or failed `BEGIN` reported `WriterClosed` | runner treated it as a fatal database shutdown | real error returned per op | `panicking_write_reports_an_error_and_spares_its_batch` |
| Job claim ordered by `(priority, id)` against an index on `(…, priority, next_run_at, id)` | every claim sorted all due jobs of the campaign | order by `(priority, next_run_at, id)` | `maintenance_queries_use_indexes` |
| Stale-data counts/purge and "errors only" logs scanned whole tables | opening Settings → Data retention on the 10M-row benchmark DB ran a 38.5 s query (warm) holding one of the three read connections | migration `0006_retention_indexes.sql` (partial indexes on API rows only): same query ≤ 10 ms | `maintenance_queries_use_indexes` |
| Retention pruning ran only at startup | logs/metric history grew without bound in long sessions | pruning every 6 h | — |
| Export limit checked before the save dialog, slot leaked if the reader failed to open | more than 2 concurrent exports; permanently lost slots | slot reserved before the dialog, released by guard | `export_slots_hold_across_the_dialog` |
| `request_timeout_secs` baked into the HTTP client at startup | setting silently ignored until restart | per-request timeout | `request_timeout_applies_per_request` |
| Corrupt campaign config loaded as `CampaignConfig::default()` | resuming could run unintended searches | conversion error | `corrupt_campaign_rows_are_errors_not_defaults` |

### Second pass (independent review)

| Finding | Impact | Fix | Test |
| --- | --- | --- | --- |
| `Engine` drop did not cancel `closing` | maintenance task (and any runners) retained `Arc<Shared>` → writer thread and open DB leaked across tests / forgotten shutdown | `Drop for Engine` cancels the token | crash-recovery test drops the engine before reopen; suite no longer retains writers |
| Cancelled jobs logged full quota cost | stop/shutdown while waiting on the rate limiter or mock latency invented durable spend (local estimate exhausted without an HTTP call) | cancel only releases the job; providers reserve after admission; durable logs record outcomes only | `pause_resume_and_stop` (log = counter, zero `cancelled` rows) |
| Rate limiter ran before the circuit breaker | an open breaker still waited on / consumed GCRA slots | acquire the breaker first, then `until_ready`, then reserve | covered by provider unit tests |
| Mock reserved quota after its latency sleep | cancel during the simulated RTT left the session tracker under-counting admitted work | reserve, then sleep (mirrors real provider: reserve, then HTTP) | engine stop/pause tests |
| `quota_used_today` used only `(created_at)` | provider switch / startup reload scanned every recent log row | migration `0007_provider_quota_index.sql` on `(provider, created_at)` | `maintenance_queries_use_indexes` |
| `Database` `Drop` joined the writer on a Tokio worker | could stall the runtime if the last handle was dropped from an async task | join on a dedicated thread when a runtime is present; prefer `close()` | `dropping_last_handle_releases_the_writer` (sync path) |
| Test `Harness` dropped `TempDir` before `Engine` | database file unlinked while the writer still held it | field order: engine first, `_dir` last | — |

Reviewed and left as is: the single-writer design (ingest is quota-bound) and
per-campaign in-memory job claims (≤ `max_concurrent_requests`). Mid-flight
HTTP cancels can leave the in-memory tracker slightly ahead of durable logs
until restart; that is preferred to inventing spend for pre-admission cancels.

## Frontend

- `lib/ipc.ts` is the only place that calls `invoke`; it also detects the
  desktop runtime. In a plain browser the app shows "Desktop runtime required"
  rather than fake data.
- Server state: TanStack Query (`lib/queries.ts`). Tables use
  `useInfiniteQuery` with keyset cursors and virtualized rows.
- Events from Rust update the progress cache directly; table invalidation is
  throttled to once per 3 s during campaigns.
- UI state: one small Zustand store (`store/ui.ts`) — current screen, language,
  selected niche/campaign, toasts, export tray.
- i18n: typed dictionaries (`lib/i18n.ts`); the Vietnamese dictionary must
  define every English key (compile-time check).

## Tauri version pin

`tauri ~2.12` / `tauri-build ~2.7`: Tauri 2.13 moves to gtk-rs 0.19 while
`tauri-plugin-dialog` (via `rfd`) still links gtk 0.18, which Cargo rejects
(`links = "gtk"` conflict) on every platform's lockfile resolution. Upgrade both
together once the dialog plugin moves to gtk 0.19.

## Known design trade-offs

- One SQLite file and one writer thread: simple, crash-safe, fast enough for
  the API's quota-bound ingest rate (10 000 units/day by default ≈ ≤ 5 000
  results/day from search). Reads never block on the writer (WAL).
- Analytics are computed on demand with SQL + Rust over bounded samples
  (`INSIGHT_SAMPLE = 5000`) rather than a columnar engine; see
  `performance.md` for measured latencies.
