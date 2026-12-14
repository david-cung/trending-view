import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import type * as T from './types'

export class IpcError extends Error {
  kind: string
  constructor(kind: string, message: string) {
    super(message)
    this.kind = kind
  }
}

/** True when running inside the Tauri desktop runtime. */
export function hasDesktopRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
}

async function call<R>(cmd: string, args?: Record<string, unknown>): Promise<R> {
  try {
    return await invoke<R>(cmd, args)
  } catch (e) {
    if (e && typeof e === 'object' && 'message' in e) {
      const err = e as T.CmdError
      throw new IpcError(err.kind ?? 'internal', String(err.message))
    }
    throw new IpcError('internal', String(e))
  }
}

export const api = {
  appInfo: () => call<T.AppInfo>('app_info'),
  overview: () => call<T.Overview>('dashboard_overview'),
  getSettings: () => call<T.AppSettings>('get_settings'),
  saveSettings: (settings: T.AppSettings) => call<T.AppSettings>('save_settings', { settings }),
  providerInfo: () => call<T.ProviderInfo>('provider_info'),
  setApiKey: (api_key: string) => call<T.ProviderInfo>('set_api_key', { api_key }),
  deleteApiKey: () => call<T.ProviderInfo>('delete_api_key'),
  testConnection: () => call<T.ConnectionTest>('test_provider_connection'),
  openExternal: (url: string) => call<void>('open_external', { url }),
  systemSnapshot: () => call<T.SystemSnapshot>('system_snapshot'),
  providerLogs: (errors_only: boolean, limit: number) =>
    call<T.ProviderLogRow[]>('provider_logs', { errors_only, limit }),
  staleCounts: () => call<T.StaleCounts>('stale_data_counts'),
  purgeStale: () => call<T.RetentionReport>('purge_stale_data'),
  purgeDemo: (include_synthetic: boolean) => call<{ channels_deleted: number; videos_deleted: number }>('purge_demo_data', { include_synthetic }),
  checkpoint: () => call<void>('checkpoint_database'),
  chooseDatabaseLocation: () => call<string | null>('choose_database_location'),
  resetDatabaseLocation: () => call<string>('reset_database_location'),

  listCampaigns: () => call<T.CampaignRow[]>('list_campaigns'),
  getCampaign: (id: number) => call<T.CampaignRow>('get_campaign', { id }),
  createCampaign: (config: T.CampaignConfig) => call<T.CampaignRow>('create_campaign', { config }),
  previewKeywords: (config: T.CampaignConfig) => call<T.KeywordPreview[]>('preview_keywords', { config }),
  startCampaign: (id: number) => call<void>('start_campaign', { id }),
  pauseCampaign: (id: number) => call<void>('pause_campaign', { id }),
  stopCampaign: (id: number) => call<void>('stop_campaign', { id }),
  retryFailedJobs: (id: number) => call<number>('retry_failed_jobs', { id }),
  duplicateCampaign: (id: number) => call<T.CampaignRow>('duplicate_campaign', { id }),
  deleteCampaign: (id: number) => call<void>('delete_campaign', { id }),
  campaignProgress: (id: number) => call<T.CampaignProgress>('campaign_progress', { id }),
  campaignJobs: (id: number, status: string | null, limit: number) =>
    call<T.JobRow[]>('campaign_jobs', { id, status, limit }),
  campaignKeywords: (id: number) =>
    call<{ keywords: T.KeywordPreview[]; checkpoints: T.CheckpointRow[] }>('campaign_keywords', { id }),

  queryChannels: (query: T.ChannelQuery) => call<T.Page<T.ChannelRow>>('query_channels', { query }),
  queryVideos: (query: T.VideoQuery) => call<T.Page<T.VideoRow>>('query_videos', { query }),
  channelDetail: (id: number) => call<T.ChannelDetail>('channel_detail', { id }),
  videoHistory: (id: number) => call<T.MetricPoint[]>('video_history', { id }),
  setFlag: (kind: 'channel' | 'video', id: number, flag: 'pinned' | 'hidden', value: boolean) =>
    call<void>('set_flag', { kind, id, flag, value }),
  setWatchlist: (kind: 'channel' | 'video', id: number, watched: boolean, note?: string | null) =>
    call<void>('set_watchlist', { kind, id, watched, note: note ?? null }),

  listNiches: () => call<T.NicheRow[]>('list_niches'),
  getNiche: (slug: string) => call<T.NicheDefinition>('get_niche', { slug }),
  saveNiche: (niche: T.NicheDefinition) => call<number>('save_niche', { niche }),
  deleteNiche: (slug: string) => call<void>('delete_niche', { slug }),
  exportNiches: () => call<string | null>('export_niches'),
  importNiches: () => call<{ imported: number; path: string } | null>('import_niches'),

  nicheDistribution: () => call<T.NicheStat[]>('niche_distribution'),
  nicheInsight: (slug: string) => call<T.NicheInsight>('niche_insight', { slug }),
  countryDistribution: (niche: string | null, limit: number) =>
    call<T.Sampled<T.Bucket>>('country_distribution', { niche, limit }),
  languageDistribution: (niche: string | null, limit: number) =>
    call<T.Sampled<T.Bucket>>('language_distribution', { niche, limit }),
  subscriberBands: (niche: string | null) => call<T.Sampled<T.SubscriberBand>>('subscriber_bands', { niche }),
  topVideos: (metric: T.TopMetric, niche: string | null, campaign_id: number | null, limit: number) =>
    call<T.VideoRow[]>('top_videos', { metric, niche, campaign_id, limit }),
  topChannels: (by_views: boolean, niche: string | null, limit: number) =>
    call<T.ChannelRow[]>('top_channels', { by_views, niche, limit }),
  smallChannelHits: (max_subscribers: number, min_views: number, niche: string | null, limit: number) =>
    call<T.VideoRow[]>('small_channel_hits', { max_subscribers, min_views, niche, limit }),
  publicationFrequency: (niche: string | null, channel_id: number | null, weeks: number) =>
    call<T.Sampled<T.TimeBucket>>('publication_frequency', { niche, channel_id, weeks }),

  startExport: (scope: T.ExportScope, format: T.ExportFormat) =>
    call<{ export_id: number; path: string } | null>('start_export', { scope, format, options: null }),
  cancelExport: (export_id: number) => call<boolean>('cancel_export', { export_id }),
  exportHistory: () => call<T.ExportHistoryRow[]>('export_history'),
}

export const events = {
  onProgress: (cb: (p: T.CampaignProgress) => void): Promise<UnlistenFn> =>
    listen<T.CampaignProgress>('campaign-progress', (e) => cb(e.payload)),
  onState: (cb: (s: T.CampaignStateEvent) => void): Promise<UnlistenFn> =>
    listen<T.CampaignStateEvent>('campaign-state', (e) => cb(e.payload)),
  onExport: (cb: (p: T.ExportProgress) => void): Promise<UnlistenFn> =>
    listen<T.ExportProgress>('export-progress', (e) => cb(e.payload)),
}
