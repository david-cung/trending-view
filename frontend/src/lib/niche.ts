import type { NicheKeyword } from './types'

/** One keyword per line; an optional two-letter "lang:" prefix sets the language. */
export function textToKeywords(text: string): NicheKeyword[] {
  return text
    .split('\n')
    .map((l) => l.trim())
    .filter(Boolean)
    .map((l) => {
      const m = /^([a-z]{2}):\s*(.+)$/i.exec(l)
      return m ? { keyword: m[2].trim(), language: m[1].toLowerCase(), country: null } : { keyword: l, language: null, country: null }
    })
}

export function keywordsToText(list: NicheKeyword[]): string {
  return list.map((k) => (k.language ? `${k.language}: ${k.keyword}` : k.keyword)).join('\n')
}
