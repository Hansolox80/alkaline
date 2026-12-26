// Walks the calculators of local AI: every model, in every format and context, on PCs from no card at all to 96 GB, in both
// languages and four window sizes. The rules are the ones of `measure.mjs`; `audit.mjs` covers the rest of the screen.
//
//   node scripts/visual/calculator.mjs <folder> --bridge 7110 [--card none,6,96] [--lang en,pt-BR] [--size 1040x680]
//     [--shots <folder>] [--jobs 4] [--every]
//
// Each view moves the real controls and waits for the sums of the real program. The formats, contexts, batches and caches are
// dealt between the models, and the end says how many pairs of them appeared. `--every` is the long walk: all the
// combinations of all the controls, measuring only the calculator.
import { mkdirSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { launch } from './browser.mjs'
import { findings, options, verdict } from './found.mjs'
import { measure } from './measure.mjs'
import { boot, serve, settled, speak } from './serve.mjs'

const words = process.argv.slice(2)
const { option, list, sizes: window } = options(words)
const ui = resolve(words[0] ?? 'dist')
const bridge = option('bridge', '7099')
const shots = option('shots', '')
const jobs = Number(option('jobs', '4'))
const every = words.includes('--every')
const sizes = window('1040x680,1360x880,1920x1080,3840x2160')

const PC = {
  ram: { gb: 63.7, free: 38.2, mts: 5600, kind: 'DDR5' },
  cpu: { name: 'AMD Ryzen 9 9950X3D', cores: 16, threads: 32, features: ['AVX', 'AVX2', 'FMA3', 'F16C', 'AVX-512', 'VNNI'] },
  drive: { model: 'Samsung SSD 9100 PRO with Heatsink 4TB', mbps: 14210 },
  portable: false,
}
const card = (name, gb, free, gbps, integrated = false) => ({ name, gb, free, gbps, integrated })
const small = { ...PC, ram: { gb: 15.71, free: 6.9, mts: 3200, kind: 'DDR4' }, drive: { model: 'KXG70ZNV1T02 NVMe KIOXIA 1024GB', mbps: 2104 }, portable: true }
/** From nothing free to everything free. */
const CARDS = {
  none: { ...small, ram: { ...small.ram, gb: 7.86, free: 0.4 }, gpus: [] },
  2: { ...small, gpus: [card('NVIDIA GeForce GTX 1050', 2, 0, 112)] },
  6: { ...small, gpus: [card('NVIDIA GeForce RTX 3060 Laptop GPU', 6, 5.6, 336)] },
  full: { ...small, gpus: [card('NVIDIA GeForce RTX 3060 Laptop GPU', 6, 0, 336)] },
  12: { ...PC, gpus: [card('NVIDIA GeForce RTX 5070', 12, 9.8, 672)] },
  24: { ...PC, gpus: [card('AMD Radeon RX 7900 XTX', 24, 24, 960)] },
  two: { ...PC, gpus: [card('NVIDIA GeForce RTX 3090', 24, 21.3, 936), card('NVIDIA GeForce RTX 3090', 24, 23.7, 936)] },
  shared: { ...PC, ram: { gb: 31.4, free: 22.8, mts: 8000, kind: 'LPDDR5' }, gpus: [card('AMD Radeon(TM) 8060S Graphics', 96, 96, 256, true)] },
  96: { ...PC, ram: { gb: 191.6, free: 170.2, mts: 6000, kind: 'DDR5' }, gpus: [card('NVIDIA RTX PRO 6000 Blackwell Workstation Edition', 96, 96, 1792)] },
}
const cards = list('card', every ? '6' : Object.keys(CARDS).join(','))

/** Runs before the page: how many questions are waiting for an answer. */
const COUNT = `window.__waiting = 0; { const ask = window.fetch; window.fetch = (...a) => { window.__waiting++; return ask(...a).finally(() => window.__waiting--) } }`

/**
 * Inside the page: moves the controls of the calculator as a person would, for the models from `from` on, and measures each
 * stop. Stops at the first `most` views, so that the pages answer from time to time.
 */
async function calculator({ from, turns, every, most }) {
  const frame = () => new Promise((r) => requestAnimationFrame(r))
  const still = async () => {
    for (let quiet = 0; quiet < 2; ) {
      await frame()
      quiet = window.__waiting === 0 ? quiet + 1 : 0
    }
  }
  const write = (el, value) => {
    if (el.value === String(value)) return
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(el), 'value').set.call(el, String(value))
    el.dispatchEvent(new Event(el.matches('select') ? 'change' : 'input', { bubbles: true }))
  }
  const area = document.querySelector('main section:has(> button[aria-expanded])')
  const all = (what) => [...area.querySelectorAll(what)]
  const group = (i) => [...all('[role="radiogroup"]')[i].querySelectorAll('button')]
  const press = (b) => b.getAttribute('aria-checked') === 'true' || b.click()
  const out = { views: 0, texts: 0, problems: [], pairs: [], next: null }

  press(group(0)[0])
  await still()
  const known = [...all('select')[0].options].map((o) => o.value)
  press(group(0)[2])
  await still()
  const steps = Number(all('input[type="range"]')[0].max) + 1
  const models = [...known, ...Array.from({ length: steps }, (_, i) => i)]

  for (let m = from; m < models.length; m++) {
    const byName = m < known.length
    press(group(0)[byName ? 0 : 2])
    await still()
    write(byName ? all('select')[0] : all('input[type="range"]')[0], models[m])
    await still()
    const formats = [...all('select').at(-1).options].map((o) => o.value)
    const views = []
    if (every) for (let q = 0; q < formats.length; q++) for (let c = 0; c < 7; c++) for (let b = 0; b < 4; b++) for (let k = 0; k < 4; k++) views.push([q, c, b, k])
    else for (let turn = 0; turn < turns; turn++) views.push([(m * 3 + turn * 5) % formats.length, (m + turn * 3) % 7, (m + turn) % 4, (Math.floor(m / 4) + turn) % 4])
    for (const [q, c, b, k] of views) {
      write(all('select').at(-1), formats[q])
      write(all('input[type="range"]')[byName ? 0 : 1], c)
      press(group(1)[b])
      // Without Flash Attention, the other caches are off.
      const flash = area.querySelector('[role="switch"]')
      if ((flash.getAttribute('aria-checked') === 'true') !== k < 3) flash.click()
      await frame()
      if (k < 3) press(group(2)[k])
      await still()
      // The slider of the layers at the end says what happens when it goes over.
      const layers = all('input[type="range"]').at(-1)
      if ((q + c) % 3 === 0 && layers.max !== '6') {
        write(layers, layers.max)
        await frame()
      }
      const { texts, problems } = window.__measure(every ? area : undefined)
      out.views++
      out.texts += texts
      out.pairs.push([formats[q], `c${c}`, `b${b}`, `k${k}`].join('|'))
      const label = byName ? all('select')[0].selectedOptions[0].textContent : `size ${models[m]}`
      for (const p of problems) out.problems.push([`${label} ${formats[q]} context ${c} batch ${b} cache ${k}`, p])
    }
    if (out.views >= most && m + 1 < models.length) return { ...out, next: m + 1 }
  }
  return out
}

