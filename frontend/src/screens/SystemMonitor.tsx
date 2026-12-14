import { useMemo, useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { api } from '@/lib/ipc'
import { useT } from '@/lib/i18n'
import { useUi } from '@/store/ui'
import { errorMessage } from '@/lib/queries'
import { bytes, dateTime, decimal, elapsed, integer } from '@/lib/format'
import type { SystemSnapshot } from '@/lib/types'
import { Badge, Button, Card, Empty, Progress, Stat, Switch } from '@/components/ui'
import { Chart } from '@/components/Chart'

const HISTORY = 120

interface Sampled {
  snapshot: SystemSnapshot
  history: { ts: number; mem: number; cpu: number }[]
}

export function SystemMonitor() {
  const { t, locale } = useT()
  const toast = useUi((s) => s.toast)
  const [errorsOnly, setErrorsOnly] = useState(false)
  const qc = useQueryClient()
  const query = useQuery({
    queryKey: ['system'],
    queryFn: async (): Promise<Sampled> => {
      const snapshot = await api.systemSnapshot()
      const prev = qc.getQueryData<Sampled>(['system'])?.history ?? []
      const r = snapshot.resources
      const point = r ? [{ ts: Date.now(), mem: r.total_memory_bytes / 1048576, cpu: r.total_cpu_percent }] : []
      return { snapshot, history: [...prev.slice(-(HISTORY - 1)), ...point] }
    },
    refetchInterval: 2000,
  })
  const history = useMemo(() => query.data?.history ?? [], [query.data])
  const logs = useQuery({ queryKey: ['provider-logs', errorsOnly], queryFn: () => api.providerLogs(errorsOnly, 200), refetchInterval: 5000 })

  const option = useMemo(
    () => ({
      tooltip: { trigger: 'axis' },
      legend: { textStyle: { color: '#94a3b8' }, top: 0 },
      grid: { left: 8, right: 16, top: 28, bottom: 8, containLabel: true },
      xAxis: { type: 'time', axisLine: { lineStyle: { color: '#334155' } } },
      yAxis: [
        { type: 'value', name: 'MiB', splitLine: { lineStyle: { color: '#1e293b' } } },
        { type: 'value', name: 'CPU %', splitLine: { show: false } },
      ],
      series: [
        { type: 'line', name: t('sys.memory'), showSymbol: false, data: history.map((p) => [p.ts, Math.round(p.mem)]), color: '#38bdf8' },
        { type: 'line', name: t('sys.cpu'), yAxisIndex: 1, showSymbol: false, data: history.map((p) => [p.ts, Math.round(p.cpu * 10) / 10]), color: '#ef4444' },
      ],
    }),
    [history, t],
  )

  const s: SystemSnapshot | undefined = query.data?.snapshot
  if (!s) return <Empty>{query.isError ? errorMessage(query.error) : t('common.loading')}</Empty>
  const r = s.resources
  const w = s.runtime.writer

  return (
    <div className="h-full space-y-4 overflow-y-auto p-5">
      <div className="flex items-center gap-3">
        <h1 className="text-lg font-semibold text-slate-100">{t('sys.title')}</h1>
        <span className="text-xs text-slate-500">
          {t('sys.uptime')}: {elapsed(s.uptime_secs)}
        </span>
      </div>
      <div className="grid grid-cols-2 gap-3 xl:grid-cols-4">
        <Stat tone="blue" label={t('sys.total')} value={r ? bytes(r.total_memory_bytes) : '—'} sub={r ? `${t('sys.core')}: ${bytes(r.core.memory_bytes)}` : t('sys.unavailable')} />
        <Stat tone="red" label={t('sys.cpu')} value={r ? `${decimal(r.total_cpu_percent, 1, locale)}%` : '—'} sub={r ? `${r.cpu_count} logical CPUs` : undefined} />
        <Stat tone="green" label={t('sys.workers')} value={`${s.runtime.active_workers}/${s.runtime.max_workers}`} sub={`${s.runtime.running_campaigns} running campaigns`} />
        <Stat tone="amber" label={t(s.quota.search ? 'provider.generalQuota' : 'provider.quota')} value={`${integer(s.quota.used_units, locale)}`} sub={`/ ${integer(s.quota.daily_limit, locale)} · ${s.quota.day}`} />
        {s.quota.search && (
          <Stat tone="amber" label={t('provider.searchQuota')} value={integer(s.quota.search.used_calls, locale)} sub={`/ ${integer(s.quota.search.daily_limit, locale)} · ${s.quota.day}`} />
        )}
      </div>
      <Card title={`${t('sys.memory')} & ${t('sys.cpu')}`}>
        <div className="p-2">{history.length > 1 ? <Chart option={option} height={220} /> : <Empty>{t('common.loading')}</Empty>}</div>
        {r && <p className="px-4 pb-3 text-[11px] text-slate-500">{r.coverage_note}</p>}
      </Card>
      <div className="grid grid-cols-1 gap-4 xl:grid-cols-3">
        <Card title={t('sys.children')}>
          <div className="space-y-1 p-4 text-xs">
            {r ? (
              <>
                <div className="flex justify-between text-slate-300">
                  <span>
                    {t('sys.core')} · {r.core.name} ({r.core.pid})
                  </span>
                  <span className="tabular-nums">{bytes(r.core.memory_bytes)}</span>
                </div>
                {r.children.map((c) => (
                  <div key={c.pid} className="flex justify-between text-slate-400">
                    <span className="truncate">
                      {c.name} ({c.pid})
                    </span>
                    <span className="tabular-nums">{bytes(c.memory_bytes)}</span>
                  </div>
                ))}
                {r.children.length === 0 && <p className="text-slate-500">—</p>}
              </>
            ) : (
              <p className="text-slate-500">{t('sys.unavailable')}</p>
            )}
          </div>
        </Card>
        <Card title={t('sys.writer')}>
          <dl className="grid grid-cols-2 gap-2 p-4 text-xs">
            <dt className="text-slate-500">{t('sys.queue')}</dt>
            <dd className="text-right tabular-nums text-slate-200">
              {w.queue_len}/{w.queue_capacity}
            </dd>
            <dd className="col-span-2">
              <Progress value={(w.queue_len / Math.max(1, w.queue_capacity)) * 100} tone="blue" />
            </dd>
            <dt className="text-slate-500">{t('sys.commits')}</dt>
            <dd className="text-right tabular-nums text-slate-200">{integer(w.commits, locale)}</dd>
            <dt className="text-slate-500">{t('sys.records')}</dt>
            <dd className="text-right tabular-nums text-slate-200">{integer(w.records, locale)}</dd>
            <dt className="text-slate-500">ops / failed</dt>
            <dd className="text-right tabular-nums text-slate-200">
              {integer(w.ops, locale)} / {integer(w.failed_ops, locale)}
            </dd>
            <dt className="text-slate-500">busy</dt>
            <dd className="text-right tabular-nums text-slate-200">{elapsed(Math.round(w.busy_ms / 1000))}</dd>
          </dl>
        </Card>
        <Card
          title={t('sys.database')}
          actions={
            <Button size="sm" variant="outline" onClick={() => api.checkpoint().then(() => query.refetch()).catch((e) => toast('error', errorMessage(e)))}>
              {t('sys.checkpoint')}
            </Button>
          }
        >
          <dl className="grid grid-cols-2 gap-2 p-4 text-xs">
            <dt className="text-slate-500">DB</dt>
            <dd className="text-right tabular-nums text-slate-200">{bytes(s.database.db_bytes)}</dd>
            <dt className="text-slate-500">{t('sys.wal')}</dt>
            <dd className="text-right tabular-nums text-slate-200">{bytes(s.database.wal_bytes)}</dd>
            <dt className="text-slate-500">pages</dt>
            <dd className="text-right tabular-nums text-slate-200">
              {integer(s.database.page_count, locale)} × {bytes(s.database.page_size)}
            </dd>
            <dt className="text-slate-500">free pages</dt>
            <dd className="text-right tabular-nums text-slate-200">{integer(s.database.freelist_count, locale)}</dd>
            <dt className="text-slate-500">
              {t('sys.requests')} ({t('sys.lastMinute')})
            </dt>
            <dd className="text-right tabular-nums text-slate-200">
              {s.requests.ok_last_minute} ok · {s.requests.errors_last_minute} err
            </dd>
            <dt className="text-slate-500">
              {t('sys.requests')} ({t('sys.lastHour')})
            </dt>
            <dd className="text-right tabular-nums text-slate-200">
              {s.requests.ok_last_hour} ok · {s.requests.errors_last_hour} err
            </dd>
            <dt className="text-slate-500">{t('sys.latency')}</dt>
            <dd className="text-right tabular-nums text-slate-200">{s.requests.avg_latency_ms_last_hour === null ? '—' : `${Math.round(s.requests.avg_latency_ms_last_hour)} ms`}</dd>
          </dl>
        </Card>
      </div>
      <Card title={t('sys.logs')} actions={<Switch checked={errorsOnly} onChange={setErrorsOnly} label={<span className="text-xs">{t('sys.errorsOnly')}</span>} />}>
        <div className="max-h-96 overflow-y-auto">
          {(logs.data ?? []).length === 0 && <Empty>{t('common.noData')}</Empty>}
          {(logs.data ?? []).map((l) => (
            <div key={l.id} className="grid grid-cols-[150px_70px_150px_1fr_70px_70px] items-center gap-2 border-t border-slate-800/60 px-4 py-1.5 text-xs">
              <span className="text-slate-500">{dateTime(l.created_at, locale)}</span>
              <Badge tone={l.status === 'ok' ? 'green' : 'red'}>{l.status}</Badge>
              <span className="truncate text-slate-300">{l.operation}</span>
              <span className="truncate text-slate-400" title={l.message ?? ''}>
                {l.error_code ? `${l.error_code}: ` : ''}
                {l.message ?? (l.item_count !== null ? `${l.item_count} items` : '')}
                {l.campaign_id ? ` · #${l.campaign_id}` : ''}
              </span>
              <span className="text-right tabular-nums text-slate-500">{l.quota_cost}u</span>
              <span className="text-right tabular-nums text-slate-500">{l.duration_ms} ms</span>
            </div>
          ))}
        </div>
      </Card>
    </div>
  )
}
