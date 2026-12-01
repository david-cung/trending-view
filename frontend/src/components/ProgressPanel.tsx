import { TriangleExclamationPoint } from 'lucide-react'
import { useT, type MessageKey } from '@/lib/i18n'
import { decimal, elapsed, integer } from '@/lib/format'
import { stateTone } from '@/lib/campaign'
import type { CampaignProgress } from '@/lib/types'
import { Badge, Progress } from './ui'

/** Live numbers come from engine events; every figure is read from the database. */
export function ProgressPanel({ p, name }: { p: CampaignProgress; name?: string }) {
  const { t, locale } = useT()
  const jobsTotal = p.jobs.pending + p.jobs.running + p.jobs.done + p.jobs.failed + p.jobs.skipped
  const jobsDone = p.jobs.done + p.jobs.failed + p.jobs.skipped
  const stats: [string, string][] = [
    [t('progress.elapsed'), elapsed(p.elapsed_secs)],
    [t('progress.rate'), decimal(p.channels_per_minute, 1, locale)],
    [t('progress.workers'), String(p.active_workers)],
    [t('progress.requests'), `${integer(p.requests_ok, locale)} · ${integer(p.requests_failed, locale)} ${t('progress.failed')}`],
    [t('progress.quota'), `${integer(p.quota_units_used, locale)} (${integer(p.quota.used_units, locale)}/${integer(p.quota.daily_limit, locale)} today)`],
    [t('progress.jobs'), `${integer(p.jobs.pending, locale)} ${t('progress.pending')} · ${integer(p.jobs.running, locale)} ${t('progress.running')} · ${integer(p.jobs.done, locale)} ${t('progress.done')}`],
  ]
  return (
    <div className="rounded-xl border border-slate-800 bg-slate-900/60 p-4" data-testid="progress-panel">
      <div className="flex flex-wrap items-center gap-2">
        <span className="text-[11px] font-semibold uppercase tracking-wider text-slate-500">{t('dash.currentCampaign')}</span>
        <span className="truncate text-sm font-semibold text-slate-100">{name ?? `#${p.campaign_id}`}</span>
        <Badge tone={stateTone(p.state)}>{t(`state.${p.state}` as MessageKey)}</Badge>
        {p.provider === 'mock' && <Badge tone="amber">{t('source.mock')}</Badge>}
        <span className="ml-auto text-xs tabular-nums text-slate-400">
          {integer(p.qualified_channels, locale)} / {integer(p.target_channels, locale)} {t('dash.ofTarget')}
        </span>
      </div>
      <Progress className="mt-3" value={p.completion_pct} tone={p.state === 'QUOTA_EXHAUSTED' ? 'amber' : p.state === 'COMPLETED' ? 'green' : 'red'} />
      <div className="mt-1 flex justify-between text-[11px] text-slate-500">
        <span>
          {t('progress.jobs')}: {integer(jobsDone, locale)} / {integer(jobsTotal, locale)}
        </span>
        <span>{decimal(p.completion_pct, 1, locale)}%</span>
      </div>
      <dl className="mt-3 grid grid-cols-2 gap-x-4 gap-y-2 text-xs md:grid-cols-3 xl:grid-cols-6">
        {stats.map(([k, v]) => (
          <div key={k} className="min-w-0">
            <dt className="text-slate-500">{k}</dt>
            <dd className="truncate tabular-nums text-slate-200" title={v}>
              {v}
            </dd>
          </div>
        ))}
      </dl>
      {(p.last_error || p.finish_reason) && (
        <div className="mt-3 flex items-start gap-2 rounded-md border border-slate-800 bg-slate-950/50 px-3 py-2 text-xs">
          {p.last_error && <TriangleExclamationPoint className="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-400" />}
          <span className="text-slate-300">
            {p.last_error ? `${t('progress.lastError')}: ${p.last_error}` : `${t('progress.finished')}: ${p.finish_reason}`}
          </span>
        </div>
      )}
    </div>
  )
}
