import { afterAll, beforeAll, beforeEach, expect, it, vi } from 'vitest'

// The module reads the first tab from the window and saves the last one a moment after each change.
let nav: typeof import('./nav')
beforeAll(async () => {
  vi.stubGlobal('window', {})
  vi.useFakeTimers()
  nav = await import('./nav')
})
afterAll(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
})
beforeEach(() => {
  nav.tabStore.set('overview.panel')
})

it('the gear opens the settings and goes back to where the person was', () => {
  nav.go('hw.gpu')
  nav.toggleSettings()
  expect(nav.tabStore.get()).toBe(nav.SETTINGS)
  nav.toggleSettings()
  expect(nav.tabStore.get()).toBe('hw.gpu')
})

it('the gear also goes back when the settings were opened in another way', () => {
  nav.go('net.ping')
  nav.go(nav.SETTINGS)
  // A second visit to the same screen isn't a place to go back to.
  nav.go(nav.SETTINGS)
  nav.toggleSettings()
  expect(nav.tabStore.get()).toBe('net.ping')
})
