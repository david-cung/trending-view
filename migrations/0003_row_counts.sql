-- Exact row counters for the dashboard overview, maintained by triggers so the
-- overview stays O(1) instead of scanning channels/videos on every refresh.
-- Keys: 'videos', 'channels_with_details', 'channels:<source>'.
CREATE TABLE row_counts (
    name TEXT PRIMARY KEY,
    n    INTEGER NOT NULL
) WITHOUT ROWID;

INSERT INTO row_counts (name, n) SELECT 'videos', COUNT(*) FROM videos;
INSERT INTO row_counts (name, n)
    SELECT 'channels_with_details', COUNT(*) FROM channels WHERE last_refreshed_at IS NOT NULL;
INSERT INTO row_counts (name, n)
    SELECT 'channels:' || source, COUNT(*) FROM channels GROUP BY source;

CREATE TRIGGER row_counts_channels_ai AFTER INSERT ON channels BEGIN
    INSERT INTO row_counts (name, n) VALUES ('channels:' || new.source, 1)
        ON CONFLICT(name) DO UPDATE SET n = n + 1;
    UPDATE row_counts SET n = n + 1
        WHERE name = 'channels_with_details' AND new.last_refreshed_at IS NOT NULL;
END;

CREATE TRIGGER row_counts_channels_ad AFTER DELETE ON channels BEGIN
    UPDATE row_counts SET n = n - 1 WHERE name = 'channels:' || old.source;
    UPDATE row_counts SET n = n - 1
        WHERE name = 'channels_with_details' AND old.last_refreshed_at IS NOT NULL;
END;

CREATE TRIGGER row_counts_channels_au AFTER UPDATE OF source, last_refreshed_at ON channels BEGIN
    UPDATE row_counts SET n = n - 1 WHERE name = 'channels:' || old.source;
    INSERT INTO row_counts (name, n) VALUES ('channels:' || new.source, 1)
        ON CONFLICT(name) DO UPDATE SET n = n + 1;
    UPDATE row_counts
        SET n = n + (new.last_refreshed_at IS NOT NULL) - (old.last_refreshed_at IS NOT NULL)
        WHERE name = 'channels_with_details';
END;

CREATE TRIGGER row_counts_videos_ai AFTER INSERT ON videos BEGIN
    UPDATE row_counts SET n = n + 1 WHERE name = 'videos';
END;

CREATE TRIGGER row_counts_videos_ad AFTER DELETE ON videos BEGIN
    UPDATE row_counts SET n = n - 1 WHERE name = 'videos';
END;
