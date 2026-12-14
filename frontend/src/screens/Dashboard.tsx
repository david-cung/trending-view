import { useEffect, useId, useMemo, useState } from 'react'
import { Activity, CircleCheck, CirclePlay, Crosshair, Pause, Play, Search, Settings, SlidersHorizontal, Square, TriangleExclamationPoint, Users } from 'lucide-react'
import { api } from '@/lib/ipc'
import { nicheName, useT } from '@/lib/i18n'
import { useUi } from '@/store/ui'
import { errorMessage, invalidateCampaigns, useAppInfo, useCampaigns, useNiches, useOverview, useProgress } from '@/lib/queries'
import { useQueryClient } from '@tanstack/react-query'
import { canPause, canStop, defaultConfig, parseKeywords, STARTABLE_STATES } from '@/lib/campaign'
import { integer, percent, UNKNOWN } from '@/lib/format'
import type { CampaignConfig } from '@/lib/types'
import { Button, Field, Input, Select, Stat } from '@/components/ui'
import { AdvancedCampaignFields, RegionSelect, TargetInput } from '@/components/CampaignForm'
import { ProgressPanel } from '@/components/ProgressPanel'
import { ChannelTable } from '@/components/ChannelTable'

export function Dashboard() {
  const { t, lang, locale } = useT()
  const qc = useQueryClient()
  const niche = useUi((s) => s.niche)
  const campaignId = useUi((s) => s.campaignId)
  const setCampaignId = useUi((s) => s.setCampaignId)
  const setScreen = useUi((s) => s.setScreen)
  const toast = useUi((s) => s.toast)
  const info = useAppInfo()
  const overview = useOverview()
  const niches = useNiches()
  const campaigns = useCampaigns()
  const progress = useProgress(campaignId)
  const [config, setConfig] = useState<CampaignConfig>(() => defaultConfig(niche))
  const [keywordText, setKeywordText] = useState('')
  const [advanced, setAdvanced] = useState(false)
  const [busy, setBusy] = useState(false)
  const [search, setSearch] = useState('')
  const [debounced, setDebounced] = useState('')
  const [statusFilter, setStatusFilter] = useState<string>('')
  const advancedId = useId()

  const [prevNiche, setPrevNiche] = useState(niche)
  if (niche !== prevNiche) {
    setPrevNiche(niche)
    setConfig((c) => ({ ...c, niche_slug: niche }))
  }
  useEffect(() => {
    const h = setTimeout(() => setDebounced(search.trim()), 250)
    return () => clearTimeout(h)
  }, [search])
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
      campaign_status: campaignId === null ? null : statusFilter || null,
      niche_slug: campaignId ? null : niche,
    }),
    [debounced, campaignId, statusFilter, niche],
  )

  const isMock = info.data?.provider.kind === 'mock'
  const providerMissing = info.data?.provider.configured === false
  const channels = campaignId === null ? overview.data?.channels : p?.discovered_channels ?? current?.discovered_channels
  const videos = campaignId === null ? overview.data?.videos : p?.discovered_videos ?? current?.discovered_videos
  const activeNiche = niches.data?.find((n) => n.slug === config.niche_slug)
  const actions = state && campaignId !== null && (
    <>
      {STARTABLE_STATES.includes(state) && state !== 'COMPLETED' && state !== 'CREATED' && (
        <Button size="sm" variant="success" onClick={() => run(() => api.startCampaign(campaignId))} disabled={busy || providerMissing}>
          <Play className="size-3.5" aria-hidden="true" />
          {t('dash.resume')}
        </Button>
      )}
      {canPause(state) && (
        <Button size="sm" variant="outline" onClick={() => run(() => api.pauseCampaign(campaignId))} disabled={busy}>
          <Pause className="size-3.5" aria-hidden="true" />
          {t('dash.pause')}
        </Button>
      )}
      {canStop(state) && (
        <Button size="sm" variant="outline" className="text-rose-300" onClick={() => run(() => api.stopCampaign(campaignId))} disabled={busy}>
          <Square className="size-3.5" aria-hidden="true" />
          {t('dash.stop')}
        </Button>
      )}
    </>
  )

  return (
    <div className="workspace-surface h-full overflow-y-auto">
      <div className="mx-auto flex h-full max-w-[1680px] min-w-0 flex-col gap-4 p-3 sm:p-5 lg:gap-5 lg:p-6">
        <div className="flex shrink-0 flex-wrap items-center justify-between gap-2">
          <h1 className="text-[clamp(1.5rem,2.6vw,2.125rem)] leading-tight font-semibold tracking-tight text-slate-50">{t('nav.dashboard')}</h1>
          <Button variant="outline" onClick={() => setScreen('campaigns')}>
            {t('nav.campaigns')}
          </Button>
        </div>

        <div className="grid shrink-0 grid-cols-2 gap-2 sm:gap-3 lg:grid-cols-4">
          <Stat tone="blue" icon={Users} label={t('dash.channels')} value={channels == null ? UNKNOWN : integer(channels, locale)} />
          <Stat tone="violet" icon={CirclePlay} label={t('dash.videos')} value={videos == null ? UNKNOWN : integer(videos, locale)} />
          <Stat tone="green" icon={CircleCheck} label={t('dash.qualified')} value={p ? integer(p.qualified_channels, locale) : UNKNOWN} />
          <Stat tone="amber" icon={Crosshair} label={t('dash.completion')} value={p ? percent(p.completion_pct / 100, 0, locale) : UNKNOWN} />
        </div>

        <div className="grid shrink-0 items-start gap-3 lg:grid-cols-[minmax(0,1.45fr)_minmax(0,1fr)]">
          <form
            className="min-w-0 rounded-xl border border-navy-700 bg-navy-850 p-4 sm:p-5"
            onSubmit={(event) => {
              event.preventDefault()
              if (!busy && !providerMissing) void start()
            }}
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h2 className="text-base font-semibold text-slate-50">{t('dash.quickStart')}</h2>
              {activeNiche && (
                <span className="rounded-full bg-sky-400/10 px-2.5 py-1 text-xs font-medium text-sky-200">
                  {t('dash.activeNiche', { niche: nicheName(lang, activeNiche) })}
                </span>
              )}
            </div>
            <div className="mt-4 grid grid-cols-2 items-end gap-3 sm:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_minmax(105px,0.65fr)]">
              <Field label={t('dash.keywords')} hint={t('dash.keywordsHint')} className="col-span-2 sm:col-span-1">
                <Input
                  value={keywordText}
                  onChange={(e) => setKeywordText(e.target.value)}
                  placeholder="pokemon cards, nintendo"
                  aria-label={t('dash.keywords')}
                />
              </Field>
              <RegionSelect config={config} onChange={setConfig} />
              <TargetInput config={config} onChange={setConfig} />
            </div>
            {providerMissing && (
              <div className="mt-3 flex flex-wrap items-center justify-between gap-2 rounded-lg border border-amber-400/20 bg-amber-400/10 px-3 py-2 text-xs text-amber-100" role="status">
                <span className="flex min-w-0 items-center gap-2">
                  <TriangleExclamationPoint className="size-4 shrink-0" aria-hidden="true" />
                  {t(info.data?.provider.kind === 'yt_dlp' ? 'provider.extractorMissing' : 'provider.keyMissing')}
                </span>
                <Button size="sm" variant="outline" onClick={() => setScreen('settings')}>
                  <Settings className="size-3.5" aria-hidden="true" />
                  {t('nav.settings')}
                </Button>
              </div>
            )}
            {isMock && <p className="mt-3 text-xs text-amber-200">{t('provider.mockHint')}</p>}

            <div className="mt-4 flex flex-wrap items-center justify-between gap-2 border-t border-navy-700 pt-3">
              <Button variant="ghost" aria-expanded={advanced} aria-controls={advancedId} onClick={() => setAdvanced((a) => !a)}>
                <SlidersHorizontal className="size-4 text-slate-400" aria-hidden="true" />
                {t('dash.advanced')}
              </Button>
              <Button type="submit" variant="primary" className="h-9" disabled={busy || providerMissing} data-testid="start-campaign">
                <Play className="size-4" aria-hidden="true" />
                {t('dash.start')}
              </Button>
            </div>
            <div id={advancedId} hidden={!advanced} className={advanced ? 'mt-3 border-t border-navy-700 pt-3' : undefined}>
              {advanced && (
                <AdvancedCampaignFields
                  config={config}
                  onChange={setConfig}
                  keywordText={keywordText}
                  onKeywordText={setKeywordText}
                  showKeywords={false}
                  showNiche
                />
              )}
            </div>
          </form>

          {p ? (
            <ProgressPanel p={p} name={current?.name} compact actions={actions} />
          ) : (
            <section className="min-w-0 rounded-xl border border-navy-700 bg-navy-850 p-4 sm:p-5">
              <h2 className="text-base font-semibold text-slate-50">{t('dash.currentCampaign')}</h2>
              <div className="mt-3 flex min-h-20 items-center gap-3 rounded-lg border border-dashed border-navy-700 bg-navy-900/75 p-3">
                <span className="grid size-9 shrink-0 place-items-center rounded-lg bg-navy-800 text-sky-300">
                  <Activity className="size-[18px]" aria-hidden="true" />
                </span>
                <p className="text-sm text-slate-400">
                  {campaignId !== null ? current?.name ?? t('common.loading') : t(campaigns.data?.length ? 'dash.selectCampaign' : 'dash.noCampaign')}
                </p>
              </div>
              {actions && <div className="mt-3 flex flex-wrap gap-2">{actions}</div>}
            </section>
          )}
        </div>

        <section className="flex min-h-64 min-w-0 flex-1 flex-col gap-2" aria-labelledby="dashboard-results">
          <h2 id="dashboard-results" className="text-base font-semibold text-slate-50">{t('dash.results')}</h2>
          <div className="flex min-h-0 flex-1">
            <ChannelTable
              query={tableQuery}
              showCampaignStatus={campaignId !== null}
              toolbar={
                <>
                  <div className="relative min-w-32 max-w-md flex-1 basis-44">
                    <Search className="pointer-events-none absolute left-2.5 top-2 size-4 text-slate-400" aria-hidden="true" />
                    <Input
                      className="pl-8"
                      placeholder={t('dash.searchPlaceholder')}
                      value={search}
                      onChange={(e) => setSearch(e.target.value)}
                      aria-label={t('common.search')}
                    />
                  </div>
                  <Select
                    className="max-w-full w-44 text-xs"
                    value={campaignId ?? ''}
                    onChange={(e) => {
                      setCampaignId(e.target.value ? Number(e.target.value) : null)
                      setStatusFilter('')
                    }}
                    aria-label={t('filter.campaign')}
                  >
                    <option value="">{t('dash.allCampaigns')}</option>
                    {(campaigns.data ?? []).map((c) => (
                      <option key={c.id} value={c.id}>{c.name}</option>
                    ))}
                  </Select>
                  {campaignId !== null && (
                    <Select
                      className="max-w-full w-36 text-xs"
                      value={statusFilter}
                      onChange={(e) => setStatusFilter(e.target.value)}
                      aria-label={t('filter.campaignStatus')}
                    >
                      <option value="">{t('dash.allStatuses')}</option>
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
        </section>
      </div>
    </div>
  )
}
