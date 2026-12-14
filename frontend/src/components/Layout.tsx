import { useEffect, useRef, useState, type ReactNode, type RefObject } from 'react'
import {
  Activity,
  Bookmark,
  ChartLine,
  ChevronDown,
  CirclePlay,
  Layers,
  LayoutDashboard,
  Rocket,
  Search,
  Settings,
  TrendingUp,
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

const NICHE_POPOVER_ID = 'niche-picker'

export function TopBar({ hasNiches }: { hasNiches: boolean }) {
  const { t, lang } = useT()
  const setScreen = useUi((s) => s.setScreen)
  const niche = useUi((s) => s.niche)
  const niches = useNiches()
  const selected = niches.data?.find((n) => n.slug === niche)
  const [pickerOpen, setPickerOpen] = useState(false)
  const pickerButton = useRef<HTMLButtonElement>(null)
  const pickerPanel = useRef<HTMLElement>(null)
  const showPicker = hasNiches && pickerOpen

  useEffect(() => {
    if (!showPicker) return
    const dismissOutside = (event: PointerEvent) => {
      if (!(event.target instanceof Node)) return
      if (pickerPanel.current?.contains(event.target) || pickerButton.current?.contains(event.target)) return
      setPickerOpen(false)
    }
    const dismissOnEscape = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return
      setPickerOpen(false)
      pickerButton.current?.focus()
    }
    document.addEventListener('pointerdown', dismissOutside)
    document.addEventListener('keydown', dismissOnEscape)
    return () => {
      document.removeEventListener('pointerdown', dismissOutside)
      document.removeEventListener('keydown', dismissOnEscape)
    }
  }, [showPicker])

  return (
    <header
      className="flex h-14 shrink-0 items-center justify-between gap-2 border-b border-navy-700 bg-navy-900 px-3 sm:px-5"
      onBlur={(event) => {
        if (showPicker && event.relatedTarget && !event.currentTarget.contains(event.relatedTarget)) setPickerOpen(false)
      }}
    >
      <button
        onClick={() => setScreen('dashboard')}
        className="flex min-w-0 items-center gap-2.5 rounded-lg text-left focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-rose-400"
      >
        <span className="grid size-8 shrink-0 place-items-center rounded-lg bg-rose-500 text-white shadow-lg shadow-rose-950/60">
          <TrendingUp className="size-[18px]" aria-hidden="true" />
        </span>
        <span className="truncate text-sm font-semibold tracking-tight text-slate-50 sm:text-base">Trending View</span>
      </button>
      <div className="flex min-w-0 items-center gap-2 sm:gap-3">
        {hasNiches && (
          <Button
            ref={pickerButton}
            variant="outline"
            onClick={() => setPickerOpen((open) => !open)}
            aria-expanded={showPicker}
            aria-controls={showPicker ? NICHE_POPOVER_ID : undefined}
            aria-label={t('sidebar.niches')}
            className="max-w-44 min-w-0 shrink rounded-lg"
          >
            <Layers className="size-4 shrink-0 text-sky-300" aria-hidden="true" />
            <span className="hidden truncate sm:inline">{selected ? nicheName(lang, selected) : t('sidebar.allNiches')}</span>
            <ChevronDown className="hidden size-3.5 shrink-0 text-slate-400 sm:block" aria-hidden="true" />
          </Button>
        )}
        <ProviderStatus />
      </div>
      {showPicker && (
        <NicheSidebar panel={pickerPanel} onSelect={() => {
          setPickerOpen(false)
          pickerButton.current?.focus()
        }} />
      )}
    </header>
  )
}

