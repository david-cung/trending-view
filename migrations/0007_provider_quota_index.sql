-- quota_used_today filters by provider and created_at. The created_at-only
-- index forced a scan of every recent log row and filtered in the engine;
-- a composite index makes provider switches and startup reload O(today's rows).
CREATE INDEX idx_provider_logs_provider_day
    ON provider_logs (provider, created_at);
