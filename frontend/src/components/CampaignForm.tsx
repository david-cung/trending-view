import { useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { api } from '@/lib/ipc'
import { useT, nicheName, type MessageKey } from '@/lib/i18n'
import { useAppInfo, useNiches } from '@/lib/queries'
import { LANGUAGES, REGIONS, maxSearchQuota, parseKeywords } from '@/lib/campaign'
import { integer, parseOptionalInt } from '@/lib/format'
import type { CampaignConfig, ContentFilter, KeywordStrategy, SearchKind } from '@/lib/types'
import { Badge, Field, Input, Select, Textarea } from './ui'

type Props = { config: CampaignConfig; onChange: (c: CampaignConfig) => void }

const REGION_LABELS: Record<string, string> = {
  US: 'United States (US)',
  GB: 'United Kingdom (GB)',
  CA: 'Canada (CA)',
  AU: 'Australia (AU)',
  IN: 'India (IN)',
  VN: 'Vietnam (VN)',
  JP: 'Japan (JP)',
  KR: 'South Korea (KR)',
  DE: 'Germany (DE)',
  FR: 'France (FR)',
  ES: 'Spain (ES)',
  BR: 'Brazil (BR)',
  MX: 'Mexico (MX)',
  ID: 'Indonesia (ID)',
  PH: 'Philippines (PH)',
  TH: 'Thailand (TH)',
}

export function RegionSelect({ config, onChange }: Props) {
  const { t } = useT()
  const provider = useAppInfo().data?.provider
  const dictionaryOnly = provider?.kind === 'yt_dlp' && !provider.capabilities.supports_region_filter
  return (
    <Field label={t(dictionaryOnly ? 'dash.keywordCountry' : 'dash.country')} hint={t(dictionaryOnly ? 'dash.keywordCountryHint' : 'dash.countryHint')}>
      <Select value={config.region_code ?? ''} onChange={(e) => onChange({ ...config, region_code: e.target.value || null })} aria-label={t(dictionaryOnly ? 'dash.keywordCountry' : 'dash.country')}>
        <option value="">{t('common.any')}</option>
        {REGIONS.map((r) => (
          <option key={r} value={r}>
            {REGION_LABELS[r] ?? r}
          </option>
        ))}
      </Select>
    </Field>
  )
}

export function NicheSelect({ config, onChange }: Props) {
  const { t, lang } = useT()
  const niches = useNiches()
  return (
    <Field label={t('dash.niche')}>
      <Select value={config.niche_slug ?? ''} onChange={(e) => onChange({ ...config, niche_slug: e.target.value || null })} aria-label={t('dash.niche')}>
        <option value="">{t('common.none')}</option>
        {(niches.data ?? []).map((n) => (
          <option key={n.slug} value={n.slug}>
            {n.parent_slug ? '· ' : ''}
            {nicheName(lang, n)}
          </option>
        ))}
      </Select>
    </Field>
  )
}

function NumberInput({ value, onChange, placeholder, label }: { value: number | null; onChange: (v: number | null) => void; placeholder?: string; label: string }) {
  const [text, setText] = useState(value === null ? '' : String(value))
  return (
    <Input
      aria-label={label}
      inputMode="numeric"
      value={text}
      placeholder={placeholder ?? '—'}
      onChange={(e) => {
        setText(e.target.value)
        onChange(parseOptionalInt(e.target.value))
      }}
    />
  )
}

export function TargetInput({ config, onChange }: Props) {
  const { t } = useT()
  return (
    <Field label={t('dash.target')}>
      <NumberInput label={t('dash.target')} value={config.target_channels} onChange={(v) => onChange({ ...config, target_channels: v ?? 100 })} />
    </Field>
  )
}

export function AdvancedCampaignFields({
  config,
  onChange,
  keywordText,
  onKeywordText,
  showKeywords = true,
  showNiche = true,
}: Props & { keywordText: string; onKeywordText: (s: string) => void; showKeywords?: boolean; showNiche?: boolean }) {
  const { t } = useT()
  const provider = useAppInfo().data?.provider
  const dictionaryOnly = provider?.kind === 'yt_dlp' && !provider.capabilities.supports_language_filter
  const set = <K extends keyof CampaignConfig>(k: K, v: CampaignConfig[K]) => onChange({ ...config, [k]: v })
  const toggleKind = (k: SearchKind) => {
    const has = config.search_kinds.includes(k)
    const next = has ? config.search_kinds.filter((x) => x !== k) : [...config.search_kinds, k]
    if (next.length) set('search_kinds', next)
  }
  const preview = useQuery({
    queryKey: ['keyword-preview', { ...config, seed_keywords: parseKeywords(keywordText) }],
    queryFn: () => api.previewKeywords({ ...config, seed_keywords: parseKeywords(keywordText) }),
    staleTime: 10_000,
  })
  const kwCount = preview.data?.length ?? 0

  return (
    <div className="grid gap-3">
      {showKeywords && (
        <Field label={t('dash.keywords')} hint={t('dash.keywordsHint')}>
          <Textarea
            rows={2}
            value={keywordText}
            onChange={(e) => onKeywordText(e.target.value)}
            placeholder="pokemon cards, pokemon tcg opening"
            aria-label={t('dash.keywords')}
          />
        </Field>
      )}
      <div className="grid grid-cols-1 gap-2.5 md:grid-cols-[1fr_1fr_1fr]">
        {showNiche && <NicheSelect config={config} onChange={onChange} />}
        <Field label={t('campaign.strategy')}>
          <Select value={config.keyword_strategy} onChange={(e) => set('keyword_strategy', e.target.value as KeywordStrategy)}>
            {(['manual', 'niche_dictionary', 'combinations'] as const).map((s) => (
              <option key={s} value={s}>
                {t(`campaign.strategy.${s}` as MessageKey)}
              </option>
            ))}
          </Select>
        </Field>
        <Field label={t(dictionaryOnly ? 'dash.keywordLanguage' : 'dash.language')} hint={dictionaryOnly ? t('dash.keywordLanguageHint') : undefined}>
          <Select value={config.language ?? ''} onChange={(e) => set('language', e.target.value || null)}>
            <option value="">{t('common.any')}</option>
            {LANGUAGES.map((l) => (
              <option key={l} value={l}>
                {l}
              </option>
            ))}
          </Select>
        </Field>
      </div>
      <div className="grid grid-cols-2 gap-2.5 md:grid-cols-4 xl:grid-cols-6">
        <Field label={t('filter.minSubs')}>
          <NumberInput label={t('filter.minSubs')} value={config.min_subscribers} onChange={(v) => set('min_subscribers', v)} />
        </Field>
        <Field label={t('filter.maxSubs')}>
          <NumberInput label={t('filter.maxSubs')} value={config.max_subscribers} onChange={(v) => set('max_subscribers', v)} />
        </Field>
        <Field label={t('filter.minViews')}>
          <NumberInput label={t('filter.minViews')} value={config.min_video_views} onChange={(v) => set('min_video_views', v)} />
        </Field>
        <Field label={t('campaign.contentFilter')}>
          <Select value={config.content_filter} onChange={(e) => set('content_filter', e.target.value as ContentFilter)}>
            {(['any', 'long_form', 'short_form', 'live'] as const).map((c) => (
              <option key={c} value={c}>
                {t(`content.${c}` as MessageKey)}
              </option>
            ))}
          </Select>
        </Field>
        <Field label={t('campaign.minDuration')}>
          <NumberInput label={t('campaign.minDuration')} value={config.min_duration_seconds} onChange={(v) => set('min_duration_seconds', v)} />
        </Field>
        <Field label={t('campaign.maxDuration')}>
          <NumberInput label={t('campaign.maxDuration')} value={config.max_duration_seconds} onChange={(v) => set('max_duration_seconds', v)} />
        </Field>
        <Field label={t('campaign.maxKeywords')}>
          <NumberInput label={t('campaign.maxKeywords')} value={config.max_keywords} onChange={(v) => set('max_keywords', v ?? 20)} />
        </Field>
        <Field label={t('campaign.maxPages')}>
          <NumberInput label={t('campaign.maxPages')} value={config.max_pages_per_keyword} onChange={(v) => set('max_pages_per_keyword', v ?? 3)} />
        </Field>
        <Field label={t('campaign.uploads')}>
          <NumberInput label={t('campaign.uploads')} value={config.uploads_per_channel} onChange={(v) => set('uploads_per_channel', v ?? 5)} />
        </Field>
        <Field label={t('campaign.maxRuntime')}>
          <NumberInput label={t('campaign.maxRuntime')} value={config.max_runtime_minutes} onChange={(v) => set('max_runtime_minutes', v)} />
        </Field>
        <Field label={t('campaign.publishedAfter')}>
          <Input
            type="date"
            value={config.published_after ? new Date(config.published_after * 1000).toISOString().slice(0, 10) : ''}
            onChange={(e) => set('published_after', e.target.value ? Math.floor(Date.parse(e.target.value + 'T00:00:00Z') / 1000) : null)}
          />
        </Field>
        <Field label={t('campaign.searchKinds')}>
          <div className="flex h-9 items-center gap-3 text-sm text-slate-300">
            {(['video', 'channel'] as const).map((k) => (
              <label key={k} className="inline-flex items-center gap-1.5">
                <input type="checkbox" className="accent-red-500" checked={config.search_kinds.includes(k)} onChange={() => toggleKind(k)} />
                {k === 'video' ? t('col.videos') : t('col.channel')}
              </label>
            ))}
          </div>
        </Field>
      </div>
      <div className="rounded-lg border border-slate-800 bg-slate-950/40 p-3">
        <div className="mb-2 flex flex-wrap items-center justify-between gap-2 text-xs text-slate-400">
          <span className="font-semibold uppercase tracking-wider">
            {t('campaign.preview')} ({kwCount})
          </span>
          {provider?.kind === 'youtube_data_api' && (
            <span>{t('campaign.quotaEstimate')}: ≤ {integer(maxSearchQuota(kwCount, config))} {t('campaign.searchCalls')}</span>
          )}
        </div>
        <div className="flex max-h-24 flex-wrap gap-1 overflow-y-auto">
          {preview.isError && <span className="text-xs text-rose-300">{String((preview.error as Error).message)}</span>}
          {(preview.data ?? []).map((k) => (
            <Badge key={k.keyword} tone={k.source === 'manual' ? 'blue' : k.source === 'combination' ? 'violet' : 'slate'} className="normal-case tracking-normal">
              {k.keyword}
            </Badge>
          ))}
        </div>
      </div>
    </div>
  )
}
