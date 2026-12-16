import { lazy, Suspense } from 'react'
import type { EChartsCoreOption } from 'echarts/core'
import { useT } from '@/lib/i18n'
import { Empty } from './ui'

const ChartCanvas = lazy(() => import('./ChartCanvas'))

export function Chart({ option, height = 260 }: { option: EChartsCoreOption; height?: number }) {
  const { t } = useT()
  return (
    <Suspense fallback={<div style={{ height }}><Empty><span role="status">{t('common.loading')}</span></Empty></div>}>
      <ChartCanvas option={option} height={height} />
    </Suspense>
  )
}
