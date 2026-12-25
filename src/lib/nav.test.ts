import { afterAll, beforeAll, expect, it, vi } from 'vitest'

// The module reads the first tab from the window and saves the last one a moment after each change.
let nav: typeof import('./nav')
beforeAll(async () => {
  vi.stubGlobal('window', { __ALKALINE__: { tab: 'tools.settings' } })
  vi.useFakeTimers()
  nav = await import('./nav')
})
afterAll(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

it('opens where the settings are now when the last screen was saved before they moved', () => {
  expect(nav.tabStore.get()).toBe('settings.general')
})

it('an old address given later also finds the settings', () => {
  nav.go('hw.gpu')
  expect(nav.tabStore.get()).toBe('hw.gpu')
  nav.go('tools.settings')
  expect(nav.tabStore.get()).toBe('settings.general')
})
