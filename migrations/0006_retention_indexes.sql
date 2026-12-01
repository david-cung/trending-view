-- Retention only concerns YouTube API rows. Without an index the stale-data
-- count on the Settings screen scanned every channel and video (38 s on the
-- 10M-row benchmark database). Partial indexes keep mock and synthetic rows out,
-- so they cost nothing on demo or benchmark data.
CREATE INDEX idx_channels_source_freshness
    ON channels (COALESCE(last_refreshed_at, first_discovered_at))
    WHERE source = 'youtube_data_api_v3';
CREATE INDEX idx_videos_source_freshness
    ON videos (COALESCE(last_refreshed_at, first_discovered_at))
    WHERE source = 'youtube_data_api_v3';

-- "Errors only" provider log view: errors are rare, so walking the whole log
-- backwards to find the newest ones degraded with log size.
CREATE INDEX idx_provider_logs_errors ON provider_logs (id) WHERE status = 'error';
