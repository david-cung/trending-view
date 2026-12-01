-- Partial freshness indexes for yt-dlp rows (retention / purge).
CREATE INDEX IF NOT EXISTS idx_channels_ytdlp_freshness
  ON channels (COALESCE(last_refreshed_at, first_discovered_at))
  WHERE source = 'yt_dlp';

CREATE INDEX IF NOT EXISTS idx_videos_ytdlp_freshness
  ON videos (COALESCE(last_refreshed_at, first_discovered_at))
  WHERE source = 'yt_dlp';
