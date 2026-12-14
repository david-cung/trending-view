import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { createColumnHelper, flexRender, getCoreRowModel, useReactTable } from '@tanstack/react-table'
import { useVirtualizer } from '@tanstack/react-virtual'
import { useQueryClient } from '@tanstack/react-query'
import { ArrowDown, ArrowUp, Bookmark, BookmarkCheck, Eye, EyeOff, ExternalLink, Info, Pin, PinOff } from 'lucide-react'
import { api } from '@/lib/ipc'
import { errorMessage, useAppInfo, useChannelPages, useNiches } from '@/lib/queries'
import { useT, nicheName, type MessageKey } from '@/lib/i18n'
import { useUi } from '@/store/ui'
import { cn, compact, countryFlag, duration, UNKNOWN } from '@/lib/format'
import type { ChannelQuery, ChannelRow, ChannelSort } from '@/lib/types'
import { Badge, Button, Empty } from './ui'
import { ExportMenu } from './ExportMenu'

const col = createColumnHelper<ChannelRow>()
const HEADER_HEIGHT = 32

export function SourceBadge({ source }: { source: string }) {
  const { t } = useT()
  if (source === 'youtube_data_api_v3' || source === 'yt_dlp') return null
  return (
    <Badge tone={source === 'mock' ? 'amber' : 'violet'} title={t('provider.mockHint')}>
      {t(`source.${source}` as MessageKey)}
    </Badge>
  )
}

export function Avatar({ url, title, size = 28 }: { url: string | null; title: string; size?: number }) {
  const [failed, setFailed] = useState(false)
  const initials = title.replace(/^\[[A-Z]+\]\s*/, '').slice(0, 2).toUpperCase()
  if (!url || failed) {
    return (
      <div className="flex shrink-0 items-center justify-center rounded-full bg-slate-700 text-[9px] font-bold text-slate-200" style={{ width: size, height: size }}>
        {initials}
      </div>
    )
  }
  return <img src={url} alt="" width={size} height={size} loading="lazy" referrerPolicy="no-referrer" onError={() => setFailed(true)} className="shrink-0 rounded-full bg-slate-800 object-cover" style={{ width: size, height: size }} />
}

export function Thumb({ url, w = 52 }: { url: string | null; w?: number }) {
  const [failed, setFailed] = useState(false)
  const h = Math.round((w * 9) / 16)
  if (!url || failed) return <div className="shrink-0 rounded-[3px] bg-slate-800" style={{ width: w, height: h }} />
  return <img src={url} alt="" loading="lazy" referrerPolicy="no-referrer" onError={() => setFailed(true)} className="shrink-0 rounded-[3px] bg-slate-800 object-cover" style={{ width: w, height: h }} />
}

function SortHeader({ label, sortKey, sort, ascending, onSort, hint }: { label: string; sortKey: ChannelSort; sort: ChannelSort; ascending: boolean; onSort: (k: ChannelSort) => void; hint?: string }) {
  const active = sort === sortKey
  return (
    <button onClick={() => onSort(sortKey)} title={hint} className={cn('inline-flex items-center gap-1 hover:text-slate-200', active && 'text-slate-100')}>
      {label}
      {active && (ascending ? <ArrowUp className="h-3 w-3" /> : <ArrowDown className="h-3 w-3" />)}
    </button>
  )
}

export interface ChannelTableProps {
  query: ChannelQuery
  showCampaignStatus?: boolean
  toolbar?: ReactNode
  emptyText?: ReactNode
}

