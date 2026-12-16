# YouTube Niche Harvester

Local-first desktop app for discovering YouTube channels and videos by niche,
tracking them over time and analysing the collected sample. Rust backend
(Tauri v2, SQLite WAL + FTS5) and a React frontend. YouTube is the data source.

## Trending View in 28 seconds

See how to find popular videos from small channels, combine filters and export
a shortlist. This Vietnamese demo uses illustrative data.

[![Trending View demo showing campaign setup, video filters and export](docs/promo/Trending-View-preview.webp)](docs/promo/Trending-View-16x9.mp4?raw=true)

Download the full video with music in [landscape (16:9)](docs/promo/Trending-View-16x9.mp4?raw=true)
or [portrait (9:16)](docs/promo/Trending-View-9x16.mp4?raw=true).

## Features

- **Providers:** `yt-dlp` for public YouTube metadata, the optional YouTube Data
  API v3 with an API key in the operating system credential store, and a
  deterministic demo provider. Demo records are marked `[MOCK]`.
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

New databases use **yt-dlp**. Run `bash scripts/fetch-ytdlp.sh` from the
repository to get the appropriate executable. In **Settings**, enter its
absolute path in **yt-dlp binary path**, select **yt-dlp**, and save. **Test
connection** checks that YouTube returns a video. Choose a keyword and start a
campaign from **Dashboard** to collect channel and video metadata.

To use the official provider, choose **YouTube Data API v3**, enter the key,
click **Save key**, then save the settings and test the connection. The
Settings and System Monitor screens show separate daily limits for API search
and metadata requests. See the [Google quota reference](https://developers.google.com/youtube/data/determine_quota_cost).

**Settings → Data & retention → Delete mock data** removes demo records and
demo campaigns. Choose **Delete all mock & synthetic data** to include
benchmark records.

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

- The yt-dlp integration extracts public metadata. Campaigns respect provider
  access limits and quota. Review the [YouTube API Services Developer Policies](https://developers.google.com/youtube/terms/developer-policies)
  when configuring the official provider.
- While the app is running, maintenance expires stored API metadata within the
  configured retention window, capped at 30 days. The app displays current API
  statistics in the explorers.
- Market reports and niche insights describe the yt-dlp sample. Demo and
  synthetic data are excluded from those views.
