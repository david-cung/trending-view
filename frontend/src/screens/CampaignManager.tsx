import { useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Copy, Pause, Play, Plus, RotateCcw, Square, Trash } from 'lucide-react'
import { api } from '@/lib/ipc'
import { useT, type MessageKey } from '@/lib/i18n'
import { useUi } from '@/store/ui'
import { errorMessage, invalidateCampaigns, useAppInfo, useCampaigns, useProgress } from '@/lib/queries'
import { canPause, canStop, defaultConfig, parseKeywords, stateTone, STARTABLE_STATES } from '@/lib/campaign'
import { cn, dateTime, integer } from '@/lib/format'
import type { CampaignConfig, CampaignRow } from '@/lib/types'
import { Badge, Button, Card, Dialog, Empty, Field, Input, Select } from '@/components/ui'
import { AdvancedCampaignFields, NicheSelect, RegionSelect, TargetInput } from '@/components/CampaignForm'
import { ProgressPanel } from '@/components/ProgressPanel'
import { ExportMenu } from '@/components/ExportMenu'

export function CampaignManager() {
  const { t, locale } = useT()
  const campaigns = useCampaigns()
  const selectedId = useUi((s) => s.campaignId)
  const select = useUi((s) => s.setCampaignId)
  const [creating, setCreating] = useState(false)
  const selected = campaigns.data?.find((c) => c.id === selectedId) ?? null

  return (
    <div className="grid h-full min-h-0 grid-cols-[minmax(340px,420px)_1fr] gap-4 p-5">
      <Card
        className="flex min-h-0 flex-col"
        title={t('campaign.title')}
        actions={
          <Button size="sm" variant="primary" onClick={() => setCreating(true)}>
            <Plus className="h-3.5 w-3.5" />
            {t('campaign.new')}
          </Button>
        }
      >
        <div className="min-h-0 flex-1 overflow-y-auto">
          {campaigns.data?.length === 0 && <Empty>{t('campaign.none')}</Empty>}
          {(campaigns.data ?? []).map((c) => (
            <button
              key={c.id}
              onClick={() => select(c.id)}
              className={cn('flex w-full flex-col gap-1 border-b border-slate-800/70 px-4 py-2.5 text-left hover:bg-slate-800/40', c.id === selectedId && 'bg-slate-800/70')}
            >
              <div className="flex items-center gap-2">
                <span className="text-xs text-slate-500">#{c.id}</span>
                <span className="min-w-0 flex-1 truncate text-sm font-medium text-slate-100">{c.name}</span>
                <Badge tone={stateTone(c.state)}>{t(`state.${c.state}` as MessageKey)}</Badge>
              </div>
              <div className="flex gap-3 text-[11px] text-slate-500">
                <span>
                  {integer(c.qualified_channels, locale)}/{integer(c.target_channels, locale)} {t('dash.qualified').toLowerCase()}
                </span>
                <span>
                  {integer(c.discovered_videos, locale)} {t('dash.videos').toLowerCase()}
                </span>
                {c.provider === 'mock' && <span className="text-amber-400">{t('source.mock')}</span>}
                <span className="ml-auto">{dateTime(c.created_at, locale)}</span>
              </div>
            </button>
          ))}
        </div>
      </Card>
      <div className="min-h-0 overflow-y-auto">{selected ? <CampaignDetail c={selected} /> : <Empty>{t('campaign.select')}</Empty>}</div>
      <NewCampaignDialog open={creating} onClose={() => setCreating(false)} />
    </div>
  )
}

