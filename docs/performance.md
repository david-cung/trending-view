# Performance

All numbers below were measured on 2026-11-30/12-01 on one machine; nothing is
extrapolated. Re-run the commands to get numbers for your hardware.

**Machine:** Apple M1 Pro (10 cores), 16 GiB RAM, internal SSD, macOS 26.7.3.
Release builds (`cargo build --release`), Rust 1.97, bundled SQLite (rusqlite
0.43).

## Storage benchmark (`ynh-bench`)

Synthetic data (`crates/storage/src/synthetic.rs`, rows labelled
`[SYNTHETIC]`): channels with 2 videos each, 20-word vocabulary, log-uniform
view counts, 7 countries + unknown, every channel assigned to one of the 27
niches. Queries use the application's own read-connection settings (16 MiB page
cache, read-only, `mmap_size=0`) and page size 100.

```sh
cargo build --release -p ynh-storage --bin ynh-bench
/usr/bin/time -l target/release/ynh-bench --db /tmp/b.db --channels 1000000   # generate + measure
/usr/bin/time -l target/release/ynh-bench --db /tmp/b.db --skip-generate      # measure only
```

### Dataset

| Channels | Videos | DB file | Load time | Load rate (rows/s) |
| --- | --- | --- | --- | --- |
| 100 000 | 200 000 | 89 MB | 20.6 s | 14 543 |
| 1 000 000 | 2 000 000 | 898 MB | 8 min 39 s | 5 776 |
| 10 000 000 | 20 000 000 | 9.27 GB | 4 h 59 min | 1 668 |

Bulk load is one connection inserting through the normal upsert path (FTS
triggers, every secondary index, counter triggers) in 5 000-row transactions. 100k and 1M were
loaded with a 16 MiB page cache, 10M with 256 MiB (`--load-cache-mib`). The
rate falls as random-key indexes (`youtube_id`, FTS) outgrow the cache. This is
not the app's ingest path: real ingest is bounded by API quota (default 10 000
units/day ≈ a few thousand records/day).

### Query latency (ms, p50 / p95; 50 runs, 5 for analytics, after warm-up)

| Query | 100k | 1M | 10M |
| --- | --- | --- | --- |
| Channels, page 1 by subscribers | 0.34 / 0.49 | 0.23 / 0.27 | 0.24 / 0.31 |
| Channels, page 1 by views | 0.30 / 0.38 | 0.27 / 0.40 | 0.29 / 0.46 |
| Channels, page 50 (keyset cursor) | 0.47 / 0.68 | 2.14 / 2.39 | 6.56 / 7.24 |
| Channels, country = VN + 1K–50K subscribers | 0.51 / 0.75 | 0.58 / 0.78 | 0.91 / 1.21 |
| Channels, full-text "pokemon hist" | 2.00 / 2.28 | 11.06 / 11.48 | 81.80 / 82.93 |
| Videos, page 1 by views | 0.16 / 0.19 | 0.18 / 0.23 | 0.18 / 0.32 |
| Videos, full-text "mystery" sorted by views | 2.79 / 2.98 | 25.73 / 26.27 | 281.27 / 284.91 |
| Small-channel hits (≤ 10K subs, ≥ 1M views) | 0.17 / 0.24 | 0.17 / 0.29 | 0.19 / 0.22 |
| Dashboard overview counters | 0.02 / 0.02 | 0.02 / 0.07 | 0.02 / 0.08 |
| Niche distribution | 0.02 / 0.03 | 0.02 / 0.03 | 0.02 / 0.03 |
| Country distribution (chart sample) | 17.04 / 17.15 | 17.58 / 17.82 | 19.35 / 20.14 |
| Subscriber bands (chart sample) | 18.70 / 19.04 | 19.37 / 20.32 | 21.15 / 21.64 |
| Publication frequency (chart sample) | 31.16 / 31.45 | 32.14 / 38.22 | 36.36 / 36.94 |

"mystery" matches ~10 % of all videos (2M rows at 10M) — a worst case for a
sorted search; rarer terms are faster. Full-text search cost grows with the
number of matches because the match list is materialized before the
sort-index walk (see `database-design.md`).

### Query-phase memory (`/usr/bin/time -l`, `--skip-generate`)

| Dataset | Peak RSS | Peak footprint |
| --- | --- | --- |
| 100k | 34.5 MB | 28.3 MB |
| 1M | 37.2 MB | 31.0 MB |
| 10M | 57.6 MB | 51.4 MB |

The process holds a writer, 3 pooled readers and a dedicated reader (16 MiB
cache each) — the same as the app.

### Regressions found and fixed by the 10M run

| Query | Before | After | Fix |
| --- | --- | --- | --- |
| Small-channel hits | 460 ms at 100k (full join + sort) | 0.19 ms at 10M | ratio expression index, one row per channel (migration 2) |
| Dashboard overview | 287 ms at 1M (`COUNT(*)` scans) | 0.02 ms | trigger-maintained counters (migration 3) |
| Video search "mystery" sorted | 1 944 ms at 1M | 25.7 ms at 1M | adaptive plan: walk the sort index for common terms |
| Country + subscriber range | 20 723 ms at 10M | 0.91 ms | composite index + plan choice independent of `sqlite_stat1` (migration 4) |
| Niche distribution | > 1 min per call at 10M | 0.02 ms | per-niche counters (migration 5) |
| Country / bands / frequency charts | 22–23 s at 10M | 19–36 ms | bounded 50 000-channel chart sample, labelled in UI |

## Desktop app memory

Measured with `footprint` (macOS physical footprint, which counts only memory
the process owns, unlike RSS which double-counts shared pages) on the release
`.app`, window open on the Dashboard, idle (0 % CPU), about 25 s after launch.
On macOS, WKWebView runs in three WebKit XPC services that are not child
processes of the app, so the in-app System Monitor cannot see them; they were
identified by launch time.

| Process | Empty database | 10M-channel database |
| --- | --- | --- |
| `youtube-niche-harvester` (Rust core) | 24 MB | 26 MB |
| `com.apple.WebKit.WebContent` (UI) | 67 MB | 90 MB |
| `com.apple.WebKit.GPU` | 7.8 MB | 14 MB |
| `com.apple.WebKit.Networking` | 5.6 MB | 5.9 MB |
| **Total** | **≈ 104 MB** | **≈ 136 MB** |

With the 10M database, the UI requested data 0.25 s after the database was
opened. The difference in WebContent is the 200-row first page of channels plus
chart data. Memory under an active campaign was not measured with the packaged
app (UI automation was unavailable in this environment); the engine's own
bounds are listed in `architecture.md`.

App bundle size: 19.6 MiB (`.app`, unsigned, arm64).

## Frontend bundle

`vite build`: main chunk 525 kB (153 kB gzip), ECharts chunk 552 kB (187 kB
gzip, loaded with the app), CSS 55 kB.

## Reproducing app memory measurements

```sh
open -n "target/release/bundle/macos/YouTube Niche Harvester.app"
APP=$(pgrep -f MacOS/youtube-niche-harvester)
ps -axo pid,lstart,comm | grep com.apple.WebKit     # pick the ones started with the app
footprint -p $APP; footprint -p <webcontent-pid>     # etc.
```

On Windows use Task Manager → Details (the app plus its `msedgewebview2.exe`
children, which the System Monitor includes); on Linux the WebKitGTK
`WebKitWebProcess` children are included as well.
