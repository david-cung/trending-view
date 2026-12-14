import { useMemo, useState, type ReactNode } from 'react'
import { useQuery } from '@tanstack/react-query'
import { api } from '@/lib/ipc'
import { useT, nicheName } from '@/lib/i18n'
import { useUi } from '@/store/ui'
import { errorMessage } from '@/lib/queries'
import { compact, decimal, integer, parseOptionalInt } from '@/lib/format'
import type { Bucket, Sampled, TopMetric } from '@/lib/types'
import { Card, Empty, Input, Select } from '@/components/ui'
import { Chart } from '@/components/Chart'
import { palette } from '@/lib/palette'
import { Avatar, SourceBadge, Thumb } from '@/components/ChannelTable'

const axis = { axisLine: { lineStyle: { color: '#334155' } }, splitLine: { lineStyle: { color: '#1e293b' } } }

export function MarketAnalysis() {
  const { t, lang, locale } = useT()
  const niche = useUi((s) => s.niche)
  const toast = useUi((s) => s.toast)
  const openChannel = useUi((s) => s.openChannel)
  const [metric, setMetric] = useState<TopMetric>('views')
  const [maxSubs, setMaxSubs] = useState('10000')
  const [minViews, setMinViews] = useState('100000')

  const dist = useQuery({ queryKey: ['niche-dist'], queryFn: api.nicheDistribution })
  const countries = useQuery({ queryKey: ['countries', niche], queryFn: () => api.countryDistribution(niche, 15) })
  const languages = useQuery({ queryKey: ['languages', niche], queryFn: () => api.languageDistribution(niche, 15) })
  const bands = useQuery({ queryKey: ['bands', niche], queryFn: () => api.subscriberBands(niche) })
  const freq = useQuery({ queryKey: ['freq', niche], queryFn: () => api.publicationFrequency(niche, null, 26) })
  const top = useQuery({ queryKey: ['top-videos', metric, niche], queryFn: () => api.topVideos(metric, niche, null, 25) })
  const topCh = useQuery({ queryKey: ['top-channels', niche], queryFn: () => api.topChannels(false, niche, 15) })
  const subsN = parseOptionalInt(maxSubs) ?? 10000
  const viewsN = parseOptionalInt(minViews) ?? 100000
  const hits = useQuery({ queryKey: ['small-hits', subsN, viewsN, niche], queryFn: () => api.smallChannelHits(subsN, viewsN, niche, 25) })

  const nicheOption = useMemo(() => {
    const rows = (dist.data ?? []).filter((n) => n.channels > 0).slice(0, 15).reverse()
    return {
      tooltip: { trigger: 'axis', axisPointer: { type: 'shadow' } },
      xAxis: { type: 'value', ...axis },
      yAxis: { type: 'category', data: rows.map((r) => nicheName(lang, r)), ...axis },
      series: [{ type: 'bar', data: rows.map((r) => ({ value: r.channels, itemStyle: { color: r.color ?? palette[0] } })), barMaxWidth: 16 }],
    }
  }, [dist.data, lang])

  const pie = (data: Sampled<Bucket> | undefined) => ({
    tooltip: { trigger: 'item' },
    series: [
      {
        type: 'pie',
        radius: ['45%', '75%'],
        itemStyle: { borderColor: '#0f172a', borderWidth: 2 },
        label: { color: '#94a3b8' },
        data: (data?.items ?? []).map((d, i) => ({ name: d.key === 'unknown' ? t('common.unknown') : d.key, value: d.count, itemStyle: { color: d.key === 'unknown' ? '#475569' : palette[i % palette.length] } })),
      },
    ],
  })
  const countryOption = useMemo(() => pie(countries.data), [countries.data]) // eslint-disable-line react-hooks/exhaustive-deps
  const languageOption = useMemo(() => pie(languages.data), [languages.data]) // eslint-disable-line react-hooks/exhaustive-deps

  const bandOption = useMemo(
    () => ({
      tooltip: { trigger: 'axis' },
      xAxis: { type: 'category', data: (bands.data?.items ?? []).map((b) => (b.band === 'unknown' ? t('common.unknown') : b.band)), ...axis },
      yAxis: { type: 'value', ...axis },
      series: [{ type: 'bar', data: (bands.data?.items ?? []).map((b) => b.channels), itemStyle: { color: '#38bdf8' }, barMaxWidth: 36 }],
    }),
    [bands.data, t],
  )

  const freqOption = useMemo(
    () => ({
      tooltip: { trigger: 'axis' },
      legend: { textStyle: { color: '#94a3b8' }, top: 0 },
      grid: { left: 8, right: 16, top: 28, bottom: 8, containLabel: true },
      xAxis: { type: 'category', data: (freq.data?.items ?? []).map((f) => f.period), ...axis },
      yAxis: [
        { type: 'value', ...axis },
        { type: 'value', ...axis, splitLine: { show: false } },
      ],
      series: [
        { type: 'bar', name: t('dash.videos'), data: (freq.data?.items ?? []).map((f) => f.videos), itemStyle: { color: '#ef4444' }, barMaxWidth: 18 },
        { type: 'line', name: t('col.views'), yAxisIndex: 1, data: (freq.data?.items ?? []).map((f) => f.total_views), itemStyle: { color: '#f59e0b' }, showSymbol: false },
      ],
    }),
    [freq.data, t],
  )

  const open = (url: string) => api.openExternal(url).catch((e) => toast('error', errorMessage(e)))
  const chartOr = (q: { isLoading: boolean; items?: unknown[] }, node: ReactNode) =>
    q.isLoading ? <Empty>{t('common.loading')}</Empty> : !q.items?.length ? <Empty>{t('common.noData')}</Empty> : node
  const items = <T,>(q: { isLoading: boolean; data?: Sampled<T> }) => ({ isLoading: q.isLoading, items: q.data?.items })
  const sample = countries.data

  return (
    <div className="h-full space-y-4 overflow-y-auto p-5">
      <div className="flex items-center gap-3">
        <h1 className="text-lg font-semibold text-slate-100">{t('market.title')}</h1>
        <span className="text-xs text-slate-500">{t('dash.sampleNote')}</span>
        {sample && sample.sample_size < sample.population && (
          <span className="text-xs text-amber-400/80" data-testid="chart-sample-note">
            {t('market.sampled', { n: integer(sample.sample_size, locale), total: integer(sample.population, locale) })}
          </span>
        )}
      </div>
      <p className="text-xs text-slate-400">{t('market.sourceNote')}</p>
      <div className="grid grid-cols-1 gap-4 xl:grid-cols-3">
        <Card title={t('market.byNiche')} className="xl:col-span-1">
          <div className="p-2">{chartOr({ isLoading: dist.isLoading, items: dist.data?.filter((n) => n.channels > 0) }, <Chart option={nicheOption} height={320} />)}</div>
        </Card>
        <Card title={t('market.countries')}>
          <div className="p-2">{chartOr(items(countries), <Chart option={countryOption} height={320} />)}</div>
          <p className="px-4 pb-3 text-[11px] text-slate-500">{t('col.countryHint')}</p>
        </Card>
        <Card title={t('market.languages')}>
          <div className="p-2">{chartOr(items(languages), <Chart option={languageOption} height={320} />)}</div>
        </Card>
        <Card title={t('market.bands')}>
          <div className="p-2">{chartOr(items(bands), <Chart option={bandOption} height={260} />)}</div>
        </Card>
        <Card title={t('market.frequency')} className="xl:col-span-2">
          <div className="p-2">{chartOr(items(freq), <Chart option={freqOption} height={260} />)}</div>
        </Card>
      </div>
      <div className="grid grid-cols-1 gap-4 xl:grid-cols-2">
        <Card
          title={t('market.topVideos')}
          actions={
            <Select className="h-7 w-32 text-xs" value={metric} onChange={(e) => setMetric(e.target.value as TopMetric)}>
              <option value="views">{t('col.views')}</option>
              <option value="likes">{t('col.likes')}</option>
              <option value="comments">{t('col.comments')}</option>
              <option value="recent">{t('col.published')}</option>
            </Select>
          }
        >
          <div className="max-h-[420px] overflow-y-auto">
            {(top.data ?? []).length === 0 && <Empty>{t('common.noData')}</Empty>}
            {(top.data ?? []).map((v, i) => (
              <div key={v.id} className="flex items-center gap-3 border-t border-slate-800/60 px-4 py-2">
                <span className="w-5 text-right text-xs tabular-nums text-slate-500">{i + 1}</span>
                <Thumb url={v.thumbnail_url} w={64} />
                <div className="min-w-0 flex-1">
                  <button onClick={() => open(v.url)} className="block max-w-full truncate text-left text-sm text-slate-100 hover:text-sky-300">
                    {v.title}
                  </button>
                  <button onClick={() => openChannel(v.channel.id)} className="truncate text-xs text-slate-500 hover:text-slate-300">
                    {v.channel.title}
                  </button>
                </div>
                <SourceBadge source={v.source} />
                <span className="w-16 text-right text-sm tabular-nums text-slate-200">
                  {compact(metric === 'likes' ? v.like_count : metric === 'comments' ? v.comment_count : v.view_count, locale)}
                </span>
              </div>
            ))}
          </div>
        </Card>
        <Card title={t('market.topChannels')}>
          <div className="max-h-[420px] overflow-y-auto">
            {(topCh.data ?? []).length === 0 && <Empty>{t('common.noData')}</Empty>}
            {(topCh.data ?? []).map((c, i) => (
              <button key={c.id} onClick={() => openChannel(c.id)} className="flex w-full items-center gap-3 border-t border-slate-800/60 px-4 py-2 text-left hover:bg-slate-800/30">
                <span className="w-5 text-right text-xs tabular-nums text-slate-500">{i + 1}</span>
                <Avatar url={c.avatar_url} title={c.title} size={28} />
                <span className="min-w-0 flex-1 truncate text-sm text-slate-100">{c.title}</span>
                <SourceBadge source={c.source} />
                <span className="w-16 text-right text-sm tabular-nums text-slate-200">{compact(c.subscriber_count, locale)}</span>
              </button>
            ))}
          </div>
        </Card>
      </div>
      <Card
        title={t('market.smallHits')}
        actions={
          <>
            <Input className="h-7 w-28 text-xs" value={maxSubs} onChange={(e) => setMaxSubs(e.target.value)} aria-label={t('filter.maxSubs')} />
            <Input className="h-7 w-28 text-xs" value={minViews} onChange={(e) => setMinViews(e.target.value)} aria-label={t('filter.minViews')} />
          </>
        }
      >
        <p className="px-4 pt-2 text-xs text-slate-500">{t('market.smallHitsHint', { subs: integer(subsN, locale), views: integer(viewsN, locale) })}</p>
        <div className="max-h-[420px] overflow-y-auto">
          {(hits.data ?? []).length === 0 && <Empty>{t('common.noData')}</Empty>}
          {(hits.data ?? []).map((v) => (
            <div key={v.id} className="flex items-center gap-3 border-t border-slate-800/60 px-4 py-2">
              <Thumb url={v.thumbnail_url} w={64} />
              <div className="min-w-0 flex-1">
                <button onClick={() => open(v.url)} className="block max-w-full truncate text-left text-sm text-slate-100 hover:text-sky-300">
                  {v.title}
                </button>
                <button onClick={() => openChannel(v.channel.id)} className="truncate text-xs text-slate-500 hover:text-slate-300">
                  {v.channel.title} · {compact(v.channel.subscriber_count, locale)} subs
                </button>
              </div>
              <SourceBadge source={v.source} />
              <div className="text-right">
                <div className="text-sm tabular-nums text-slate-200">{compact(v.view_count, locale)}</div>
                <div className="text-[11px] tabular-nums text-emerald-400">{decimal(v.views_per_subscriber, 1, locale)}× subs</div>
              </div>
            </div>
          ))}
        </div>
      </Card>
    </div>
  )
}
