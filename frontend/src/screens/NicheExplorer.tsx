import { useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Download, Pencil, Play, Plus, Trash, Upload } from 'lucide-react'
import { api } from '@/lib/ipc'
import { useT, nicheName } from '@/lib/i18n'
import { useUi } from '@/store/ui'
import { errorMessage, keys, useNiches } from '@/lib/queries'
import { cn, compact, decimal, integer, percent } from '@/lib/format'
import type { NicheDefinition } from '@/lib/types'
import { Badge, Button, Card, Dialog, Empty, Field, Input, Select, Textarea } from '@/components/ui'
import { NICHE_ICON_NAMES, nicheIcon } from '@/components/icons'
import { keywordsToText, textToKeywords } from '@/lib/niche'

export function NicheExplorer() {
  const { t, lang, locale } = useT()
  const qc = useQueryClient()
  const niches = useNiches()
  const niche = useUi((s) => s.niche)
  const setNiche = useUi((s) => s.setNiche)
  const setScreen = useUi((s) => s.setScreen)
  const toast = useUi((s) => s.toast)
  const [editing, setEditing] = useState<NicheDefinition | null>(null)
  const [confirmDelete, setConfirmDelete] = useState(false)
  const selected = niches.data?.find((n) => n.slug === niche) ?? null
  const insight = useQuery({ queryKey: ['niche-insight', niche], queryFn: () => api.nicheInsight(niche as string), enabled: !!niche })
  const definition = useQuery({ queryKey: ['niche-def', niche], queryFn: () => api.getNiche(niche as string), enabled: !!niche })

  const refresh = () => {
    qc.invalidateQueries({ queryKey: keys.niches })
    qc.invalidateQueries({ queryKey: ['niche-def'] })
  }
  const run = async (fn: () => Promise<unknown>) => {
    try {
      await fn()
    } catch (e) {
      toast('error', errorMessage(e))
    } finally {
      refresh()
    }
  }

  return (
    <div className="grid h-full min-h-0 grid-cols-[1fr_minmax(360px,440px)] gap-4 p-5">
      <div className="flex min-h-0 flex-col gap-3">
        <div className="flex items-center gap-2">
          <h1 className="mr-auto text-lg font-semibold text-slate-100">{t('niche.title')}</h1>
          <Button size="sm" variant="outline" onClick={() => run(async () => {
            const r = await api.importNiches()
            if (r) toast('success', `${r.imported} niches imported`)
          })}>
            <Upload className="h-3.5 w-3.5" />
            {t('niche.import')}
          </Button>
          <Button size="sm" variant="outline" onClick={() => run(async () => {
            const p = await api.exportNiches()
            if (p) toast('success', p)
          })}>
            <Download className="h-3.5 w-3.5" />
            {t('niche.export')}
          </Button>
          <Button size="sm" variant="primary" onClick={() => setEditing({ slug: '', name: '', name_vi: null, description: null, icon: 'tag', color: '#38bdf8', parent_slug: null, keywords: [], is_custom: true })}>
            <Plus className="h-3.5 w-3.5" />
            {t('niche.newCustom')}
          </Button>
        </div>
        <div className="grid min-h-0 flex-1 auto-rows-min grid-cols-2 gap-3 overflow-y-auto lg:grid-cols-3 2xl:grid-cols-4">
          {(niches.data ?? []).map((n) => {
            const Icon = nicheIcon(n.icon)
            return (
              <button
                key={n.slug}
                onClick={() => setNiche(n.slug)}
                className={cn('flex flex-col gap-2 rounded-xl border bg-slate-900/60 p-3 text-left transition-colors hover:border-slate-600', n.slug === niche ? 'border-red-500/70 ring-1 ring-red-500/40' : 'border-slate-800')}
              >
                <div className="flex items-center gap-2">
                  <span className="flex h-8 w-8 items-center justify-center rounded-lg" style={{ backgroundColor: `${n.color ?? '#64748b'}22`, color: n.color ?? '#94a3b8' }}>
                    <Icon className="h-4 w-4" />
                  </span>
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-sm font-semibold text-slate-100">{nicheName(lang, n)}</div>
                    {n.parent_slug && <div className="truncate text-[11px] text-slate-500">↳ {n.parent_slug}</div>}
                  </div>
                  {n.is_custom && <Badge tone="violet">{t('niche.custom')}</Badge>}
                </div>
                <div className="flex gap-3 text-xs text-slate-400">
                  <span>
                    <b className="text-slate-200">{compact(n.channel_count, locale)}</b> {t('niche.channels')}
                  </span>
                  <span>
                    <b className="text-slate-200">{n.keyword_count}</b> {t('niche.keywords')}
                  </span>
                </div>
              </button>
            )
          })}
        </div>
      </div>
      <div className="min-h-0 space-y-4 overflow-y-auto">
        {!selected ? (
          <Card>
            <Empty>{t('niche.select')}</Empty>
          </Card>
        ) : (
          <>
            <Card
              title={nicheName(lang, selected)}
              actions={
                <>
                  <Button size="sm" variant="ghost" onClick={() => definition.data && setEditing(definition.data)} title={t('common.edit')}>
                    <Pencil className="h-3.5 w-3.5" />
                  </Button>
                  {selected.is_custom && (
                    <Button size="sm" variant="ghost" onClick={() => setConfirmDelete(true)} title={t('common.delete')}>
                      <Trash className="h-3.5 w-3.5" />
                    </Button>
                  )}
                </>
              }
            >
              <div className="space-y-3 p-4">
                {selected.description && <p className="text-sm text-slate-400">{selected.description}</p>}
                <Button size="sm" variant="primary" onClick={() => setScreen('dashboard')}>
                  <Play className="h-3.5 w-3.5" />
                  {t('niche.startCampaign')}
                </Button>
              </div>
            </Card>
            <Card title={t('niche.insight')}>
              <div className="p-4">
                <p className="mb-2 text-xs text-slate-400">{t('market.sourceNote')}</p>
                {insight.data ? (
                  <dl className="grid grid-cols-2 gap-3 text-sm">
                    {(
                      [
                        [t('niche.sample'), `${integer(insight.data.sample_channels, locale)} ch · ${integer(insight.data.sample_videos, locale)} vid`],
                        [t('niche.medianViews'), compact(insight.data.median_video_views, locale)],
                        [t('niche.medianVps'), decimal(insight.data.median_views_per_subscriber, 2, locale)],
                        [t('niche.medianEngagement'), percent(insight.data.median_engagement_rate, 2, locale)],
                        [t('niche.breakout'), percent(insight.data.small_channel_breakout_rate, 1, locale)],
                        [t('niche.competition'), insight.data.competition_score === null ? '—' : `${decimal(insight.data.competition_score, 1, locale)}%`],
                        [t('niche.opportunity'), decimal(insight.data.opportunity_score, 1, locale)],
                        [t('niche.uploads30'), integer(insight.data.uploads_last_30d, locale)],
                      ] as const
                    ).map(([k, v]) => (
                      <div key={k}>
                        <dt className="text-[11px] uppercase tracking-wider text-slate-500">{k}</dt>
                        <dd className="tabular-nums text-slate-100">{v}</dd>
                      </div>
                    ))}
                  </dl>
                ) : (
                  <Empty>{t('common.loading')}</Empty>
                )}
                <p className="mt-3 text-[11px] text-slate-500">{t('niche.heuristicNote')}</p>
              </div>
            </Card>
            <Card title={`${t('campaign.keywords')} (${definition.data?.keywords.length ?? 0})`}>
              <div className="flex max-h-72 flex-wrap gap-1 overflow-y-auto p-4">
                {(definition.data?.keywords ?? []).map((k, i) => (
                  <Badge key={i} tone="slate" className="normal-case tracking-normal">
                    {k.language && <span className="text-sky-300">{k.language}</span>}
                    {k.country && <span className="text-amber-300">{k.country}</span>}
                    {k.keyword}
                  </Badge>
                ))}
              </div>
            </Card>
          </>
        )}
      </div>
      {editing && <NicheEditor initial={editing} onClose={() => setEditing(null)} onSaved={(slug) => { refresh(); setNiche(slug) }} />}
      <Dialog
        open={confirmDelete}
        onClose={() => setConfirmDelete(false)}
        title={t('common.delete')}
        footer={
          <>
            <Button variant="ghost" onClick={() => setConfirmDelete(false)}>
              {t('common.cancel')}
            </Button>
            <Button variant="danger" onClick={() => run(async () => {
              await api.deleteNiche(niche as string)
              setNiche(null)
              setConfirmDelete(false)
            })}>
              {t('common.delete')}
            </Button>
          </>
        }
      >
        <p className="text-sm text-slate-300">{t('niche.deleteConfirm')}</p>
      </Dialog>
    </div>
  )
}

