import { useEffect } from 'react'
import { useInfiniteQuery, useMutation, useQuery, useQueryClient, type QueryClient } from '@tanstack/react-query'
import { api, events, IpcError } from './ipc'
import type { CampaignProgress, CampaignRow, ChannelQuery, Cursor, VideoQuery } from './types'
import { useUi } from '@/store/ui'

export const PAGE_SIZE = 200

export const keys = {
  appInfo: ['app-info'] as const,
  overview: ['overview'] as const,
  niches: ['niches'] as const,
  campaigns: ['campaigns'] as const,
  progress: (id: number) => ['progress', id] as const,
  channels: (q: ChannelQuery) => ['channels', q] as const,
  videos: (q: VideoQuery) => ['videos', q] as const,
}

export function useAppInfo() {
  return useQuery({ queryKey: keys.appInfo, queryFn: api.appInfo, staleTime: 30_000 })
}

export function useOverview() {
  return useQuery({ queryKey: keys.overview, queryFn: api.overview, refetchInterval: 10_000 })
}

export function useNiches() {
  return useQuery({ queryKey: keys.niches, queryFn: api.listNiches, staleTime: 60_000 })
}

export function useCampaigns() {
  return useQuery({ queryKey: keys.campaigns, queryFn: api.listCampaigns })
}

export function useProgress(id: number | null) {
  return useQuery({
    queryKey: keys.progress(id ?? 0),
    queryFn: () => api.campaignProgress(id as number),
    enabled: id !== null,
    // Live updates arrive through events; this is a fallback for missed events.
    refetchInterval: 15_000,
  })
}

/**
 * Cursor-paginated rows. The total number of rows kept in memory is capped by
 * `maxRows` (Settings → frontend cache rows); beyond that, users narrow filters
 * or export.
 */
export function useChannelPages(query: ChannelQuery, maxRows: number, enabled = true) {
  return useInfiniteQuery({
    queryKey: keys.channels(query),
    queryFn: ({ pageParam }) => api.queryChannels({ ...query, cursor: pageParam, limit: PAGE_SIZE }),
    initialPageParam: null as Cursor | null,
    getNextPageParam: (last, pages) =>
      pages.length * PAGE_SIZE >= maxRows ? undefined : (last.next_cursor ?? undefined),
    enabled,
  })
}

export function useVideoPages(query: VideoQuery, maxRows: number, enabled = true) {
  return useInfiniteQuery({
    queryKey: keys.videos(query),
    queryFn: ({ pageParam }) => api.queryVideos({ ...query, cursor: pageParam, limit: PAGE_SIZE }),
    initialPageParam: null as Cursor | null,
    getNextPageParam: (last, pages) =>
      pages.length * PAGE_SIZE >= maxRows ? undefined : (last.next_cursor ?? undefined),
    enabled,
  })
}

export function errorMessage(e: unknown): string {
  if (e instanceof IpcError) return e.message
  if (e instanceof Error) return e.message
  return String(e)
}

/** Mutation helper that reports failures as toasts and refreshes campaign data. */
export function useCampaignAction<A>(fn: (arg: A) => Promise<unknown>) {
  const qc = useQueryClient()
  const toast = useUi((s) => s.toast)
  return useMutation({
    mutationFn: fn,
    onError: (e) => toast('error', errorMessage(e)),
    onSettled: () => invalidateCampaigns(qc),
  })
}

export function invalidateCampaigns(qc: QueryClient) {
  qc.invalidateQueries({ queryKey: keys.campaigns })
  qc.invalidateQueries({ queryKey: ['progress'] })
  qc.invalidateQueries({ queryKey: keys.overview })
}

/** Routes engine events into the query cache and UI store. */
export function useEngineEvents() {
  const qc = useQueryClient()
  const upsertExport = useUi((s) => s.upsertExport)
  const toast = useUi((s) => s.toast)
  useEffect(() => {
    const unlisten: Array<Promise<() => void>> = []
    let lastRowsRefresh = 0
    unlisten.push(
      events.onProgress((p: CampaignProgress) => {
        qc.setQueryData(keys.progress(p.campaign_id), p)
        qc.setQueryData<CampaignRow[]>(keys.campaigns, (rows) =>
          rows?.map((r) =>
            r.id === p.campaign_id
              ? {
                  ...r,
                  state: p.state,
                  discovered_channels: p.discovered_channels,
                  qualified_channels: p.qualified_channels,
                  discovered_videos: p.discovered_videos,
                }
              : r,
          ),
        )
        // Refresh visible result tables at most every 3 s while campaigns run.
        const now = Date.now()
        if (now - lastRowsRefresh > 3000) {
          lastRowsRefresh = now
          qc.invalidateQueries({ queryKey: ['channels'] })
          qc.invalidateQueries({ queryKey: ['videos'] })
          qc.invalidateQueries({ queryKey: keys.overview })
        }
      }),
    )
    unlisten.push(
      events.onState((s) => {
        invalidateCampaigns(qc)
        qc.invalidateQueries({ queryKey: ['channels'] })
        qc.invalidateQueries({ queryKey: ['videos'] })
        if (s.state === 'QUOTA_EXHAUSTED' || s.state === 'FAILED') {
          toast('error', s.message ?? s.state)
        }
      }),
    )
    unlisten.push(
      events.onExport((e) => {
        upsertExport(e)
        if (e.status === 'failed') toast('error', e.error ?? 'export failed')
      }),
    )
    return () => {
      unlisten.forEach((p) => p.then((f) => f()).catch(() => undefined))
    }
  }, [qc, upsertExport, toast])
}
