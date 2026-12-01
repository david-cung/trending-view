import { useEffect, useMemo, useState } from 'react'
import { ChevronDown, ChevronRight, Pause, Play, Search, Square } from 'lucide-react'
import { api } from '@/lib/ipc'
import { useT } from '@/lib/i18n'
import { useUi } from '@/store/ui'
import { errorMessage, invalidateCampaigns, useAppInfo, useCampaigns, useOverview, useProgress } from '@/lib/queries'
import { useQueryClient } from '@tanstack/react-query'
import { canPause, canStop, defaultConfig, parseKeywords, STARTABLE_STATES } from '@/lib/campaign'
import { integer, percent } from '@/lib/format'
import type { CampaignConfig } from '@/lib/types'
import { Button, Input, Select, Stat } from '@/components/ui'
import { AdvancedCampaignFields, NicheSelect, RegionSelect, TargetInput } from '@/components/CampaignForm'
import { ProgressPanel } from '@/components/ProgressPanel'
import { ChannelTable } from '@/components/ChannelTable'

export function Dashboard() {
  const { t, locale } = useT()
  const qc = useQueryClient()
  const niche = useUi((s) => s.niche)
  const campaignId = useUi((s) => s.campaignId)
  const setCampaignId = useUi((s) => s.setCampaignId)
  const toast = useUi((s) => s.toast)
  const info = useAppInfo()
  const overview = useOverview()
  const campaigns = useCampaigns()
  const progress = useProgress(campaignId)
  const [config, setConfig] = useState<CampaignConfig>(() => defaultConfig(niche))
  const [keywordText, setKeywordText] = useState('')
  const [advanced, setAdvanced] = useState(false)
  const [busy, setBusy] = useState(false)
  const [search, setSearch] = useState('')
  const [debounced, setDebounced] = useState('')
  const [statusFilter, setStatusFilter] = useState<string>('')

  const [prevNiche, setPrevNiche] = useState(niche)
  if (niche !== prevNiche) {
    setPrevNiche(niche)
    setConfig((c) => ({ ...c, niche_slug: niche }))
  }
  useEffect(() => {
    const h = setTimeout(() => setDebounced(search.trim()), 250)
    return () => clearTimeout(h)
  }, [search])
  useEffect(() => {
    if (campaignId === null && campaigns.data?.length) setCampaignId(campaigns.data[0].id)
  }, [campaignId, campaigns.data, setCampaignId])

  const current = campaigns.data?.find((c) => c.id === campaignId) ?? null
  const p = progress.data
  const state = p?.state ?? current?.state

  const run = async (fn: () => Promise<unknown>) => {
    setBusy(true)
    try {
      await fn()
    } catch (e) {
      toast('error', errorMessage(e))
    } finally {
      setBusy(false)
      invalidateCampaigns(qc)
    }
  }

  const start = () =>
    run(async () => {
      const seeds = parseKeywords(keywordText)
      const name = config.name || [config.niche_slug ?? seeds[0] ?? 'campaign', config.region_code ?? ''].filter(Boolean).join(' · ')
      const created = await api.createCampaign({ ...config, name, seed_keywords: seeds })
      setCampaignId(created.id)
      await api.startCampaign(created.id)
      toast('success', `${t('campaign.created_ok')}: ${created.name}`)
    })

  const tableQuery = useMemo(
    () => ({
      search: debounced || null,
      campaign_id: campaignId,
      campaign_status: statusFilter || null,
      niche_slug: campaignId ? null : niche,
    }),
    [debounced, campaignId, statusFilter, niche],
  )

  const isMock = info.data?.provider.kind === 'mock'
  const channels = p?.discovered_channels ?? overview.data?.channels ?? 0
  const videos = p?.discovered_videos ?? overview.data?.videos ?? 0

  return (
    <div className="flex h-full min-h-0 flex-col gap-4 overflow-y-auto p-5">
      <section className="rounded-xl border border-slate-800 bg-slate-900/60 p-4">
        <div className="grid grid-cols-1 items-end gap-3 md:grid-cols-[1fr_1.3fr_1fr_auto]">
          <RegionSelect config={config} onChange={setConfig} />
          <NicheSelect config={config} onChange={setConfig} />
          <TargetInput config={config} onChange={setConfig} />
          <div className="flex gap-2">
            <Button variant="primary" onClick={start} disabled={busy} data-testid="start-campaign">
              <Play className="h-4 w-4" />
              {t('dash.start')}
            </Button>
            {current && state && STARTABLE_STATES.includes(state) && state !== 'COMPLETED' && state !== 'CREATED' && (
              <Button variant="success" onClick={() => run(() => api.startCampaign(current.id))} disabled={busy}>
                <Play className="h-4 w-4" />
                {t('dash.resume')}
              </Button>
            )}
            <Button variant="warning" onClick={() => current && run(() => api.pauseCampaign(current.id))} disabled={busy || !current || !state || !canPause(state)}>
              <Pause className="h-4 w-4" />
              {t('dash.pause')}
            </Button>
            <Button variant="danger" onClick={() => current && run(() => api.stopCampaign(current.id))} disabled={busy || !current || !state || !canStop(state)}>
              <Square className="h-4 w-4" />
              {t('dash.stop')}
            </Button>
          </div>
        </div>
        <button className="mt-3 inline-flex items-center gap-1 text-xs font-medium text-slate-400 hover:text-slate-200" onClick={() => setAdvanced((a) => !a)}>
          {advanced ? <ChevronDown className="h-3.5 w-3.5" /> : <ChevronRight className="h-3.5 w-3.5" />}
          {t('dash.advanced')}
        </button>
        {advanced && (
          <div className="mt-3">
            <AdvancedCampaignFields config={config} onChange={setConfig} keywordText={keywordText} onKeywordText={setKeywordText} />
          </div>
        )}
        {isMock && <p className="mt-3 text-xs text-amber-300/90">{t('provider.mockHint')}</p>}
      </section>

      <div className="grid grid-cols-2 gap-3 xl:grid-cols-4">
        <Stat tone="red" label={t('dash.channels')} value={integer(channels, locale)} sub={p ? t('dash.discovered') : undefined} />
        <Stat tone="blue" label={t('dash.videos')} value={integer(videos, locale)} sub={p ? t('dash.discovered') : undefined} />
        <Stat tone="green" label={t('dash.qualified')} value={p ? integer(p.qualified_channels, locale) : '—'} sub={p ? `${integer(p.channels_with_video, locale)} ${t('dash.withVideo')}` : undefined} />
        <Stat tone="amber" label={t('dash.completion')} value={p ? percent(p.completion_pct / 100, 0, locale) : '—'} sub={p ? `${integer(p.qualified_channels, locale)} / ${integer(p.target_channels, locale)} ${t('dash.ofTarget')}` : undefined} />
      </div>

      {p ? <ProgressPanel p={p} name={current?.name} /> : <div className="rounded-xl border border-dashed border-slate-800 p-4 text-sm text-slate-500">{t('dash.noCampaign')}</div>}

      <div className="min-h-[480px] flex-1">
        <ChannelTable
          query={tableQuery}
          showCampaignStatus={campaignId !== null}
          toolbar={
            <>
              <div className="relative w-72">
                <Search className="pointer-events-none absolute left-2.5 top-2 h-3.5 w-3.5 text-slate-500" />
                <Input className="h-8 pl-8 text-xs" placeholder={t('dash.searchPlaceholder')} value={search} onChange={(e) => setSearch(e.target.value)} aria-label={t('common.search')} />
              </div>
              <Select className="h-8 w-56 text-xs" value={campaignId ?? ''} onChange={(e) => setCampaignId(e.target.value ? Number(e.target.value) : null)} aria-label={t('filter.campaign')}>
                <option value="">{t('common.all')}</option>
                {(campaigns.data ?? []).map((c) => (
                  <option key={c.id} value={c.id}>
                    #{c.id} {c.name}
                  </option>
                ))}
              </Select>
              {campaignId !== null && (
                <Select className="h-8 w-40 text-xs" value={statusFilter} onChange={(e) => setStatusFilter(e.target.value)} aria-label={t('filter.campaignStatus')}>
                  <option value="">{t('common.all')}</option>
                  <option value="qualified">{t('cstatus.qualified')}</option>
                  <option value="discovered">{t('cstatus.discovered')}</option>
                  <option value="filtered">{t('cstatus.filtered')}</option>
                  <option value="unavailable">{t('cstatus.unavailable')}</option>
                </Select>
              )}
            </>
          }
        />
      </div>
    </div>
  )
}
