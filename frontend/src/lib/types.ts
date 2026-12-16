// Mirrors the serde shapes of the Rust IPC types (snake_case throughout).
// Nullable numbers are `null` when the provider did not report a value — they
// must never be rendered as 0.

export type CampaignState =
  | 'CREATED'
  | 'QUEUED'
  | 'RUNNING'
  | 'PAUSING'
  | 'PAUSED'
  | 'STOPPING'
  | 'STOPPED'
  | 'COMPLETED'
  | 'FAILED'
  | 'QUOTA_EXHAUSTED'

export type ProviderKind = 'yt_dlp' | 'youtube_data_api' | 'mock'
export type DataSource = 'youtube_data_api_v3' | 'yt_dlp' | 'mock' | 'synthetic'
export type SearchKind = 'video' | 'channel'
export type ContentFilter = 'any' | 'long_form' | 'short_form' | 'live'
export type KeywordStrategy = 'manual' | 'niche_dictionary' | 'combinations'

export interface CampaignConfig {
  name: string
  region_code: string | null
  language: string | null
  niche_slug: string | null
  seed_keywords: string[]
  keyword_strategy: KeywordStrategy
  max_keywords: number
  search_kinds: SearchKind[]
  target_channels: number
  min_subscribers: number | null
  max_subscribers: number | null
  min_video_views: number | null
  min_duration_seconds: number | null
  max_duration_seconds: number | null
  published_after: number | null
  published_before: number | null
  content_filter: ContentFilter
  max_runtime_minutes: number | null
  max_pages_per_keyword: number
  uploads_per_channel: number
}

export interface CampaignRow {
  id: number
  uuid: string
  name: string
  provider: string
  state: CampaignState
  config: CampaignConfig
  niche_slug: string | null
  target_channels: number
  discovered_channels: number
  qualified_channels: number
  channels_with_video: number
  discovered_videos: number
  requests_ok: number
  requests_failed: number
  quota_units_used: number
  runtime_secs: number
  last_error: string | null
  finish_reason: string | null
  created_at: number
  updated_at: number
  started_at: number | null
  finished_at: number | null
}

export interface JobCounts {
  pending: number
  running: number
  done: number
  failed: number
  skipped: number
}

export interface QuotaStatus {
  day: string
  used_units: number
  daily_limit: number
  remaining_units: number
  exhausted: boolean
  search?: { used_calls: number; daily_limit: number; exhausted: boolean } | null
}

export interface CampaignProgress {
  campaign_id: number
  state: CampaignState
  provider: string
  target_channels: number
  discovered_channels: number
  qualified_channels: number
  channels_with_video: number
  discovered_videos: number
  completion_pct: number
  requests_ok: number
  requests_failed: number
  quota_units_used: number
  jobs: JobCounts
  elapsed_secs: number
  channels_per_minute: number | null
  active_workers: number
  quota: QuotaStatus
  last_error: string | null
  finish_reason: string | null
}

export interface JobRow {
  id: number
  kind: string
  status: string
  attempts: number
  max_attempts: number
  last_error: string | null
  result_count: number | null
  summary: string
  updated_at: number
}

export interface CheckpointRow {
  keyword: string
  search_kind: string
  pages_fetched: number
  exhausted: boolean
  has_next_page: boolean
  updated_at: number
}

export interface KeywordPreview {
  keyword: string
  source: string
}

export interface ProviderCapabilities {
  id: string
  display_name: string
  real_data: boolean
  max_batch_size: number
  max_page_size: number
  supports_region_filter: boolean
  supports_language_filter: boolean
  supports_channel_search: boolean
  supports_statistics: boolean
  allows_metric_history: boolean
  policy_note: string
}

export interface ProviderInfo {
  kind: ProviderKind
  capabilities: ProviderCapabilities
  quota: QuotaStatus
  has_api_key: boolean
  configured: boolean
}

