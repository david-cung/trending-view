-- YouTube Niche Harvester: initial schema.
-- Timestamps are INTEGER unix seconds (UTC). Counters are 64-bit INTEGER.
-- Missing statistics are NULL, never 0.

CREATE TABLE niches (
    id            INTEGER PRIMARY KEY,
    slug          TEXT NOT NULL UNIQUE,
    name          TEXT NOT NULL,
    name_vi       TEXT,
    description   TEXT,
    icon          TEXT,
    color         TEXT,
    parent_id     INTEGER REFERENCES niches(id) ON DELETE SET NULL,
    is_custom     INTEGER NOT NULL DEFAULT 0,
    sort_order    INTEGER NOT NULL DEFAULT 0,
    created_at    INTEGER NOT NULL
);

-- '' means "any" so that the UNIQUE constraint works (NULLs are distinct in SQLite).
CREATE TABLE niche_keywords (
    id         INTEGER PRIMARY KEY,
    niche_id   INTEGER NOT NULL REFERENCES niches(id) ON DELETE CASCADE,
    keyword    TEXT NOT NULL,
    language   TEXT NOT NULL DEFAULT '',
    country    TEXT NOT NULL DEFAULT '',
    UNIQUE (niche_id, keyword, language, country)
);

CREATE TABLE channels (
    id                   INTEGER PRIMARY KEY,
    youtube_id           TEXT NOT NULL UNIQUE,
    title                TEXT NOT NULL,
    handle               TEXT,
    description          TEXT,
    avatar_url           TEXT,
    subscriber_count     INTEGER,
    view_count           INTEGER,
    video_count          INTEGER,
    declared_country     TEXT,
    default_language     TEXT,
    uploads_playlist_id  TEXT,
    published_at         INTEGER,
    first_discovered_at  INTEGER NOT NULL,
    last_refreshed_at    INTEGER,
    source               TEXT NOT NULL,
    flags                INTEGER NOT NULL DEFAULT 0,
    top_video_id         INTEGER,
    top_video_views      INTEGER,
    pinned               INTEGER NOT NULL DEFAULT 0,
    hidden               INTEGER NOT NULL DEFAULT 0
);

-- Sort keys use COALESCE(x, -1) so NULL ("unknown") sorts last in DESC order
-- while keyset pagination stays a simple row-value comparison.
CREATE INDEX idx_channels_subs ON channels (COALESCE(subscriber_count, -1), id);
CREATE INDEX idx_channels_views ON channels (COALESCE(view_count, -1), id);
CREATE INDEX idx_channels_published ON channels (COALESCE(published_at, -1), id);
CREATE INDEX idx_channels_discovered ON channels (first_discovered_at, id);
CREATE INDEX idx_channels_top_views ON channels (COALESCE(top_video_views, -1), id);
CREATE INDEX idx_channels_country ON channels (declared_country);
CREATE INDEX idx_channels_refresh ON channels (last_refreshed_at);

