import { forwardRef, useEffect, type ButtonHTMLAttributes, type InputHTMLAttributes, type ReactNode, type SelectHTMLAttributes, type TextareaHTMLAttributes } from 'react'
import { X, type LucideIcon } from 'lucide-react'
import { cn } from '@/lib/format'

type Variant = 'default' | 'primary' | 'danger' | 'warning' | 'success' | 'ghost' | 'outline'
type Size = 'sm' | 'md' | 'icon'

const variants: Record<Variant, string> = {
  default: 'bg-[#1a2436] text-slate-100 hover:bg-[#223049] border border-[#2a384e]',
  primary: 'bg-rose-600 text-white hover:bg-rose-500',
  danger: 'bg-rose-600 text-white hover:bg-rose-500',
  warning: 'bg-amber-500 text-slate-950 hover:bg-amber-400 font-semibold',
  success: 'bg-emerald-600 text-white hover:bg-emerald-500 font-semibold',
  ghost: 'text-slate-300 hover:bg-[#1a2436] hover:text-slate-100',
  outline: 'border border-[#2a384e] text-slate-200 hover:bg-[#1a2436]',
}

const sizes: Record<Size, string> = {
  sm: 'h-7 px-2.5 text-xs gap-1.5',
  md: 'h-8 px-3 text-[13px] gap-1.5',
  icon: 'h-7 w-7 justify-center',
}

export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: Variant
  size?: Size
}

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  { className, variant = 'default', size = 'md', type = 'button', ...props },
  ref,
) {
  return (
    <button
      ref={ref}
      type={type}
      className={cn(
        'inline-flex shrink-0 items-center rounded-md font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-sky-500/60 disabled:pointer-events-none disabled:opacity-45',
        variants[variant],
        sizes[size],
        className,
      )}
      {...props}
    />
  )
})

export const Input = forwardRef<HTMLInputElement, InputHTMLAttributes<HTMLInputElement>>(function Input(
  { className, ...props },
  ref,
) {
  return (
    <input
      ref={ref}
      className={cn(
        'h-8 w-full rounded-md border border-[#2a384e] bg-[#0d1524] px-2.5 text-[13px] text-slate-100 placeholder:text-slate-500 focus:border-sky-500/60 focus:outline-none focus:ring-1 focus:ring-sky-500/30 disabled:opacity-50',
        className,
      )}
      {...props}
    />
  )
})

export const Textarea = forwardRef<HTMLTextAreaElement, TextareaHTMLAttributes<HTMLTextAreaElement>>(
  function Textarea({ className, ...props }, ref) {
    return (
      <textarea
        ref={ref}
        className={cn(
          'w-full rounded-md border border-[#2a384e] bg-[#0d1524] px-2.5 py-1.5 text-[13px] text-slate-100 placeholder:text-slate-500 focus:border-sky-500/60 focus:outline-none focus:ring-1 focus:ring-sky-500/30',
          className,
        )}
        {...props}
      />
    )
  },
)

export const Select = forwardRef<HTMLSelectElement, SelectHTMLAttributes<HTMLSelectElement>>(function Select(
  { className, children, ...props },
  ref,
) {
  return (
    <select
      ref={ref}
      className={cn(
        'h-8 w-full rounded-md border border-[#2a384e] bg-[#0d1524] px-2 text-[13px] text-slate-100 focus:border-sky-500/60 focus:outline-none focus:ring-1 focus:ring-sky-500/30 disabled:opacity-50',
        className,
      )}
      {...props}
    >
      {children}
    </select>
  )
})

export function Field({ label, hint, children, className }: { label: ReactNode; hint?: ReactNode; children: ReactNode; className?: string }) {
  return (
    <label className={cn('flex min-w-0 flex-col gap-1', className)}>
      <span className="text-xs font-medium text-slate-300" title={typeof hint === 'string' ? hint : undefined}>
        {label}
      </span>
      {children}
    </label>
  )
}

export function Card({ className, children, title, actions }: { className?: string; children: ReactNode; title?: ReactNode; actions?: ReactNode }) {
  return (
    <section className={cn('rounded-lg border border-[#1e2a3d] bg-[#0d1524]/90 shadow-sm', className)}>
      {(title || actions) && (
        <header className="flex items-center justify-between gap-2 border-b border-[#1e2a3d] px-3 py-2">
          <h3 className="text-[13px] font-semibold text-slate-200">{title}</h3>
          <div className="flex items-center gap-1.5">{actions}</div>
        </header>
      )}
      {children}
    </section>
  )
}

const badgeTones = {
  slate: 'bg-slate-800 text-slate-300 border-slate-700',
  red: 'bg-red-500/15 text-red-300 border-red-500/30',
  amber: 'bg-amber-500/15 text-amber-300 border-amber-500/30',
  green: 'bg-emerald-500/15 text-emerald-300 border-emerald-500/30',
  blue: 'bg-sky-500/15 text-sky-300 border-sky-500/30',
  violet: 'bg-violet-500/15 text-violet-300 border-violet-500/30',
}

