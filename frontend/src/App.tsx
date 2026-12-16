import { lazy, Suspense, useEffect, type ComponentType } from 'react'
import { MonitorX } from 'lucide-react'
import { hasDesktopRuntime } from '@/lib/ipc'
import { errorMessage, useAppInfo, useEngineEvents } from '@/lib/queries'
import { useT } from '@/lib/i18n'
import { useUi, type Screen } from '@/store/ui'
import { ExportTray, MainNav, Toasts, TopBar } from '@/components/Layout'
import { ChannelDrawer } from '@/components/ChannelDrawer'
import { Dashboard } from '@/screens/Dashboard'
import { Empty } from '@/components/ui'

const SCREENS: Record<Screen, ComponentType> = {
  dashboard: Dashboard,
  niches: lazy(() => import('@/screens/NicheExplorer').then((module) => ({ default: module.NicheExplorer }))),
  channels: lazy(() => import('@/screens/Explorers').then((module) => ({ default: module.ChannelExplorer }))),
  videos: lazy(() => import('@/screens/Explorers').then((module) => ({ default: module.VideoExplorer }))),
  campaigns: lazy(() => import('@/screens/CampaignManager').then((module) => ({ default: module.CampaignManager }))),
  market: lazy(() => import('@/screens/MarketAnalysis').then((module) => ({ default: module.MarketAnalysis }))),
  watchlist: lazy(() => import('@/screens/Explorers').then((module) => ({ default: module.Watchlist }))),
  system: lazy(() => import('@/screens/SystemMonitor').then((module) => ({ default: module.SystemMonitor }))),
  settings: lazy(() => import('@/screens/Settings').then((module) => ({ default: module.Settings }))),
}

const WITH_NICHE_SIDEBAR = new Set(['dashboard', 'niches', 'channels', 'videos', 'market'])

function Shell() {
  const screen = useUi((s) => s.screen)
  const setLang = useUi((s) => s.setLang)
  const info = useAppInfo()
  const { t } = useT()
  useEngineEvents()

  useEffect(() => {
    const l = info.data?.settings.language
    if (l === 'vi' || l === 'en') {
      setLang(l)
      document.documentElement.lang = l
    }
  }, [info.data?.settings.language, setLang])

  if (info.isError) {
    return (
      <div className="flex h-screen flex-col items-center justify-center gap-2 p-8 text-center">
        <h1 className="text-lg font-semibold text-rose-300">{t('app.loadFailed')}</h1>
        <p className="max-w-xl text-sm text-slate-400">{errorMessage(info.error)}</p>
      </div>
    )
  }

  const hasNiches = WITH_NICHE_SIDEBAR.has(screen)
  const ActiveScreen = SCREENS[screen]

  return (
    <div className="flex h-screen flex-col overflow-hidden">
      <TopBar hasNiches={hasNiches} />
      <div className="flex min-h-0 flex-1">
        <MainNav />
        <main className="min-h-0 min-w-0 flex-1 overflow-hidden">
          <Suspense fallback={<Empty><span role="status">{t('common.loading')}</span></Empty>}>
            <ActiveScreen />
          </Suspense>
        </main>
      </div>
      <ChannelDrawer />
      <ExportTray />
      <Toasts />
    </div>
  )
}

export default function App() {
  const { t } = useT()
  if (!hasDesktopRuntime()) {
    return (
      <div className="flex h-screen flex-col items-center justify-center gap-3 p-8 text-center">
        <MonitorX className="h-10 w-10 text-slate-500" />
        <h1 className="text-lg font-semibold text-slate-100">{t('app.desktopRequired')}</h1>
        <p className="max-w-lg text-sm text-slate-400">{t('app.desktopRequiredBody')}</p>
      </div>
    )
  }
  return <Shell />
}
