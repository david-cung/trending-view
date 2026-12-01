import { clsx, type ClassValue } from 'clsx'
import { twMerge } from 'tailwind-merge'

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs))
}

/** Placeholder for values the provider did not report. Never shown as 0. */
export const UNKNOWN = '—'

export function compact(n: number | null | undefined, locale = 'en'): string {
  if (n === null || n === undefined || Number.isNaN(n)) return UNKNOWN
  return new Intl.NumberFormat(locale, { notation: 'compact', maximumFractionDigits: 1 }).format(n)
}

export function integer(n: number | null | undefined, locale = 'en'): string {
  if (n === null || n === undefined || Number.isNaN(n)) return UNKNOWN
  return new Intl.NumberFormat(locale, { maximumFractionDigits: 0 }).format(n)
}

export function percent(fraction: number | null | undefined, digits = 1, locale = 'en'): string {
  if (fraction === null || fraction === undefined || Number.isNaN(fraction)) return UNKNOWN
  return new Intl.NumberFormat(locale, { style: 'percent', maximumFractionDigits: digits }).format(fraction)
}

export function decimal(n: number | null | undefined, digits = 2, locale = 'en'): string {
  if (n === null || n === undefined || Number.isNaN(n)) return UNKNOWN
  return new Intl.NumberFormat(locale, { maximumFractionDigits: digits }).format(n)
}

export function duration(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined) return UNKNOWN
  const h = Math.floor(seconds / 3600)
  const m = Math.floor((seconds % 3600) / 60)
  const s = Math.floor(seconds % 60)
  const mm = String(m).padStart(h ? 2 : 1, '0')
  const ss = String(s).padStart(2, '0')
  return h ? `${h}:${mm}:${ss}` : `${mm}:${ss}`
}

export function elapsed(seconds: number): string {
  if (seconds < 60) return `${seconds}s`
  const h = Math.floor(seconds / 3600)
  const m = Math.floor((seconds % 3600) / 60)
  return h ? `${h}h ${m}m` : `${m}m ${seconds % 60}s`
}

export function date(ts: number | null | undefined, locale = 'en'): string {
  if (ts === null || ts === undefined) return UNKNOWN
  return new Date(ts * 1000).toLocaleDateString(locale, { year: 'numeric', month: 'short', day: 'numeric' })
}

export function dateTime(ts: number | null | undefined, locale = 'en'): string {
  if (ts === null || ts === undefined) return UNKNOWN
  return new Date(ts * 1000).toLocaleString(locale, {
    year: 'numeric',
    month: 'short',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  })
}

export function bytes(n: number | null | undefined): string {
  if (n === null || n === undefined) return UNKNOWN
  const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB']
  let v = n
  let i = 0
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024
    i++
  }
  return `${v.toFixed(i === 0 ? 0 : 1)} ${units[i]}`
}

/** Parses a user-entered number; empty input means "no limit" (null). */
export function parseOptionalInt(value: string): number | null {
  const trimmed = value.replace(/[\s,_]/g, '')
  if (!trimmed) return null
  const m = /^(\d+(?:\.\d+)?)([kKmMbB])?$/.exec(trimmed)
  if (!m) return null
  const mult = { k: 1e3, m: 1e6, b: 1e9 }[m[2]?.toLowerCase() as 'k' | 'm' | 'b'] ?? 1
  return Math.round(parseFloat(m[1]) * mult)
}

export function countryFlag(code: string | null | undefined): string {
  if (!code || code.length !== 2) return ''
  const base = 0x1f1e6
  const upper = code.toUpperCase()
  return String.fromCodePoint(base + upper.charCodeAt(0) - 65, base + upper.charCodeAt(1) - 65)
}
