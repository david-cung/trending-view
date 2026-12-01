# Provider evaluation

Measured on 2026-12-01, macOS 26 / Apple M1 Pro. Live network tests against
YouTube. Numbers are observations, not guarantees.

## Candidates

| Project | Stars (approx.) | License | Role |
| --- | --- | --- | --- |
| [yt-dlp/yt-dlp](https://github.com/yt-dlp/yt-dlp) | ~212k | Unlicense | **Primary** metadata extractor |
| [LuanRT/YouTube.js](https://github.com/LuanRT/YouTube.js) | large / active | MIT | Deferred — only if yt-dlp gaps block campaigns |
| YouTube Data API v3 | official | Google ToS | Optional; requires API key + quota |
| Mock | in-repo | MIT | Automated tests / offline demo only |

Other reference projects (NewPipe, Invidious, FreeTube, Playwright, Scrapy,
Firecrawl, Crawl4AI, Spider) were reviewed for patterns. None are integrated:
Playwright/browser automation is out of scope; Scrapy/Firecrawl are general
crawlers; NewPipeExtractor is JVM-centric.

## yt-dlp (selected)

| Field | Value |
| --- | --- |
| Tested version | `2026.11.23` (`yt-dlp_macos` universal binary) |
| SHA-256 | `57654854886d0398a798895aadf5173e2749fbb5e249b9f3728022ab376e11fb` |
| Runtime deps | Standalone macOS binary (no system Python). Windows: `yt-dlp.exe`. Linux: platform binary or zipimport + Python 3. |
| Packaging | Prefer official release binaries; fetch via `scripts/fetch-ytdlp.sh` |

### Spike results (metadata only, `--skip-download`)

| Operation | Mode | Wall time | Max RSS | Outcome |
| --- | --- | --- | --- | --- |
| `ytsearch5:…` | `--flat-playlist -J` | ~14.7 s | ~89 MiB | Video ids/titles/duration; **no** `channel_id` / views |
| `ytsearch3:…` | `-J` full | ~19.4 s | ~206 MiB | Full video + channel id, views, followers, thumbs |
| `ytsearch2:…` | `--print "%()j"` | ~18.2 s | ~157 MiB | Line-JSON with channel id, views, likes, followers |
| Channel `/videos` | `--flat-playlist -J --playlist-end 5` | ~14 s | ~96 MiB | Upload ids, titles, views, duration |
| Channel root | `--flat-playlist -J --playlist-end 1` | ~14 s | ~96 MiB | `channel_follower_count` on playlist object |
| Single video | `--print "%()j"` / `-J` | ~15 s | ~140–146 MiB | Views, likes, comments, duration, upload date |
| Channel search URL (`sp=EgIQAg`) | `--flat-playlist -J` | ~14 s | ~84 MiB | Channel ids + follower counts |

### Capabilities (verified)

- Keyword video discovery (`ytsearchN:`)
- Channel id from non-flat / `--print` extract
- Video views, likes, comments, duration, upload date, thumbnails
- Approximate subscriber count (`channel_follower_count`)
- Channel upload listing (`/videos` flat)
- Channel-oriented search via results URL filter
- Missing fields stay absent (flat search omits stats)

### Gaps / limits

- Flat search alone is insufficient for channel discovery (no `channel_id`)
- No official Google quota; subject to YouTube access limits / blocks — pause on denial
- Region/language filters are weaker than the Data API
- Related-video / suggestion APIs not required for v1; not validated here
- YouTube.js **not** required for the verified discovery path

## Decision

**Default provider: yt-dlp** (key-free). Official Data API remains optional.
Mock remains for tests and explicit demo mode. YouTube.js sidecar is deferred
until a measured capability gap appears.
