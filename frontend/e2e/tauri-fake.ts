import type { Page } from '@playwright/test'

/**
 * Installs a fake `__TAURI_INTERNALS__` so the real UI can be exercised in a
 * browser. Every record it returns is labelled `[MOCK]` with `source: "mock"`;
 * it is a test double for the Rust backend, not application data.
 */
export async function installTauriFake(page: Page, configured = true) {
  await page.addInitScript((configured) => {
    type Handler = (payload: unknown) => void
    const callbacks = new Map<number, Handler>()
    const listeners = new Map<string, number[]>()
    let nextId = 1
    const calls: { cmd: string; args: unknown }[] = []
    const now = Math.floor(Date.now() / 1000)

    const settings = {
      provider: configured ? 'mock' : 'yt_dlp',
      extractor_binary_path: '',
      max_concurrent_requests: 4,
      max_pending_jobs: 1000,
      write_queue_capacity: 1000,
      db_batch_size: 250,
      retry_attempts: 3,
      request_timeout_secs: 20,
      max_response_bytes: 8388608,
      requests_per_second: 5,
      daily_quota_units: 10000,
      daily_search_calls: 100,
      sqlite_cache_mib: 16,
      read_connections: 3,
      frontend_cache_rows: 2000,
      max_running_campaigns: 2,
      refresh_after_days: 7,
      retention_days: 30,
      metrics_history_enabled: true,
      provider_log_retention_days: 14,
      theme: 'dark',
      language: 'en',
      export_include_descriptions: false,
    }
    const quota = { day: '2026-11-30', used_units: 0, daily_limit: 10000, remaining_units: 10000, exhausted: false }
    const provider = {
      kind: settings.provider,
      configured,
      has_api_key: false,
      quota,
      capabilities: {
        id: 'mock',
        display_name: 'Mock provider (demo data)',
        real_data: false,
        max_batch_size: 50,
        max_page_size: 50,
        supports_region_filter: configured,
        supports_language_filter: configured,
        supports_channel_search: true,
        supports_statistics: true,
        allows_metric_history: true,
        policy_note: 'Deterministic generated data',
      },
    }
    const niches = [
      { id: 1, slug: 'gaming', name: 'Gaming', name_vi: 'Trò chơi', description: null, icon: 'gamepad-2', color: '#ef4444', parent_slug: null, is_custom: false, keyword_count: 8, channel_count: 2 },
      { id: 2, slug: 'pokemon', name: 'Pokémon', name_vi: 'Pokémon', description: null, icon: 'circle-dot', color: '#facc15', parent_slug: 'gaming', is_custom: false, keyword_count: 6, channel_count: 0 },
      { id: 3, slug: 'history', name: 'History', name_vi: 'Lịch sử', description: null, icon: 'landmark', color: '#a16207', parent_slug: null, is_custom: false, keyword_count: 7, channel_count: 0 },
    ]
    const channel = (id: number, subs: number | null) => ({
      id,
      youtube_id: `UCmock${String(id).padStart(18, '0')}`,
      title: `[MOCK] Gaming channel ${id}`,
      handle: `@mockgaming${id}`,
      avatar_url: null,
      url: `https://www.youtube.com/channel/UCmock${String(id).padStart(18, '0')}`,
      subscriber_count: subs,
      view_count: subs === null ? null : subs * 40,
      video_count: 120,
      country: id % 2 ? 'US' : null,
      language: 'en',
      published_at: now - 86400 * 900,
      first_discovered_at: now - 60,
      last_refreshed_at: now - 60,
      source: 'mock',
      flags: 1,
      pinned: false,
      hidden: false,
      in_watchlist: false,
      niches: ['gaming'],
      campaign_status: 'qualified',
      video: {
        id: id * 10,
        youtube_id: `mockvid${String(id).padStart(4, '0')}`,
        title: `[MOCK] Top video ${id}`,
        thumbnail_url: null,
        url: `https://www.youtube.com/watch?v=mockvid${String(id).padStart(4, '0')}`,
        view_count: 250000 + id,
        like_count: 1000,
        comment_count: 100,
        duration_seconds: 640,
        published_at: now - 86400 * 3,
        content_type: 'video',
      },
    })
    const channels = Array.from({ length: 300 }, (_, i) => channel(i + 1, i === 1 ? null : 100000 - i * 100))
    const campaigns: Record<string, unknown>[] = []
    const emit = (event: string, payload: unknown) => {
      for (const id of listeners.get(event) ?? []) callbacks.get(id)?.({ event, id, payload })
    }
    const progress = (id: number, state: string, qualified: number) => ({
      campaign_id: id,
      state,
      provider: 'mock',
      target_channels: 100,
      discovered_channels: qualified + 5,
      qualified_channels: qualified,
      channels_with_video: qualified,
      discovered_videos: qualified * 4,
      completion_pct: qualified,
      requests_ok: qualified * 2,
      requests_failed: 0,
      quota_units_used: qualified * 3,
      jobs: { pending: 4, running: 2, done: qualified, failed: 0, skipped: 0 },
      elapsed_secs: 12,
      channels_per_minute: 30,
      active_workers: 2,
      quota,
      last_error: null,
      finish_reason: null,
    })

    const handlers: Record<string, (args: Record<string, unknown>) => unknown> = {
      app_info: () => ({ version: '0.1.0', database_path: '/tmp/fake.db', default_database_path: '/tmp/fake.db', schema_version: 1, platform: 'macos', settings, provider }),
      dashboard_overview: () => ({ channels: channels.length, channels_with_details: channels.length, videos: 1200, campaigns: campaigns.length, running_campaigns: 0, real_channels: 0, mock_channels: channels.length, synthetic_channels: 0, watchlist: 0, last_discovery_at: now }),
      list_niches: () => niches,
      list_campaigns: () => campaigns,
      preview_keywords: () => [
        { keyword: 'gaming highlights', source: 'niche' },
        { keyword: 'speedrun', source: 'niche' },
      ],
      create_campaign: (a) => {
        const cfg = a.config as Record<string, unknown>
        const row = { id: campaigns.length + 1, uuid: 'u', name: cfg.name, provider: 'mock', state: 'CREATED', config: cfg, niche_slug: cfg.niche_slug, target_channels: cfg.target_channels, discovered_channels: 0, qualified_channels: 0, channels_with_video: 0, discovered_videos: 0, requests_ok: 0, requests_failed: 0, quota_units_used: 0, runtime_secs: 0, last_error: null, finish_reason: null, created_at: now, updated_at: now, started_at: null, finished_at: null }
        campaigns.unshift(row)
        return row
      },
      start_campaign: (a) => {
        const id = a.id as number
        const c = campaigns.find((x) => x.id === id)
        if (c) c.state = 'RUNNING'
        setTimeout(() => emit('campaign-progress', progress(id, 'RUNNING', 42)), 50)
        return null
      },
      pause_campaign: (a) => {
        const c = campaigns.find((x) => x.id === a.id)
        if (c) c.state = 'PAUSED'
        emit('campaign-state', { campaign_id: a.id, state: 'PAUSED', message: null })
        return null
      },
      campaign_progress: (a) => {
        const c = campaigns.find((x) => x.id === a.id)
        return progress(a.id as number, (c?.state as string) ?? 'CREATED', c?.state === 'CREATED' ? 0 : 42)
      },
      query_channels: (a) => {
        const q = a.query as { cursor: { id: number } | null; limit: number; search: string | null }
        const filtered = q.search ? channels.filter((c) => c.title.toLowerCase().includes(q.search!.toLowerCase())) : channels
        const start = q.cursor ? filtered.findIndex((c) => c.id === q.cursor!.id) + 1 : 0
        const rows = filtered.slice(start, start + q.limit)
        const last = rows.at(-1)
        return { rows, next_cursor: last && start + q.limit < filtered.length ? { key: 0, id: last.id } : null }
      },
      query_videos: () => ({ rows: [], next_cursor: null }),
      set_watchlist: (a) => {
        const c = channels.find((x) => x.id === a.id)
        if (c) c.in_watchlist = a.watched as boolean
        return null
      },
      open_external: () => null,
      start_export: () => ({ export_id: 1, path: '/tmp/channels.csv' }),
      export_history: () => [],
      save_settings: (a) => Object.assign(settings, a.settings),
      purge_demo_data: () => ({ channels_deleted: 0, videos_deleted: 0 }),
      stale_data_counts: () => ({ retention_days: 30, channels: 0, videos: 0 }),
      niche_distribution: () => [],
      country_distribution: () => ({ items: [{ key: 'VN', count: 3 }], sample_size: 50000, population: 120000 }),
      language_distribution: () => ({ items: [], sample_size: 0, population: 0 }),
      subscriber_bands: () => ({ items: [], sample_size: 0, population: 0 }),
      publication_frequency: () => ({ items: [], sample_size: 0, population: 0 }),
      top_videos: () => [],
      top_channels: () => [],
      small_channel_hits: () => [],
      'plugin:event|listen': (a) => {
        const list = listeners.get(a.event as string) ?? []
        list.push(a.handler as number)
        listeners.set(a.event as string, list)
        return a.handler
      },
      'plugin:event|unlisten': () => null,
    }

    const w = window as unknown as Record<string, unknown>
    w.__TAURI_INTERNALS__ = {
      invoke: async (cmd: string, args: Record<string, unknown> = {}) => {
        calls.push({ cmd, args })
        const h = handlers[cmd]
        if (!h) throw { kind: 'internal', message: `fake backend: unhandled command ${cmd}` }
        return h(args)
      },
      transformCallback: (cb: Handler) => {
        const id = nextId++
        callbacks.set(id, cb)
        return id
      },
      unregisterCallback: (id: number) => callbacks.delete(id),
      convertFileSrc: (p: string) => p,
      metadata: { currentWindow: { label: 'main' }, currentWebview: { windowLabel: 'main', label: 'main' } },
    }
    w.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => undefined }
    w.__fakeCalls = calls
    w.__fakeEmit = emit
  }, configured)
}

export async function fakeCalls(page: Page): Promise<{ cmd: string; args: Record<string, unknown> }[]> {
  return page.evaluate(() => (window as unknown as { __fakeCalls: { cmd: string; args: Record<string, unknown> }[] }).__fakeCalls)
}
