import { useState, type ReactNode } from 'react'
import {
  Activity,
  Bookmark,
  ChartLine,
  CirclePlay,
  Layers,
  LayoutDashboard,
  Rocket,
  Search,
  Settings,
  Users,
  X,
  CircleCheck,
  TriangleExclamationPoint,
  Info,
  Loader,
} from 'lucide-react'
import type { LucideIcon } from 'lucide-react'
import { useAppInfo, useNiches } from '@/lib/queries'
import { useT, nicheName, type MessageKey } from '@/lib/i18n'
import { useUi, type Screen } from '@/store/ui'
import { cn, compact, integer } from '@/lib/format'
import { nicheIcon } from './icons'
import { api } from '@/lib/ipc'
import { Button, Input, Progress } from './ui'

const NAV: { id: Screen; icon: LucideIcon; label: MessageKey }[] = [
  { id: 'dashboard', icon: LayoutDashboard, label: 'nav.dashboard' },
  { id: 'niches', icon: Layers, label: 'nav.niches' },
  { id: 'channels', icon: Users, label: 'nav.channels' },
  { id: 'videos', icon: CirclePlay, label: 'nav.videos' },
  { id: 'campaigns', icon: Rocket, label: 'nav.campaigns' },
  { id: 'market', icon: ChartLine, label: 'nav.market' },
  { id: 'watchlist', icon: Bookmark, label: 'nav.watchlist' },
  { id: 'system', icon: Activity, label: 'nav.system' },
  { id: 'settings', icon: Settings, label: 'nav.settings' },
]

export function TopBar() {
  const { t } = useT()
  const screen = useUi((s) => s.screen)
  const setScreen = useUi((s) => s.setScreen)
  return (
    <header className="flex h-11 shrink-0 items-center gap-3 border-b border-[#1e2a3d] bg-[#070b14] px-3">
      <div className="flex items-center gap-2 pr-2">
        <div className="flex h-6 w-6 items-center justify-center rounded bg-red-600">
          <CirclePlay className="h-3.5 w-3.5 text-white" />
        </div>
        <span className="text-[13px] font-bold tracking-tight text-slate-100">
          YT <span className="text-red-500">Intelligence</span>
        </span>
      </div>
      <nav className="flex min-w-0 flex-1 items-center gap-0.5 overflow-x-auto" aria-label="Main">
        {NAV.map((n) => (
          <button
            key={n.id}
            onClick={() => setScreen(n.id)}
            aria-current={screen === n.id ? 'page' : undefined}
            className={cn(
              'flex h-7 shrink-0 items-center gap-1.5 rounded px-2 text-[12px] font-medium transition-colors',
              screen === n.id ? 'bg-[#1a2436] text-slate-50' : 'text-slate-400 hover:bg-[#121a2a] hover:text-slate-200',
            )}
          >
            <n.icon className="h-3.5 w-3.5" />
            {t(n.label)}
          </button>
        ))}
      </nav>
      <ProviderStatus />
    </header>
  )
}

export function ProviderStatus() {
  const { t } = useT()
  const info = useAppInfo()
  const setScreen = useUi((s) => s.setScreen)
  const p = info.data?.provider
  if (!p) return null
  const mock = p.kind === 'mock'
  const tone = mock
    ? 'text-amber-300 border-amber-500/35 bg-amber-500/10'
    : p.configured
      ? 'text-emerald-300 border-emerald-500/35 bg-emerald-500/10'
      : 'text-rose-300 border-rose-500/35 bg-rose-500/10'
  const label = mock ? t('provider.mock') : p.configured ? t('provider.live') : t('provider.notConfigured')
  return (
    <button
      onClick={() => setScreen('settings')}
      title={mock ? t('provider.mockHint') : p.capabilities.policy_note}
      className={cn('flex shrink-0 items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-[11px] font-medium', tone)}
      data-testid="provider-status"
    >
      <span className={cn('h-1.5 w-1.5 rounded-full', mock ? 'bg-amber-400' : p.configured ? 'bg-emerald-400' : 'bg-rose-400')} />
      {label}
      {!mock && (
        <span className="text-slate-400">
          · {integer(p.quota.used_units)}/{integer(p.quota.daily_limit)}
        </span>
      )}
    </button>
  )
}

