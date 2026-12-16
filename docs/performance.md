# Performance

Measurements are specific to the hardware and workload described in each
section. Re-run the benchmarks to get numbers for your hardware.

**Machine:** Apple M1 Pro (10 cores), 16 GiB RAM, internal SSD, macOS 26.7.3.
Release builds (`cargo build --release`), Rust 1.97, bundled SQLite (rusqlite
0.43).

**Datasets:** synthetic channels labelled `[SYNTHETIC]` (2 videos each, 20-word
vocabulary, log-uniform views, 7 countries + unknown, niches assigned). Files
live under `target/bench/{100k,1m,10m}.db` (schema v7 after open/migrate).

## Storage benchmark (`ynh-bench`)

```sh
cargo build --release -p ynh-storage --bin ynh-bench
/usr/bin/time -l target/release/ynh-bench --db target/bench/1m.db --channels 1000000
/usr/bin/time -l target/release/ynh-bench --db target/bench/1m.db --skip-generate --iterations 50
```

Queries use the application's read-connection settings (16 MiB page cache per
connection, read-only, `mmap_size=0`, `temp_store=FILE`) and page size 100.

### Dataset / insertion throughput

| Channels | Videos | DB file | Load time | Load rate (rows/s) |
| --- | --- | --- | --- | --- |
| 100 000 | 200 000 | 89 MB | 20.6 s | 14 543 |
| 1 000 000 | 2 000 000 | 898 MB | 8 min 39 s | 5 776 |
| 10 000 000 | 20 000 000 | 8.89 GB (VACUUM) / 9.27 GB as generated | 4 h 59 min | 1 668 |

Bulk load is one connection inserting through the normal upsert path (FTS
triggers, every secondary index, counter triggers) in 5 000-row transactions.
100k and 1M used a 16 MiB page cache; 10M used 256 MiB (`--load-cache-mib`).
Rate falls as random-key indexes outgrow the cache. This is **not** the app's
ingest path: real ingest is API-quota-bound (default 10 000 units/day).

### Query latency (ms, p50; 50 runs, 5 for analytics; measured 2026-12-01 after audit)

| Query | 100k | 1M | 10M |
| --- | --- | --- | --- |
| Channels, page 1 by subscribers | 0.23 | 0.25 | 0.25 |
| Channels, page 1 by views | 0.25 | 0.27 | 0.32 |
| Channels, page 50 (keyset cursor) | 0.52 | 2.16 | 6.49 |
| Channels, country = VN + 1K–50K subscribers | 0.59 | 0.56 | 0.97 |
| Channels, full-text "pokemon hist" | 2.02 | 11.07 | 82.75 |
| Videos, page 1 by views | 0.16 | 0.17 | 0.19 |
| Videos, full-text "mystery" sorted by views | 3.00 | 26.52 | 287.39 |
| Small-channel hits | 0.18 | 0.18 | 0.19 |
| Dashboard overview counters | 0.02 | 0.02 | 0.02 |
| Niche distribution | 0.02 | 0.02 | 0.02 |
| Country distribution (chart sample) | 17.05 | 17.67 | 19.28 |
| Subscriber bands (chart sample) | 18.75 | 19.40 | 21.21 |
| Publication frequency (chart sample) | 30.53 | 31.90 | 35.52 |

Same-session baseline (before the list-description change) matched these within
run-to-run noise (≤ 5 % on hot queries). "mystery" matches ~10 % of videos
(~2M rows at 10M) — worst case for sorted FTS.

### IPC payload sizes (JSON, page of 100 unless noted)

Measured by `ynh-bench` (`payload_bytes`) on synthetic data (descriptions are
`NULL`, so list vs export-with-descriptions payloads match there):

| Page | 100k | 1M | 10M |
| --- | --- | --- | --- |
| Channels by subscribers | 81 196 B | 81 565 B | 81 984 B |
| Videos by views (list, no descriptions) | 69 571 B | 70 081 B | 70 470 B |

With **real descriptions**, list pages used to embed up to 5 000 characters per
video. Controlled measurement (50 videos × 2 KiB description each):

| Mode | JSON bytes | Delta |
| --- | --- | --- |
| `include_descriptions: false` (IPC list default) | 31 775 | — |
| `include_descriptions: true` (exports when opted in) | 132 625 | **+100 850 B** |

Fix: list queries select `NULL` for description unless
`VideoQuery.include_descriptions` is set; exports set the flag when the user
opts in. Null descriptions are also skipped in Serde output.

### Query-phase memory (`/usr/bin/time -l`, `--skip-generate`, 50 iterations)

| Dataset | Peak RSS | Peak footprint | CPU user |
| --- | --- | --- | --- |
| 100k | 34.7 MB | 28.5 MB | 0.77 s |
| 1M | 37.4 MB | 31.2 MB | 2.56 s |
| 10M | 197–263 MB | 253–275 MB | ≈ 18 s |

