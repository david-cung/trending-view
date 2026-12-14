# Security

## Threat model

Single-user desktop app. The main risks are a compromised or buggy WebView
(e.g. via crafted channel titles/descriptions) escalating into the host, leaking
the API key, writing outside user-chosen locations, and exported files attacking
spreadsheet users. The app has no network listener.

## WebView isolation

- **CSP** (`src-tauri/tauri.conf.json`):
  `default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline';
  img-src 'self' data: https://i.ytimg.com https://yt3.ggpht.com
  https://yt3.googleusercontent.com; connect-src ipc: http://ipc.localhost;
  object-src 'none'; base-uri 'self'; form-action 'none'; frame-ancestors 'none'`.
  No remote scripts, no `eval`, and no network access from the page except the
  YouTube image CDNs. `'unsafe-inline'` for styles is needed by charting and
  virtualized-row positioning; it does not allow script.
- `withGlobalTauri: false`. `freezePrototype` is **off**: with
  `Object.prototype` frozen, ECharts throws while loading (it assigns
  `constructor` on plain objects) and the UI never boots. An E2E test
  (`frozen-prototype.spec.ts`) boots the UI under whatever the config says, so
  re-enabling it without replacing the chart library fails CI. The app runs no
  third-party or remote script, so the CSP remains the primary control.
- **Capabilities** (`src-tauri/capabilities/default.json`): window `main` gets
  only `core:event:allow-listen` and `core:event:allow-unlisten`. No fs, shell,
  http, opener or dialog permissions are granted to the frontend; those plugins
  are used from Rust only.
- React escapes all text. Descriptions and titles are rendered as text, never as
  HTML.

## IPC

- Every command is a typed Rust function; payloads are deserialized into
  structs (unknown enum values are rejected).
- Validation in `src-tauri/src/commands`: ids must be positive; free text ≤ 200
  chars; slugs/country/language/source tokens are `[A-Za-z0-9_-]{1,64}`;
  campaign configs go through `CampaignConfig::validate`; settings through
  `AppSettings::sanitized` (every numeric limit clamped); niches through
  `NicheDefinition::validate`.
- Page sizes are capped at 500 rows and id filters at 10 000 ids in storage, so
  a malicious caller cannot request unbounded results.
- Errors cross IPC as `{kind, message}`; messages never include secrets or
  SQL.

## Filesystem

- The frontend never supplies paths. Export, niche import/export and database
  relocation open a **native dialog from Rust**; the chosen path is then
  validated (absolute, expected extension, existing parent directory).
- Exports write to a temporary file in the target directory and rename on
  success; failures and cancellations delete the temporary file.
- Niche import reads at most 5 MiB and validates format, version and every
  niche before writing.
- No command exposes arbitrary file reads, writes, or shell execution.

## External links

`open_external` accepts only URLs starting with `https://www.youtube.com/`,
`https://youtube.com/`, `https://youtu.be/`,
`https://console.cloud.google.com/`, `https://developers.google.com/youtube/`
or `https://support.google.com/youtube/`, ≤ 2048 chars, with no whitespace or
control characters (`ynh_domain::is_allowed_external_url`). Links are opened by
the OS browser via `tauri-plugin-opener` from Rust.

## Secrets

- The YouTube API key is stored in the OS credential store (`keyring` crate:
  macOS Keychain, Windows Credential Manager, Linux Secret Service) under
  service `youtube-niche-harvester`, never in SQLite, `config.json`, exports or
  logs.
- The frontend can set, delete and test the key but never read it back; IPC
  only reports whether a key exists.
- The key is sent only to `https://www.googleapis.com` (HTTPS enforced in
  release builds via `reqwest` `https_only`). Request errors are logged with
  `without_url()`; provider logs store operation names and truncated API error
  messages, not URLs.
- On Linux without a Secret Service provider, saving a key fails with a clear
  error; there is no plaintext fallback.

## SQL

All queries use bound parameters. The few dynamically assembled fragments
(sort expressions, fixed sub-queries) come from Rust enums and constants, never
from user strings. Full-text queries quote every token (`fts_query`), so FTS5
operators cannot be injected.

## Exports

- Spreadsheet formula injection: any text cell starting with `=`, `+`, `-`, `@`,
  tab or carriage return is prefixed with `'` in CSV and XLSX
  (`sanitize_spreadsheet_text`). Numbers are written as numbers.
- JSON exports are produced with `serde_json` (no string concatenation).

## Data minimisation and policy

- The official YouTube Data API provider uses separate search and metadata quota
  budgets. Quota exhaustion pauses campaigns (`QUOTA_EXHAUSTED`). The yt-dlp
  process runs a metadata-only extraction with timeouts and concurrency limits.
- Stale API data can be purged (retention window, default 30 days, in line with
  the YouTube API Services Developer Policies).
- Thumbnails and avatars are loaded directly from YouTube's image CDNs, which
  means those hosts see the user's IP address — the same as visiting YouTube.

## Known limitations

- The `keyring` backend depends on the platform; headless Linux sessions
  without a Secret Service cannot store a key.
- The database itself is not encrypted; it contains only public YouTube
  metadata and the user's notes/settings. Use full-disk encryption if notes are
  sensitive.
