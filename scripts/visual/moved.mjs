// What has another place or size between two builds of the interface. A margin that goes missing overlaps nothing, so no rule of
// the audit sees it: before a change in something that many screens share, keep a build, and compare it with the new one.
//
//   node scripts/visual/moved.mjs <folder before> <folder after> --bridge 7110+7112 [--only hw,ai.api] [--pc laptop,desktop]
//     [--lang pt-BR] [--size 1360x880]
//
// The program at each port and the example PCs are the ones of `audit.mjs`. The exit code is 1 when something moved.
import { resolve } from 'node:path'
import { launch } from './browser.mjs'
import { findings, options } from './found.mjs'
import { go, TABS, unfold } from './screens.mjs'
import { boot, serve, settled, speak } from './serve.mjs'

const words = process.argv.slice(2)
const { option, list, sizes } = options(words)
const builds = words.slice(0, 2).map((folder) => resolve(folder))
const bridge = option('bridge', '7110')
const only = list('only', '')
const tabs = TABS.filter((t) => only.some((o) => t.startsWith(o)))

/** Every part of a screen, with its box. Of a title, only its words: the box around them may leave room for the focus. */
const places = () => {
  const main = document.querySelector('main')
  main.scrollTop = 0
  const said = (e) => (e.getAttribute('aria-label') ?? e.innerText ?? '').replace(/\s+/g, ' ').trim().replace(/[\d.,]+/g, '#').slice(0, 50)
  return [...main.querySelectorAll('section, h1, h2, h3, p, li, table, tr, canvas, button, input, select, textarea, [role]')]
    .filter((e) => e.getClientRects().length > 0)
    .map((e) => {
      const words = document.createRange()
      words.selectNodeContents(e)
      const r = (/^H\d$/.test(e.tagName) ? words : e).getBoundingClientRect()
      return { name: `${e.localName} "${said(e)}"`, x: r.left, y: r.top, wide: r.width, tall: r.height }
    })
}

const { note, print } = findings()
let same = 0
const compare = (scene, where, [before, after]) => {
  const odd = before.findIndex((e, i) => e.name !== after[i]?.name)
  if (odd >= 0 || before.length !== after.length) return note(scene, where, { rule: 'other contents', text: `${before[odd]?.name ?? 'nothing'}, now ${after[odd < 0 ? before.length : odd]?.name ?? 'nothing'}` })
  const off = before.map((a, i) => [a, after[i]]).filter(([a, b]) => ['x', 'y', 'wide', 'tall'].some((k) => Math.abs(a[k] - b[k]) > 0.5))
  if (off.length === 0) return same++
  const at = (e) => `${Math.round(e.wide)}×${Math.round(e.tall)} at ${Math.round(e.x)}, ${Math.round(e.y)}`
  // What comes below a box that grew moved with it: the first ones tell the reason.
  for (const [a, b] of off.slice(0, 3)) note(scene, where, { rule: 'moved', text: `${a.name}: from ${at(a)} to ${at(b)}${off.length > 3 ? `, with ${off.length - 1} more` : ''}` })
}

const browser = await launch()
try {
  for (const lang of list('lang', 'pt-BR')) {
    await speak(bridge, lang)
    for (const pc of list('pc', 'laptop'))
      for (const [width, height] of sizes('1360x880')) {
        const open = async (ui) => {
          const server = await serve(ui, bridge, pc, lang)
          const page = await browser.open(`http://127.0.0.1:${server.port}/?bridge=${server.port}`, boot(pc, lang), [])
          await page.size(width, height)
          await settled(page, server.state, 500)
          return { page, server, still: () => settled(page, server.state) }
        }
        const both = await Promise.all(builds.map(open))
        const where = `${pc} ${lang} ${width}x${height}`
        for (const tab of tabs) {
          const look = (act) => Promise.all(both.map(async ({ page, still }) => (await act(page), await still(), page.run(places))))
          compare(tab, where, await look((page) => go(page, tab)))
          compare(`${tab} (open)`, where, await look(unfold))
        }
        for (const { page, server } of both) {
          await page.close()
          server.close()
        }
      }
  }
} finally {
  await browser.close()
}
const moved = print()
console.log(`\n${same} views with everything in the same place${moved ? `, and ${moved} differences` : ''}`)
process.exit(moved > 0 ? 1 : 0)
