# Trending View — YouTube niche research tool

![Trending View. Small channels. Breakout videos.](docs/promo/banner.jpg)

Find **YouTube videos with far more views than their channels have subscribers**.
Trending View helps you research a niche, compare channels and save examples
for your next video. It stores results locally and works without a YouTube API
key through [yt-dlp](https://github.com/yt-dlp/yt-dlp).

[Try the filters](#how-to-find-small-youtube-channels-with-high-views) ·
[Run from source](#quick-start) · [FAQ](#faq) ·
[Hướng dẫn tiếng Việt](docs/huong-dan.md)

## Trending View in 28 seconds

The Vietnamese demo and screenshots use labelled sample data. The preview is
silent. Download the MP4 with music in [landscape (16:9)](docs/promo/Trending-View-16x9.mp4?raw=true)
or [portrait (9:16)](docs/promo/Trending-View-9x16.mp4?raw=true).

[![Trending View demo showing campaign setup, video filters and export](docs/promo/Trending-View-preview.webp)](docs/promo/Trending-View-16x9.mp4?raw=true)

## How to find small YouTube channels with high views

Suppose you want to make animated stories about work. Which videos reached
well beyond the size of their channel?

1. [Configure yt-dlp](#quick-start). On **Dashboard**, choose **Animation**,
   enter `office animation` under **Seed keywords** and select **Start campaign**.
2. Open **Videos** and choose your campaign. Set **Min video views** to
   `100000` and **Max channel subscribers** to `49999`. Both limits apply together.
3. Compare **Views / sub**. In the demo, 360,000 views on a 12,000-subscriber
   channel gives a ratio of **30×**. Check the publication date too. Older videos
   have had more time to accumulate views.
4. Bookmark interesting videos for your **Watchlist**, or choose **Export
   filtered results** to save the full shortlist as CSV, Excel (XLSX) or JSON.

![Videos filtered to at least 100,000 views on channels with fewer than 50,000 subscribers. The rows are mock examples.](docs/promo/videos.png)

For one result per channel, open **Market → Small channels with high-view videos**.
Set the two thresholds again there. Market ranks each channel's most-viewed
video in your yt-dlp sample by views per subscriber.

<details>
<summary>See the campaign dashboard and progress controls</summary>

![Animation campaign with a seed keyword, progress, pause and stop controls in demo mode](docs/promo/campaign.png)

</details>

## Features

| Goal | Where to go |
| --- | --- |
| Explore a niche | **Niches** includes 27 built-in categories, custom niches and keyword lists. |
| Compare competitors | **Channels** and **Videos** let you search, filter and pin results. Save channels and videos to **Watchlist**. |
| Research a U.S. audience | **Videos → U.S. adult audience** finds topics in titles and descriptions. **Why it fits** shows the matching excerpts. |
| Resume a search | **Campaigns** keeps progress across pauses and restarts. Official API campaigns pause when the quota runs out. |
| Check collection health | **System** shows requests, quotas and local database activity. |

The desktop interface is available in English and Vietnamese. Some build files
and desktop windows use the name **YouTube Niche Harvester**.

## FAQ

### Can I research YouTube without an API key?

Yes. The default provider uses yt-dlp for public metadata only. It skips audio
and video downloads. The optional YouTube Data API v3 requires a key.
The demo provider uses records marked `[MOCK]`.

### How can I find topics for U.S. adults?

Enable **U.S. adult audience** in **Videos** on results collected with yt-dlp.
The filter looks for both an adult-life topic and a U.S. context. In the
example below, a job interview supplies the topic and an American office
supplies the setting. That could inspire a story about interviewing with a
former boss.

![Why it fits shows the job interview and American office excerpts in a mock example](docs/promo/detail.png)

These excerpts describe the content. Actual viewer ages and locations require
authorized YouTube Analytics data. [How the filter works](docs/analytics.md#us-adult-audience-filter).

### Does a high views-per-subscriber ratio mean a video went viral?

A high ratio tells you how views compare to channel size. To judge whether
the video is unusual for that channel, compare it with other uploads of
similar age and format. Missing statistics appear as `—`. Market reports cover
only the collected sample. See the [metric definitions](docs/analytics.md).

## Requirements

| Tool | Version |
| --- | --- |
| Rust | stable ≥ 1.87 (tested with 1.97) |
| Node.js | ≥ 22.12 (tested with 24; see `.nvmrc`) |
| macOS | 11+ (WKWebView) |
| Windows | 10/11 with WebView2 |
| Linux | WebKitGTK 4.1 and the usual Tauri prerequisites |

## Quick start

Use a [Tauri development environment](https://v2.tauri.app/start/prerequisites/)
with the tools above. Run these commands from the repository root.

```sh
npm install                 # Tauri CLI
npm --prefix frontend install
npm run dev                 # tauri dev: Vite on 127.0.0.1:1420 + Rust app
npm run build               # release bundle (target/release/bundle/…)
```

**For yt-dlp**, use an existing executable or run `bash scripts/fetch-ytdlp.sh`
in a separate terminal at the repository root. The script downloads the
platform binary into `binaries/`. In **Settings**, select **yt-dlp**, enter the
absolute path in **yt-dlp binary path**, save and click **Test connection**.
Then [start your first campaign](#how-to-find-small-youtube-channels-with-high-views).

To use the official provider, choose **YouTube Data API v3**, enter the key,
click **Save key**, then save the settings and test the connection. The
Settings and System Monitor screens show separate daily limits for API search
and metadata requests. See the [Google quota reference](https://developers.google.com/youtube/data/determine_quota_cost).

**Settings → Data & retention → Delete mock data** removes demo records and
demo campaigns. Choose **Delete all mock & synthetic data** to include
benchmark records.

## Checks

The backend uses Rust, Tauri v2 and SQLite (WAL and FTS5). The frontend uses
React and TypeScript. Run the following checks from the repository root.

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