export function ChannelTable({ query, showCampaignStatus, toolbar, emptyText }: ChannelTableProps) {
  const { t, lang, locale } = useT()
  const qc = useQueryClient()
  const toast = useUi((s) => s.toast)
  const openChannel = useUi((s) => s.openChannel)
  const info = useAppInfo()
  const niches = useNiches()
  const [sort, setSort] = useState<ChannelSort>(query.sort ?? 'subscribers')
  const [ascending, setAscending] = useState(false)
  const [selected, setSelected] = useState<Set<number>>(new Set())
  const maxRows = info.data?.settings.frontend_cache_rows ?? 2000

  const fullQuery = useMemo<ChannelQuery>(() => ({ ...query, sort, ascending }), [query, sort, ascending])
  const pages = useChannelPages(fullQuery, maxRows)
  const rows = useMemo(() => pages.data?.pages.flatMap((p) => p.rows) ?? [], [pages.data])
  const lastPage = pages.data?.pages.at(-1)
  const truncated = !pages.hasNextPage && !!lastPage?.next_cursor

  useEffect(() => setSelected(new Set()), [fullQuery])

  const onSort = (k: ChannelSort) => {
    if (k === sort) setAscending((a) => !a)
    else {
      setSort(k)
      setAscending(false)
    }
  }

  const act = async (fn: () => Promise<unknown>) => {
    try {
      await fn()
      qc.invalidateQueries({ queryKey: ['channels'] })
      qc.invalidateQueries({ queryKey: ['videos'] })
    } catch (e) {
      toast('error', errorMessage(e))
    }
  }

  const nicheLabel = (slug: string) => {
    const n = niches.data?.find((x) => x.slug === slug)
    return n ? nicheName(lang, n) : slug
  }

  const columns = [
    col.display({
      id: 'select',
      header: () => (
        <input
          type="checkbox"
          aria-label="Select all loaded"
          className="accent-red-500"
          checked={rows.length > 0 && selected.size === rows.length}
          onChange={(e) => setSelected(e.target.checked ? new Set(rows.map((r) => r.id)) : new Set())}
        />
      ),
      cell: ({ row }) => (
        <input
          type="checkbox"
          aria-label="Select row"
          className="accent-red-500"
          checked={selected.has(row.original.id)}
          onChange={(e) => {
            const next = new Set(selected)
            if (e.target.checked) next.add(row.original.id)
            else next.delete(row.original.id)
            setSelected(next)
          }}
        />
      ),
      meta: { width: '32px' },
    }),
    col.display({
      id: 'channel',
      header: () => t('col.channel'),
      cell: ({ row: { original: c } }) => (
        <div className="flex min-w-0 items-center gap-2">
          <Avatar url={c.avatar_url} title={c.title} size={28} />
          <div className="min-w-0">
            <button onClick={() => openChannel(c.id)} className="block max-w-full truncate text-left text-[12px] font-semibold text-slate-100 hover:text-sky-300" title={c.title}>
              {c.title}
            </button>
            <div className="flex items-center gap-1.5 text-[10px] text-slate-500">
              <span className="truncate">{c.handle ?? c.youtube_id}</span>
              <SourceBadge source={c.source} />
              {c.pinned && <Pin className="h-3 w-3 text-amber-400" />}
            </div>
          </div>
        </div>
      ),
      meta: { width: 'minmax(200px, 1.35fr)' },
    }),
    col.display({
      id: 'video',
      header: () => <SortHeader label={t('col.topVideo')} sortKey="video_views" sort={sort} ascending={ascending} onSort={onSort} />,
      cell: ({ row: { original: c } }) =>
        c.video ? (
          <div className="flex min-w-0 items-center gap-2">
            <Thumb url={c.video.thumbnail_url} w={48} />
            <div className="min-w-0">
              <button onClick={() => api.openExternal(c.video!.url).catch((e) => toast('error', errorMessage(e)))} className="block max-w-full truncate text-left text-[11px] text-slate-200 hover:text-sky-300" title={c.video.title}>
                {c.video.title}
              </button>
              <div className="text-[10px] text-slate-500">
                <span className="text-emerald-400/90">{compact(c.video.view_count, locale)}</span>
                {' · '}
                {duration(c.video.duration_seconds)}
              </div>
            </div>
          </div>
        ) : (
          <span className="text-xs text-slate-600">{UNKNOWN}</span>
        ),
      meta: { width: 'minmax(190px, 1.25fr)' },
    }),
    col.display({
      id: 'subs',
      header: () => <SortHeader label={t('col.subs')} sortKey="subscribers" sort={sort} ascending={ascending} onSort={onSort} />,
      cell: ({ row: { original: c } }) => <span className="text-[12px] tabular-nums text-slate-200" title={c.subscriber_count === null ? 'Hidden or not fetched' : undefined}>{compact(c.subscriber_count, locale)}</span>,
      meta: { width: '80px', align: 'right' },
    }),
    col.display({
      id: 'views',
      header: () => <SortHeader label={t('col.views')} sortKey="views" sort={sort} ascending={ascending} onSort={onSort} />,
      cell: ({ row: { original: c } }) => <span className="text-[12px] tabular-nums text-slate-300">{compact(c.view_count, locale)}</span>,
      meta: { width: '80px', align: 'right' },
    }),
    col.display({
      id: 'videos',
      header: () => t('col.videos'),
      cell: ({ row: { original: c } }) => <span className="text-[12px] tabular-nums text-slate-400">{compact(c.video_count, locale)}</span>,
      meta: { width: '56px', align: 'right' },
    }),
    col.display({
      id: 'country',
      header: () => <span title={t('col.countryHint')}>{t('col.country')}</span>,
      cell: ({ row: { original: c } }) =>
        c.country ? (
          <span className="text-xs text-slate-300" title={t('col.countryHint')}>
            {countryFlag(c.country)} {c.country}
          </span>
        ) : (
          <span className="text-xs text-slate-600">{UNKNOWN}</span>
        ),
      meta: { width: '72px' },
    }),
    col.display({
      id: 'niches',
      header: () => t('col.niches'),
      cell: ({ row: { original: c } }) => (
        <div className="flex min-w-0 flex-wrap gap-1">
          {c.niches.slice(0, 2).map((n) => (
            <Badge key={n} tone="slate" className="normal-case tracking-normal">
              {nicheLabel(n)}
            </Badge>
          ))}
        </div>
      ),
      meta: { width: 'minmax(90px, 0.6fr)' },
    }),
    ...(showCampaignStatus
      ? [
          col.display({
            id: 'cstatus',
            header: () => t('col.status'),
            cell: ({ row: { original: c } }) =>
              c.campaign_status ? (
                <Badge tone={c.campaign_status === 'qualified' ? 'green' : c.campaign_status === 'filtered' ? 'slate' : c.campaign_status === 'unavailable' ? 'red' : 'blue'}>
                  {t(`cstatus.${c.campaign_status}` as MessageKey)}
                </Badge>
              ) : null,
            meta: { width: '96px' },
          }),
        ]
      : []),
    col.display({
      id: 'actions',
      header: () => <span className="sr-only">{t('col.actions')}</span>,
      cell: ({ row: { original: c } }) => (
        <div className="flex items-center justify-end gap-0.5">
          <Button size="icon" variant="ghost" title={t('action.openChannel')} onClick={() => api.openExternal(c.url).catch((e) => toast('error', errorMessage(e)))}>
            <ExternalLink className="h-3.5 w-3.5" />
          </Button>
          <Button size="icon" variant="ghost" title={c.in_watchlist ? t('action.unwatch') : t('action.watch')} onClick={() => act(() => api.setWatchlist('channel', c.id, !c.in_watchlist))}>
            {c.in_watchlist ? <BookmarkCheck className="h-3.5 w-3.5 text-sky-400" /> : <Bookmark className="h-3.5 w-3.5" />}
          </Button>
          <Button size="icon" variant="ghost" title={c.pinned ? t('action.unpin') : t('action.pin')} onClick={() => act(() => api.setFlag('channel', c.id, 'pinned', !c.pinned))}>
            {c.pinned ? <PinOff className="h-3.5 w-3.5" /> : <Pin className="h-3.5 w-3.5" />}
          </Button>
          <Button size="icon" variant="ghost" title={c.hidden ? t('action.unhide') : t('action.hide')} onClick={() => act(() => api.setFlag('channel', c.id, 'hidden', !c.hidden))}>
            {c.hidden ? <Eye className="h-3.5 w-3.5" /> : <EyeOff className="h-3.5 w-3.5" />}
          </Button>
          <Button size="icon" variant="ghost" title={t('action.details')} onClick={() => openChannel(c.id)}>
            <Info className="h-3.5 w-3.5" />
          </Button>
        </div>
      ),
      meta: { width: '150px' },
    }),
  ]

  // eslint-disable-next-line react-hooks/incompatible-library
  const table = useReactTable({ data: rows, columns, getCoreRowModel: getCoreRowModel(), getRowId: (r) => String(r.id) })
  const template = table
    .getVisibleLeafColumns()
    .map((c) => (c.columnDef.meta as { width?: string } | undefined)?.width ?? '1fr')
    .join(' ')
  const minWidth = showCampaignStatus ? 1144 : 1040

  const scrollRef = useRef<HTMLDivElement>(null)
  const tableRows = table.getRowModel().rows
  const virtualizer = useVirtualizer({
    count: tableRows.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => 44,
    scrollMargin: HEADER_HEIGHT,
    overscan: 14,
  })
  const items = virtualizer.getVirtualItems()
  const lastIndex = items.at(-1)?.index ?? 0

  useEffect(() => {
    if (lastIndex >= tableRows.length - 30 && pages.hasNextPage && !pages.isFetchingNextPage) {
      pages.fetchNextPage()
    }
  }, [lastIndex, tableRows.length, pages])

  const selectedIds = [...selected]

  return (
    <div className="flex h-full min-h-0 w-full flex-col overflow-hidden rounded-xl border border-navy-700 bg-navy-850">
      <div className="flex shrink-0 flex-wrap items-center gap-2 border-b border-navy-700 px-3 py-2">
        {toolbar}
        <div className="ml-auto flex items-center gap-1.5">
          {selected.size > 0 && (
            <>
              <span className="text-[11px] text-slate-400">
                {selected.size} {t('common.selected')}
              </span>
              <Button size="sm" variant="ghost" onClick={() => setSelected(new Set())}>
                {t('common.clearSelection')}
              </Button>
              <ExportMenu label={t('export.selected')} scope={() => ({ entity: 'channels', query: { ids: selectedIds, sort, ascending, include_hidden: true } })} />
            </>
          )}
          <ExportMenu label={t('export.filtered')} scope={() => ({ entity: 'channels', query: { ...fullQuery, cursor: null } })} disabled={rows.length === 0} />
        </div>
      </div>
      <div ref={scrollRef} className="min-h-0 flex-1 overflow-auto" data-testid="channel-table">
        <div
          className="sticky top-0 z-10 grid items-center gap-2 border-b border-navy-700 bg-navy-900 px-3 text-[11px] font-medium text-slate-400"
          style={{ gridTemplateColumns: template, height: HEADER_HEIGHT, minWidth }}
        >
          {table.getHeaderGroups()[0].headers.map((h) => (
            <div key={h.id} className={cn('min-w-0', (h.column.columnDef.meta as { align?: string } | undefined)?.align === 'right' && 'text-right')}>
              {flexRender(h.column.columnDef.header, h.getContext())}
            </div>
          ))}
        </div>
        {pages.isLoading ? (
          <Empty>{t('common.loading')}</Empty>
        ) : pages.isError ? (
          <Empty>
            <span className="text-rose-300">{errorMessage(pages.error)}</span>
          </Empty>
        ) : rows.length === 0 ? (
          <Empty>{emptyText ?? t('common.noData')}</Empty>
        ) : (
          <div className="relative" style={{ height: virtualizer.getTotalSize(), minWidth }}>
            {items.map((vi) => {
              const row = tableRows[vi.index]
              return (
                <div
                  key={row.id}
                  data-index={vi.index}
                  className={cn(
                    'absolute left-0 grid w-full items-center gap-2 border-b border-navy-700/70 px-3 text-xs hover:bg-navy-800',
                    row.original.hidden && 'opacity-50',
                    selected.has(row.original.id) && 'bg-sky-500/5',
                  )}
                  style={{ gridTemplateColumns: template, height: vi.size, transform: `translateY(${vi.start - HEADER_HEIGHT}px)` }}
                >
                  {row.getVisibleCells().map((cell) => (
                    <div key={cell.id} className={cn('min-w-0', (cell.column.columnDef.meta as { align?: string } | undefined)?.align === 'right' && 'text-right')}>
                      {flexRender(cell.column.columnDef.cell, cell.getContext())}
                    </div>
                  ))}
                </div>
              )
            })}
          </div>
        )}
      </div>
      <div className="flex shrink-0 items-center justify-between border-t border-navy-700 px-3 py-1.5 text-[11px] text-slate-400">
        <span>
          {t('common.showing')} {rows.length.toLocaleString(locale)} {t('common.loaded')}
          {pages.hasNextPage && ` · ${t('common.more')}`}
          {truncated && ` · ${t('common.limitReached', { n: maxRows.toLocaleString(locale) })}`}
          {pages.isFetchingNextPage && ` · ${t('common.loading')}`}
        </span>
        <span className="truncate pl-2">{t('dash.sampleNote')}</span>
      </div>
    </div>
  )
}
