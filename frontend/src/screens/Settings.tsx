import { useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { ExternalLink, KeyRound } from 'lucide-react'
import { api } from '@/lib/ipc'
import { useT, type MessageKey } from '@/lib/i18n'
import { useUi } from '@/store/ui'
import { errorMessage, keys, useAppInfo } from '@/lib/queries'
import { dateTime, integer } from '@/lib/format'
import type { AppInfo, AppSettings } from '@/lib/types'
import { Badge, Button, Card, Dialog, Field, Input, Select, Switch } from '@/components/ui'

const API_KEY_HELP = 'https://developers.google.com/youtube/v3/getting-started'

export function Settings() {
  const info = useAppInfo()
  if (!info.data) return null
  return <SettingsForm info={info.data} />
}

function SettingsForm({ info }: { info: AppInfo }) {
  const { t, locale } = useT()
  const qc = useQueryClient()
  const toast = useUi((s) => s.toast)
  const setLang = useUi((s) => s.setLang)
  const setCampaignId = useUi((s) => s.setCampaignId)
  const [draft, setDraft] = useState<AppSettings>(info.settings)
  const [apiKey, setApiKey] = useState('')
  const [confirmDemo, setConfirmDemo] = useState<'mock' | 'all' | null>(null)
  const [testing, setTesting] = useState(false)
  const stale = useQuery({ queryKey: ['stale'], queryFn: api.staleCounts })
  const exports = useQuery({ queryKey: ['export-history'], queryFn: api.exportHistory, refetchInterval: 5000 })

  const p = info.provider
  const pendingProvider = draft.provider !== p.kind || (draft.provider === 'yt_dlp' && draft.extractor_binary_path !== info.settings.extractor_binary_path)
  const set = <K extends keyof AppSettings>(k: K, v: AppSettings[K]) => setDraft({ ...draft, [k]: v })
  const refresh = () => {
    qc.invalidateQueries({ queryKey: keys.appInfo })
    qc.invalidateQueries({ queryKey: keys.overview })
  }
  const run = async (fn: () => Promise<unknown>, ok?: string) => {
    try {
      await fn()
      if (ok) toast('success', ok)
    } catch (e) {
      toast('error', errorMessage(e))
    } finally {
      refresh()
    }
  }

  const save = () =>
    run(async () => {
      const saved = await api.saveSettings(draft)
      setDraft(saved)
      setLang(saved.language === 'vi' ? 'vi' : 'en')
    }, t('set.saved'))

  const num = (k: keyof AppSettings, label: MessageKey) => (
    <Field label={t(label)}>
      <Input
        inputMode="numeric"
        value={String(draft[k])}
        onChange={(e) => {
          const n = Number(e.target.value.replace(/\D/g, ''))
          set(k, (Number.isFinite(n) ? n : 0) as never)
        }}
      />
    </Field>
  )

  return (
    <div className="h-full space-y-4 overflow-y-auto p-5">
      <div className="flex items-center gap-3">
        <h1 className="mr-auto text-lg font-semibold text-slate-100">{t('set.title')}</h1>
        <Button variant="primary" onClick={save} data-testid="save-settings">
          {t('common.save')}
        </Button>
      </div>

      <Card title={t('set.provider')}>
        <div className="grid gap-4 p-4 md:grid-cols-2">
          <div className="space-y-3">
            <Field label={t('set.provider')}>
              <Select value={draft.provider} onChange={(e) => set('provider', e.target.value as AppSettings['provider'])} data-testid="provider-select">
                <option value="yt_dlp">{t('set.providerYtdlp')}</option>
                <option value="youtube_data_api">{t('set.providerYoutube')}</option>
                <option value="mock">{t('set.providerMock')}</option>
              </Select>
            </Field>
            <Field label={t('set.extractorPath')} hint={t('set.extractorPathHint')}>
              <Input
                value={draft.extractor_binary_path}
                onChange={(e) => set('extractor_binary_path', e.target.value)}
                placeholder="/path/to/yt-dlp"
                spellCheck={false}
              />
            </Field>
            <div className="flex flex-wrap items-center gap-2 text-xs">
              <Badge tone={p.kind === 'mock' ? 'amber' : p.configured ? 'green' : 'red'}>{p.capabilities.display_name}</Badge>
              {p.kind === 'yt_dlp' && p.configured && <Badge tone="slate">{t('provider.extractorFound')}</Badge>}
              <span className="text-slate-500">
                {t(p.quota.search ? 'provider.generalQuota' : 'provider.quota')}: {integer(p.quota.used_units, locale)}/{integer(p.quota.daily_limit, locale)} ({p.quota.day})
              </span>
              {p.quota.search && <span className="text-slate-500">
                {t('provider.searchQuota')}: {integer(p.quota.search.used_calls, locale)}/{integer(p.quota.search.daily_limit, locale)}
              </span>}
            </div>
            <p className="text-xs text-slate-500">{p.capabilities.policy_note}</p>
            {pendingProvider && <p className="text-xs text-amber-300">{t('provider.saveBeforeTest')}</p>}
            <Button
              size="sm"
              variant="outline"
              disabled={pendingProvider || testing || !p.configured}
              onClick={async () => {
                setTesting(true)
                try {
                  await run(async () => {
                    const r = await api.testConnection()
                    toast(r.ok ? 'success' : 'error', r.ok
                      ? t(p.kind === 'mock' ? 'provider.mockCheckOk' : 'provider.liveCheckOk')
                      : r.code ? `${r.code}: ${r.message}` : r.message)
                  })
                } finally {
                  setTesting(false)
                }
              }}
            >
              {t(testing ? 'provider.testing' : 'set.test')}
            </Button>
          </div>
          <div className="space-y-3">
            <Field label={t('set.apiKey')} hint={t('set.apiKeyHint')}>
              <div className="flex gap-2">
                <Input type="password" autoComplete="off" spellCheck={false} placeholder={p.has_api_key ? '••••••••••••' : 'AIza…'} value={apiKey} onChange={(e) => setApiKey(e.target.value)} disabled={draft.provider !== 'youtube_data_api'} />
                <Button
                  onClick={() =>
                    run(async () => {
                      await api.setApiKey(apiKey)
                      setApiKey('')
                    }, t('set.saveKey'))
                  }
                  disabled={draft.provider !== 'youtube_data_api' || !apiKey.trim()}
                >
                  <KeyRound className="h-3.5 w-3.5" />
                  {t('set.saveKey')}
                </Button>
              </div>
            </Field>
            <p className="text-xs text-slate-500">
              {draft.provider === 'youtube_data_api'
                ? p.has_api_key
                  ? t('set.apiKeySaved')
                  : t('set.apiKeyMissing')
                : t('set.apiKeyOptional')}{' '}
              {draft.provider === 'youtube_data_api' ? t('set.apiKeyHint') : null}
            </p>
            <div className="flex flex-wrap gap-2">
              {p.has_api_key && (
                <Button size="sm" variant="ghost" onClick={() => run(() => api.deleteApiKey(), t('set.removeKey'))}>
                  {t('set.removeKey')}
                </Button>
              )}
              <Button size="sm" variant="ghost" onClick={() => api.openExternal(API_KEY_HELP).catch((e) => toast('error', errorMessage(e)))}>
                <ExternalLink className="h-3.5 w-3.5" />
                {t('set.getKey')}
              </Button>
            </div>
          </div>
        </div>
      </Card>

      <Card title={t('set.performance')}>
        <div className="grid grid-cols-2 gap-3 p-4 md:grid-cols-4 xl:grid-cols-6">
          {num('max_concurrent_requests', 'set.concurrency')}
          {num('requests_per_second', 'set.rps')}
          {num('max_pending_jobs', 'set.pending')}
          {num('write_queue_capacity', 'set.writeQueue')}
          {num('db_batch_size', 'set.batch')}
          {num('retry_attempts', 'set.retries')}
          {num('request_timeout_secs', 'set.timeout')}
          {num('daily_quota_units', 'set.quota')}
          {draft.provider === 'youtube_data_api' && num('daily_search_calls', 'provider.searchQuota')}
          {num('sqlite_cache_mib', 'set.cache')}
          {num('read_connections', 'set.readers')}
          {num('max_running_campaigns', 'set.runningCampaigns')}
          {num('frontend_cache_rows', 'set.cacheRows')}
        </div>
        <p className="px-4 pb-3 text-xs text-slate-500">{t('set.restartNote')}</p>
      </Card>

      <Card title={t('set.data')}>
        <div className="grid grid-cols-2 gap-3 p-4 md:grid-cols-4">
          {num('refresh_after_days', 'set.refreshDays')}
          {num('retention_days', 'set.retentionDays')}
          {num('provider_log_retention_days', 'set.logRetention')}
          <div className="flex items-end pb-2">
            <Switch checked={draft.provider !== 'youtube_data_api' && draft.metrics_history_enabled} onChange={(v) => set('metrics_history_enabled', v)} disabled={draft.provider === 'youtube_data_api'} label={t('set.metricsHistory')} />
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-3 border-t border-slate-800 px-4 py-3 text-sm">
          <span className="text-slate-400">
            {t('set.stale')}: {stale.data ? `${integer(stale.data.channels, locale)} ch · ${integer(stale.data.videos, locale)} vid (> ${stale.data.retention_days} d)` : '—'}
          </span>
          <Button size="sm" variant="outline" disabled={!stale.data || stale.data.channels + stale.data.videos === 0} onClick={() => run(async () => {
            const r = await api.purgeStale()
            toast('success', `${r.stale_channels_deleted} channels, ${r.stale_videos_deleted} videos deleted`)
            stale.refetch()
          })}>
            {t('set.purgeStale')}
          </Button>
          <Button size="sm" variant="danger" className="ml-auto" onClick={() => setConfirmDemo('mock')}>
            {t('set.purgeMock')}
          </Button>
          <Button size="sm" variant="danger" onClick={() => setConfirmDemo('all')}>
            {t('set.purgeDemo')}
          </Button>
        </div>
        <p className="px-4 pb-3 text-xs text-slate-500">{t('set.retentionHint')}</p>
      </Card>

      <div className="grid grid-cols-1 gap-4 xl:grid-cols-2">
        <Card title={t('set.appearance')}>
          <div className="grid grid-cols-2 gap-3 p-4">
            <Field label={t('set.language')}>
              <Select value={draft.language} onChange={(e) => set('language', e.target.value)} data-testid="language-select">
                <option value="en">English</option>
                <option value="vi">Tiếng Việt</option>
              </Select>
            </Field>
            <div className="flex items-end pb-2">
              <Switch checked={draft.export_include_descriptions} onChange={(v) => set('export_include_descriptions', v)} label={t('set.exportDescriptions')} />
            </div>
          </div>
        </Card>
        <Card title={t('set.dbLocation')}>
          <div className="space-y-2 p-4 text-sm">
            <div className="break-all rounded-md border border-slate-800 bg-slate-950/50 px-3 py-2 font-mono text-xs text-slate-300">{info.database_path}</div>
            <div className="flex gap-2">
              <Button size="sm" variant="outline" onClick={() => run(async () => {
                const p = await api.chooseDatabaseLocation()
                if (p) toast('info', `${t('set.locationNote')} → ${p}`)
              })}>
                {t('set.changeLocation')}
              </Button>
              <Button size="sm" variant="ghost" onClick={() => run(async () => toast('info', `${t('set.locationNote')} → ${await api.resetDatabaseLocation()}`))}>
                {t('set.resetLocation')}
              </Button>
            </div>
            <p className="text-xs text-slate-500">{t('set.locationNote')}</p>
          </div>
        </Card>
      </div>

      <Card title={t('export.history')}>
        <div className="max-h-64 overflow-y-auto">
          {(exports.data ?? []).map((e) => (
            <div key={e.id} className="grid grid-cols-[140px_60px_1fr_80px_80px] items-center gap-2 border-t border-slate-800/60 px-4 py-1.5 text-xs">
              <span className="text-slate-500">{dateTime(e.created_at, locale)}</span>
              <Badge>{e.format}</Badge>
              <span className="truncate text-slate-300" title={e.path}>
                {e.scope} → {e.path}
              </span>
              <span className="text-right tabular-nums text-slate-400">{integer(e.row_count, locale)}</span>
              <Badge tone={e.status === 'done' ? 'green' : e.status === 'running' ? 'blue' : 'red'}>{e.status}</Badge>
            </div>
          ))}
        </div>
      </Card>

      <Card title={t('set.about')}>
        <div className="p-4 text-xs text-slate-400">
          v{info.version} · schema {info.schema_version} · {info.platform}
        </div>
      </Card>

      <Dialog
        open={confirmDemo !== null}
        onClose={() => setConfirmDemo(null)}
        title={t(confirmDemo === 'all' ? 'set.purgeDemo' : 'set.purgeMock')}
        footer={
          <>
            <Button variant="ghost" onClick={() => setConfirmDemo(null)}>
              {t('common.cancel')}
            </Button>
            <Button variant="danger" onClick={() => run(async () => {
              const r = await api.purgeDemo(confirmDemo === 'all')
              setConfirmDemo(null)
              setCampaignId(null)
              toast('success', `${r.channels_deleted} channels, ${r.videos_deleted} videos deleted`)
              qc.invalidateQueries()
            })}>
              {t('common.delete')}
            </Button>
          </>
        }
      >
        <p className="text-sm text-slate-300">{t(confirmDemo === 'all' ? 'set.purgeDemoConfirm' : 'set.purgeMockConfirm')}</p>
      </Dialog>
    </div>
  )
}