export interface AppSettings {
  provider: ProviderKind
  extractor_binary_path: string
  max_concurrent_requests: number
  max_pending_jobs: number
  write_queue_capacity: number
  db_batch_size: number
  retry_attempts: number
  request_timeout_secs: number
  max_response_bytes: number
  requests_per_second: number
  daily_quota_units: number
  daily_search_calls: number
  sqlite_cache_mib: number
  read_connections: number
  frontend_cache_rows: number
  max_running_campaigns: number
  refresh_after_days: number
  retention_days: number
  metrics_history_enabled: boolean
  provider_log_retention_days: number
  theme: string
  language: string
  export_include_descriptions: boolean
}

export interface AppInfo {
  version: string
  database_path: string
  default_database_path: string
  schema_version: number
  platform: string
  settings: AppSettings
  provider: ProviderInfo
}

export interface Overview {
  channels: number
  channels_with_details: number
  videos: number
  campaigns: number
  running_campaigns: number
  real_channels: number
  mock_channels: number
  synthetic_channels: number
  watchlist: number
  last_discovery_at: number | null
}

export interface Cursor {
  key: number
  id: number
}

export interface Page<T> {
  rows: T[]
  next_cursor: Cursor | null
}

export interface VideoBrief {
  id: number
  youtube_id: string
  title: string
  thumbnail_url: string | null
  url: string
  view_count: number | null
  like_count: number | null
  comment_count: number | null
  duration_seconds: number | null
  published_at: number | null
  content_type: string
}

export interface ChannelRow {
  id: number
  youtube_id: string
  title: string
  handle: string | null
  avatar_url: string | null
  url: string
  subscriber_count: number | null
  view_count: number | null
  video_count: number | null
  country: string | null
  language: string | null
  published_at: number | null
  first_discovered_at: number
  last_refreshed_at: number | null
  source: DataSource
  flags: number
  pinned: boolean
  hidden: boolean
  in_watchlist: boolean
  niches: string[]
  campaign_status: string | null
  video: VideoBrief | null
}

export interface ChannelBrief {
  id: number
  youtube_id: string
  title: string
  handle: string | null
  avatar_url: string | null
  subscriber_count: number | null
  country: string | null
}

export interface VideoRow {
  id: number
  youtube_id: string
  title: string
  description: string | null
  thumbnail_url: string | null
  url: string
  view_count: number | null
  like_count: number | null
  comment_count: number | null
  duration_seconds: number | null
  published_at: number | null
  first_discovered_at: number
  last_refreshed_at: number | null
  content_type: string
  source: DataSource
  flags: number
  pinned: boolean
  hidden: boolean
  in_watchlist: boolean
  channel: ChannelBrief
  views_per_subscriber: number | null
  engagement_rate: number | null
  us_adult_evidence?: { adult_topic: string; us_context: string }
}

export interface MetricPoint {
  observed_at: number
  a: number | null
  b: number | null
  c: number | null
}

export interface ChannelDetail {
  channel: ChannelRow
  description: string | null
  uploads_playlist_id: string | null
  top_videos: VideoRow[]
  history: MetricPoint[]
  campaigns: [number, string, string][]
}

export type ChannelSort = 'subscribers' | 'views' | 'published' | 'discovered' | 'video_views'
export type VideoSort = 'views' | 'likes' | 'comments' | 'published' | 'discovered'

export interface ChannelQuery {
  search?: string | null
  niche_slug?: string | null
  campaign_id?: number | null
  campaign_status?: string | null
  country?: string | null
  language?: string | null
  min_subscribers?: number | null
  max_subscribers?: number | null
  min_video_views?: number | null
  source?: string | null
  pinned_only?: boolean
  watchlist_only?: boolean
  include_hidden?: boolean
  ids?: number[] | null
  sort?: ChannelSort
  ascending?: boolean
  cursor?: Cursor | null
  limit?: number
}

export interface VideoQuery {
  search?: string | null
  channel_id?: number | null
  campaign_id?: number | null
  niche_slug?: string | null
  min_views?: number | null
  max_views?: number | null
  max_channel_subscribers?: number | null
  content_type?: string | null
  published_after?: number | null
  published_before?: number | null
  min_duration?: number | null
  max_duration?: number | null
  source?: string | null
  us_adult_only?: boolean
  details_only?: boolean
  pinned_only?: boolean
  watchlist_only?: boolean
  include_hidden?: boolean
  ids?: number[] | null
  sort?: VideoSort
  ascending?: boolean
  cursor?: Cursor | null
  limit?: number
}

