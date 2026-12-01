# AGENTS.md

Guidance for coding agents working in this repository.

## Build and check

```sh
export CARGO_TARGET_DIR=$PWD/target          # keep builds in the workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm --prefix frontend run check              # lint + typecheck + vitest + build
npm --prefix frontend run test:e2e           # Playwright, Chromium (E2E_WEBKIT=1 adds WebKit)
npm run dev                                  # tauri dev
```

Node ≥ 22.12 is required (Vite 8); `.nvmrc` pins 24. All of the above must pass
before a change is done.

## Ground rules

- **No fabricated data.** Mock rows are `[MOCK]` / `source = 'mock'`; synthetic
  benchmark rows are `[SYNTHETIC]`. Never present either as real, and never
  write performance numbers into docs that were not measured (see
  `docs/performance.md` for how to measure).
- **Providers.** Default is **yt-dlp** (key-free sidecar; metadata only, no
  media downloads). Official YouTube Data API v3 is optional. Mock is tests /
  explicit demo only. No CAPTCHA/proxy/key-rotation evasion. On access denial or
  rate limits, pause/stop and persist state. API quota exhaustion →
  `QUOTA_EXHAUSTED`.
- **Unknown ≠ zero.** Missing statistics stay `NULL`/`None` end to end and render
  as `—`.
- **Bounded everything.** New queues, caches, pages and IPC responses need an
  explicit limit. No `OFFSET` pagination; use keyset cursors over an index.
- **Security.** Parameterized SQL only (dynamic SQL fragments only from enums or
  constants). Validate every IPC input in `src-tauri/src/commands`. The frontend
  never passes file paths; open native dialogs from Rust. Do not widen
  `capabilities/default.json` or the CSP without a documented reason. Never log
  the API key or request URLs.
- **No placeholders.** Don't add TODO stubs or fake implementations; if a feature
  isn't done, list it in `docs/implementation-status.md`.

## Where things go

| Change | Location |
| --- | --- |
| Domain types, state machine, validation | `crates/domain` |
| External API calls | `crates/providers` (implement `YoutubeProvider`) |
| SQL, schema, queries, analytics | `crates/storage` + a **new** `migrations/000N_*.sql` (never edit a shipped migration) |
| Campaign orchestration | `crates/engine` |
| IPC commands | `src-tauri/src/commands/*` (thin: validate → call engine/storage → map errors) |
| UI | `frontend/src` — IPC wrappers in `lib/ipc.ts`, types in `lib/types.ts`, strings in `lib/i18n.ts` (add both `en` and `vi`) |

## Conventions

- IPC is snake_case on both sides (`#[tauri::command(rename_all = "snake_case")]`).
- Errors cross IPC as `{kind, message}` (`src-tauri/src/error.rs`).
- Every sortable column needs a `(COALESCE(col, -1), id)` index; assert new query
  plans with `ynh_storage::query::explain` in tests.
- Writes go through `Database::write` (single writer, savepoint per op); reads
  through `Database::read`.
- Frontend tables: `useInfiniteQuery` + cursor + `@tanstack/react-virtual`;
  respect `frontend_cache_rows`.
- Lucide 1.x icon names differ from 0.x (e.g. `TriangleExclamationPoint`,
  `Trash`, `Funnel`); check `node_modules/lucide-react` before importing.
- Tauri is pinned to `~2.12` (see `docs/architecture.md`).

## Benchmarks

```sh
cargo run --release -p ynh-storage --bin ynh-bench -- --db /tmp/b.db --channels 1000000
/usr/bin/time -l target/release/ynh-bench --db /tmp/b.db --skip-generate   # query phase only
```
