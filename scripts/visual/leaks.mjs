// What the interface costs while it is open. Laps around every screen in one window, with everything unfolded, as in a day
// with alkaline open: after each lap, the memory has to be the one of the lap before, and no screen may leave a timer, a
// listener, a picture or an object of the browser's own behind. Then the long lists of a PC with hundreds of everything: only
// the rows near the window exist.
//
//   node scripts/visual/leaks.mjs <folder> --bridge 7110 [--laps 6] [--pc laptop] [--lang pt-BR] [--only hw,ai.api]
import { resolve } from 'node:path'
import { launch } from './browser.mjs'
import { options, verdict } from './found.mjs'
import { boot, scenarioOf, serve, settled, source, speak } from './serve.mjs'

const words = process.argv.slice(2)
const { option, list } = options(words)
const ui = resolve(words[0] ?? 'dist')
const bridge = option('bridge', '7110')
const laps = Number(option('laps', '6'))
const scenario = option('pc', 'laptop')
const lang = option('lang', 'pt-BR')
const only = list('only', '')
const TABS = [...source('src/modules/registry.tsx').matchAll(/tab\('([a-z.]+)'/g)].map((m) => m[1]).filter((t) => only.some((o) => t.startsWith(o)))

/** Counts what the page starts and doesn't end. Runs before it. */
const COUNT = `(${() => {
  const live = { timers: new Set(), listeners: 0, observers: 0, sounds: 0 }
  const { setInterval: start, clearInterval: stop } = window
  window.setInterval = (...a) => {
    const id = start(...a)
    live.timers.add(id)
    return id
  }
  window.clearInterval = (id) => {
    live.timers.delete(id)
    stop(id)
  }
  for (const name of ['ResizeObserver', 'MutationObserver', 'IntersectionObserver']) {
    window[name] = class extends window[name] {
      #on = false
      observe(...a) {
        if (!this.#on) live.observers++
        this.#on = true
        super.observe(...a)
      }
      disconnect() {
        if (this.#on) live.observers--
        this.#on = false
        super.disconnect()
      }
    }
  }
  for (const target of [window, document]) {
    const [on, off] = [target.addEventListener.bind(target), target.removeEventListener.bind(target)]
    const known = new Map()
    const id = (type, o) => `${type} ${typeof o === 'object' ? Boolean(o?.capture) : Boolean(o)}`
    target.addEventListener = (type, f, o) => {
      const mine = known.get(f) ?? known.set(f, new Set()).get(f)
      if (!mine.has(id(type, o))) live.listeners++
      mine.add(id(type, o))
      on(type, f, o)
    }
    target.removeEventListener = (type, f, o) => {
      if (known.get(f)?.delete(id(type, o))) live.listeners--
      off(type, f, o)
    }
  }
  const Sound = window.AudioContext
  window.AudioContext = class extends Sound {
    constructor(...a) {
      super(...a)
      live.sounds++
    }
    close() {
      live.sounds--
      return super.close()
    }
  }
  const pictures = new Set()
  const get = HTMLCanvasElement.prototype.getContext
  HTMLCanvasElement.prototype.getContext = function (...a) {
    pictures.add(new WeakRef(this))
    return get.apply(this, a)
  }
  window.__left = () => {
    const loose = [...pictures].map((r) => r.deref()).filter((c) => c && !c.isConnected)
    return { timers: live.timers.size, listeners: live.listeners, observers: live.observers, sounds: live.sounds, pictures: loose.reduce((sum, c) => sum + c.width * c.height * 4, 0) }
  }
}})()`

const problems = []
const errors = []
await speak(bridge, lang)
const browser = await launch()

async function open(pc) {
  const server = await serve(ui, bridge, pc, lang)
  const page = await browser.open(`http://127.0.0.1:${server.port}/?bridge=${server.port}`, `${COUNT};${boot(pc, lang)}`, errors)
  await page.size(1360, 880)
  const still = (least) => settled(page, server.state, least)
  await still(800)
  return {
    page,
    still,
    async go(tab) {
      await page.run(async (id) => {
        const hit = () => Boolean(document.querySelector(`[data-id="${id}"]`)?.click() ?? document.querySelector(`[data-id="${id}"]`))
        for (const pillar of hit() ? [] : document.querySelectorAll('aside nav button')) {
          pillar.click()
          await new Promise((r) => requestAnimationFrame(() => setTimeout(r, 40)))
          if (hit()) return
        }
      }, tab)
      await still(60)
      await page.run(async () => {
        for (const b of document.querySelectorAll('main [aria-expanded="false"]:enabled')) {
          if (b.isConnected) b.click()
          await new Promise((r) => setTimeout(r, 10))
        }
      })
      await still(60)
    },
    async close() {
      await page.close()
      server.close()
    },
  }
}

/** What the browser kept more of in each of the last three laps, without slowing down: nobody lets go of it. */
function piling(laps) {
  const last = laps.slice(-4)
  if (last.length < 4) return []
  return [...last[3].keys()]
    .filter((kind) => kind.startsWith('blink::'))
    .map((kind) => ({ kind, n: last.map((kept) => kept.get(kind) ?? 0) }))
    .filter(({ n }) => n[1] - n[0] >= 5 && n[2] - n[1] >= 5 && n[3] - n[2] >= Math.max(5, (n[1] - n[0]) * 0.75))
}

const quiet = 'settings.about'
{
  const { page, go, close } = await open(scenario)
  await page.cdp('HeapProfiler.enable')
  const look = async () => {
    for (let i = 0; i < 2; i++) await page.cdp('HeapProfiler.collectGarbage')
    const { usedSize } = await page.cdp('Runtime.getHeapUsage')
    const { nodes, jsEventListeners } = await page.cdp('Memory.getDOMCounters')
    return { mb: usedSize / 1048576, nodes, handlers: jsEventListeners, ...(await page.run(() => window.__left())) }
  }
  await go(quiet)
  const first = await look()
  const kept = []
  let before = null
  for (let lap = 1; lap <= laps; lap++) {
    for (const tab of TABS) {
      await go(tab)
      // Only the first lap stops after each screen, to know which one left what.
      if (lap > 1) continue
      await go(quiet)
      const now = await page.run(() => window.__left())
      for (const [what, usual] of Object.entries({ ...now, ...first })) if (what in now && now[what] > usual) problems.push(`${tab} leaves ${what}: ${now[what]}, and it was ${usual}`)
    }
    await go(quiet)
    const now = await look()
    console.log(`lap ${lap}: ${now.mb.toFixed(2)} MB of JavaScript, ${now.nodes} nodes, ${now.handlers} handlers, ${now.timers} timers, ${now.listeners} listeners on the window, ${now.observers} observers`)
    if (lap > 2 && now.nodes > before.nodes * 1.02) problems.push(`lap ${lap}: ${now.nodes} nodes, and it was ${before.nodes}`)
    if (lap > 2 && now.handlers > before.handlers * 1.02) problems.push(`lap ${lap}: ${now.handlers} handlers, and it was ${before.handlers}`)
    before = now
    kept.push(await page.kept())
  }
  for (const { kind, n } of piling(kept)) problems.push(`the browser keeps more at each lap: ${n.join(', ')} ${kind.slice(0, 90)}`)
  await close()
}

/** The screens with a long list, and how many of its rows may exist before anyone scrolls. */
const LISTS = ['hw.sensors', 'hw.usage', 'hw.crashes', 'games.library', 'games.fps', 'net.lan', 'tools.startup', 'tools.drivers', 'tools.usbcom', 'tools.changes', 'ai.models']
const FEW = 100
const { crowd } = scenarioOf('crowded')
const lists = LISTS.filter((t) => TABS.includes(t))
if (lists.length) {
  const { page, go, close } = await open('crowded')
  const rows = () => page.run(() => Math.max(...[...document.querySelectorAll('main table, main ul')].map((l) => l.querySelectorAll(':scope > li, tbody > tr').length)))
  for (const tab of lists) {
    await go(tab)
    const first = await rows()
    if (first > FEW) problems.push(`${tab}: ${first} rows before anyone scrolls`)
    // Down to the end, as with the wheel: the page, and the lists with a scroll of their own.
    await page.run(async () => {
      for (let still = 0; still < 5; ) {
        const tall = document.querySelectorAll('main tr, main li').length
        for (const el of document.querySelectorAll('main, main *')) if (el.scrollHeight > el.clientHeight + 8 && /auto|scroll/.test(getComputedStyle(el).overflowY)) el.scrollTop = el.scrollHeight
        await new Promise((r) => setTimeout(r, 60))
        still = document.querySelectorAll('main tr, main li').length === tall ? still + 1 : 0
      }
    })
    const all = await rows()
    // The list of USB devices leaves out the ones that are connected, and the games with an estimate are always the same.
    if (tab !== 'games.fps' && all < crowd * 0.8) problems.push(`${tab}: only ${all} of ${crowd} rows at the end of the list`)
    console.log(`${tab}: ${first} rows at first, ${all} at the end`)
  }
  await close()
}

await browser.close()
problems.push(...new Set(errors))
for (const p of problems) console.log(p)
console.log(`\n${TABS.length} screens, ${laps} laps: ${verdict(problems.length)}`)
process.exit(problems.length ? 1 : 0)
