// The screens of the interface, and the way to each one in its page.
import { source } from './serve.mjs'

export const TABS = [...source('src/modules/registry.tsx').matchAll(/tab\('([a-z.]+)'/g)].map((m) => m[1])

/** Opens a screen as a person does, through its area in the sidebar when its tab isn't there. */
export const go = (page, tab) =>
  page.run(async (id) => {
    const pause = () => new Promise((r) => setTimeout(r, 60))
    const hit = () => {
      const b = document.querySelector(`[data-id="${id}"]`)
      b?.click()
      return Boolean(b)
    }
    if (hit()) return true
    for (const p of document.querySelectorAll('aside nav button')) {
      p.click()
      await pause()
      if (hit()) return true
    }
    return false
  }, tab)

/** Opens everything that is folded, and says how many there were. A list that keeps only one row open stops by itself. */
export const unfold = (page) =>
  page.run(async () => {
    let opened = 0
    const closed = () => [...document.querySelectorAll('main [aria-expanded="false"]')].filter((b) => !b.disabled)
    for (let last = Infinity; closed().length > 0 && closed().length < last && opened < 60; ) {
      last = closed().length
      for (const b of closed()) {
        if (!b.isConnected || b.getAttribute('aria-expanded') !== 'false') continue
        b.click()
        opened++
        await new Promise((r) => setTimeout(r, 15))
      }
    }
    return opened
  })
