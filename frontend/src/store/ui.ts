import { create } from 'zustand'

export type Screen =
  | 'dashboard'
  | 'niches'
  | 'channels'
  | 'videos'
  | 'campaigns'
  | 'market'
  | 'watchlist'
  | 'system'
  | 'settings'

export interface Toast {
  id: number
  kind: 'info' | 'success' | 'error'
  message: string
}

export interface ExportJob {
  export_id: number
  path: string
  rows: number
  status: 'running' | 'done' | 'cancelled' | 'failed'
  error: string | null
}

interface UiState {
  screen: Screen
  lang: 'en' | 'vi'
  /** Niche selected in the left sidebar (null = all niches). */
  niche: string | null
  /** Campaign shown on the dashboard. */
  campaignId: number | null
  /** Channel shown in the detail drawer. */
  detailChannelId: number | null
  toasts: Toast[]
  exports: Record<number, ExportJob>
  setScreen: (s: Screen) => void
  setLang: (l: 'en' | 'vi') => void
  setNiche: (n: string | null) => void
  setCampaignId: (id: number | null) => void
  openChannel: (id: number | null) => void
  toast: (kind: Toast['kind'], message: string) => void
  dismissToast: (id: number) => void
  upsertExport: (e: ExportJob) => void
  dismissExport: (id: number) => void
}

let toastSeq = 0

export const useUi = create<UiState>((set) => ({
  screen: 'dashboard',
  lang: 'en',
  niche: null,
  campaignId: null,
  detailChannelId: null,
  toasts: [],
  exports: {},
  setScreen: (screen) => set({ screen }),
  setLang: (lang) => set({ lang }),
  setNiche: (niche) => set({ niche }),
  setCampaignId: (campaignId) => set({ campaignId }),
  openChannel: (detailChannelId) => set({ detailChannelId }),
  toast: (kind, message) => {
    const id = ++toastSeq
    set((s) => ({ toasts: [...s.toasts.slice(-4), { id, kind, message }] }))
    setTimeout(() => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })), kind === 'error' ? 8000 : 4000)
  },
  dismissToast: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),
  upsertExport: (e) => set((s) => ({ exports: { ...s.exports, [e.export_id]: e } })),
  dismissExport: (id) =>
    set((s) => {
      const next = { ...s.exports }
      delete next[id]
      return { exports: next }
    }),
}))
