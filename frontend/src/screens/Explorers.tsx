import { useEffect, useMemo, useState } from 'react'
import { Search } from 'lucide-react'
import { useT, type MessageKey } from '@/lib/i18n'
import { useUi } from '@/store/ui'
import { useCampaigns } from '@/lib/queries'
import { parseOptionalInt } from '@/lib/format'
import { LANGUAGES, REGIONS } from '@/lib/campaign'
import type { ChannelQuery, VideoQuery } from '@/lib/types'
import { Button, Input, Select, Switch } from '@/components/ui'
import { ChannelTable } from '@/components/ChannelTable'
import { VideoTable } from '@/components/VideoTable'

function useDebounced(value: string, ms = 250) {
  const [v, setV] = useState(value)
  useEffect(() => {
    const h = setTimeout(() => setV(value), ms)
    return () => clearTimeout(h)
  }, [value, ms])
  return v
}

function NumFilter({ label, value, onChange }: { label: string; value: string; onChange: (v: string) => void }) {
  return <Input className="h-8 w-32 text-xs" placeholder={label} aria-label={label} value={value} onChange={(e) => onChange(e.target.value)} />
}

function SearchBox({ value, onChange }: { value: string; onChange: (v: string) => void }) {
  const { t } = useT()
  return (
    <div className="relative w-64">
      <Search className="pointer-events-none absolute left-2.5 top-2 h-3.5 w-3.5 text-slate-500" />
      <Input className="h-8 pl-8 text-xs" placeholder={t('dash.searchPlaceholder')} value={value} onChange={(e) => onChange(e.target.value)} aria-label={t('common.search')} />
    </div>
  )
}

const SOURCES = ['yt_dlp', 'youtube_data_api_v3', 'mock', 'synthetic'] as const

export function ChannelExplorer() {
  const { t } = useT()
  const niche = useUi((s) => s.niche)
  const campaigns = useCampaigns()
  const [search, setSearch] = useState('')
  const [country, setCountry] = useState('')
  const [language, setLanguage] = useState('')
  const [minSubs, setMinSubs] = useState('')
  const [maxSubs, setMaxSubs] = useState('')
  const [minViews, setMinViews] = useState('')
  const [source, setSource] = useState('')
  const [campaign, setCampaign] = useState('')
  const [pinned, setPinned] = useState(false)
  const [hidden, setHidden] = useState(false)
  const q = useDebounced(search)
  const nums = useDebounced(`${minSubs}|${maxSubs}|${minViews}`, 400)

  const query = useMemo<ChannelQuery>(() => {
    const [a, b, c] = nums.split('|')
    return {
      search: q.trim() || null,
      niche_slug: niche,
      country: country || null,
      language: language || null,
      min_subscribers: parseOptionalInt(a),
      max_subscribers: parseOptionalInt(b),
      min_video_views: parseOptionalInt(c),
      source: source || null,
      campaign_id: campaign ? Number(campaign) : null,
      pinned_only: pinned,
      include_hidden: hidden,
    }
  }, [q, niche, country, language, nums, source, campaign, pinned, hidden])

  const reset = () => {
    setSearch('')
    setCountry('')
    setLanguage('')
    setMinSubs('')
    setMaxSubs('')
    setMinViews('')
    setSource('')
    setCampaign('')
    setPinned(false)
    setHidden(false)
  }

  return (
    <div className="flex h-full min-h-0 flex-col p-5">
      <ChannelTable
        query={query}
        showCampaignStatus={!!campaign}
        toolbar={
          <>
            <SearchBox value={search} onChange={setSearch} />
            <Select className="h-8 w-28 text-xs" value={country} onChange={(e) => setCountry(e.target.value)} aria-label={t('col.country')} title={t('col.countryHint')}>
              <option value="">{t('col.country')}</option>
              <option value="unknown">{t('common.unknown')}</option>
              {REGIONS.map((r) => (
                <option key={r} value={r}>
                  {r}
                </option>
              ))}
            </Select>
            <Select className="h-8 w-28 text-xs" value={language} onChange={(e) => setLanguage(e.target.value)} aria-label={t('col.language')}>
              <option value="">{t('col.language')}</option>
              {LANGUAGES.map((l) => (
                <option key={l} value={l}>
                  {l}
                </option>
              ))}
            </Select>
            <NumFilter label={t('filter.minSubs')} value={minSubs} onChange={setMinSubs} />
            <NumFilter label={t('filter.maxSubs')} value={maxSubs} onChange={setMaxSubs} />
            <NumFilter label={t('filter.minViews')} value={minViews} onChange={setMinViews} />
            <Select className="h-8 w-28 text-xs" value={source} onChange={(e) => setSource(e.target.value)} aria-label={t('col.source')}>
              <option value="">{t('col.source')}</option>
              {SOURCES.map((s) => (
                <option key={s} value={s}>
                  {t(`source.${s}` as MessageKey)}
                </option>
              ))}
            </Select>
            <Select className="h-8 w-44 text-xs" value={campaign} onChange={(e) => setCampaign(e.target.value)} aria-label={t('filter.campaign')}>
              <option value="">{t('filter.campaign')}</option>
              {(campaigns.data ?? []).map((c) => (
                <option key={c.id} value={c.id}>
                  #{c.id} {c.name}
                </option>
              ))}
            </Select>
            <Switch checked={pinned} onChange={setPinned} label={<span className="text-xs">{t('filter.pinned')}</span>} />
            <Switch checked={hidden} onChange={setHidden} label={<span className="text-xs">{t('filter.hidden')}</span>} />
            <Button size="sm" variant="ghost" onClick={reset}>
              {t('filter.reset')}
            </Button>
          </>
        }
      />
    </div>
  )
}

