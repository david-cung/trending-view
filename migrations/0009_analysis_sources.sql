-- Keep source-specific niche counts available without repeatedly scanning channel_niches.
INSERT INTO row_counts (name, n)
    SELECT 'niche-source:' || cn.niche_id || ':' || c.source, COUNT(*)
    FROM channel_niches cn JOIN channels c ON c.id = cn.channel_id
    GROUP BY cn.niche_id, c.source;

CREATE TRIGGER niche_source_counts_ai AFTER INSERT ON channel_niches BEGIN
    INSERT INTO row_counts (name, n)
        SELECT 'niche-source:' || new.niche_id || ':' || source, 1 FROM channels WHERE id = new.channel_id
        ON CONFLICT(name) DO UPDATE SET n = n + 1;
END;

CREATE TRIGGER niche_source_counts_ad AFTER DELETE ON channel_niches BEGIN
    UPDATE row_counts SET n = n - 1
        WHERE name = ('niche-source:' || old.niche_id || ':' ||
            (SELECT source FROM channels WHERE id = old.channel_id));
END;

CREATE TRIGGER niche_source_counts_channels_bd BEFORE DELETE ON channels BEGIN
    UPDATE row_counts SET n = n - 1 WHERE name IN (
        SELECT 'niche-source:' || niche_id || ':' || old.source
        FROM channel_niches WHERE channel_id = old.id);
END;

CREATE TRIGGER niche_source_counts_channels_au AFTER UPDATE OF source ON channels
WHEN old.source <> new.source BEGIN
    UPDATE row_counts SET n = n - 1 WHERE name IN (
        SELECT 'niche-source:' || niche_id || ':' || old.source
        FROM channel_niches WHERE channel_id = old.id);
    INSERT INTO row_counts (name, n)
        SELECT 'niche-source:' || niche_id || ':' || new.source, 1
        FROM channel_niches WHERE channel_id = new.id
        ON CONFLICT(name) DO UPDATE SET n = n + 1;
END;

CREATE TRIGGER niche_source_counts_niches_ad AFTER DELETE ON niches BEGIN
    DELETE FROM row_counts WHERE name GLOB 'niche-source:' || old.id || ':*';
END;

CREATE INDEX idx_channels_source_id ON channels(source, id) WHERE source = 'yt_dlp';
CREATE INDEX idx_videos_source_id ON videos(source, id) WHERE source = 'yt_dlp';
CREATE INDEX idx_market_channel_subs ON channels(source, COALESCE(subscriber_count, -1), id) WHERE source = 'yt_dlp';
CREATE INDEX idx_market_channel_views ON channels(source, COALESCE(view_count, -1), id) WHERE source = 'yt_dlp';
CREATE INDEX idx_market_video_views ON videos(source, COALESCE(view_count, -1), id) WHERE source = 'yt_dlp';
CREATE INDEX idx_market_video_likes ON videos(source, COALESCE(like_count, -1), id) WHERE source = 'yt_dlp';
CREATE INDEX idx_market_video_comments ON videos(source, COALESCE(comment_count, -1), id) WHERE source = 'yt_dlp';
CREATE INDEX idx_market_video_published ON videos(source, COALESCE(published_at, -1), id) WHERE source = 'yt_dlp';
CREATE INDEX idx_market_channel_ratio ON channels(source, CAST(top_video_views AS REAL) / subscriber_count)
    WHERE source = 'yt_dlp' AND subscriber_count > 0;

-- Existing public API records keep only the current values in channels/videos.
DELETE FROM channel_metrics
    WHERE channel_id IN (SELECT id FROM channels WHERE source = 'youtube_data_api_v3');
DELETE FROM video_metrics
    WHERE video_id IN (SELECT id FROM videos WHERE source = 'youtube_data_api_v3');

CREATE TRIGGER channel_history_source_au AFTER UPDATE OF source ON channels
WHEN old.source <> new.source BEGIN
    DELETE FROM channel_metrics WHERE channel_id = new.id;
END;

CREATE TRIGGER video_history_source_au AFTER UPDATE OF source ON videos
WHEN old.source <> new.source BEGIN
    DELETE FROM video_metrics WHERE video_id = new.id;
END;

CREATE TRIGGER channel_top_video_ad AFTER DELETE ON videos
WHEN (SELECT top_video_id FROM channels WHERE id = old.channel_id) = old.id BEGIN
    UPDATE channels SET (top_video_id, top_video_views) = (
        SELECT v.id, v.view_count FROM videos v
        WHERE v.channel_id = old.channel_id AND v.view_count IS NOT NULL
        ORDER BY COALESCE(v.view_count, -1) DESC, v.id DESC LIMIT 1
    ) WHERE id = old.channel_id;
END;
