import { useMemo } from 'react'
import { useQuery } from '@tanstack/react-query'
import { ExternalLink, X } from 'lucide-react'
import { api } from '@/lib/ipc'
import { errorMessage } from '@/lib/queries'
import { useT, type MessageKey } from '@/lib/i18n'
import { useUi } from '@/store/ui'
import { compact, countryFlag, date, dateTime, duration, UNKNOWN } from '@/lib/format'
import { Badge, Button, Empty } from './ui'
import { Avatar, SourceBadge, Thumb } from './ChannelTable'
import { Chart } from './Chart'

export function ChannelDrawer() {
  const { t, locale } = useT()
  const id = useUi((s) => s.detailChannelId)
  const close = useUi((s) => s.openChannel)
  const toast = useUi((s) => s.toast)
  const detail = useQuery({ queryKey: ['channel-detail', id], queryFn: () => api.channelDetail(id as number), enabled: id !== null })
  const open = (url: string) => api.openExternal(url).catch((e) => toast('error', errorMessage(e)))

  const historyOption = useMemo(() => {
    const h = detail.data?.history ?? []
    return {
      tooltip: { trigger: 'axis' },
      xAxis: { type: 'time', axisLine: { lineStyle: { color: '#334155' } } },
      yAxis: { type: 'value', splitLine: { lineStyle: { color: '#1e293b' } } },
      series: [{ type: 'line', name: t('col.subs'), showSymbol: true, data: h.filter((p) => p.a !== null).map((p) => [p.observed_at * 1000, p.a]), color: '#ef4444' }],
    }
  }, [detail.data, t])

  if (id === null) return null
  const d = detail.data
  const c = d?.channel
  return (
    <div className="fixed inset-0 z-40 flex justify-end bg-slate-950/50" onMouseDown={() => close(null)}>
      <aside className="flex h-full w-[520px] max-w-full flex-col border-l border-slate-700 bg-slate-900 shadow-2xl" onMouseDown={(e) => e.stopPropagation()} aria-label="Channel details">
        <header className="flex items-start gap-3 border-b border-slate-800 p-4">
          {c && <Avatar url={c.avatar_url} title={c.title} size={48} />}
          <div className="min-w-0 flex-1">
            <h2 className="truncate text-base font-semibold text-slate-100">{c?.title ?? t('common.loading')}</h2>
            {c && (
              <div className="mt-0.5 flex flex-wrap items-center gap-1.5 text-xs text-slate-400">
                <span>{c.handle ?? c.youtube_id}</span>
                <SourceBadge source={c.source} />
                {c.country && (
                  <span title={t('col.countryHint')}>
                    {countryFlag(c.country)} {c.country}
                  </span>
                )}
              </div>
            )}
          </div>
          <Button size="icon" variant="ghost" onClick={() => close(null)} aria-label={t('common.close')}>
            <X className="h-4 w-4" />
          </Button>
        </header>
        <div className="min-h-0 flex-1 space-y-5 overflow-y-auto p-4">
          {detail.isError && <Empty>{errorMessage(detail.error)}</Empty>}
          {c && d && (
            <>
              <div className="grid grid-cols-3 gap-2">
                {[
                  [t('col.subs'), compact(c.subscriber_count, locale)],
                  [t('col.views'), compact(c.view_count, locale)],
                  [t('col.videos'), compact(c.video_count, locale)],
                ].map(([k, v]) => (
                  <div key={k} className="rounded-lg border border-slate-800 bg-slate-950/40 p-2.5">
                    <div className="text-[10px] uppercase tracking-wider text-slate-500">{k}</div>
                    <div className="text-lg font-semibold tabular-nums text-slate-100">{v}</div>
                  </div>
                ))}
              </div>
              <div className="flex flex-wrap gap-2 text-xs text-slate-400">
                <span>
                  {t('col.published')}: {date(c.published_at, locale)}
                </span>
                <span>·</span>
                <span>
                  {t('col.discovered')}: {dateTime(c.first_discovered_at, locale)}
                </span>
                <span>·</span>
                <span>
                  {t('col.language')}: {c.language ?? UNKNOWN}
                </span>
              </div>
              <div className="flex gap-2">
                <Button size="sm" variant="primary" onClick={() => open(c.url)}>
                  <ExternalLink className="h-3.5 w-3.5" />
                  {t('action.openChannel')}
                </Button>
                {d.uploads_playlist_id && (
                  <Button size="sm" variant="outline" onClick={() => open(`https://www.youtube.com/playlist?list=${encodeURIComponent(d.uploads_playlist_id!)}`)}>
                    {t('detail.uploads')}
                  </Button>
                )}
              </div>
              {d.description && (
                <section>
                  <h3 className="mb-1 text-xs font-semibold uppercase tracking-wider text-slate-500">{t('detail.description')}</h3>
                  <p className="line-clamp-6 whitespace-pre-line text-sm text-slate-300">{d.description}</p>
                </section>
              )}
              <section>
                <h3 className="mb-1 text-xs font-semibold uppercase tracking-wider text-slate-500">{t('detail.history')}</h3>
                {d.history.length > 1 ? <Chart option={historyOption} height={160} /> : <p className="text-xs text-slate-500">{t('detail.noHistory')}</p>}
              </section>
              <section>
                <h3 className="mb-2 text-xs font-semibold uppercase tracking-wider text-slate-500">{t('detail.topVideos')}</h3>
                <div className="space-y-2">
                  {d.top_videos.length === 0 && <p className="text-xs text-slate-500">{t('common.noData')}</p>}
                  {d.top_videos.map((v) => (
                    <button key={v.id} onClick={() => open(v.url)} className="flex w-full items-center gap-2.5 rounded-md p-1 text-left hover:bg-slate-800/60">
                      <Thumb url={v.thumbnail_url} w={88} />
                      <div className="min-w-0 flex-1">
                        <div className="line-clamp-2 text-xs text-slate-200">{v.title}</div>
                        <div className="mt-0.5 text-[11px] text-slate-500">
                          {compact(v.view_count, locale)} · {duration(v.duration_seconds)} · {date(v.published_at, locale)}
                        </div>
                      </div>
                    </button>
                  ))}
                </div>
              </section>
              {d.campaigns.length > 0 && (
                <section>
                  <h3 className="mb-1 text-xs font-semibold uppercase tracking-wider text-slate-500">{t('detail.campaigns')}</h3>
                  <ul className="space-y-1 text-sm">
                    {d.campaigns.map(([cid, name, status]) => (
                      <li key={cid} className="flex items-center justify-between gap-2 text-slate-300">
                        <span className="truncate">{name}</span>
                        <Badge tone={status === 'qualified' ? 'green' : 'slate'}>{t(`cstatus.${status}` as MessageKey)}</Badge>
                      </li>
                    ))}
                  </ul>
                </section>
              )}
            </>
          )}
        </div>
      </aside>
    </div>
  )
}
