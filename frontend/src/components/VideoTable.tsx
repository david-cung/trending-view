import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { useVirtualizer } from '@tanstack/react-virtual'
import { useQueryClient } from '@tanstack/react-query'
import { ArrowDown, ArrowUp, Bookmark, BookmarkCheck, Eye, EyeOff, ExternalLink, Pin, PinOff } from 'lucide-react'
import { api } from '@/lib/ipc'
import { errorMessage, useAppInfo, useVideoPages } from '@/lib/queries'
import { useT, type MessageKey } from '@/lib/i18n'
import { useUi } from '@/store/ui'
import { cn, compact, date, decimal, duration, percent } from '@/lib/format'
import type { VideoQuery, VideoRow, VideoSort } from '@/lib/types'
import { Badge, Button, Dialog, Empty } from './ui'
import { ExportMenu } from './ExportMenu'
import { Avatar, SourceBadge, Thumb } from './ChannelTable'

interface Column {
  id: string
  width: string
  align?: 'right'
  header: ReactNode
  cell: (v: VideoRow) => ReactNode
}

export function VideoTable({ query, toolbar, emptyText }: { query: VideoQuery; toolbar?: ReactNode; emptyText?: ReactNode }) {
  const { t, locale } = useT()
  const qc = useQueryClient()
  const toast = useUi((s) => s.toast)
  const openChannel = useUi((s) => s.openChannel)
  const info = useAppInfo()
  const [sort, setSort] = useState<VideoSort>(query.sort ?? 'views')
  const [ascending, setAscending] = useState(false)
  const [selected, setSelected] = useState<Set<number>>(new Set())
  const [evidenceVideo, setEvidenceVideo] = useState<VideoRow | null>(null)
  const maxRows = info.data?.settings.frontend_cache_rows ?? 2000

  const fullQuery = useMemo<VideoQuery>(() => ({ ...query, sort, ascending }), [query, sort, ascending])
  const pages = useVideoPages(fullQuery, maxRows)
  const rows = useMemo(() => pages.data?.pages.flatMap((p) => p.rows) ?? [], [pages.data])
  const truncated = !pages.hasNextPage && !!pages.data?.pages.at(-1)?.next_cursor

  useEffect(() => setSelected(new Set()), [fullQuery])

  const onSort = (k: VideoSort) => {
    if (k === sort) setAscending((a) => !a)
    else {
      setSort(k)
      setAscending(false)
    }
  }
  const sortHeader = (label: string, k: VideoSort) => (
    <button onClick={() => onSort(k)} className={cn('inline-flex items-center gap-1 hover:text-slate-200', sort === k && 'text-slate-100')}>
      {label}
      {sort === k && (ascending ? <ArrowUp className="h-3 w-3" /> : <ArrowDown className="h-3 w-3" />)}
    </button>
  )
  const act = async (fn: () => Promise<unknown>) => {
    try {
      await fn()
      qc.invalidateQueries({ queryKey: ['videos'] })
    } catch (e) {
      toast('error', errorMessage(e))
    }
  }
  const open = (url: string) => api.openExternal(url).catch((e) => toast('error', errorMessage(e)))

  const columns: Column[] = [
    {
      id: 'select',
      width: '32px',
      header: (
        <input type="checkbox" aria-label="Select all loaded" className="accent-red-500" checked={rows.length > 0 && selected.size === rows.length} onChange={(e) => setSelected(e.target.checked ? new Set(rows.map((r) => r.id)) : new Set())} />
      ),
      cell: (v) => (
        <input
          type="checkbox"
          aria-label="Select row"
          className="accent-red-500"
          checked={selected.has(v.id)}
          onChange={(e) => {
            const next = new Set(selected)
            if (e.target.checked) next.add(v.id)
            else next.delete(v.id)
            setSelected(next)
          }}
        />
      ),
    },
    {
      id: 'video',
      width: 'minmax(260px, 2fr)',
      header: t('col.video'),
      cell: (v) => (
        <div className="flex min-w-0 items-center gap-2.5">
          <Thumb url={v.thumbnail_url} w={72} />
          <div className="min-w-0">
            <button onClick={() => open(v.url)} className="block max-w-full truncate text-left text-[13px] font-medium text-slate-100 hover:text-sky-300" title={v.title}>
              {v.title}
            </button>
            <div className="flex items-center gap-1.5 text-[11px] text-slate-500">
              <Badge tone={v.content_type === 'short_form' ? 'violet' : v.content_type === 'live' ? 'red' : 'slate'}>{t(`content.${v.content_type}` as MessageKey)}</Badge>
              <span>{duration(v.duration_seconds)}</span>
              <SourceBadge source={v.source} />
              {v.us_adult_evidence && (
                <Button size="sm" variant="ghost" className="h-5 px-1.5 text-sky-300" aria-haspopup="dialog" onClick={() => setEvidenceVideo(v)}>
                  {t('audience.evidence')}
                </Button>
              )}
            </div>
          </div>
        </div>
      ),
    },
    {
      id: 'channel',
      width: 'minmax(160px, 1fr)',
      header: t('col.channel'),
      cell: (v) => (
        <button onClick={() => openChannel(v.channel.id)} className="flex min-w-0 items-center gap-2 text-left hover:text-sky-300">
          <Avatar url={v.channel.avatar_url} title={v.channel.title} size={22} />
          <span className="min-w-0">
            <span className="block truncate text-xs text-slate-200">{v.channel.title}</span>
            <span className="block text-[11px] text-slate-500">{compact(v.channel.subscriber_count, locale)} subs</span>
          </span>
        </button>
      ),
    },
    { id: 'views', width: '84px', align: 'right', header: sortHeader(t('col.views'), 'views'), cell: (v) => <span className="tabular-nums text-slate-200">{compact(v.view_count, locale)}</span> },
    { id: 'likes', width: '72px', align: 'right', header: sortHeader(t('col.likes'), 'likes'), cell: (v) => <span className="tabular-nums text-slate-400">{compact(v.like_count, locale)}</span> },
    { id: 'comments', width: '80px', align: 'right', header: sortHeader(t('col.comments'), 'comments'), cell: (v) => <span className="tabular-nums text-slate-400">{compact(v.comment_count, locale)}</span> },
    { id: 'vps', width: '76px', align: 'right', header: <span title="views ÷ channel subscribers">{t('col.vps')}</span>, cell: (v) => <span className="tabular-nums text-slate-300">{decimal(v.views_per_subscriber, 2, locale)}</span> },
    { id: 'eng', width: '80px', align: 'right', header: <span title="(likes + comments) ÷ views">{t('col.engagement')}</span>, cell: (v) => <span className="tabular-nums text-slate-300">{percent(v.engagement_rate, 2, locale)}</span> },
    { id: 'published', width: '100px', align: 'right', header: sortHeader(t('col.published'), 'published'), cell: (v) => <span className="text-xs text-slate-400">{date(v.published_at, locale)}</span> },
    {
      id: 'actions',
      width: '120px',
      header: <span className="sr-only">{t('col.actions')}</span>,
      cell: (v) => (
        <div className="flex items-center justify-end gap-0.5">
          <Button size="icon" variant="ghost" title={t('action.openVideo')} onClick={() => open(v.url)}>
            <ExternalLink className="h-3.5 w-3.5" />
          </Button>
          <Button size="icon" variant="ghost" title={v.in_watchlist ? t('action.unwatch') : t('action.watch')} onClick={() => act(() => api.setWatchlist('video', v.id, !v.in_watchlist))}>
            {v.in_watchlist ? <BookmarkCheck className="h-3.5 w-3.5 text-sky-400" /> : <Bookmark className="h-3.5 w-3.5" />}
          </Button>
          <Button size="icon" variant="ghost" title={v.pinned ? t('action.unpin') : t('action.pin')} onClick={() => act(() => api.setFlag('video', v.id, 'pinned', !v.pinned))}>
            {v.pinned ? <PinOff className="h-3.5 w-3.5" /> : <Pin className="h-3.5 w-3.5" />}
          </Button>
          <Button size="icon" variant="ghost" title={v.hidden ? t('action.unhide') : t('action.hide')} onClick={() => act(() => api.setFlag('video', v.id, 'hidden', !v.hidden))}>
            {v.hidden ? <Eye className="h-3.5 w-3.5" /> : <EyeOff className="h-3.5 w-3.5" />}
          </Button>
        </div>
      ),
    },
  ]
  const template = columns.map((c) => c.width).join(' ')

  const scrollRef = useRef<HTMLDivElement>(null)
  // eslint-disable-next-line react-hooks/incompatible-library
  const virtualizer = useVirtualizer({ count: rows.length, getScrollElement: () => scrollRef.current, estimateSize: () => 48, overscan: 14 })
  const items = virtualizer.getVirtualItems()
  const lastIndex = items.at(-1)?.index ?? 0
  useEffect(() => {
    if (lastIndex >= rows.length - 30 && pages.hasNextPage && !pages.isFetchingNextPage) pages.fetchNextPage()
  }, [lastIndex, rows.length, pages])

  const selectedIds = [...selected]
  return (
    <div className="flex h-full min-h-0 flex-col overflow-hidden rounded-lg border border-[#1e2a3d] bg-[#0d1524]/70">
      <div className="flex flex-wrap items-center gap-2 border-b border-[#1e2a3d] px-2.5 py-1.5">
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
              <ExportMenu label={t('export.selected')} scope={() => ({ entity: 'videos', query: { ids: selectedIds, sort, ascending, include_hidden: true } })} />
            </>
          )}
          <ExportMenu label={t('export.filtered')} scope={() => ({ entity: 'videos', query: { ...fullQuery, cursor: null } })} disabled={rows.length === 0} />
        </div>
      </div>
      <div className="grid items-center gap-2 border-b border-[#1e2a3d] bg-[#070b14]/60 px-2.5 py-1.5 text-[10px] font-semibold uppercase tracking-wider text-slate-500" style={{ gridTemplateColumns: template }}>
        {columns.map((c) => (
          <div key={c.id} className={cn('min-w-0', c.align === 'right' && 'text-right')}>
            {c.header}
          </div>
        ))}
      </div>
      <div ref={scrollRef} className="min-h-0 flex-1 overflow-auto" data-testid="video-table">
        {pages.isLoading ? (
          <Empty>{t('common.loading')}</Empty>
        ) : pages.isError ? (
          <Empty>
            <span className="text-rose-300">{errorMessage(pages.error)}</span>
          </Empty>
        ) : rows.length === 0 ? (
          <Empty>{emptyText ?? t('common.noData')}</Empty>
        ) : (
          <div style={{ height: virtualizer.getTotalSize(), position: 'relative' }}>
            {items.map((vi) => {
              const v = rows[vi.index]
              return (
                <div key={v.id} className={cn('absolute left-0 grid w-full items-center gap-2 border-b border-[#1e2a3d]/50 px-2.5 text-[12px] hover:bg-[#152033]/70', v.hidden && 'opacity-50')} style={{ gridTemplateColumns: template, height: vi.size, transform: `translateY(${vi.start}px)` }}>
                  {columns.map((c) => (
                    <div key={c.id} className={cn('min-w-0', c.align === 'right' && 'text-right')}>
                      {c.cell(v)}
                    </div>
                  ))}
                </div>
              )
            })}
          </div>
        )}
      </div>
      <div className="flex items-center justify-between border-t border-[#1e2a3d] px-2.5 py-1 text-[10px] text-slate-500">
        <span>
          {t('common.showing')} {rows.length.toLocaleString(locale)} {t('common.loaded')}
          {pages.hasNextPage && ` · ${t('common.more')}`}
          {truncated && ` · ${t('common.limitReached', { n: maxRows.toLocaleString(locale) })}`}
        </span>
        <span className="truncate pl-2">{t('dash.sampleNote')}</span>
      </div>
      {evidenceVideo?.us_adult_evidence && (
        <Dialog open onClose={() => setEvidenceVideo(null)} title={t('audience.evidence')}>
          <p className="mb-4 text-sm font-medium text-slate-100">{evidenceVideo.title}</p>
          <dl className="space-y-3 text-sm">
            <div>
              <dt className="text-slate-400">{t('audience.adultTopic')}</dt>
              <dd className="break-words text-slate-100">{evidenceVideo.us_adult_evidence.adult_topic}</dd>
            </div>
            <div>
              <dt className="text-slate-400">{t('audience.usContext')}</dt>
              <dd className="break-words text-slate-100">{evidenceVideo.us_adult_evidence.us_context}</dd>
            </div>
          </dl>
          <p className="mt-4 text-xs text-slate-400">{t('audience.usAdultHint')}</p>
        </Dialog>
      )}
    </div>
  )
}