/** Inside the page: each card and each amount of RAM that the simulator offers. */
async function upgrade() {
  const frame = () => new Promise((r) => requestAnimationFrame(r))
  const area = [...document.querySelectorAll('main section:has(> button[aria-expanded])')].at(-1)
  if (area.querySelector('button').getAttribute('aria-expanded') === 'false') area.querySelector('button').click()
  const still = async () => {
    for (let quiet = 0; quiet < 2; ) {
      await frame()
      quiet = window.__waiting === 0 ? quiet + 1 : 0
    }
  }
  await still()
  const pick = (el, i) => {
    Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(el, el.options[i].value)
    el.dispatchEvent(new Event('change', { bubbles: true }))
  }
  const out = { views: 0, texts: 0, problems: [] }
  const selects = () => area.querySelectorAll('select')
  for (let i = 0; i < selects()[0].options.length; i++) {
    pick(selects()[0], i)
    pick(selects()[1], i % selects()[1].options.length)
    await still()
    const { texts, problems } = window.__measure(area)
    out.views++
    out.texts += texts
    for (const p of problems) out.problems.push([`${selects()[0].selectedOptions[0].textContent} + ${selects()[1].selectedOptions[0].textContent}`, p])
  }
  return out
}

const { note, print } = findings()
const seen = new Set()
let views = 0
let texts = 0

async function walk(name, lang, [width, height], browser) {
  const crashes = []
  const server = await serve(ui, bridge, 'laptop', lang, CARDS[name])
  const before = `${boot('laptop', lang, { tab: 'ai.readiness' })}; ${COUNT}; localStorage.setItem('folds', '{"calc":true}'); window.__measure = ${measure}`
  const page = await browser.open(`http://127.0.0.1:${server.port}/?bridge=${server.port}`, before, crashes)
  await page.size(width, height)
  await settled(page, server.state, 500)
  const where = `${name} ${lang} ${width}x${height}`
  const count = (scene, r) => {
    views += r.views
    texts += r.texts
    for (const [what, p] of r.problems) note(scene, `${where}: ${what}`, p)
    for (const c of crashes.splice(0)) note(scene, where, { rule: 'error in the page', text: c.slice(0, 300) })
  }
  const turns = width === sizes[0][0] ? 4 : 1
  for (let from = 0; from !== null; ) {
    const r = await page.run(calculator, { from, turns, every, most: 400 })
    count('calculator', r)
    for (const p of r.pairs) {
      const parts = p.split('|')
      for (let i = 0; i < 4; i++) for (let j = i + 1; j < 4; j++) seen.add(`${parts[i]}|${parts[j]}`)
    }
    from = r.next
  }
  if (shots) await page.shot(join(shots, `calculator-${name}-${lang}-${width}.png`))
  if (!every) count('upgrade', await page.run(upgrade))
  await page.close()
  server.close()
}

if (shots) mkdirSync(shots, { recursive: true })
const began = Date.now()
const browser = await launch()
try {
  for (const lang of list('lang', 'en,pt-BR')) {
    await speak(bridge, lang)
    const queue = cards.flatMap((c) => sizes.map((s) => [c, s]))
    await Promise.all(Array.from({ length: jobs }, async () => {
      for (let part; (part = queue.shift()); ) await walk(part[0], lang, part[1], browser)
    }))
  }
} finally {
  await browser.close()
}
const problems = print()
const kinds = [...seen].reduce((all, p) => all.add(p.split('|')[0]).add(p.split('|')[1]), new Set())
const formats = [...kinds].filter((k) => !/^[cbk]\d$/.test(k)).length
const possible = formats * (7 + 4 + 4) + 7 * 4 + 7 * 4 + 4 * 4
console.log(`\n${views} views and ${texts} texts measured in ${Math.round((Date.now() - began) / 1000)} s, ${seen.size} of ${possible} pairs of format, context, batch and cache: ${verdict(problems)}`)
process.exit(problems > 0 ? 1 : 0)
