# Database design

SQLite 3 (bundled via `rusqlite`), one file per installation:
`<app data dir>/youtube-niche-harvester.db` (relocatable in Settings).

## Connection model (`crates/storage/src/db.rs`)

| Connection | Count | Settings |
| --- | --- | --- |
| Writer | 1 dedicated OS thread (`ynh-db-writer`) | `journal_mode=WAL`, `synchronous=NORMAL`, `journal_size_limit=64 MiB`, `wal_autocheckpoint=1000`, `foreign_keys=ON` |
| Readers | `read_connections` (default 3), used via `spawn_blocking` behind a semaphore | opened `SQLITE_OPEN_READ_ONLY` |
| Export readers | one per running export (≤ 2) | read-only |

All connections: `busy_timeout=5s`, `cache_size=-<sqlite_cache_mib>` (default
16 MiB), `temp_store=FILE`, `mmap_size=0`, 64 cached prepared statements.
`temp_store=FILE` matters for bounded memory: large sorts and index builds
(e.g. a migration creating an index on 10M rows) spill to temporary files
instead of growing the heap. (With `MEMORY`, the benchmark run that applied
migration 4 to the 10M database and assigned niches with a 256 MiB bulk-load
cache peaked at 670 MB RSS.)

**Writes** are closures sent over a bounded `mpsc` channel
(`write_queue_capacity`); senders await when it is full (backpressure). The
writer drains up to `batch_weight` (≈ records) worth of operations into one
transaction; each operation runs inside its own `SAVEPOINT`, so a failing
or panicking operation rolls back alone while the rest of the group commits,
and its caller receives the actual error (a panic becomes
`StorageError::Task`, a failed `BEGIN`/`SAVEPOINT` becomes
`StorageError::Commit`). A passive WAL
checkpoint runs after ≥ 30 s of activity when the queue is empty; shutdown
(`Database::close` or dropping the last handle) flushes the queue, runs
`wal_checkpoint(TRUNCATE)` and `PRAGMA optimize`, and joins the writer thread.

**Reads** never wait for the writer (WAL snapshot isolation).

## Migrations (`migrations/*.sql`, `crates/storage/src/migrations.rs`)

Append-only list, each applied in its own transaction and recorded in
`schema_migrations`. Opening a database whose version is newer than the app
supports fails with `SchemaTooNew` instead of risking corruption.

| Version | Content |
| --- | --- |
| 1 `init` | all tables, keyset indexes, FTS5 tables and sync triggers |
| 2 `small_channel_hits` | expression index for views-per-subscriber ranking |
| 3 `row_counts` | trigger-maintained exact counters for the dashboard |
| 4 `country_subs_index` | `(declared_country, COALESCE(subscriber_count, -1), id)` replaces the single-column country index |
| 5 `niche_counts` | per-niche channel counters (`niche:<id>`) maintained by `channel_niches` triggers |
| 6 `retention_indexes` | partial indexes `COALESCE(last_refreshed_at, first_discovered_at) WHERE source = 'youtube_data_api_v3'` on channels and videos for the stale-data count/purge (mock and synthetic rows are not indexed); partial index on `provider_logs(id) WHERE status = 'error'` for the errors-only log view |

## Schema

Timestamps are unix seconds (UTC). Unknown statistics are `NULL`, never `0`.

### Catalog

- `channels` — one row per YouTube channel id. Statistics, declared country,
  language, uploads playlist, `source` (`youtube_data_api_v3` | `mock` |
  `synthetic`), `flags` (bit 0 = details fetched), `top_video_id/views`
  (denormalized best known video, maintained on video upsert), `pinned`,
  `hidden`.
- `videos` — one row per video id, FK to `channels` (`ON DELETE CASCADE`),
  statistics, duration, `content_type` (`video` | `short_form` | `live` |
  `upcoming` | `unknown`).
- `channel_metrics`, `video_metrics` — timestamped snapshots
  (`PRIMARY KEY (id, observed_at)`, `WITHOUT ROWID`) written when metadata is
  refreshed and `metrics_history_enabled` is on. Used for observed velocity and
  history charts.
- `niches`, `niche_keywords`, `channel_niches` — taxonomy (27 built-in niches
  seeded idempotently, custom niches allowed, optional parent) and
  channel↔niche assignment.

### Campaigns and crawl state

- `campaigns` — config JSON, state, counters, timing, last error, finish reason.
- `campaign_keywords` — generated keyword list.
- `campaign_channels` — per-campaign status (`discovered` | `qualified` |
  `filtered` | `unavailable`) and the representative video that matched.
- `campaign_videos` — videos seen by a campaign.
- `crawl_jobs` — persistent queue: `UNIQUE(campaign_id, job_key)` makes
  enqueueing idempotent; claims walk `idx_crawl_jobs_claim (campaign_id,
  status, priority, next_run_at, id)` in index order (`ORDER BY priority,
  next_run_at, id`), so a claim never sorts the campaign's due jobs.
