import { expect, test } from '@playwright/test'
import { fakeCalls, installTauriFake } from './tauri-fake'

test('a missing yt-dlp executable blocks collection and explains keyword region', async ({ page }) => {
  await installTauriFake(page, false)
  await page.goto('/')

  await expect(page.getByTestId('start-campaign')).toBeDisabled()
  await expect(page.getByText('Set the yt-dlp executable path before starting a campaign.')).toBeVisible()
  await expect(page.getByRole('combobox', { name: 'Keyword region' })).toBeVisible()
  expect((await fakeCalls(page)).some((call) => call.cmd === 'start_campaign')).toBe(false)
})

test('mock cleanup keeps the synthetic flag off', async ({ page }) => {
  await installTauriFake(page)
  await page.goto('/')
  await page.getByRole('navigation', { name: 'Main' }).getByRole('button', { name: 'Settings' }).click()
  await page.getByRole('button', { name: 'Delete mock data', exact: true }).click()
  await page.getByRole('button', { name: 'Delete', exact: true }).click()
  await expect.poll(async () => (await fakeCalls(page)).find((call) => call.cmd === 'purge_demo_data')?.args)
    .toEqual({ include_synthetic: false })
})
