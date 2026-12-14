import type { ReactNode } from 'react'
import { ChevronDown, TriangleExclamationPoint } from 'lucide-react'
import { useT, type MessageKey } from '@/lib/i18n'
import { decimal, elapsed, integer } from '@/lib/format'
import { stateTone } from '@/lib/campaign'
import type { CampaignProgress } from '@/lib/types'
import { Badge, Progress } from './ui'

/** Live numbers come from engine events; every figure is read from the database. */
export function ProgressPanel({ p, name, compact = false, actions }: { p: CampaignProgress; name?: string; compact?: boolean; actions?: ReactNode }) {
  const { t, locale } = useT()
  const jobsTotal = p.jobs.pending + p.jobs.running + p.jobs.done + p.jobs.failed + p.jobs.skipped
  const jobsDone = p.jobs.done + p.jobs.failed + p.jobs.skipped
  const stats: [string, string][] = [
    [t('progress.elapsed'), elapsed(p.elapsed_secs)],
    [t('progress.rate'), decimal(p.channels_per_minute, 1, locale)],
    [t('progress.workers'), String(p.active_workers)],
    [t('progress.requests'), `${integer(p.requests_ok, locale)} · ${integer(p.requests_failed, locale)} ${t('progress.failed')}`],
    [t(p.quota.search ? 'provider.generalQuota' : 'progress.quota'), `${integer(p.quota.used_units, locale)}/${integer(p.quota.daily_limit, locale)}`],
    [t('progress.jobs'), `${integer(p.jobs.pending, locale)} ${t('progress.pending')} · ${integer(p.jobs.running, locale)} ${t('progress.running')} · ${integer(p.jobs.done, locale)} ${t('progress.done')}`],
  ]
  if (p.quota.search) {
    stats.push([t('provider.searchQuota'), `${integer(p.quota.search.used_calls, locale)}/${integer(p.quota.search.daily_limit, locale)}`])
  }
  const breakdown = (
    <dl className="grid grid-cols-2 gap-x-4 gap-y-2 text-xs sm:grid-cols-3">
      {stats.map(([k, v]) => (
        <div key={k} className="min-w-0">
          <dt className="text-slate-400">{k}</dt>
          <dd className="font-medium tabular-nums text-slate-100">{v}</dd>
        </div>
      ))}
    </dl>
  )
  return (
    <section className="rounded-xl border border-navy-700 bg-navy-850 p-4" data-testid="progress-panel">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-sm font-semibold text-slate-100">{t('dash.currentCampaign')}</h2>
        <div className="flex flex-wrap gap-1.5">
          <Badge tone={stateTone(p.state)}>{t(`state.${p.state}` as MessageKey)}</Badge>
          {p.provider === 'mock' && <Badge tone="amber">{t('source.mock')}</Badge>}
        </div>
      </div>
      <p className="mt-2 break-words text-sm text-slate-300">{name ?? `#${p.campaign_id}`}</p>
      <div className="mt-3 flex flex-wrap items-baseline justify-between gap-1 text-xs text-slate-400">
        <span className="tabular-nums">{integer(p.qualified_channels, locale)} / {integer(p.target_channels, locale)} {t('dash.ofTarget')}</span>
        <span className="text-sm font-semibold tabular-nums text-slate-100">{decimal(p.completion_pct, 1, locale)}%</span>
      </div>
      <Progress className="mt-1.5 h-1.5" label={t('dash.completion')} value={p.completion_pct} tone={p.state === 'QUOTA_EXHAUSTED' ? 'amber' : p.state === 'COMPLETED' ? 'green' : 'blue'} />
      <div className="mt-2 text-xs text-slate-400">{t('progress.jobs')} · {integer(jobsDone, locale)} / {integer(jobsTotal, locale)}</div>
      {actions && <div className="mt-3 flex flex-wrap gap-2">{actions}</div>}
      {compact ? (
        <details className="group mt-3 border-t border-navy-700 pt-2">
          <summary className="flex w-fit cursor-pointer list-none items-center gap-1.5 rounded text-xs font-medium text-slate-300 hover:text-slate-50 focus-visible:outline-2 focus-visible:outline-sky-400">
            <ChevronDown className="size-3.5 -rotate-90 group-open:rotate-0" aria-hidden="true" />
            {t('progress.details')}
          </summary>
          <div className="mt-3">{breakdown}</div>
        </details>
      ) : <div className="mt-4 border-t border-navy-700 pt-3">{breakdown}</div>}
      {(p.last_error || p.finish_reason) && (
        <div className="mt-2 flex items-start gap-2 rounded-md border border-[#1e2a3d] bg-[#070b14]/50 px-2.5 py-1.5 text-[11px]">
          {p.last_error && <TriangleExclamationPoint className="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-400" />}
          <span className="text-slate-300">
            {p.last_error ? `${t('progress.lastError')}: ${p.last_error}` : `${t('progress.finished')}: ${p.finish_reason}`}
          </span>
        </div>
      )}
    </section>
  )
}
