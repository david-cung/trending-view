-- Exact channel count per niche ('niche:<id>' in row_counts), so the niche
-- sidebar and market overview do not scan channel_niches.
INSERT INTO row_counts (name, n)
    SELECT 'niche:' || niche_id, COUNT(*) FROM channel_niches GROUP BY niche_id;

CREATE TRIGGER row_counts_channel_niches_ai AFTER INSERT ON channel_niches BEGIN
    INSERT INTO row_counts (name, n) VALUES ('niche:' || new.niche_id, 1)
        ON CONFLICT(name) DO UPDATE SET n = n + 1;
END;

CREATE TRIGGER row_counts_channel_niches_ad AFTER DELETE ON channel_niches BEGIN
    UPDATE row_counts SET n = n - 1 WHERE name = 'niche:' || old.niche_id;
END;

CREATE TRIGGER row_counts_niches_ad AFTER DELETE ON niches BEGIN
    DELETE FROM row_counts WHERE name = 'niche:' || old.id;
END;