export function MainNav() {
  const { t } = useT()
  const screen = useUi((s) => s.screen)
  const setScreen = useUi((s) => s.setScreen)
  return (
    <nav className="flex w-14 shrink-0 flex-col gap-1 overflow-auto border-r border-navy-700 bg-navy-900 px-2 py-3 sm:py-4 xl:w-48 xl:px-3" aria-label={t('nav.main')}>
        {NAV.map((n) => (
          <button
            key={n.id}
            onClick={() => setScreen(n.id)}
            aria-current={screen === n.id ? 'page' : undefined}
            title={t(n.label)}
            className={cn(
              'flex h-10 w-full shrink-0 items-center justify-center gap-2.5 rounded-lg border text-[13px] font-medium transition-colors focus-visible:outline-2 focus-visible:outline-rose-400 xl:justify-start xl:px-2.5',
              n.id === 'system' && 'mt-auto',
              screen === n.id ? 'border-rose-400/20 bg-rose-500/10 text-rose-200' : 'border-transparent text-slate-400 hover:bg-navy-800 hover:text-slate-100',
            )}
          >
            <n.icon className="size-[18px] shrink-0" aria-hidden="true" />
            <span className="sr-only xl:not-sr-only">{t(n.label)}</span>
          </button>
        ))}
    </nav>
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
  const label = mock ? t('provider.mock')
    : p.kind === 'yt_dlp' ? t(p.configured ? 'source.yt_dlp' : 'provider.extractorMissingShort')
    : t(p.configured ? 'provider.live' : 'provider.notConfigured')
  return (
    <button
      onClick={() => setScreen('settings')}
      title={mock ? t('provider.mockHint') : p.capabilities.policy_note}
      className={cn('flex min-w-0 items-center gap-1.5 rounded-full border px-2.5 py-1 text-xs font-medium focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-sky-400', tone)}
      data-testid="provider-status"
    >
      <span className={cn('size-1.5 shrink-0 rounded-full', mock ? 'bg-amber-400' : p.configured ? 'bg-emerald-400' : 'bg-rose-400')} />
      <span className="truncate">{label}</span>
      {!mock && p.configured && (
        <span className="hidden shrink-0 text-slate-300 lg:inline">
          {p.quota.search
            ? `· ${t('provider.searchQuota')} ${integer(p.quota.search.used_calls)}/${integer(p.quota.search.daily_limit)}`
            : `· ${integer(p.quota.used_units)}/${integer(p.quota.daily_limit)}`}
        </span>
      )}
    </button>
  )
}

function NicheSidebar({ panel, onSelect }: { panel: RefObject<HTMLElement | null>; onSelect: () => void }) {
  const { t, lang } = useT()
  const niches = useNiches()
  const niche = useUi((s) => s.niche)
  const setNiche = useUi((s) => s.setNiche)
  const searchInput = useRef<HTMLInputElement>(null)
  const [filter, setFilter] = useState('')
  useEffect(() => { searchInput.current?.focus() }, [])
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
        onClick={() => {
          setNiche(slug)
          onSelect()
        }}
        aria-pressed={active}
        className={cn(
          'flex min-h-9 w-full items-center gap-2 rounded-md py-1 pr-2 text-left text-[13px] transition-colors focus-visible:outline-2 focus-visible:outline-sky-400',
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

  const visibleNiches = roots.flatMap((r) => render(r.slug, 0))

  return (
    <aside
      ref={panel}
      id={NICHE_POPOVER_ID}
      aria-label={t('sidebar.niches')}
      className="niche-picker z-40 flex flex-col rounded-xl border border-navy-700 bg-navy-850 text-slate-200 shadow-2xl"
      data-testid="niche-sidebar"
    >
      <div className="space-y-2 px-3 pb-2 pt-3">
        <div className="px-0.5 text-sm font-semibold text-slate-100">{t('sidebar.niches')}</div>
        <div className="relative">
          <Search className="pointer-events-none absolute left-2.5 top-2 size-4 text-slate-400" aria-hidden="true" />
          <Input
            ref={searchInput}
            className="pl-8"
            placeholder={t('sidebar.search')}
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            aria-label={t('sidebar.search')}
          />
        </div>
      </div>
      <div className="min-h-0 flex-1 space-y-px overflow-y-auto px-2 pb-2">
        {item(null, t('sidebar.allNiches'), null, null, total)}
        {visibleNiches}
        {q && visibleNiches.length === 0 && <p className="px-2 py-3 text-sm text-slate-400">{t('sidebar.noMatch')}</p>}
      </div>
    </aside>
  )
}

export function Toasts() {
  const toasts = useUi((s) => s.toasts)
  const dismiss = useUi((s) => s.dismissToast)
  return (
    <div className="pointer-events-none fixed bottom-4 right-4 z-[60] flex w-[min(24rem,calc(100vw-2rem))] flex-col gap-2">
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
