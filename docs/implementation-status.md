# Implementation status

Last verified: 2026-12-01 on macOS 26.7.3 (Apple M1 Pro). "Verified" means
covered by automated tests or exercised in the built app as noted.

## Collection and data controls update

- The dashboard explains missing provider configuration before starting. The
  connection check requests actual video metadata. yt-dlp uses campaign region
  and language to select dictionary terms.
- Google API search and metadata budgets now have separate counters. Both are
  local estimates and the Google Cloud project remains authoritative.
- Market reports and niche insights use the yt-dlp sample. Migration 0009 adds
  source-specific counts and ranking indexes. Settings can remove Mock records
  and campaigns while retaining benchmark data.
- The engine expires API metadata at startup and periodically in bounded batches.
  An expired channel linked to retained videos keeps an ID-only placeholder.
  API history and derived metrics are unavailable.

Verification on Windows: the frontend lint, typecheck, 14 unit tests and
production build passed. The Chromium tests passed using the fake IPC backend.
The yt-dlp probe returned a public YouTube video ID on Windows.
All 99 workspace Rust tests passed on Ubuntu 24.04 under WSL, including the
Tauri command tests. The workspace Clippy and rustfmt checks passed. The
Tauri debug build opened a temporary SQLite database with all nine migrations
applied. The WSL WebView could not initialize EGL.
Setups with an official key and native macOS or Windows bundles still need
live verification.

## Done

| Area | Status | Evidence |
| --- | --- | --- |
| Workspace: domain, providers, storage, engine, export, Tauri app | done | `cargo test --workspace` (102 tests), Clippy `-D warnings` and rustfmt clean |
| SQLite WAL, single writer with group commit, read pool, 10 migrations | done | `crates/storage/src/db.rs` tests, `tests/storage.rs` |
| Keyset pagination on every sortable list, index usage asserted | done | `sorted_pages_use_indexes`, `small_channel_hits_walk_the_ratio_index` |
| FTS5 search (channels, videos), injection-safe, adaptive plan | done | `search_plans_agree_with_brute_force` |
| Exact dashboard/niche counters at any scale | done | `overview_counters_match_table_counts`, `synthetic_niche_assignment_is_idempotent` |
| **yt-dlp key-free provider** (default), supervised process runner, JSON-line parse | done | `crates/providers/src/ytdlp/*`; unit parse tests; live spike in `docs/provider-evaluation.md` (2026.11.23). Binary via `scripts/fetch-ytdlp.sh` |
| YouTube Data API v3 provider (optional), quota, job-level retries, circuit breaker | done | `crates/providers/tests/youtube_api.rs` (wiremock). Live key not exercised here |
| Deterministic mock provider, labelled end to end | done | provider + engine tests, UI badges (demo / CI only) |
| Campaign state machine, persistent idempotent jobs, checkpoints, crash recovery, quota pause | done | `crates/engine/tests/campaigns.rs` (11 tests incl. `crash_recovery_resumes_interrupted_campaign`, `quota_exhaustion_pauses_without_consuming_attempts`) |
| Graceful shutdown (pause runners, flush writer, truncate WAL) | done | macOS Quit verified on the packaged app ("database writer stopped" logged, WAL 0 bytes). Window close goes through `ExitRequested`, which was not separately exercised |
| Niche taxonomy (27 built-in, en/vi), custom niches, import/export | done | domain + storage tests |
| Keyword strategies: manual, niche dictionary, combinations | done | `keywords.rs` tests |
| Analytics with documented formulas | done | `docs/analytics.md`, unit tests |
| Exports CSV / JSON / XLSX, streaming, cancellable, formula-injection protection | done | `crates/export` tests |
| OS keychain for the API key | done | packaged app initializes the macOS Keychain store (debug log) |
| IPC validation, CSP, minimal capabilities, Rust-side dialogs, URL allowlist | done | `docs/security.md`, `src-tauri/src/commands` tests |
| System monitor (process + child memory/CPU, DB/WAL size, writer queue, quota, provider log) | done | System Monitor screen |
| Screens: Dashboard, Niche Explorer, Channel Explorer, Video Explorer, Campaign Manager, Market Analysis, Watchlist, System Monitor, Settings | done | Playwright e2e (Chromium) visits all screens |
| English / Vietnamese UI | done | typed dictionaries; e2e switches to Vietnamese |
| Frontend lint, typecheck, unit tests, build | done | `npm --prefix frontend run check` (14 Vitest tests) |
| E2E tests | done (Chromium) | 12 Playwright tests against a labelled fake IPC layer, including combined video audience filters, keyboard access to niche filters, and the minimum desktop window size |
| Release bundle | done (macOS) | `npx tauri build --bundles app` → 19.6 MiB `.app`; launches, migrates an existing database through the current schema, UI loads and calls IPC (verified from logs), also against the 10M-row database |
| Benchmarks 100k / 1M / 10M | done | `performance.md` |

