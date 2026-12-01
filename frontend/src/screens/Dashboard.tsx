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
import { Button, Field, Input, Select, Stat } from '@/components/ui'
import { AdvancedCampaignFields, RegionSelect, TargetInput } from '@/components/CampaignForm'
import { ProgressPanel } from '@/components/ProgressPanel'
import { ChannelTable } from '@/components/ChannelTable'

function ratioPct(num: number, den: number): number | null {
  if (!den || den <= 0) return null
  return Math.max(0, Math.min(100, (num / den) * 100))
}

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
  const channelProgress = p ? ratioPct(p.discovered_channels, p.target_channels) : null
  const videoCoverage = p ? ratioPct(p.channels_with_video, Math.max(p.discovered_channels, 1)) : null
  const qualifiedProgress = p ? ratioPct(p.qualified_channels, p.target_channels) : null
  const completionProgress = p ? p.completion_pct : null

  return (
    <div className="flex h-full min-h-0 flex-col gap-2 overflow-hidden p-2.5 md:p-3">
      <section className="shrink-0 rounded-lg border border-[#1e2a3d] bg-[#0d1524]/90 p-2.5">
        <div className="grid grid-cols-1 items-end gap-2 lg:grid-cols-[minmax(140px,0.9fr)_minmax(200px,1.4fr)_minmax(110px,0.7fr)_auto]">
          <RegionSelect config={config} onChange={setConfig} />
          <Field label={t('dash.keywords')} hint={t('dash.keywordsHint')}>
            <Input
              value={keywordText}
              onChange={(e) => setKeywordText(e.target.value)}
              placeholder="pokemon cards, nintendo"
              aria-label={t('dash.keywords')}
            />
          </Field>
          <TargetInput config={config} onChange={setConfig} />
          <div className="flex flex-wrap gap-1.5 pb-0.5">
            <Button variant="success" onClick={start} disabled={busy} data-testid="start-campaign">
              <Play className="h-3.5 w-3.5" />
              {t('dash.start')}
            </Button>
            {current && state && STARTABLE_STATES.includes(state) && state !== 'COMPLETED' && state !== 'CREATED' && (
              <Button variant="success" onClick={() => run(() => api.startCampaign(current.id))} disabled={busy}>
                <Play className="h-3.5 w-3.5" />
                {t('dash.resume')}
              </Button>
            )}
            <Button
              variant="warning"
              onClick={() => current && run(() => api.pauseCampaign(current.id))}
              disabled={busy || !current || !state || !canPause(state)}
            >
              <Pause className="h-3.5 w-3.5" />
              {t('dash.pause')}
            </Button>
            <Button
              variant="danger"
              onClick={() => current && run(() => api.stopCampaign(current.id))}
              disabled={busy || !current || !state || !canStop(state)}
            >
              <Square className="h-3.5 w-3.5" />
              {t('dash.stop')}
            </Button>
          </div>
        </div>
        <button
          className="mt-2 inline-flex items-center gap-1 text-[11px] font-medium text-slate-400 hover:text-slate-200"
          onClick={() => setAdvanced((a) => !a)}
        >
          {advanced ? <ChevronDown className="h-3.5 w-3.5" /> : <ChevronRight className="h-3.5 w-3.5" />}
          {t('dash.advanced')}
        </button>
        {advanced && (
          <div className="mt-2.5 border-t border-[#1e2a3d] pt-2.5">
            <AdvancedCampaignFields
              config={config}
              onChange={setConfig}
              keywordText={keywordText}
              onKeywordText={setKeywordText}
              showKeywords={false}
              showNiche
            />
          </div>
        )}
        {isMock && <p className="mt-2 text-[11px] text-amber-300/90">{t('provider.mockHint')}</p>}
      </section>

      <div className="grid shrink-0 grid-cols-2 gap-2 xl:grid-cols-4">
        <Stat
          tone="slate"
          label={t('dash.channels')}
          value={integer(channels, locale)}
          sub={p ? t('dash.discovered') : undefined}
          progress={channelProgress}
        />
        <Stat
          tone="violet"
          label={t('dash.videos')}
          value={integer(videos, locale)}
          sub={p ? t('dash.discovered') : undefined}
          progress={videoCoverage}
        />
        <Stat
          tone="green"
          label={t('dash.qualified')}
          value={p ? integer(p.qualified_channels, locale) : '—'}
          sub={p ? `${integer(p.channels_with_video, locale)} ${t('dash.withVideo')}` : undefined}
          progress={qualifiedProgress}
        />
        <Stat
          tone="amber"
          label={t('dash.completion')}
          value={p ? percent(p.completion_pct / 100, 0, locale) : '—'}
          sub={p ? `${integer(p.qualified_channels, locale)} / ${integer(p.target_channels, locale)} ${t('dash.ofTarget')}` : undefined}
          progress={completionProgress}
        />
      </div>

      {p ? (
        <div className="shrink-0">
          <ProgressPanel p={p} name={current?.name} />
        </div>
      ) : (
        <div className="shrink-0 rounded-lg border border-dashed border-[#1e2a3d] px-3 py-2 text-[12px] text-slate-500">{t('dash.noCampaign')}</div>
      )}

      <div className="min-h-0 flex-1">
        <ChannelTable
          query={tableQuery}
          showCampaignStatus={campaignId !== null}
          toolbar={
            <>
              <div className="relative min-w-[200px] flex-1 max-w-md">
                <Search className="pointer-events-none absolute left-2.5 top-2 h-3.5 w-3.5 text-slate-500" />
                <Input
                  className="h-8 pl-8 text-xs"
                  placeholder={t('dash.searchPlaceholder')}
                  value={search}
                  onChange={(e) => setSearch(e.target.value)}
                  aria-label={t('common.search')}
                />
              </div>
              <Select
                className="h-8 w-48 text-xs"
                value={campaignId ?? ''}
                onChange={(e) => setCampaignId(e.target.value ? Number(e.target.value) : null)}
                aria-label={t('filter.campaign')}
              >
                <option value="">{t('common.all')}</option>
                {(campaigns.data ?? []).map((c) => (
                  <option key={c.id} value={c.id}>
                    #{c.id} {c.name}
                  </option>
                ))}
              </Select>
              {campaignId !== null && (
                <Select
                  className="h-8 w-36 text-xs"
                  value={statusFilter}
                  onChange={(e) => setStatusFilter(e.target.value)}
                  aria-label={t('filter.campaignStatus')}
                >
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