export function NicheSidebar() {
  const { t, lang } = useT()
  const niches = useNiches()
  const niche = useUi((s) => s.niche)
  const setNiche = useUi((s) => s.setNiche)
  const [filter, setFilter] = useState('')
  const q = filter.trim().toLowerCase()
  const roots = (niches.data ?? []).filter((n) => !n.parent_slug)
  const children = (slug: string) => (niches.data ?? []).filter((n) => n.parent_slug === slug)
  const total = (niches.data ?? []).reduce((a, n) => a + n.channel_count, 0)
  const match = (label: string, slug: string) => !q || label.toLowerCase().includes(q) || slug.includes(q)

  const item = (slug: string | null, label: string, icon: string | null, color: string | null, count: number, depth = 0) => {
    const Icon = slug ? nicheIcon(icon) : Layers
    const active = niche === slug
    const accent = color ?? '#38bdf8'
    return (
      <button
        key={slug ?? 'all'}
        onClick={() => setNiche(slug)}
        className={cn(
          'group flex w-full items-center gap-2 rounded py-1 pr-1.5 text-left text-[12px] transition-colors',
          active ? 'bg-sky-500/15 text-sky-100 ring-1 ring-inset ring-sky-500/40' : 'text-slate-300 hover:bg-[#152033]',
        )}
        style={{ paddingLeft: 6 + depth * 12 }}
      >
        <span
          className="flex h-5 w-5 shrink-0 items-center justify-center rounded-[4px]"
          style={{ background: active ? 'rgba(56,189,248,0.25)' : `${accent}22` }}
        >
          <Icon className="h-3 w-3" style={{ color: active ? '#7dd3fc' : accent }} />
        </span>
        <span className="min-w-0 flex-1 truncate font-medium">{label}</span>
        {count > 0 && (
          <span className={cn('tabular-nums text-[10px]', active ? 'text-sky-300/80' : 'text-slate-500')}>{compact(count)}</span>
        )}
      </button>
    )
  }

  const render = (slug: string, depth: number): ReactNode[] => {
    const n = (niches.data ?? []).find((x) => x.slug === slug)
    if (!n) return []
    const label = nicheName(lang, n)
    const kids = children(n.slug).flatMap((c) => render(c.slug, depth + 1))
    if (!match(label, n.slug) && kids.length === 0) return []
    return [item(n.slug, label, n.icon, n.color, n.channel_count, depth), ...kids]
  }

  return (
    <aside className="flex w-52 shrink-0 flex-col border-r border-[#1e2a3d] bg-[#0a101c]" data-testid="niche-sidebar">
      <div className="space-y-2 px-2.5 pb-2 pt-3">
        <div className="px-0.5 text-[10px] font-bold uppercase tracking-[0.14em] text-slate-500">{t('sidebar.niches')}</div>
        <div className="relative">
          <Search className="pointer-events-none absolute left-2 top-1.5 h-3.5 w-3.5 text-slate-500" />
          <Input
            className="h-7 pl-7 text-[12px]"
            placeholder={t('sidebar.search')}
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            aria-label={t('sidebar.search')}
          />
        </div>
      </div>
      <div className="min-h-0 flex-1 space-y-px overflow-y-auto px-1.5 pb-3">
        {item(null, t('sidebar.allNiches'), null, null, total)}
        {roots.flatMap((r) => render(r.slug, 0))}
      </div>
    </aside>
  )
}

export function Toasts() {
  const toasts = useUi((s) => s.toasts)
  const dismiss = useUi((s) => s.dismissToast)
  return (
    <div className="pointer-events-none fixed bottom-4 right-4 z-[60] flex w-96 flex-col gap-2">
      {toasts.map((t) => {
        const Icon = t.kind === 'error' ? TriangleExclamationPoint : t.kind === 'success' ? CircleCheck : Info
        return (
          <div
            key={t.id}
            role={t.kind === 'error' ? 'alert' : 'status'}
            className={cn(
              'pointer-events-auto flex items-start gap-2 rounded-lg border px-3 py-2.5 text-sm shadow-xl',
              t.kind === 'error' ? 'border-rose-500/40 bg-rose-950 text-rose-100' : t.kind === 'success' ? 'border-emerald-500/40 bg-emerald-950 text-emerald-100' : 'border-slate-700 bg-slate-900 text-slate-100',
            )}
          >
            <Icon className="mt-0.5 h-4 w-4 shrink-0" />
            <span className="min-w-0 flex-1 break-words">{t.message}</span>
            <button onClick={() => dismiss(t.id)} aria-label="Dismiss" className="text-slate-400 hover:text-slate-100">
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        )
      })}
    </div>
  )
}

export function ExportTray() {
  const { t } = useT()
  const exports = useUi((s) => s.exports)
  const dismiss = useUi((s) => s.dismissExport)
  const list = Object.values(exports)
  if (!list.length) return null
  return (
    <div className="fixed bottom-4 left-4 z-[55] flex w-80 flex-col gap-2">
      {list.map((e) => (
        <div key={e.export_id} className="rounded-lg border border-slate-700 bg-slate-900 p-3 text-xs text-slate-200 shadow-xl">
          <div className="flex items-center gap-2">
            {e.status === 'running' ? <Loader className="h-3.5 w-3.5 animate-spin text-sky-400" /> : e.status === 'done' ? <CircleCheck className="h-3.5 w-3.5 text-emerald-400" /> : <TriangleExclamationPoint className="h-3.5 w-3.5 text-rose-400" />}
            <span className="font-semibold">{t(`export.${e.status}` as MessageKey)}</span>
            <span className="ml-auto tabular-nums text-slate-400">
              {integer(e.rows)} {t('common.rows')}
            </span>
          </div>
          <div className="mt-1 truncate text-slate-500" title={e.path}>
            {e.path}
          </div>
          {e.error && <div className="mt-1 text-rose-300">{e.error}</div>}
          {e.status === 'running' ? (
            <div className="mt-2 flex items-center gap-2">
              <Progress value={100} tone="blue" className="animate-pulse" />
              <Button size="sm" variant="outline" onClick={() => api.cancelExport(e.export_id)}>
                {t('common.cancel')}
              </Button>
            </div>
          ) : (
            <div className="mt-2 flex justify-end">
              <Button size="sm" variant="ghost" onClick={() => dismiss(e.export_id)}>
                {t('common.close')}
              </Button>
            </div>
          )}
        </div>
      ))}
    </div>
  )
}