The 10M peak is dominated by the common-term FTS plan for "mystery", which
materializes the match rowid set in an ephemeral structure while walking the
sort index. Page-only workloads stay near the connection-cache floor
(~4 × 16 MiB readers/writer). An EXISTS-per-row FTS probe was tried and
rejected (~100× slower at 100k). A TEMP hit-table was tried and rejected
(`PRAGMA query_only` / read-only pool forbids TEMP writes).

### WAL growth

During 1 000 channel upserts in 50-row writer batches, peak WAL stayed
**< 64 MiB** (`wal_stays_bounded_across_batched_writes`). Passive writer
shutdown TRUNCATEs the WAL to 0 bytes (also verified on the packaged app Quit
path). Idle query benches leave `*-wal` at 0 bytes.

### Earlier scaling fixes (still in effect)

| Query | Before | After | Fix |
| --- | --- | --- | --- |
| Small-channel hits | 460 ms at 100k | 0.19 ms at 10M | ratio expression index (migration 2) |
| Dashboard overview | 287 ms at 1M | 0.02 ms | trigger counters (migration 3) |
| Video search "mystery" sorted | 1 944 ms at 1M | ~27 ms at 1M | adaptive sort-index walk for common terms |
| Country + subscriber range | 20 723 ms at 10M | ~1 ms | composite index + plan choice (migration 4) |
| Niche distribution | > 1 min at 10M | 0.02 ms | per-niche counters (migration 5) |
| Chart queries | 22–23 s at 10M | 19–36 ms | 50 000-channel sample |
| Stale-data count | 38.5 s at 10M | ≤ 10 ms | partial indexes (migration 6) |
| Video list IPC with descriptions | +~100 KiB / 50 rows (measured) | omitted by default | `include_descriptions` flag |

## Desktop app memory

Measured with `footprint` on the release `.app`, Dashboard idle (~25 s after
launch). WKWebView XPC services are not app children on macOS.

| Process | Empty database | 10M-channel database |
| --- | --- | --- |
| `youtube-niche-harvester` (Rust core) | 24 MB | 26 MB |
| `com.apple.WebKit.WebContent` (UI) | 67 MB | 90 MB |
| `com.apple.WebKit.GPU` | 7.8 MB | 14 MB |
| `com.apple.WebKit.Networking` | 5.6 MB | 5.9 MB |
| **Total** | **≈ 104 MB** | **≈ 136 MB** |

UI responsiveness: tables are window-virtualized (`@tanstack/react-virtual`,
overscan 12); infinite query pages of 200 are capped at `frontend_cache_rows`
(default 2 000). Thumbnails/avatars use `loading="lazy"` and the browser HTTP
cache — there is no unbounded in-app image cache. Interactive UI timing on the
packaged app was not re-automated in this audit (macOS Accessibility /
Screen Recording unavailable to the agent); Playwright covers screen flows in
Chromium against a fake IPC layer.

App bundle size: 19.6 MiB (`.app`, unsigned, arm64).

## Frontend bundle

`vite build` (2026-12-01): main chunk 525 kB (153 kB gzip), ECharts chunk
552 kB (187 kB gzip), CSS 42 kB (8 kB gzip).

## Dashboard startup and campaign job queries

On Windows, Chromium requested 1,095.6 kB of JavaScript when opening the
previous production Dashboard build and 487.3 kB after splitting secondary
screens and chart rendering into on-demand modules. The same assets totalled
342.7 kB and 148.1 kB respectively when compressed with gzip. The test used an
empty browser cache and a fake IPC backend. ECharts first loaded when the test
opened Market Analysis and rendered a chart.

The following p50 query timings use SQLite 3.42 on Windows, with an in-memory
database containing 100,000 synthetic jobs in the measured campaign and
25,000 in another campaign. Each measurement followed 5 warmup runs and used
31 timed runs. The before and after queries returned identical rows.

| Operation | Before (ms) | After (ms) |
| --- | ---: | ---: |
| Count jobs by status | 15.406 | 0.009 |
| List 200 recent jobs | 168.927 | 1.092 |
| List 200 recent completed jobs | 134.637 | 0.826 |
| List 200 recent failed jobs | 17.144 | 0.894 |
| Update 1,000 statuses in one rolled-back transaction | 7.786 | 29.926 |

Migration 0010 backfills the per-status counts and creates the recent-job
indexes. Each job write maintains those counts and indexes in the same
transaction. The update benchmark measures that extra work in memory.

## Audit notes (2026-12-01)

Investigated and **not** changed (no measured win, or measured regression):

- DuckDB / Polars / Redis — ingest is quota-bound; analytics already sample.
- EXISTS-correlated FTS for common terms — ~100× slower (100k "mystery").
- TEMP `ynh_fts_hit` table for common FTS — fails on read-only readers.
- Redundant `idx_channels_refresh` / `idx_videos_refresh` — unused by current
  queries but harmless; dropping would need VACUUM to reclaim space.

Shipped from this audit:

- List video queries no longer load descriptions (exports opt in).
- `ynh-bench` reports `payload_bytes` for channel/video pages.
- Regression tests for IPC payload size and WAL bound + truncate-on-close.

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
