# Provider design

All external data flows through the `YoutubeProvider` trait
(`crates/providers/src/lib.rs`). Providers return normalized domain types
(`Channel`, `Video`, `PlaylistEntry`) and a typed `ProviderError`; the engine
never sees raw API JSON.

| Provider | Id / `source` column | Network | Use |
| --- | --- | --- | --- |
| `YtDlpProvider` | `yt_dlp` | yt-dlp sidecar → YouTube pages | **default**; key-free metadata |
| `YoutubeDataApiProvider` | `youtube_data_api_v3` | `https://www.googleapis.com/youtube/v3` | optional; needs an API key |
| `MockProvider` | `mock` | none | demos, tests, UI development |

`ProviderCapabilities` declares what each provider supports. New sources register
in `ProviderRegistry`. Measured yt-dlp spike: `docs/provider-evaluation.md`.
No CAPTCHA/proxy/key-rotation evasion; pause on access denial.

## yt-dlp

- Binary: `scripts/fetch-ytdlp.sh` → `binaries/yt-dlp`, or `YNH_YTDLP_PATH` / Settings path.
- Process manager: structured argv, stdout cap, timeout, kill-on-drop, concurrency semaphore.
- Search videos: `ytsearchN:` + `--print "%()j"` (needs channel id; flat search alone is insufficient).
- Search channels: results URL with channel filter `sp=EgIQAg`.
- Uploads: `channel/UC…/videos` flat playlist (UU… mapped the same way).
- Local daily budget uses soft unit cost `1` per process invocation (not Google quota).

## YouTube Data API v3

### Endpoints and quota cost

| Call | Cost (units) | Used for |
| --- | --- | --- |
| `search.list` (`type=video` or `channel`) | 100 | discovery by keyword |
| `channels.list` (`part=snippet,statistics,contentDetails`, ≤ 50 ids) | 1 | channel details |
| `videos.list` (`part=snippet,statistics,contentDetails`, ≤ 50 ids) | 1 | video details |
| `i18nLanguages.list` | 1 | *Test connection* in Settings |
| `playlistItems.list` (uploads playlist) | 1 | recent uploads of a channel |

Default daily quota is 10 000 units (configurable in Settings to match the
Google Cloud project). The Campaign form shows the worst-case search cost:
`keywords × search kinds × max pages × 100`.

### Request path

```
rate limiter → breaker.try_acquire()? → quota.reserve(cost)?
   → GET (rustls, per-request timeout = request_timeout_secs)
   → stream body with max_response_bytes cap → classify status → parse JSON
```

Every provider call is **exactly one HTTP request**. Retrying is the job
queue's responsibility (see *Retries*); the provider never retries, so one job
attempt = one charged request = one `provider_logs` row.

- **Quota** (`QuotaTracker`): a local estimate shared by all campaigns of the
  active provider. Units are reserved once the rate limiter admits the request
  and before it is sent (failed requests also cost quota). The provider is the
  source of truth: a `quotaExceeded`/`dailyLimitExceeded` response marks the
  day exhausted regardless of the estimate. Usage for the current quota day is
  restored from `provider_logs` on startup **and when the provider is switched**
  (mock and real usage are tracked separately). Requests cancelled mid-flight
  by pause/stop/shutdown are logged as charged (`error_code = 'cancelled'`),
  because the API may already have counted them; the log therefore errs on the
  high side and always matches the campaign's `quota_units_used`.
- **Quota day**: YouTube resets at midnight Pacific Time. The app uses a fixed
  UTC-8 offset (ignores DST), so during daylight saving time it considers the
  reset one hour later than it really happens — never earlier.
