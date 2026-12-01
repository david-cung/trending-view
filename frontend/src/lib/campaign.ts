import type { CampaignConfig, CampaignState } from './types'

export const REGIONS = ['US', 'GB', 'CA', 'AU', 'IN', 'VN', 'JP', 'KR', 'DE', 'FR', 'ES', 'BR', 'MX', 'ID', 'PH', 'TH']
export const LANGUAGES = ['en', 'vi', 'ja', 'ko', 'de', 'fr', 'es', 'pt', 'id', 'th', 'hi']

export const SEARCH_QUOTA_COST = 100

export function defaultConfig(niche: string | null): CampaignConfig {
  return {
    name: '',
    region_code: 'US',
    language: 'en',
    niche_slug: niche,
    seed_keywords: [],
    keyword_strategy: 'niche_dictionary',
    max_keywords: 20,
    search_kinds: ['video'],
    target_channels: 100,
    min_subscribers: null,
    max_subscribers: null,
    min_video_views: null,
    min_duration_seconds: null,
    max_duration_seconds: null,
    published_after: null,
    published_before: null,
    content_filter: 'any',
    max_runtime_minutes: null,
    max_pages_per_keyword: 3,
    uploads_per_channel: 5,
  }
}

export function parseKeywords(text: string): string[] {
  return text
    .split(/[\n,]/)
    .map((k) => k.trim())
    .filter(Boolean)
}

/** Upper bound on search quota: keywords × search kinds × pages × 100 units. */
export function maxSearchQuota(keywordCount: number, c: CampaignConfig): number {
  return keywordCount * c.search_kinds.length * c.max_pages_per_keyword * SEARCH_QUOTA_COST
}

export const ACTIVE_STATES: CampaignState[] = ['QUEUED', 'RUNNING', 'PAUSING', 'STOPPING']
export const STARTABLE_STATES: CampaignState[] = ['CREATED', 'PAUSED', 'FAILED', 'QUOTA_EXHAUSTED', 'STOPPED', 'COMPLETED']

export function canPause(s: CampaignState) {
  return s === 'RUNNING' || s === 'QUEUED'
}

export function canStop(s: CampaignState) {
  return ['RUNNING', 'PAUSING', 'QUEUED', 'CREATED', 'PAUSED', 'FAILED', 'QUOTA_EXHAUSTED'].includes(s)
}

export function stateTone(s: CampaignState): 'green' | 'amber' | 'red' | 'blue' | 'slate' {
  switch (s) {
    case 'RUNNING':
    case 'QUEUED':
      return 'blue'
    case 'COMPLETED':
      return 'green'
    case 'PAUSING':
    case 'PAUSED':
    case 'QUOTA_EXHAUSTED':
      return 'amber'
    case 'FAILED':
    case 'STOPPING':
    case 'STOPPED':
      return 'red'
    default:
      return 'slate'
  }
}