- `crawl_checkpoints` — next page token and pages fetched per
  keyword × search kind, so a resumed campaign continues where it stopped.

### Other

`watchlists` (channel/video, note; orphans pruned after purges),
`provider_logs` (operation, status, error code, quota cost, duration — no URLs,
no keys; retention `provider_log_retention_days`), `application_settings`
(JSON values), `export_history`, `row_counts`.

## Indexes and query patterns

Every sortable column has an expression index on `(COALESCE(col, -1), id)`.
`COALESCE` makes unknown values sort last in descending order while keeping
keyset pagination a plain comparison:

```sql
WHERE COALESCE(c.subscriber_count, -1) <= :key
  AND (COALESCE(c.subscriber_count, -1) < :key OR c.id < :id)
ORDER BY COALESCE(c.subscriber_count, -1) DESC, c.id DESC
LIMIT :limit
```

The cursor `{key, id}` is returned with each page; there is no `OFFSET`
anywhere. Index usage is asserted in tests with `EXPLAIN QUERY PLAN`
(`sorted_pages_use_indexes`, `small_channel_hits_walk_the_ratio_index`,
`maintenance_queries_use_indexes` for job claims, retention and logs).

Range filters are written against the same expressions
(`COALESCE(c.subscriber_count, -1) BETWEEN ? AND ?`) so they can use the index.

### Choosing between a filter index and the sort index

Low-cardinality filters are where SQLite's sampled statistics mislead it:
after `PRAGMA optimize` on the 10M-channel benchmark, `sqlite_stat1` estimated
~2 000 channels per country when the real figure was ~1.1 million, so the
planner collected all VN channels and sorted them (20.7 s). Filters that can be
either very common or very rare therefore choose the plan themselves with a
bounded count (`query::crossover`):

- matches ≤ `sqrt(limit × rows / 10)` (at least 1000): use the filter's index
  (cost ∝ matches);
- otherwise write the column with a unary `+` (e.g. `+c.declared_country = ?`)
  so it cannot drive the query, and SQLite walks the sort index, testing each
  row until the page is full (cost ∝ `limit × rows / matches`).

`rows` comes from `row_counts`; the count itself stops at the threshold. This
is used for full-text search and the country filter.

### Full-text search

`channels_fts(title, handle, description)` and `videos_fts(title,
description)` are FTS5 external-content tables (`unicode61 remove_diacritics
2`, so Vietnamese diacritics fold) kept in sync by triggers. User input is
tokenized and every token quoted (`fts_query`), the last token as a prefix —
FTS syntax cannot be injected.

Search combined with a sort uses the plan choice above (`query::fts_filter`):
rare terms drive from the FTS rowid list; common terms are written
`+v.id IN (…)` so SQLite walks the sort index and probes the materialized match
list. (An EXISTS-per-row FTS probe was measured ~100× slower; TEMP hit tables
cannot run on the read-only reader pool.)
`search_plans_agree_with_brute_force` checks that both plans — for search
and for the country filter — return exactly the brute-force result across
keyset pages.

Video **list** queries select `NULL` for `description` unless
`VideoQuery.include_descriptions` is true (exports set this when the user opts
in). Channel lists never include descriptions; the detail drawer loads them on
demand. This keeps IPC pages ~100 KiB smaller per 50 rows when descriptions are
~2 KiB each (measured).

### Counters

`row_counts` holds exact totals (`videos`, `channels_with_details`,
`channels:<source>`, `niche:<id>`) maintained by `AFTER INSERT/DELETE/UPDATE`
triggers on `channels`, `videos` and `channel_niches` (cascaded deletes fire
them too; deleting a niche removes its key). The dashboard overview, niche
sidebar and niche distribution read these instead of `COUNT(*)` over
multi-million-row tables. Verified against brute-force counts by
`overview_counters_match_table_counts` and
`synthetic_niche_assignment_is_idempotent`.

### Market charts

Country/language/subscriber-band/publication-frequency charts aggregate over a
CTE of at most 50 000 channel ids taken in descending id order (globally) or
from `idx_channel_niches_niche` (per niche), then join `channels`/`videos` by
key. Cost is bounded by the sample, not the table; see `analytics.md` for what
the sample means.

## Integrity and recovery

- `foreign_keys=ON`; deleting a channel cascades to videos, metrics, niche and
  campaign links.
- Each job's results commit atomically with the job's completion. A crash loses
  at most the in-flight jobs, which return to `pending` on the next start.
- System Monitor → *Checkpoint WAL* runs a passive `wal_checkpoint` through the
  writer; the WAL is truncated on clean shutdown.
- Purges (`purge_stale`, `purge_demo_data`) run as a single write operation and
  are refused while a campaign is running. On very large databases they hold the
  writer for the duration of the delete.

## Backups

Copy the `.db` file while the app is closed (the WAL is checkpointed and
truncated on exit), or use `sqlite3 db ".backup out.db"` while it runs.
