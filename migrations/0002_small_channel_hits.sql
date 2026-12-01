-- Ranks channels by how far their most-viewed known video outperforms their
-- subscriber base. The expression must match analytics::small_channel_hits
-- exactly for SQLite to use the index. Division by zero or NULL yields NULL,
-- which sorts last in descending order.
CREATE INDEX idx_channels_top_ratio ON channels ((CAST(top_video_views AS REAL) / subscriber_count));
