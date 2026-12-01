import { describe, expect, it } from 'vitest'
import { canPause, canStop, defaultConfig, maxSearchQuota, parseKeywords, stateTone } from './campaign'
import { keywordsToText, textToKeywords } from './niche'
import { dictionaries, translate } from './i18n'

describe('campaign helpers', () => {
  it('parses comma and newline separated keywords', () => {
    expect(parseKeywords('a, b\n c ,,\n')).toEqual(['a', 'b', 'c'])
  })

  it('estimates the search quota upper bound', () => {
    const c = { ...defaultConfig(null), search_kinds: ['video', 'channel'] as const, max_pages_per_keyword: 3 }
    expect(maxSearchQuota(10, { ...c, search_kinds: [...c.search_kinds] })).toBe(10 * 2 * 3 * 100)
  })

  it('maps lifecycle states to allowed actions', () => {
    expect(canPause('RUNNING')).toBe(true)
    expect(canPause('PAUSED')).toBe(false)
    expect(canStop('PAUSED')).toBe(true)
    expect(canStop('COMPLETED')).toBe(false)
    expect(stateTone('QUOTA_EXHAUSTED')).toBe('amber')
  })
})

describe('niche keyword text', () => {
  it('round-trips language prefixes', () => {
    const kws = textToKeywords('vi: phim hay\nmovie recap\n')
    expect(kws).toEqual([
      { keyword: 'phim hay', language: 'vi', country: null },
      { keyword: 'movie recap', language: null, country: null },
    ])
    expect(keywordsToText(kws)).toBe('vi: phim hay\nmovie recap')
  })
})

describe('i18n', () => {
  it('has a non-empty Vietnamese translation for every key', () => {
    for (const key of Object.keys(dictionaries.en) as (keyof typeof dictionaries.en)[]) {
      expect(dictionaries.vi[key], key).toBeTruthy()
    }
  })

  it('interpolates variables', () => {
    expect(translate('en', 'market.smallHitsHint', { subs: '10,000', views: '100,000' })).toContain('10,000')
  })
})
