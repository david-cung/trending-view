-- Backfill progress counts for existing campaigns and update them with each job write.
CREATE TABLE campaign_job_counts (
    campaign_id INTEGER NOT NULL REFERENCES campaigns(id) ON DELETE CASCADE,
    status      TEXT NOT NULL,
    job_count   INTEGER NOT NULL CHECK (job_count >= 0),
    PRIMARY KEY (campaign_id, status)
) WITHOUT ROWID;

INSERT INTO campaign_job_counts (campaign_id, status, job_count)
SELECT campaign_id, status, COUNT(*) FROM crawl_jobs GROUP BY campaign_id, status;

CREATE TRIGGER campaign_job_counts_insert AFTER INSERT ON crawl_jobs
BEGIN
    INSERT INTO campaign_job_counts (campaign_id, status, job_count)
    VALUES (NEW.campaign_id, NEW.status, 1)
    ON CONFLICT (campaign_id, status) DO UPDATE SET job_count = job_count + 1;
END;

CREATE TRIGGER campaign_job_counts_delete AFTER DELETE ON crawl_jobs
BEGIN
    UPDATE campaign_job_counts SET job_count = job_count - 1
    WHERE campaign_id = OLD.campaign_id AND status = OLD.status;
END;

CREATE TRIGGER campaign_job_counts_update AFTER UPDATE OF campaign_id, status ON crawl_jobs
WHEN OLD.campaign_id <> NEW.campaign_id OR OLD.status <> NEW.status
BEGIN
    UPDATE campaign_job_counts SET job_count = job_count - 1
    WHERE campaign_id = OLD.campaign_id AND status = OLD.status;
    INSERT INTO campaign_job_counts (campaign_id, status, job_count)
    VALUES (NEW.campaign_id, NEW.status, 1)
    ON CONFLICT (campaign_id, status) DO UPDATE SET job_count = job_count + 1;
END;

CREATE INDEX idx_crawl_jobs_recent
    ON crawl_jobs (campaign_id, updated_at DESC, id DESC);
CREATE INDEX idx_crawl_jobs_status_recent
    ON crawl_jobs (campaign_id, status, updated_at DESC, id DESC);
