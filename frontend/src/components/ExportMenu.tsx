import { useEffect, useRef, useState } from 'react'
import { ChevronDown, Download, FileBraces, FileSpreadsheet, FileText } from 'lucide-react'
import { api } from '@/lib/ipc'
import { errorMessage } from '@/lib/queries'
import { useT } from '@/lib/i18n'
import { useUi } from '@/store/ui'
import type { ExportFormat, ExportScope } from '@/lib/types'
import { Button } from './ui'

/** Exports always go through a native save dialog opened by the backend. */
export function ExportMenu({ scope, label, disabled }: { scope: () => ExportScope; label?: string; disabled?: boolean }) {
  const { t } = useT()
  const [open, setOpen] = useState(false)
  const ref = useRef<HTMLDivElement>(null)
  const toast = useUi((s) => s.toast)
  const upsertExport = useUi((s) => s.upsertExport)

  useEffect(() => {
    if (!open) return
    const close = (e: MouseEvent) => {
      if (!ref.current?.contains(e.target as Node)) setOpen(false)
    }
    window.addEventListener('mousedown', close)
    return () => window.removeEventListener('mousedown', close)
  }, [open])

  const run = async (format: ExportFormat) => {
    setOpen(false)
    try {
      const started = await api.startExport(scope(), format)
      if (started) {
        upsertExport({ export_id: started.export_id, path: started.path, rows: 0, status: 'running', error: null })
      }
    } catch (e) {
      toast('error', errorMessage(e))
    }
  }

  const items: { f: ExportFormat; icon: typeof FileText; label: string }[] = [
    { f: 'csv', icon: FileText, label: t('export.csv') },
    { f: 'xlsx', icon: FileSpreadsheet, label: t('export.xlsx') },
    { f: 'json', icon: FileBraces, label: t('export.json') },
  ]

  return (
    <div className="relative" ref={ref}>
      <Button size="sm" variant="outline" onClick={() => setOpen((o) => !o)} disabled={disabled}>
        <Download className="h-3.5 w-3.5" />
        {label ?? t('common.export')}
        <ChevronDown className="h-3 w-3" />
      </Button>
      {open && (
        <div className="absolute right-0 top-full z-40 mt-1 w-44 overflow-hidden rounded-md border border-slate-700 bg-slate-900 py-1 shadow-xl">
          {items.map((i) => (
            <button key={i.f} onClick={() => run(i.f)} className="flex w-full items-center gap-2 px-3 py-1.5 text-left text-sm text-slate-200 hover:bg-slate-800">
              <i.icon className="h-3.5 w-3.5 text-slate-400" />
              {i.label}
            </button>
          ))}
        </div>
      )}
    </div>
  )
}
