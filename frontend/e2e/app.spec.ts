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
  await page.getByTestId('niche-sidebar').getByRole('button', { name: /Gaming/ }).click()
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
  await expect(page.getByRole('navigation', { name: 'Main' })).toContainText('Tổng quan')
})

test('market charts state when they are computed from a sample', async ({ page }) => {
  await page.getByRole('navigation', { name: 'Main' }).getByRole('button', { name: 'Market' }).click()
  await expect(page.getByTestId('chart-sample-note')).toContainText('50,000 most recently discovered of 120,000 channels')
})

test('browser without the desktop runtime shows an explicit notice', async ({ browser }) => {
  const page = await browser.newPage()
  await page.goto('/')
  await expect(page.getByText('Desktop runtime required')).toBeVisible()
  await page.close()
})