export function Badge({ tone = 'slate', className, children, title }: { tone?: keyof typeof badgeTones; className?: string; children: ReactNode; title?: string }) {
  return (
    <span title={title} className={cn('inline-flex items-center gap-1 rounded border px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide', badgeTones[tone], className)}>
      {children}
    </span>
  )
}

export function Progress({
  value,
  className,
  tone = 'red',
  label,
}: {
  value: number
  className?: string
  tone?: 'red' | 'amber' | 'green' | 'blue' | 'violet' | 'slate'
  label?: string
}) {
  const color = {
    red: 'bg-red-500',
    amber: 'bg-amber-400',
    green: 'bg-emerald-500',
    blue: 'bg-sky-500',
    violet: 'bg-violet-500',
    slate: 'bg-slate-400',
  }[tone]
  const v = Math.max(0, Math.min(100, Number.isFinite(value) ? value : 0))
  return (
    <div className={cn('h-1 w-full overflow-hidden rounded-full bg-navy-700', className)} role="progressbar" aria-label={label} aria-valuenow={Math.round(v)} aria-valuemin={0} aria-valuemax={100}>
      <div className={cn('h-full rounded-full motion-safe:transition-[width] motion-safe:duration-500', color)} style={{ width: `${v}%` }} />
    </div>
  )
}

export function Switch({ checked, onChange, label, disabled }: { checked: boolean; onChange: (v: boolean) => void; label: ReactNode; disabled?: boolean }) {
  return (
    <label className={cn('inline-flex cursor-pointer select-none items-center gap-2 text-sm text-slate-300', disabled && 'cursor-not-allowed opacity-50')}>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        disabled={disabled}
        onClick={() => onChange(!checked)}
        className={cn('relative h-5 w-9 rounded-full transition-colors', checked ? 'bg-sky-500' : 'bg-slate-700')}
      >
        <span className={cn('absolute top-0.5 h-4 w-4 rounded-full bg-white transition-transform', checked ? 'translate-x-4' : 'translate-x-0.5')} />
      </button>
      {label}
    </label>
  )
}

export function Dialog({ open, onClose, title, children, footer, wide }: { open: boolean; onClose: () => void; title: ReactNode; children: ReactNode; footer?: ReactNode; wide?: boolean }) {
  useEffect(() => {
    if (!open) return
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && onClose()
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [open, onClose])
  if (!open) return null
  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/70 p-6 backdrop-blur-sm" onMouseDown={onClose}>
      <div
        role="dialog"
        aria-modal="true"
        className={cn('flex max-h-full w-full flex-col rounded-xl border border-slate-700 bg-slate-900 shadow-2xl', wide ? 'max-w-3xl' : 'max-w-lg')}
        onMouseDown={(e) => e.stopPropagation()}
      >
        <header className="flex items-center justify-between border-b border-slate-800 px-5 py-3">
          <h2 className="text-base font-semibold text-slate-100">{title}</h2>
          <Button variant="ghost" size="icon" onClick={onClose} aria-label="Close">
            <X className="h-4 w-4" />
          </Button>
        </header>
        <div className="min-h-0 overflow-auto px-5 py-4">{children}</div>
        {footer && <footer className="flex justify-end gap-2 border-t border-slate-800 px-5 py-3">{footer}</footer>}
      </div>
    </div>
  )
}

export function Empty({ children }: { children: ReactNode }) {
  return <div className="flex h-full min-h-24 items-center justify-center p-6 text-center text-sm text-slate-500">{children}</div>
}

export function Stat({
  label,
  value,
  sub,
  tone,
  progress,
  children,
  icon: Icon,
}: {
  label: ReactNode
  value: ReactNode
  sub?: ReactNode
  tone: 'red' | 'blue' | 'green' | 'amber' | 'violet' | 'slate'
  /** 0–100 bar under the value; omit when unknown. */
  progress?: number | null
  children?: ReactNode
  icon?: LucideIcon
}) {
  const color = {
    red: 'text-red-400',
    blue: 'text-sky-400',
    green: 'text-emerald-400',
    amber: 'text-amber-400',
    violet: 'text-violet-400',
    slate: 'text-slate-200',
  }[tone]
  const barTone = tone === 'slate' ? 'slate' : tone
  return (
    <div className={cn('min-w-0 rounded-lg border border-navy-700 bg-navy-850', Icon ? 'px-3 py-3 sm:px-4' : 'px-2.5 py-2')}>
      <div className="flex items-center justify-between gap-2">
        <div className="text-xs font-medium text-slate-400">{label}</div>
        {Icon && (
          <span className={cn('grid size-7 shrink-0 place-items-center rounded-md bg-navy-800', color)}>
            <Icon className="size-4" aria-hidden="true" />
          </span>
        )}
      </div>
      <div className={cn('mt-1 font-semibold leading-none tabular-nums tracking-tight', Icon ? 'text-[clamp(1.25rem,2.1vw,1.75rem)] text-slate-50' : `text-[22px] ${color}`)}>{value}</div>
      {sub && <div className="mt-1 text-[11px] text-slate-400">{sub}</div>}
      {progress != null && Number.isFinite(progress) && <Progress className="mt-1.5" value={progress} tone={barTone} />}
      {children}
    </div>
  )
}