## Fixed during verification

- **Blank window in the packaged app.** `freezePrototype: true` froze
  `Object.prototype`, and ECharts throws while loading under that, so the UI
  never started. The Playwright fake did not freeze the prototype, so E2E
  passed. Fixed by disabling `freezePrototype`; `frozen-prototype.spec.ts` now
  boots the UI with whatever `tauri.conf.json` specifies.
- **macOS Quit skipped shutdown.** Quitting from the app menu/Dock exited
  without `ExitRequested`, leaving the WAL un-checkpointed (no data loss — the
  WAL is replayed on open). `RunEvent::Exit` now runs the same shutdown.
- **Writer not released on drop.** Dropping the last `Database` handle did not
  join the writer thread, so reopening the file immediately could hit
  `database is locked`. Fixed and tested.
- **Scaling regressions** found by the 10M benchmark (see `performance.md`).

## Fixed in architecture review (second pass)

- **Engine drop leaked the writer** via the maintenance task's `Arc<Shared>`.
- **Cancel invented durable quota** while waiting on the rate limiter / mock RTT.
- **Circuit breaker ordered after the rate limiter**; now acquired first.
- **`quota_used_today` lacked a `(provider, created_at)` index** (migration 0007).
- **`Database` Drop could join the writer on a Tokio worker**; join is off-thread
  when a runtime is present.
- Full detail: `docs/architecture.md` → Review findings → Second pass.

## Not implemented / limitations

- **AI keyword generation** — not implemented. Keyword strategies are manual,
  niche dictionary and seed × modifier combinations only.
- **Light theme** — only the dark theme exists; the `theme` setting is stored
  but has no UI control.
- **YouTube.js sidecar** — deferred; yt-dlp covers the verified discovery path
  (`docs/provider-evaluation.md`).
- **Live Data API verification** — official provider tested against wiremock
  fixtures, not Google with a real key.
- **Existing local DBs** may still have `provider: mock` persisted — switch to
  **yt-dlp** in Settings and run `scripts/fetch-ytdlp.sh` (or set
  `YNH_YTDLP_PATH`) before expecting real metadata.
- **Interactive testing of the packaged app** — the built `.app` was launched,
  its logs, database and processes inspected, and the UI's IPC calls confirmed;
  clicking through the native window was not automated (macOS Accessibility and
  Screen Recording permissions were not available to the agent). UI flows are
  covered by Playwright in Chromium against a fake IPC layer.
- **WebKit E2E** — Playwright's WebKit build on macOS 26 times out on every
  pointer click, even on a static one-button page, so WebKit tests are opt-in
  (`E2E_WEBKIT=1`).
- **WebView memory on macOS** — WKWebView runs in WebKit XPC services that are
  not child processes of the app, so the in-app System Monitor cannot attribute
  them; it says so in its coverage note. They were measured externally (see
  `performance.md`). On Windows/Linux, child processes up to two levels deep are
  included.
- **Market charts are sampled above 50 000 channels** — country, language,
  subscriber-band and publication-frequency charts use the 50 000 most recently
  discovered channels (in scope) and say so in the UI. Counts on the dashboard
  and niche distribution are exact.
- **Full-text search on very common terms** — cost grows with the number of
  matches (≈ 280 ms for a term matching 2M of 20M videos).
- **Database outside the app's data folder on macOS** — choosing a location
  inside a privacy-protected folder (Documents, Desktop, Downloads) makes macOS
  ask for permission when the app next starts; the window appears after the
  prompt is answered.
- **Quota day** — approximated as UTC-8 (ignores DST); during daylight saving
  time the app resets its local quota estimate one hour after Google does,
  never before.
- **Shorts** — classified by duration ≤ 180 s (the API has no Shorts flag);
  labelled "Short (≤3 min)".
- **Settings that need a restart** — database connection settings (cache size,
  read connections, write queue, batch size), the request timeout and the
  database location apply after restarting the app (the UI says so).
- **Platforms** — built and run on macOS only. Windows and Linux builds are
  expected to work (no platform-specific code beyond Tauri/keyring/sysinfo) but
  were not built or tested here. Code signing, notarization and auto-update are
  not configured.
- **Tauri pinned to ~2.12** — 2.13 conflicts with `tauri-plugin-dialog` over
  gtk-rs versions (see `architecture.md`).