function CampaignDetail({ c }: { c: CampaignRow }) {
  const { t, locale } = useT()
  const qc = useQueryClient()
  const toast = useUi((s) => s.toast)
  const select = useUi((s) => s.setCampaignId)
  const info = useAppInfo()
  const progress = useProgress(c.id)
  const [jobStatus, setJobStatus] = useState('')
  const [confirmDelete, setConfirmDelete] = useState(false)
  const kw = useQuery({ queryKey: ['campaign-keywords', c.id], queryFn: () => api.campaignKeywords(c.id), refetchInterval: 5000 })
  const jobs = useQuery({ queryKey: ['campaign-jobs', c.id, jobStatus], queryFn: () => api.campaignJobs(c.id, jobStatus || null, 200), refetchInterval: 5000 })
  const state = progress.data?.state ?? c.state
  const providerKind =
    info.data?.provider.kind === 'mock' ? 'mock' : info.data?.provider.kind === 'yt_dlp' ? 'yt_dlp' : 'youtube_data_api_v3'
  const mismatch = c.provider !== providerKind

  const run = async (fn: () => Promise<unknown>, ok?: string) => {
    try {
      await fn()
      if (ok) toast('success', ok)
    } catch (e) {
      toast('error', errorMessage(e))
    } finally {
      invalidateCampaigns(qc)
      qc.invalidateQueries({ queryKey: ['campaign-jobs', c.id] })
    }
  }

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-2">
        <h2 className="mr-2 text-lg font-semibold text-slate-100">{c.name}</h2>
        {mismatch && <Badge tone="amber">{t('campaign.providerMismatch')}</Badge>}
        <div className="ml-auto flex flex-wrap gap-2">
          {STARTABLE_STATES.includes(state) && state !== 'COMPLETED' && (
            <Button size="sm" variant="success" onClick={() => run(() => api.startCampaign(c.id))} disabled={mismatch}>
              <Play className="h-3.5 w-3.5" />
              {state === 'CREATED' ? t('dash.start') : t('dash.resume')}
            </Button>
          )}
          <Button size="sm" variant="warning" disabled={!canPause(state)} onClick={() => run(() => api.pauseCampaign(c.id))}>
            <Pause className="h-3.5 w-3.5" />
            {t('dash.pause')}
          </Button>
          <Button size="sm" variant="danger" disabled={!canStop(state)} onClick={() => run(() => api.stopCampaign(c.id))}>
            <Square className="h-3.5 w-3.5" />
            {t('dash.stop')}
          </Button>
          <Button size="sm" variant="outline" disabled={(progress.data?.jobs.failed ?? 0) === 0} onClick={() => run(async () => toast('info', `${await api.retryFailedJobs(c.id)} jobs requeued`))}>
            <RotateCcw className="h-3.5 w-3.5" />
            {t('campaign.retry')}
          </Button>
          <Button size="sm" variant="outline" onClick={() => run(async () => select((await api.duplicateCampaign(c.id)).id))}>
            <Copy className="h-3.5 w-3.5" />
            {t('campaign.duplicate')}
          </Button>
          <ExportMenu label={t('campaign.exportChannels')} scope={() => ({ entity: 'channels', query: { campaign_id: c.id, campaign_status: 'qualified', include_hidden: true } })} />
          <ExportMenu label={t('campaign.exportVideos')} scope={() => ({ entity: 'videos', query: { campaign_id: c.id, include_hidden: true } })} />
          <Button size="sm" variant="ghost" onClick={() => setConfirmDelete(true)} disabled={['RUNNING', 'QUEUED', 'PAUSING', 'STOPPING'].includes(state)} title={t('common.delete')}>
            <Trash className="h-3.5 w-3.5" />
          </Button>
        </div>
      </div>
      {progress.data && <ProgressPanel p={progress.data} name={c.name} />}
      <div className="grid grid-cols-1 gap-4 xl:grid-cols-2">
        <Card title={`${t('campaign.keywords')} (${kw.data?.keywords.length ?? 0})`}>
          <div className="max-h-72 overflow-y-auto">
            <table className="w-full text-xs">
              <thead className="text-left text-slate-500">
                <tr>
                  <th className="px-4 py-1.5 font-medium">{t('campaign.keywords')}</th>
                  <th className="px-2 py-1.5 font-medium">{t('col.source')}</th>
                  <th className="px-4 py-1.5 text-right font-medium">{t('campaign.checkpoints')}</th>
                </tr>
              </thead>
              <tbody>
                {(kw.data?.keywords ?? []).map((k) => {
                  const cps = kw.data?.checkpoints.filter((cp) => cp.keyword === k.keyword) ?? []
                  return (
                    <tr key={k.keyword} className="border-t border-slate-800/60">
                      <td className="px-4 py-1.5 text-slate-200">{k.keyword}</td>
                      <td className="px-2 py-1.5 text-slate-500">{k.source}</td>
                      <td className="px-4 py-1.5 text-right text-slate-400">
                        {cps.map((cp) => `${cp.search_kind}: ${cp.pages_fetched} ${t('campaign.pages')}${cp.exhausted ? ` · ${t('campaign.exhausted')}` : ''}`).join(' | ') || '—'}
                      </td>
                    </tr>
                  )
                })}
              </tbody>
            </table>
          </div>
        </Card>
        <Card
          title={t('campaign.jobs')}
          actions={
            <Select className="h-7 w-32 text-xs" value={jobStatus} onChange={(e) => setJobStatus(e.target.value)} aria-label={t('col.status')}>
              <option value="">{t('common.all')}</option>
              {['pending', 'running', 'done', 'failed', 'skipped'].map((s) => (
                <option key={s} value={s}>
                  {s}
                </option>
              ))}
            </Select>
          }
        >
          <div className="max-h-72 overflow-y-auto">
            {(jobs.data ?? []).length === 0 && <Empty>{t('common.noData')}</Empty>}
            {(jobs.data ?? []).map((j) => (
              <div key={j.id} className="flex items-center gap-2 border-t border-slate-800/60 px-4 py-1.5 text-xs">
                <Badge tone={j.status === 'done' ? 'green' : j.status === 'failed' ? 'red' : j.status === 'running' ? 'blue' : 'slate'}>{j.status}</Badge>
                <span className="min-w-0 flex-1 truncate text-slate-300" title={j.last_error ?? j.summary}>
                  {j.summary}
                  {j.last_error && <span className="text-rose-300"> — {j.last_error}</span>}
                </span>
                <span className="tabular-nums text-slate-500">
                  {j.attempts}/{j.max_attempts}
                </span>
                <span className="tabular-nums text-slate-500">{j.result_count ?? ''}</span>
              </div>
            ))}
          </div>
        </Card>
      </div>
      <Card title="Config">
        <pre className="max-h-64 overflow-auto px-4 py-3 text-[11px] text-slate-400">{JSON.stringify(c.config, null, 2)}</pre>
      </Card>
      <Dialog
        open={confirmDelete}
        onClose={() => setConfirmDelete(false)}
        title={t('common.delete')}
        footer={
          <>
            <Button variant="ghost" onClick={() => setConfirmDelete(false)}>
              {t('common.cancel')}
            </Button>
            <Button
              variant="danger"
              onClick={() =>
                run(async () => {
                  await api.deleteCampaign(c.id)
                  select(null)
                  setConfirmDelete(false)
                })
              }
            >
              {t('common.delete')}
            </Button>
          </>
        }
      >
        <p className="text-sm text-slate-300">{t('campaign.deleteConfirm')}</p>
        <p className="mt-2 text-xs text-slate-500">
          {integer(c.discovered_channels, locale)} {t('dash.channels').toLowerCase()} · {integer(c.discovered_videos, locale)} {t('dash.videos').toLowerCase()}
        </p>
      </Dialog>
    </div>
  )
}

function NewCampaignDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { t } = useT()
  const qc = useQueryClient()
  const niche = useUi((s) => s.niche)
  const select = useUi((s) => s.setCampaignId)
  const toast = useUi((s) => s.toast)
  const [config, setConfig] = useState<CampaignConfig>(() => defaultConfig(niche))
  const [keywordText, setKeywordText] = useState('')
  const [startNow, setStartNow] = useState(true)
  const [busy, setBusy] = useState(false)

  const submit = async () => {
    setBusy(true)
    try {
      const seeds = parseKeywords(keywordText)
      const name = config.name.trim() || [config.niche_slug ?? seeds[0] ?? 'campaign', config.region_code ?? ''].filter(Boolean).join(' · ')
      const created = await api.createCampaign({ ...config, name, seed_keywords: seeds })
      if (startNow) await api.startCampaign(created.id)
      select(created.id)
      toast('success', `${t('campaign.created_ok')}: ${created.name}`)
      onClose()
    } catch (e) {
      toast('error', errorMessage(e))
    } finally {
      setBusy(false)
      invalidateCampaigns(qc)
    }
  }

  return (
    <Dialog
      open={open}
      onClose={onClose}
      wide
      title={t('campaign.new')}
      footer={
        <>
          <label className="mr-auto inline-flex items-center gap-2 text-sm text-slate-300">
            <input type="checkbox" className="accent-red-500" checked={startNow} onChange={(e) => setStartNow(e.target.checked)} />
            {t('dash.start')}
          </label>
          <Button variant="ghost" onClick={onClose}>
            {t('common.cancel')}
          </Button>
          <Button variant="primary" onClick={submit} disabled={busy}>
            {t('common.save')}
          </Button>
        </>
      }
    >
      <div className="grid gap-4">
        <div className="grid grid-cols-1 gap-3 md:grid-cols-4">
          <Field label={t('campaign.name')} className="md:col-span-1">
            <Input value={config.name} maxLength={120} onChange={(e) => setConfig({ ...config, name: e.target.value })} />
          </Field>
          <RegionSelect config={config} onChange={setConfig} />
          <NicheSelect config={config} onChange={setConfig} />
          <TargetInput config={config} onChange={setConfig} />
        </div>
        <AdvancedCampaignFields
          config={config}
          onChange={setConfig}
          keywordText={keywordText}
          onKeywordText={setKeywordText}
          showNiche={false}
        />
      </div>
    </Dialog>
  )
}
