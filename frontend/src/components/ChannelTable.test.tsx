import { describe, expect, it, vi, beforeEach } from 'vitest'
import { render, screen, waitFor, fireEvent } from '@testing-library/react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import type { ChannelRow, Page } from '@/lib/types'

const queryChannels = vi.fn()
const setWatchlist = vi.fn()
const openExternal = vi.fn()

vi.mock('@/lib/ipc', () => ({
  api: {
    queryChannels: (...a: unknown[]) => queryChannels(...a),
    setWatchlist: (...a: unknown[]) => setWatchlist(...a),
    openExternal: (...a: unknown[]) => openExternal(...a),
    setFlag: vi.fn(),
    appInfo: vi.fn(() => new Promise(() => {})),
    listNiches: vi.fn(async () => []),
  },
  IpcError: class extends Error {},
}))

import { ChannelTable } from './ChannelTable'

function row(id: number, patch: Partial<ChannelRow> = {}): ChannelRow {
  return {
    id,
    youtube_id: `UCmock${String(id).padStart(18, '0')}`,
    title: `[MOCK] Channel ${id}`,
    handle: `@mock${id}`,
    avatar_url: null,
    url: `https://www.youtube.com/channel/UCmock${id}`,
    subscriber_count: 1000 * id,
    view_count: 50_000 * id,
    video_count: 10,
    country: 'US',
    language: 'en',
    published_at: 1_600_000_000,
    first_discovered_at: 1_700_000_000,
    last_refreshed_at: 1_700_000_000,
    source: 'mock',
    flags: 0,
    pinned: false,
    hidden: false,
    in_watchlist: false,
    niches: [],
    campaign_status: null,
    video: null,
    ...patch,
  }
}

function renderTable() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  return render(
    <QueryClientProvider client={qc}>
      <div style={{ height: 800 }}>
        <ChannelTable query={{}} />
      </div>
    </QueryClientProvider>,
  )
}

describe('ChannelTable', () => {
  beforeEach(() => {
    queryChannels.mockReset()
    setWatchlist.mockReset()
  })

  it('renders rows, marks mock data and never shows unknown subscribers as 0', async () => {
    const page: Page<ChannelRow> = { rows: [row(1), row(2, { subscriber_count: null, country: null })], next_cursor: null }
    queryChannels.mockResolvedValue(page)
    renderTable()
    await screen.findByText('[MOCK] Channel 1')
    await waitFor(() => {
      expect(screen.getByText('[MOCK] Channel 1')).toBeInTheDocument()
      expect(screen.getAllByText('Mock').length).toBeGreaterThan(0)
      const second = screen.getByText('[MOCK] Channel 2').closest('[data-index]') as HTMLElement
      const cells = [...second.children].map((c) => c.textContent)
      // subscribers column (index 3) shows the unknown placeholder, not 0
      expect(cells[3]).toBe('—')
      expect(cells[6]).toBe('—')
    })
  })

  it('requests server-side sorting and pagination', async () => {
    queryChannels.mockResolvedValue({ rows: [row(1)], next_cursor: null })
    renderTable()
    await screen.findByText('[MOCK] Channel 1')
    expect(queryChannels).toHaveBeenCalledWith(expect.objectContaining({ sort: 'subscribers', ascending: false, cursor: null, limit: 200 }))
    fireEvent.click(screen.getByRole('button', { name: /^Views/ }))
    await waitFor(() => expect(queryChannels).toHaveBeenLastCalledWith(expect.objectContaining({ sort: 'views' })))
  })

  it('adds a channel to the watchlist', async () => {
    queryChannels.mockResolvedValue({ rows: [row(7)], next_cursor: null })
    setWatchlist.mockResolvedValue(undefined)
    renderTable()
    await screen.findByText('[MOCK] Channel 7')
    fireEvent.click(screen.getByTitle('Add to watchlist'))
    await waitFor(() => expect(setWatchlist).toHaveBeenCalledWith('channel', 7, true))
  })
})
