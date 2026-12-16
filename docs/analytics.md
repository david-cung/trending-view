# Analytics

Market charts and niche insights use the local **yt-dlp** discovery sample.
Search ranking, keywords and quotas shape the sample. Demo and benchmark rows
are excluded from reports. The explorers display current, unmodified YouTube
Data API values. Historical and derived metrics are disabled for API records.
The [YouTube developer policies](https://developers.google.com/youtube/terms/developer-policies)
describe the restrictions on aggregate and derived API data.

Unknown inputs are never treated as zero: if any input is `NULL`, the derived
value is `NULL` and the UI shows `—`.

Implementation: `crates/storage/src/analytics.rs` (unit-tested in the same
file).

## Per-record metrics

| Metric | Formula | Undefined when |
| --- | --- | --- |
| Views per subscriber | `video.view_count / channel.subscriber_count` | either unknown, or subscribers = 0 |
| Engagement rate | `(like_count + comment_count) / view_count` | any unknown, or views = 0 |
| Lifetime views per hour | `view_count / hours since published_at` | unknown, or published < 1 h ago |
| Observed velocity | `(views₁ − views₀) / hours(t₁ − t₀)` between the latest snapshot and the latest earlier snapshot ≥ 1 h older (`video_metrics`) | fewer than two snapshots ≥ 1 h apart, or history disabled |
| Outlier score | `views / median(views of the channel's other known videos)` | fewer than 3 reference videos, or median = 0 |

*Lifetime views per hour* is an average since upload, **not** current
velocity; only *observed velocity* reflects change over time, and it needs at
least two refreshes.

## Niche insight (`niche_insight`)

Computed over a bounded sample of the niche: up to 5 000 channels and the 5 000
most recently stored detailed videos (`INSIGHT_SAMPLE`).

| Field | Definition |
| --- | --- |
| `median_video_views` | median of known video views |
| `median_views_per_subscriber` | median of per-video views/subscriber |
| `median_engagement_rate` | median of per-video engagement rate |
| `small_channel_breakout_rate` | among channels with known subscribers ≤ 10 000: share whose best known video has ≥ 10 × subscribers in views |
| `competition_score` | share (0–100) of channels with known subscribers that have ≥ 1 000 000 subscribers |
| `opportunity_score` | `breakout_rate × (1 − big_channel_share) × 100` |
| `uploads_last_30d` / `_90d` | sampled videos published in the last 30 / 90 days |

`opportunity_score` and `competition_score` are **relative heuristics** for
comparing niches *within this database*. They are labelled as heuristics in the
UI. They depend heavily on which keywords were searched.

## Aggregates

| View | Definition |
| --- | --- |
| Niche distribution | channels assigned per niche — exact, from trigger-maintained counters (includes hidden channels) |
| Country distribution | `COALESCE(declared_country, 'unknown')`, channel's self-declared country — not the search region |
| Language distribution | `COALESCE(default_language, 'unknown')` |
| Subscriber bands | `<1K`, `1K–10K`, `10K–100K`, `100K–1M`, `1M+`, `unknown` |
| Publication frequency | videos and summed views per calendar week (SQLite `%W`, Monday-start; not ISO 8601 weeks) by `published_at`, over the last 26 weeks |

**Chart sample.** Country, language, subscriber-band and publication-frequency
charts are computed over at most `DIST_SAMPLE = 50 000` channels — the most
recently discovered ones, globally or within the selected niche (hidden
channels excluded). Each response carries `sample_size` and `population`; when
`sample_size < population` the Market screen says "Charts use the N most
recently discovered of M channels". Below 50 000 channels the charts are exact.
"Most recently discovered" is not a random sample: it over-represents your
latest campaigns.
| Top videos | sorted by views, likes, comments or publish date via keyset indexes; detailed videos only |
| Top channels | sorted by subscribers or total views via keyset indexes |
| Small channel hits | channels with known subscribers in `(0, max]` whose most-viewed known video has ≥ `min_views`, ranked by `top_video_views / subscribers` — one entry per channel |

## Dashboard counters

Totals (channels by source, channels with details, videos) come from the
trigger-maintained `row_counts` table and are exact. "Completion %" for a
campaign is `qualified_channels / target_channels`, capped at 100 %.

## U.S. adult audience filter

In Videos, **U.S. adult audience** combines with the niche, campaign, search,
subscriber, and views filters. The existing full-text index finds videos
collected with yt-dlp whose title or description contains both an adult-life
topic and a U.S. context. A known non-English language or preschool wording in
the title excludes a match. **Why it fits** shows excerpts for the two signals.
The filter suggests topics for editorial review. Viewer demographics require
authorized YouTube Analytics data.