function NicheEditor({ initial, onClose, onSaved }: { initial: NicheDefinition; onClose: () => void; onSaved: (slug: string) => void }) {
  const { t, lang } = useT()
  const niches = useNiches()
  const toast = useUi((s) => s.toast)
  const [def, setDef] = useState<NicheDefinition>(initial)
  const [kwText, setKwText] = useState(() => keywordsToText(initial.keywords.filter((k) => !k.country)))
  const regional = initial.keywords.filter((k) => k.country)
  const isNew = !initial.slug

  const save = async () => {
    try {
      const payload = { ...def, slug: def.slug.trim().toLowerCase(), keywords: [...textToKeywords(kwText), ...regional] }
      await api.saveNiche(payload)
      toast('success', t('common.save'))
      onSaved(payload.slug)
      onClose()
    } catch (e) {
      toast('error', errorMessage(e))
    }
  }

  return (
    <Dialog
      open
      wide
      onClose={onClose}
      title={isNew ? t('niche.newCustom') : nicheName(lang, initial)}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t('common.cancel')}
          </Button>
          <Button variant="primary" onClick={save}>
            {t('common.save')}
          </Button>
        </>
      }
    >
      <div className="grid grid-cols-2 gap-3">
        <Field label={t('niche.slug')}>
          <Input value={def.slug} disabled={!isNew} placeholder="my-niche" onChange={(e) => setDef({ ...def, slug: e.target.value })} />
        </Field>
        <Field label={t('niche.parent')}>
          <Select value={def.parent_slug ?? ''} onChange={(e) => setDef({ ...def, parent_slug: e.target.value || null })}>
            <option value="">{t('common.none')}</option>
            {(niches.data ?? [])
              .filter((n) => n.slug !== def.slug)
              .map((n) => (
                <option key={n.slug} value={n.slug}>
                  {nicheName(lang, n)}
                </option>
              ))}
          </Select>
        </Field>
        <Field label={t('niche.nameEn')}>
          <Input value={def.name} onChange={(e) => setDef({ ...def, name: e.target.value })} />
        </Field>
        <Field label={t('niche.nameVi')}>
          <Input value={def.name_vi ?? ''} onChange={(e) => setDef({ ...def, name_vi: e.target.value || null })} />
        </Field>
        <Field label={t('niche.icon')}>
          <Select value={def.icon ?? 'tag'} onChange={(e) => setDef({ ...def, icon: e.target.value })}>
            {NICHE_ICON_NAMES.map((i) => (
              <option key={i} value={i}>
                {i}
              </option>
            ))}
          </Select>
        </Field>
        <Field label={t('niche.color')}>
          <Input type="color" className="h-9 p-1" value={def.color ?? '#38bdf8'} onChange={(e) => setDef({ ...def, color: e.target.value })} />
        </Field>
        <Field label={t('niche.description')} className="col-span-2">
          <Input value={def.description ?? ''} onChange={(e) => setDef({ ...def, description: e.target.value || null })} />
        </Field>
        <Field label={t('niche.keywordList')} className="col-span-2">
          <Textarea rows={8} value={kwText} onChange={(e) => setKwText(e.target.value)} />
        </Field>
        {regional.length > 0 && <p className="col-span-2 text-xs text-slate-500">+ {regional.length} region-specific keywords preserved</p>}
      </div>
    </Dialog>
  )
}