export function VideoExplorer() {
  const { t } = useT()
  const niche = useUi((s) => s.niche)
  const campaigns = useCampaigns()
  const [search, setSearch] = useState('')
  const [minViews, setMinViews] = useState('')
  const [maxViews, setMaxViews] = useState('')
  const [maxChannelSubs, setMaxChannelSubs] = useState('')
  const [usAdultOnly, setUsAdultOnly] = useState(false)
  const [contentType, setContentType] = useState('')
  const [source, setSource] = useState('')
  const [campaign, setCampaign] = useState('')
  const [detailsOnly, setDetailsOnly] = useState(true)
  const [pinned, setPinned] = useState(false)
  const q = useDebounced(search)
  const nums = useDebounced(`${minViews}|${maxViews}|${maxChannelSubs}`, 400)

  const query = useMemo<VideoQuery>(() => {
    const [a, b, c] = nums.split('|')
    return {
      search: q.trim() || null,
      niche_slug: niche,
      min_views: parseOptionalInt(a),
      max_views: parseOptionalInt(b),
      max_channel_subscribers: parseOptionalInt(c),
      us_adult_only: usAdultOnly || undefined,
      content_type: contentType || null,
      source: source || null,
      campaign_id: campaign ? Number(campaign) : null,
      details_only: detailsOnly,
      pinned_only: pinned,
    }
  }, [q, niche, nums, usAdultOnly, contentType, source, campaign, detailsOnly, pinned])

  return (
    <div className="flex h-full min-h-0 flex-col gap-2 p-5">
      {usAdultOnly && <p id="us-adult-audience-hint" className="text-xs text-slate-400">{t('audience.usAdultHint')}</p>}
      <VideoTable
        query={query}
        emptyText={usAdultOnly ? t('audience.usAdultEmpty') : undefined}
        toolbar={
          <>
            <SearchBox value={search} onChange={setSearch} />
            <NumFilter label={t('filter.minViews')} value={minViews} onChange={setMinViews} />
            <NumFilter label={t('filter.maxViews')} value={maxViews} onChange={setMaxViews} />
            <NumFilter label={t('filter.maxChannelSubs')} value={maxChannelSubs} onChange={setMaxChannelSubs} />
            <Button
              variant={usAdultOnly ? 'default' : 'outline'}
              aria-pressed={usAdultOnly}
              aria-describedby={usAdultOnly ? 'us-adult-audience-hint' : undefined}
              onClick={() => setUsAdultOnly((enabled) => !enabled)}
            >
              {t('audience.usAdult')}
            </Button>
            <Select className="h-8 w-32 text-xs" value={contentType} onChange={(e) => setContentType(e.target.value)} aria-label={t('filter.contentType')}>
              <option value="">{t('filter.contentType')}</option>
              {(['video', 'short_form', 'live', 'upcoming', 'unknown'] as const).map((c) => (
                <option key={c} value={c}>
                  {t(`content.${c}` as MessageKey)}
                </option>
              ))}
            </Select>
            <Select className="h-8 w-28 text-xs" value={source} onChange={(e) => setSource(e.target.value)} aria-label={t('col.source')}>
              <option value="">{t('col.source')}</option>
              {SOURCES.map((s) => (
                <option key={s} value={s}>
                  {t(`source.${s}` as MessageKey)}
                </option>
              ))}
            </Select>
            <Select className="h-8 w-44 text-xs" value={campaign} onChange={(e) => setCampaign(e.target.value)} aria-label={t('filter.campaign')}>
              <option value="">{t('filter.campaign')}</option>
              {(campaigns.data ?? []).map((c) => (
                <option key={c.id} value={c.id}>
                  #{c.id} {c.name}
                </option>
              ))}
            </Select>
            <Switch checked={detailsOnly} onChange={setDetailsOnly} label={<span className="text-xs">{t('filter.detailsOnly')}</span>} />
            <Switch checked={pinned} onChange={setPinned} label={<span className="text-xs">{t('filter.pinned')}</span>} />
          </>
        }
      />
    </div>
  )
}

export function Watchlist() {
  const { t } = useT()
  const [tab, setTab] = useState<'channels' | 'videos'>('channels')
  const channelQuery = useMemo<ChannelQuery>(() => ({ watchlist_only: true, include_hidden: true }), [])
  const videoQuery = useMemo<VideoQuery>(() => ({ watchlist_only: true, include_hidden: true }), [])
  return (
    <div className="flex h-full min-h-0 flex-col gap-3 p-5">
      <div className="flex items-center gap-2">
        <h1 className="mr-4 text-lg font-semibold text-slate-100">{t('watch.title')}</h1>
        {(['channels', 'videos'] as const).map((k) => (
          <Button key={k} size="sm" variant={tab === k ? 'default' : 'ghost'} onClick={() => setTab(k)}>
            {t(`watch.${k}`)}
          </Button>
        ))}
      </div>
      <div className="min-h-0 flex-1">
        {tab === 'channels' ? <ChannelTable query={channelQuery} emptyText={t('watch.empty')} /> : <VideoTable query={videoQuery} emptyText={t('watch.empty')} />}
      </div>
    </div>
  )
}
