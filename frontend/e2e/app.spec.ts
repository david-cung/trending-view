import { expect, test } from '@playwright/test'
import { fakeCalls, installTauriFake } from './tauri-fake'

test.beforeEach(async ({ page }) => {
  await installTauriFake(page)
  await page.goto('/')
})

test('dashboard shows mock provider and virtualized results', async ({ page }) => {
  await expect(page.getByTestId('provider-status')).toContainText('Mock data')
  await expect(page.getByText('[MOCK] Gaming channel 1', { exact: true })).toBeVisible()
  // Virtualization: only a window of the 200-row first page is in the DOM.
  const rendered = await page.getByTestId('channel-table').locator('[data-index]').count()
  expect(rendered).toBeGreaterThan(5)
  expect(rendered).toBeLessThan(80)
  // Unknown subscriber count is rendered as a dash, not 0.
  const row2 = page.getByTestId('channel-table').locator('[data-index="1"]')
  await expect(row2).toContainText('—')
})

test('starting a campaign creates it, starts it and shows live progress', async ({ page }) => {
  await page.getByRole('button', { name: 'Niche categories' }).click()
  await page.getByTestId('niche-sidebar').getByRole('button', { name: /Gaming/ }).click()
  await expect(page.getByTestId('niche-sidebar')).toBeHidden()
  await expect(page.getByText('Collecting for Gaming')).toBeVisible()
  await page.getByTestId('start-campaign').click()
  await expect(page.getByTestId('progress-panel')).toContainText('Running')
  await expect(page.getByTestId('progress-panel')).toContainText('42 / 100')
  const cmds = (await fakeCalls(page)).map((c) => c.cmd)
  expect(cmds).toContain('create_campaign')
  expect(cmds).toContain('start_campaign')
  const create = (await fakeCalls(page)).find((c) => c.cmd === 'create_campaign')!
  expect((create.args.config as { niche_slug: string }).niche_slug).toBe('gaming')
  await page.getByRole('button', { name: 'Pause' }).click()
  await expect.poll(async () => (await fakeCalls(page)).some((c) => c.cmd === 'pause_campaign')).toBe(true)
  await page.getByRole('combobox', { name: 'Campaign', exact: true }).selectOption('')
  await expect(page.getByTestId('progress-panel')).toBeHidden()
  await expect(page.getByRole('combobox', { name: 'Campaign', exact: true })).toHaveValue('')

  await page.getByRole('navigation', { name: 'Main' }).getByRole('button', { name: 'Campaigns' }).click()
  const campaign = page.getByRole('button', { name: /gaming · US/ })
  await campaign.click()
  await expect(campaign).toHaveAttribute('aria-pressed', 'true')
  await expect(page.getByRole('heading', { name: 'gaming · US' })).toBeVisible()
  await page.getByText('Campaign configuration', { exact: true }).click()
  await expect(page.locator('pre')).toContainText('"niche_slug": "gaming"')
})

test('dashboard keeps table controls and advanced settings reachable at the minimum desktop size', async ({ page }) => {
  await page.setViewportSize({ width: 1100, height: 680 })
  const nichePicker = page.getByRole('button', { name: 'Niche categories' })
  await nichePicker.click()
  const nicheSearch = page.getByRole('textbox', { name: 'Search niches…' })
  await expect(nicheSearch).toBeFocused()
  await nicheSearch.fill('no matching niche')
  await expect(page.getByText('No matching niches.')).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(nichePicker).toBeFocused()

  const advanced = page.getByRole('button', { name: 'Filters & limits' })
  await advanced.click()
  await expect(advanced).toHaveAttribute('aria-expanded', 'true')
  await expect(page.getByRole('heading', { name: 'Channel results' })).toBeAttached()
  await page.getByRole('heading', { name: 'Channel results' }).scrollIntoViewIfNeeded()
  await expect(page.getByRole('heading', { name: 'Channel results' })).toBeInViewport()

  const table = page.getByTestId('channel-table')
  await expect.poll(() => table.evaluate((el) => el.scrollWidth > el.clientWidth && el.clientHeight > 0)).toBe(true)
  const watch = table.locator('[data-index="0"]').getByTitle('Add to watchlist')
  await watch.scrollIntoViewIfNeeded()
  await expect(watch).toBeInViewport()
})