- **Rate limit**: GCRA limiter (`governor`) at `requests_per_second`.
- **Retries** (one layer, in the persistent job queue): transient errors,
  timeouts, 5xx and `rateLimitExceeded` fail the job attempt; it is retried up
  to `retry_attempts` times with exponential backoff and jitter (5 s base,
  10 min cap), never earlier than `Retry-After` (capped at 1 h). Attempts and
  backoff survive restarts. An earlier design also retried inside the provider,
  which multiplied to (retries + 1)² requests per job (16 by default, i.e. up
  to 1 600 units for one search page) and made the logged quota lower than the
  real spend.
- **Circuit breaker**: 5 consecutive failures open the circuit for 60 s, then one
  trial request is allowed (half-open). Quota and credential errors do not count
  as failures. Admission is an RAII `Attempt`: if a trial request is cancelled
  or rejected locally (quota) without an outcome, dropping it frees the trial
  slot. Previously such a trial left the breaker refusing every request until
  the provider was rebuilt.
- **Response cap**: bodies above `max_response_bytes` (default 8 MiB) are
  rejected while streaming.

### Error classification

| Response | `ProviderError` | Engine reaction |
| --- | --- | --- |
| 403 `quotaExceeded` / `dailyLimitExceeded` | `QuotaExhausted` | job returns to queue *without* consuming an attempt; campaign → `QUOTA_EXHAUSTED` (state persisted) |
| 403 `rateLimitExceeded` / `userRateLimitExceeded`, 429 | `RateLimited` | job retried after max(backoff, `Retry-After`) |
| 400 `keyInvalid`, 401, 403 `keyExpired` | `InvalidCredentials` | campaign → `FAILED` with a clear message |
| (no key stored) | `NotConfigured` | campaign → `FAILED`: "Provider not configured" |
| circuit open | `CircuitOpen` | job released back to the queue without consuming an attempt |
| 400 other | `BadRequest` | job fails (no retry) |
| 404 / empty `items` | — | ids recorded as unavailable |
| 5xx, network, timeout | `Transient` / `Timeout` | job retried with backoff, then fails; campaign continues |

### Data mapping notes

- Missing statistics stay `NULL` (never `0`): hidden subscriber counts, disabled
  likes/comments, unknown durations. The UI shows `—`.
- `declared_country` is the channel's self-declared `snippet.country`, which is
  often absent. The campaign's `regionCode` only biases search results and is
  **not** treated as the channel's country.
- **Shorts heuristic**: the Data API has no "is Short" field. Videos with
  duration ≤ 180 s are classified `short_form`; live/upcoming broadcasts come
  from `snippet.liveBroadcastContent`. The UI labels the type "Short (≤3 min)"
  so the rule is visible.
- Durations are parsed from ISO-8601 (`PT#H#M#S`, including day components).

### Credentials

The API key is stored with the OS credential store (`keyring` crate: macOS
Keychain, Windows Credential Manager, Linux Secret Service) under service
`youtube-niche-harvester`. It is never written to SQLite, config files or logs.
Credential-store calls run on the blocking thread pool (they can block or show
an OS prompt) and only when the key or provider changes; "is a key stored" is
cached in memory, so status polling never touches the keychain.
It travels only as the `key` query parameter over HTTPS; HTTP errors are logged
`without_url()` and provider log messages are truncated and contain no URLs.

## Mock provider

Deterministic (seeded by keyword, region and page), no network, configurable
latency. Every title starts with `[MOCK]`, rows are stored with
`source = 'mock'`, and the UI shows a MOCK badge on rows, the active provider in
the top bar and separate mock/real counters. It simulates pagination (with page tokens), search snippets followed
by detail calls, hidden subscriber counts, disabled like/comment counts and
short/long durations, so the whole pipeline can be exercised offline. It does
not simulate live broadcasts or API errors (those paths are covered by
`crates/providers/tests/youtube_api.rs` against a local HTTP stub). Settings → Data & retention → *Delete all mock & synthetic data* removes
mock records and mock campaigns.

`synthetic` rows (benchmarks only, `ynh-bench`) are labelled `[SYNTHETIC]`.
