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
│   │     QuotaTracker (shared)  CircuitBreaker  GCRA rate limiter                   │
│   ├─ per-campaign runner task ── global Semaphore(max_concurrent_requests)         │
│   │     claim jobs → provider call → persist (one transaction per job)            │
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
| In-flight provider requests | global semaphore `max_concurrent_requests` (1–16) + GCRA rate limiter (`governor`) at `requests_per_second` |
| Jobs in memory per campaign | ≤ min(`max_concurrent_requests`, `max_pending_jobs`), claimed on demand; the queue itself lives in SQLite |
| Response size | `max_response_bytes` (streamed with a running limit) |
| Pending writes | bounded channel `write_queue_capacity`; senders await (backpressure) |
| Write transaction size | `batch_weight` (≈ records) per group commit |
| SQLite memory | `cache_size` per connection × (1 writer + `read_connections` + exports); `mmap_size = 0`; `temp_store = FILE` (large sorts spill to disk) |
| Market charts | ≤ 50 000 channels per chart (most recently discovered), labelled when sampled |
| IPC page size | ≤ 500 rows (`MAX_PAGE_SIZE`), ≤ 10 000 ids per filter |
| Frontend rows | infinite query pages of 200, capped at `frontend_cache_rows` (default 2000); beyond that the UI asks to refine filters or export |
| Progress events | throttled per campaign (state changes always delivered) |
| Exports | ≤ 2 concurrent, 500-row keyset pages, cancellable |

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