test('scrolling loads the next page with a cursor', async ({ page }) => {
  const table = page.getByTestId('channel-table')
  await expect(page.getByText('[MOCK] Gaming channel 1', { exact: true })).toBeVisible()
  await table.evaluate((el) => (el.scrollTop = el.scrollHeight))
  await expect.poll(async () => (await fakeCalls(page)).filter((c) => c.cmd === 'query_channels' && (c.args.query as { cursor: unknown }).cursor).length).toBeGreaterThan(0)
})

test('watchlist action and export go through IPC', async ({ page }) => {
  await expect(page.getByText('[MOCK] Gaming channel 1', { exact: true })).toBeVisible()
  await page.getByTestId('channel-table').locator('[data-index="0"]').getByTitle('Add to watchlist').click()
  await expect.poll(async () => (await fakeCalls(page)).some((c) => c.cmd === 'set_watchlist')).toBe(true)
  await page.getByRole('button', { name: 'Export filtered results' }).click()
  await page.getByRole('button', { name: 'CSV' }).click()
  await expect(page.getByText('/tmp/channels.csv')).toBeVisible()
  const exp = (await fakeCalls(page)).find((c) => c.cmd === 'start_export')!
  expect(exp.args.format).toBe('csv')
  expect((exp.args.scope as { entity: string }).entity).toBe('channels')
})

test('all screens render and Vietnamese localization applies', async ({ page }) => {
  for (const name of ['Niches', 'Channels', 'Videos', 'Campaigns', 'Market', 'Watchlist', 'Settings']) {
    await page.getByRole('navigation', { name: 'Main' }).getByRole('button', { name }).click()
    await expect(page.locator('main')).not.toBeEmpty()
  }
  await page.getByTestId('language-select').selectOption('vi')
  await page.getByTestId('save-settings').click()
  await expect(page.getByRole('navigation', { name: 'Điều hướng chính' })).toContainText('Tổng quan')
})

test('market charts load on demand and identify sampled data', async ({ page }) => {
  const chartRequests = await page.evaluate(() => performance.getEntriesByType('resource')
    .filter((entry) => new URL(entry.name).pathname.endsWith('/ChartCanvas.tsx')))
  expect(chartRequests).toHaveLength(0)
  await page.getByRole('navigation', { name: 'Main' }).getByRole('button', { name: 'Market' }).click()
  await expect(page.getByTestId('chart-sample-note')).toContainText('50,000 most recently discovered of 120,000 channels')
  await expect(page.locator('canvas').first()).toBeVisible()
})

test('video audience filtering combines with subscriber filters', async ({ page }) => {
  await page.getByRole('navigation', { name: 'Main' }).getByRole('button', { name: 'Videos' }).click()
  await page.getByRole('textbox', { name: 'Max channel subscribers' }).fill('49999')
  const audience = page.getByRole('button', { name: 'U.S. adult audience' })
  await audience.click()
  await expect(audience).toHaveAttribute('aria-pressed', 'true')
  await expect(page.getByText(/Matches adult-life topics and U.S. context/)).toBeVisible()
  await expect.poll(async () => {
    const call = (await fakeCalls(page)).filter((c) => c.cmd === 'query_videos').at(-1)
    return call?.args.query
  }).toMatchObject({ us_adult_only: true, max_channel_subscribers: 49_999 })

  await audience.click()
  await expect(audience).toHaveAttribute('aria-pressed', 'false')
  await expect(page.getByText(/Matches adult-life topics and U.S. context/)).toBeHidden()
})

test('browser without the desktop runtime shows an explicit notice', async ({ browser }) => {
  const page = await browser.newPage()
  await page.goto('/')
  await expect(page.getByText('Desktop runtime required')).toBeVisible()
  await page.close()
})
