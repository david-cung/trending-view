import { readFileSync } from 'node:fs'
import { expect, test } from '@playwright/test'
import { installTauriFake } from './tauri-fake'

// Boots the UI under the same prototype setting as the packaged app. With
// `freezePrototype: true` Tauri runs `Object.freeze(Object.prototype)` first,
// which ECharts cannot load under (it assigns `constructor` on plain objects).
const conf = JSON.parse(readFileSync(new URL('../../src-tauri/tauri.conf.json', import.meta.url), 'utf8'))
const frozen: boolean = conf.app?.security?.freezePrototype ?? false

test('app boots with the configured prototype hardening', async ({ page }) => {
  const errors: string[] = []
  page.on('pageerror', (e) => errors.push(e.message))
  if (frozen) await page.addInitScript(() => Object.freeze(Object.prototype))
  await installTauriFake(page)
  await page.goto('/')
  await expect(page.getByTestId('provider-status')).toContainText('Mock data')
  for (const name of ['Niches', 'Channels', 'Videos', 'Campaigns', 'Market', 'Watchlist', 'System', 'Settings']) {
    await page.getByRole('navigation', { name: 'Main' }).getByRole('button', { name }).click()
    await expect(page.locator('main')).not.toBeEmpty()
  }
  expect(errors).toEqual([])
})