export interface NicheKeyword {
  keyword: string
  language: string | null
  country: string | null
}

export interface NicheDefinition {
  slug: string
  name: string
  name_vi: string | null
  description: string | null
  icon: string | null
  color: string | null
  parent_slug: string | null
  keywords: NicheKeyword[]
  is_custom: boolean
}

export interface NicheRow {
  id: number
  slug: string
  name: string
  name_vi: string | null
  description: string | null
  icon: string | null
  color: string | null
  parent_slug: string | null
  is_custom: boolean
  keyword_count: number
  channel_count: number
}

export interface NicheStat {
  slug: string
  name: string
  name_vi: string | null
  color: string | null
  channels: number
}

export interface NicheInsight {
  slug: string
  sample_channels: number
  sample_videos: number
  median_video_views: number | null
  median_views_per_subscriber: number | null
  median_engagement_rate: number | null
  small_channel_breakout_rate: number | null
  competition_score: number | null
  opportunity_score: number | null
  uploads_last_30d: number
  uploads_last_90d: number
}

export interface Bucket {
  key: string
  count: number
}

export interface SubscriberBand {
  band: string
  channels: number
}

export interface TimeBucket {
  period: string
  videos: number
  total_views: number | null
}

/** Chart data computed over at most `sample_size` of `population` channels. */
export interface Sampled<T> {
  items: T[]
  sample_size: number
  population: number
}

export type TopMetric = 'views' | 'likes' | 'comments' | 'recent'

export interface ProcessUsage {
  pid: number
  name: string
  memory_bytes: number
  cpu_percent: number
}

export interface ResourceUsage {
  core: ProcessUsage
  children: ProcessUsage[]
  total_memory_bytes: number
  total_cpu_percent: number
  system_memory_bytes: number
  cpu_count: number
  coverage_note: string
}

export interface WriterStats {
  ops: number
  records: number
  commits: number
  failed_ops: number
  busy_ms: number
  queue_len: number
  queue_capacity: number
}

export interface RuntimeSnapshot {
  active_workers: number
  max_workers: number
  running_campaigns: number
  requests_ok: number
  requests_failed: number
  jobs_completed: number
  writer: WriterStats
}

export interface RequestStats {
  ok_last_minute: number
  errors_last_minute: number
  ok_last_hour: number
  errors_last_hour: number
  avg_latency_ms_last_hour: number | null
}

export interface DbFileStats {
  db_bytes: number
  wal_bytes: number
  shm_bytes: number
  page_size: number
  page_count: number
  freelist_count: number
}

export interface SystemSnapshot {
  resources: ResourceUsage | null
  runtime: RuntimeSnapshot
  requests: RequestStats
  database: DbFileStats
  uptime_secs: number
  quota: QuotaStatus
}

export interface ProviderLogRow {
  id: number
  campaign_id: number | null
  provider: string
  operation: string
  status: string
  error_code: string | null
  message: string | null
  quota_cost: number
  item_count: number | null
  duration_ms: number
  created_at: number
}

export interface ExportHistoryRow {
  id: number
  format: string
  scope: string
  path: string
  row_count: number
  status: string
  error: string | null
  created_at: number
  finished_at: number | null
}

export type ExportFormat = 'csv' | 'json' | 'xlsx'
export type ExportScope = { entity: 'channels'; query: ChannelQuery } | { entity: 'videos'; query: VideoQuery }

export interface ExportProgress {
  export_id: number
  rows: number
  status: 'running' | 'done' | 'cancelled' | 'failed'
  path: string
  error: string | null
}

export interface CampaignStateEvent {
  campaign_id: number
  state: CampaignState
  message: string | null
}

export interface ConnectionTest {
  ok: boolean
  code: string | null
  message: string
}

export interface StaleCounts {
  retention_days: number
  channels: number
  videos: number
}

export interface RetentionReport {
  provider_logs_deleted: number
  channel_metrics_deleted: number
  video_metrics_deleted: number
  stale_channels_deleted: number
  stale_videos_deleted: number
}

export interface CmdError {
  kind: string
  message: string
}
