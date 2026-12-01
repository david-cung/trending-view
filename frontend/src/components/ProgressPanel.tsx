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
    <div className="rounded-lg border border-[#1e2a3d] bg-[#0d1524]/90 p-3" data-testid="progress-panel">
      <div className="flex flex-wrap items-center gap-2">
        <span className="text-[10px] font-semibold uppercase tracking-wider text-slate-500">{t('dash.currentCampaign')}</span>
        <span className="truncate text-[13px] font-semibold text-slate-100">{name ?? `#${p.campaign_id}`}</span>
        <Badge tone={stateTone(p.state)}>{t(`state.${p.state}` as MessageKey)}</Badge>
        {p.provider === 'mock' && <Badge tone="amber">{t('source.mock')}</Badge>}
        <span className="ml-auto text-[11px] tabular-nums text-slate-400">
          {integer(p.qualified_channels, locale)} / {integer(p.target_channels, locale)} {t('dash.ofTarget')}
        </span>
      </div>
      <Progress className="mt-2" value={p.completion_pct} tone={p.state === 'QUOTA_EXHAUSTED' ? 'amber' : p.state === 'COMPLETED' ? 'green' : 'red'} />
      <div className="mt-1 flex justify-between text-[10px] text-slate-500">
        <span>
          {t('progress.jobs')}: {integer(jobsDone, locale)} / {integer(jobsTotal, locale)}
        </span>
        <span>{decimal(p.completion_pct, 1, locale)}%</span>
      </div>
      <dl className="mt-2.5 grid grid-cols-2 gap-x-3 gap-y-1.5 text-[11px] md:grid-cols-3 xl:grid-cols-6">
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
        <div className="mt-2 flex items-start gap-2 rounded-md border border-[#1e2a3d] bg-[#070b14]/50 px-2.5 py-1.5 text-[11px]">
          {p.last_error && <TriangleExclamationPoint className="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-400" />}
          <span className="text-slate-300">
            {p.last_error ? `${t('progress.lastError')}: ${p.last_error}` : `${t('progress.finished')}: ${p.finish_reason}`}
          </span>
        </div>
      )}
    </div>
  )
}