CREATE TABLE videos (
    id                      INTEGER PRIMARY KEY,
    youtube_id              TEXT NOT NULL UNIQUE,
    channel_id              INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
    title                   TEXT NOT NULL,
    description             TEXT,
    thumbnail_url           TEXT,
    duration_seconds        INTEGER,
    view_count              INTEGER,
    like_count              INTEGER,
    comment_count           INTEGER,
    published_at            INTEGER,
    first_discovered_at     INTEGER NOT NULL,
    last_refreshed_at       INTEGER,
    content_type            TEXT NOT NULL DEFAULT 'unknown',
    default_language        TEXT,
    default_audio_language  TEXT,
    category_id             TEXT,
    source                  TEXT NOT NULL,
    flags                   INTEGER NOT NULL DEFAULT 0,
    pinned                  INTEGER NOT NULL DEFAULT 0,
    hidden                  INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX idx_videos_channel ON videos (channel_id, COALESCE(view_count, -1));
CREATE INDEX idx_videos_views ON videos (COALESCE(view_count, -1), id);
CREATE INDEX idx_videos_likes ON videos (COALESCE(like_count, -1), id);
CREATE INDEX idx_videos_comments ON videos (COALESCE(comment_count, -1), id);
CREATE INDEX idx_videos_published ON videos (COALESCE(published_at, -1), id);
CREATE INDEX idx_videos_refresh ON videos (last_refreshed_at);

CREATE TABLE channel_niches (
    channel_id  INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
    niche_id    INTEGER NOT NULL REFERENCES niches(id) ON DELETE CASCADE,
    source      TEXT NOT NULL DEFAULT 'campaign',
    assigned_at INTEGER NOT NULL,
    PRIMARY KEY (channel_id, niche_id)
) WITHOUT ROWID;
CREATE INDEX idx_channel_niches_niche ON channel_niches (niche_id, channel_id);

CREATE TABLE campaigns (
    id                   INTEGER PRIMARY KEY,
    uuid                 TEXT NOT NULL UNIQUE,
    name                 TEXT NOT NULL,
    provider             TEXT NOT NULL,
    state                TEXT NOT NULL,
    config_json          TEXT NOT NULL,
    niche_id             INTEGER REFERENCES niches(id) ON DELETE SET NULL,
    target_channels      INTEGER NOT NULL,
    discovered_channels  INTEGER NOT NULL DEFAULT 0,
    qualified_channels   INTEGER NOT NULL DEFAULT 0,
    channels_with_video  INTEGER NOT NULL DEFAULT 0,
    discovered_videos    INTEGER NOT NULL DEFAULT 0,
    requests_ok          INTEGER NOT NULL DEFAULT 0,
    requests_failed      INTEGER NOT NULL DEFAULT 0,
    quota_units_used     INTEGER NOT NULL DEFAULT 0,
    runtime_secs         INTEGER NOT NULL DEFAULT 0,
    last_error           TEXT,
    finish_reason        TEXT,
    created_at           INTEGER NOT NULL,
    updated_at           INTEGER NOT NULL,
    started_at           INTEGER,
    finished_at          INTEGER
);
CREATE INDEX idx_campaigns_state ON campaigns (state);

CREATE TABLE campaign_keywords (
    id           INTEGER PRIMARY KEY,
    campaign_id  INTEGER NOT NULL REFERENCES campaigns(id) ON DELETE CASCADE,
    keyword      TEXT NOT NULL,
    source       TEXT NOT NULL,
    UNIQUE (campaign_id, keyword)
);

-- status: discovered | qualified | filtered | unavailable
CREATE TABLE campaign_channels (
    campaign_id              INTEGER NOT NULL REFERENCES campaigns(id) ON DELETE CASCADE,
    channel_id               INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
    status                   TEXT NOT NULL DEFAULT 'discovered',
    representative_video_id  INTEGER REFERENCES videos(id) ON DELETE SET NULL,
    representative_views     INTEGER,
    discovered_via           TEXT,
    discovered_at            INTEGER NOT NULL,
    PRIMARY KEY (campaign_id, channel_id)
) WITHOUT ROWID;
CREATE INDEX idx_campaign_channels_channel ON campaign_channels (channel_id);
CREATE INDEX idx_campaign_channels_status ON campaign_channels (campaign_id, status);

CREATE TABLE campaign_videos (
    campaign_id     INTEGER NOT NULL REFERENCES campaigns(id) ON DELETE CASCADE,
    video_id        INTEGER NOT NULL REFERENCES videos(id) ON DELETE CASCADE,
    keyword         TEXT,
    matches_filters INTEGER,
    discovered_at   INTEGER NOT NULL,
    PRIMARY KEY (campaign_id, video_id)
) WITHOUT ROWID;
CREATE INDEX idx_campaign_videos_video ON campaign_videos (video_id);

-- status: pending | running | done | failed | skipped
CREATE TABLE crawl_jobs (
    id            INTEGER PRIMARY KEY,
    campaign_id   INTEGER NOT NULL REFERENCES campaigns(id) ON DELETE CASCADE,
    kind          TEXT NOT NULL,
    job_key       TEXT NOT NULL,
    payload       TEXT NOT NULL,
    status        TEXT NOT NULL DEFAULT 'pending',
    priority      INTEGER NOT NULL,
    attempts      INTEGER NOT NULL DEFAULT 0,
    max_attempts  INTEGER NOT NULL,
    next_run_at   INTEGER NOT NULL,
    last_error    TEXT,
    result_count  INTEGER,
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL,
    UNIQUE (campaign_id, job_key)
);
CREATE INDEX idx_crawl_jobs_claim ON crawl_jobs (campaign_id, status, priority, next_run_at, id);

CREATE TABLE crawl_checkpoints (
    campaign_id      INTEGER NOT NULL REFERENCES campaigns(id) ON DELETE CASCADE,
    keyword          TEXT NOT NULL,
    search_kind      TEXT NOT NULL,
    next_page_token  TEXT,
    pages_fetched    INTEGER NOT NULL DEFAULT 0,
    exhausted        INTEGER NOT NULL DEFAULT 0,
    updated_at       INTEGER NOT NULL,
    PRIMARY KEY (campaign_id, keyword, search_kind)
) WITHOUT ROWID;

CREATE TABLE channel_metrics (
    channel_id        INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
    observed_at       INTEGER NOT NULL,
    subscriber_count  INTEGER,
    view_count        INTEGER,
    video_count       INTEGER,
    PRIMARY KEY (channel_id, observed_at)
) WITHOUT ROWID;

CREATE TABLE video_metrics (
    video_id       INTEGER NOT NULL REFERENCES videos(id) ON DELETE CASCADE,
    observed_at    INTEGER NOT NULL,
    view_count     INTEGER,
    like_count     INTEGER,
    comment_count  INTEGER,
    PRIMARY KEY (video_id, observed_at)
) WITHOUT ROWID;

CREATE TABLE watchlists (
    id         INTEGER PRIMARY KEY,
    kind       TEXT NOT NULL CHECK (kind IN ('channel', 'video')),
    entity_id  INTEGER NOT NULL,
    note       TEXT,
    added_at   INTEGER NOT NULL,
    UNIQUE (kind, entity_id)
);

CREATE TABLE provider_logs (
    id           INTEGER PRIMARY KEY,
    campaign_id  INTEGER REFERENCES campaigns(id) ON DELETE SET NULL,
    provider     TEXT NOT NULL,
    operation    TEXT NOT NULL,
    status       TEXT NOT NULL,
    error_code   TEXT,
    message      TEXT,
    quota_cost   INTEGER NOT NULL DEFAULT 0,
    item_count   INTEGER,
    duration_ms  INTEGER NOT NULL,
    created_at   INTEGER NOT NULL
);
CREATE INDEX idx_provider_logs_created ON provider_logs (created_at);

CREATE TABLE application_settings (
    key         TEXT PRIMARY KEY,
    value       TEXT NOT NULL,
    updated_at  INTEGER NOT NULL
);

CREATE TABLE export_history (
    id           INTEGER PRIMARY KEY,
    format       TEXT NOT NULL,
    scope        TEXT NOT NULL,
    path         TEXT NOT NULL,
    row_count    INTEGER NOT NULL DEFAULT 0,
    status       TEXT NOT NULL,
    error        TEXT,
    created_at   INTEGER NOT NULL,
    finished_at  INTEGER
);

-- Full-text search (external content tables kept in sync by triggers).
CREATE VIRTUAL TABLE channels_fts USING fts5(
    title, handle, description,
    content='channels', content_rowid='id',
    tokenize='unicode61 remove_diacritics 2'
);
CREATE TRIGGER channels_ai AFTER INSERT ON channels BEGIN
    INSERT INTO channels_fts(rowid, title, handle, description)
    VALUES (new.id, new.title, new.handle, new.description);
END;
CREATE TRIGGER channels_ad AFTER DELETE ON channels BEGIN
    INSERT INTO channels_fts(channels_fts, rowid, title, handle, description)
    VALUES ('delete', old.id, old.title, old.handle, old.description);
END;
CREATE TRIGGER channels_au AFTER UPDATE OF title, handle, description ON channels
WHEN old.title IS NOT new.title OR old.handle IS NOT new.handle OR old.description IS NOT new.description
BEGIN
    INSERT INTO channels_fts(channels_fts, rowid, title, handle, description)
    VALUES ('delete', old.id, old.title, old.handle, old.description);
    INSERT INTO channels_fts(rowid, title, handle, description)
    VALUES (new.id, new.title, new.handle, new.description);
END;

CREATE VIRTUAL TABLE videos_fts USING fts5(
    title, description,
    content='videos', content_rowid='id',
    tokenize='unicode61 remove_diacritics 2'
);
CREATE TRIGGER videos_ai AFTER INSERT ON videos BEGIN
    INSERT INTO videos_fts(rowid, title, description) VALUES (new.id, new.title, new.description);
END;
CREATE TRIGGER videos_ad AFTER DELETE ON videos BEGIN
    INSERT INTO videos_fts(videos_fts, rowid, title, description)
    VALUES ('delete', old.id, old.title, old.description);
END;
CREATE TRIGGER videos_au AFTER UPDATE OF title, description ON videos
WHEN old.title IS NOT new.title OR old.description IS NOT new.description
BEGIN
    INSERT INTO videos_fts(videos_fts, rowid, title, description)
    VALUES ('delete', old.id, old.title, old.description);
    INSERT INTO videos_fts(rowid, title, description) VALUES (new.id, new.title, new.description);
END;
