import type { ReactNode } from 'react'
import {
  Activity,
  Bookmark,
  ChartLine,
  CirclePlay,
  Layers,
  LayoutDashboard,
  Rocket,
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
import { Button, Progress } from './ui'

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
    <header className="flex h-12 shrink-0 items-center gap-4 border-b border-slate-800 bg-slate-950/80 px-4">
      <div className="flex items-center gap-2">
        <div className="flex h-7 w-7 items-center justify-center rounded-md bg-red-600">
          <CirclePlay className="h-4 w-4 text-white" />
        </div>
        <span className="text-sm font-bold tracking-tight text-slate-100">
          YT <span className="text-red-500">{t('app.name')}</span>
        </span>
      </div>
      <nav className="flex min-w-0 flex-1 items-center gap-0.5 overflow-x-auto" aria-label="Main">
        {NAV.map((n) => (
          <button
            key={n.id}
            onClick={() => setScreen(n.id)}
            aria-current={screen === n.id ? 'page' : undefined}
            className={cn(
              'flex h-8 shrink-0 items-center gap-1.5 rounded-md px-2.5 text-xs font-medium transition-colors',
              screen === n.id ? 'bg-slate-800 text-slate-50' : 'text-slate-400 hover:bg-slate-900 hover:text-slate-200',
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
  const tone = mock ? 'text-amber-300 border-amber-500/40 bg-amber-500/10' : p.configured ? 'text-emerald-300 border-emerald-500/40 bg-emerald-500/10' : 'text-rose-300 border-rose-500/40 bg-rose-500/10'
  const label = mock ? t('provider.mock') : p.configured ? t('provider.live') : t('provider.notConfigured')
  return (
    <button
      onClick={() => setScreen('settings')}
      title={mock ? t('provider.mockHint') : p.capabilities.policy_note}
      className={cn('flex shrink-0 items-center gap-2 rounded-full border px-3 py-1 text-xs font-medium', tone)}
      data-testid="provider-status"
    >
      <span className={cn('h-2 w-2 rounded-full', mock ? 'bg-amber-400' : p.configured ? 'bg-emerald-400' : 'bg-rose-400')} />
      {label}
      {!mock && (
        <span className="text-slate-400">
          · {t('provider.quota')} {integer(p.quota.used_units)}/{integer(p.quota.daily_limit)}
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
  const roots = (niches.data ?? []).filter((n) => !n.parent_slug)
  const children = (slug: string) => (niches.data ?? []).filter((n) => n.parent_slug === slug)
  const total = (niches.data ?? []).reduce((a, n) => a + n.channel_count, 0)

  const item = (slug: string | null, label: string, icon: string | null, color: string | null, count: number, depth = 0) => {
    const Icon = slug ? nicheIcon(icon) : Layers
    const active = niche === slug
    return (
      <button
        key={slug ?? 'all'}
        onClick={() => setNiche(slug)}
        className={cn(
          'group flex w-full items-center gap-2 rounded-md py-1.5 pr-2 text-left text-[13px] transition-colors',
          active ? 'bg-red-600 text-white shadow' : 'text-slate-300 hover:bg-slate-800/70',
        )}
        style={{ paddingLeft: 8 + depth * 14 }}
      >
        <Icon className="h-3.5 w-3.5 shrink-0" style={{ color: active ? undefined : (color ?? undefined) }} />
        <span className="min-w-0 flex-1 truncate">{label}</span>
        {count > 0 && <span className={cn('text-[10px] tabular-nums', active ? 'text-red-100' : 'text-slate-500')}>{compact(count)}</span>}
      </button>
    )
  }

  const render = (slug: string, depth: number): ReactNode[] => {
    const n = (niches.data ?? []).find((x) => x.slug === slug)
    if (!n) return []
    return [item(n.slug, nicheName(lang, n), n.icon, n.color, n.channel_count, depth), ...children(n.slug).flatMap((c) => render(c.slug, depth + 1))]
  }

  return (
    <aside className="flex w-56 shrink-0 flex-col border-r border-slate-800 bg-slate-950/40">
      <div className="px-4 pb-2 pt-4 text-[10px] font-bold uppercase tracking-[0.14em] text-slate-500">{t('sidebar.niches')}</div>
      <div className="min-h-0 flex-1 space-y-0.5 overflow-y-auto px-2 pb-4">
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
