# YouTube Niche Harvester

Local-first desktop app for discovering YouTube channels and videos by niche,
tracking them over time and analysing the collected sample. Rust backend
(Tauri v2, SQLite WAL + FTS5), React frontend, no server, no external services
other than the official YouTube Data API v3.

- **Providers:** official YouTube Data API v3 (your API key, stored in the OS
  credential store) or a deterministic **mock** provider for demos. Mock rows are
  labelled `[MOCK]` everywhere and counted separately; they are never presented
  as real data.
- **Campaigns:** keyword discovery per niche/region/language with a persistent,
  idempotent job queue, pause/resume/stop, crash recovery and quota-aware pausing
  (`QUOTA_EXHAUSTED`) — quota limits are never bypassed.
- **Screens:** Dashboard, Niche Explorer, Channel Explorer, Video Explorer,
  Campaign Manager, Market Analysis, Watchlist, System Monitor, Settings.
  English and Vietnamese UI.
- **Exports:** CSV / JSON / XLSX, streamed with bounded memory, spreadsheet
  formula-injection protection.

## Requirements

| Tool | Version |
| --- | --- |
| Rust | stable ≥ 1.87 (tested with 1.97) |
| Node.js | ≥ 22.12 (tested with 24; see `.nvmrc`) |
| macOS | 11+ (WKWebView) |
| Windows | 10/11 with WebView2 |
| Linux | WebKitGTK 4.1 and the usual Tauri prerequisites |

## Quick start

```sh
npm install                 # Tauri CLI
npm --prefix frontend install
npm run dev                 # tauri dev: Vite on 127.0.0.1:1420 + Rust app
npm run build               # release bundle (target/release/bundle/…)
```

The app starts in **mock mode**. To use real data: Settings → Provider →
*YouTube Data API v3*, paste an API key (create one in Google Cloud Console with
the YouTube Data API v3 enabled), *Test connection*, then save.

## Checks

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm --prefix frontend run check      # eslint, tsc, vitest, vite build
npm --prefix frontend run test:e2e   # Playwright (Chromium) against a fake IPC layer
```

## Layout

```
crates/domain     pure types: models, campaign state machine, niches, keywords, settings
crates/providers  YouTube Data API v3 client, mock provider, quota tracker, circuit breaker
crates/storage    SQLite: single writer + read pool, migrations, queries, analytics, bench CLI
crates/engine     campaign engine (runners, job queue, persistence, progress, secrets trait)
crates/export     streaming CSV/JSON/XLSX export
src-tauri         Tauri shell: IPC commands, events, OS keychain, system monitor
frontend          React 19 + Vite + Tailwind UI
migrations        SQL migrations (append-only)
docs              design notes, measured performance, security, status
```

See [docs/architecture.md](docs/architecture.md) to get oriented and
[docs/implementation-status.md](docs/implementation-status.md) for what is and
is not done.

## Data and compliance notes

- Only the official API is used. No scraping, no unofficial endpoints, no key
  rotation, no CAPTCHA or rate-limit evasion.
- YouTube API Services policies require refreshing or deleting most stored API
  data within 30 days; Settings → Data & retention shows stale counts and purges them
  (`retention_days`, default 30).
- All statistics describe the locally collected sample, not YouTube as a whole.
