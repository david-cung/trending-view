# YouTube Niche Harvester — SPEC

Local-first Tauri v2 desktop app for niche discovery from seed keywords.

## Non-negotiables

- Rust orchestration + SQLite WAL; no Electron/Redis/Postgres/DuckDB mandatory stack.
- **Default provider: yt-dlp** (key-free). Official YouTube Data API v3 is optional.
- Mock provider is for tests / explicit demo only — never presented as real YouTube data.
- Unknown statistics stay `NULL` and render as `—`.
- Bounded queues, workers, IPC pages, and frontend caches.
- Metadata only — never download video/audio media.
- No CAPTCHA/proxy/key-rotation evasion. Pause on access denial / rate limits.
- Do not fabricate collection or benchmark numbers.

## Providers

| Id | Key | Role |
| --- | --- | --- |
| `yt_dlp` | none | Primary discovery / enrichment via supervised sidecar |
| `youtube_data_api_v3` | Keychain | Optional official API |
| `mock` | none | Deterministic labelled demo / CI |

See `docs/provider-evaluation.md` for measured spike results.

## Install extractor

```bash
./scripts/fetch-ytdlp.sh
# then Settings → provider yt-dlp, or export YNH_YTDLP_PATH=./binaries/yt-dlp
```

## Verification

```bash
export CARGO_TARGET_DIR=$PWD/target
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm --prefix frontend run check
```
