// Goes through the two pages that a phone opens, the remote dashboard and the shared AI, in both languages and themes and
// from the smallest phone to a tablet, with the rules of `measure.mjs`. The pages are put together here as `core::web` does,
// from the same files and dictionaries, and the readings are examples: nothing is turned on.
//
//   node scripts/visual/phone.mjs [--lang en,pt-BR] [--theme dark,light] [--size 360x740] [--shots <folder>]
import { mkdirSync } from 'node:fs'
import { createServer } from 'node:http'
import { join } from 'node:path'
import { launch } from './browser.mjs'
import { DRAWN } from './drawn.mjs'
import { findings, options, verdict } from './found.mjs'
import { measure } from './measure.mjs'
import { source } from './serve.mjs'
import { texts, words } from './words.mjs'

const { option, list, sizes } = options(process.argv.slice(2))
const shots = option('shots', '')
/** With a camera above and a bar of the system below, as an iPhone, when it is tall enough to have them. */
const notch = (width, height) => (height > width * 2 ? [47, 34] : [0, 0])
const SIZES = sizes('320x568,360x740,390x844,844x390,768x1024,1280x800')

const GB = 1024 ** 3
/** The list that keeps a number and its unit in the same line. */
const UNITS = [...source('src-tauri/src/core/fmt.rs').match(/const UNITS: &\[&str\] = &\[([^\]]*)\]/)[1].matchAll(/"([^"]+)"/g)].map((m) => m[1])
const now = Date.now()
const wave = (t, a, b, period) => a + ((b - a) * (1 + Math.sin(t / period))) / 2
const past = Array.from({ length: 900 }, (_, i) => [now - (900 - i) * 1000, [Math.round(wave(i, 58, 92, 60)), Math.round(wave(i, 50, 74, 90)), Math.round(wave(i, 60, 88, 90))]])

/** What `remote::data` sends, for PCs that leave the page full, empty, hot and asleep. */
function readings(lang) {
  const say = words(lang)
  const who = { pc: 'DESKTOP-ALKALINE-01', version: '1.1-b1 — Sodium', cpu: 'AMD Ryzen 9 9950X3D', cores: say('remote_cores', { n: 16 }), gpu: 'NVIDIA GeForce RTX 5090', ram: '2 × 32 GB DDR5 · 6000 MT/s' }
  const drive = { name: 'Samsung SSD 9100 PRO with Heatsink 4TB', size: 4_000_787_030_016, health: 'healthy', life: 97, temp: 48, letter: 'C:', free: 41.2 * GB, total: 3725 * GB }
  const full = {
    t: now,
    cpu: { load: 64.2, temp: 78.4, clock: 4588, power: 142.6, held: { on: false, text: say('remote_held_none') } },
    gpu: { load: 97.3, temp: 71, clock: 2910, power: 468.4, hotspot: 82, vram: [21.4 * GB, 32 * GB], asleep: false },
    ram: [48.7 * GB, 63.7 * GB, 71.2 * GB],
    net: [184_000_000, 11_800_000],
    disk: [6_120_000_000, 412_000_000, 87],
    energy: { watts: 692.4, cost: 0.66, measured: false, missing: [] },
    fps: { process: 'Cyberpunk2077.exe', pid: 4242, fps: 118.4, frametimeMs: 8.4, low1: 92.1, low01: 71.8 },
    ai: { model: 'Qwen3-Coder-Next-80B-A3B-Instruct-Q4_K_M', active: true, speed: 47.9, vram: 21.4 * GB, used: 28_412, context: 32_768, hot: false, spilled: true },
    battery: null,
    plugged: null,
  }
  const why = say('remote_needs_admin')
  return {
    full: { who, drive, past, live: full },
    hot: {
      who,
      past,
      drive: { ...drive, health: 'critical', life: null, temp: 71, free: 4.1 * GB },
      live: { ...full, cpu: { ...full.cpu, temp: 99.6, held: { on: true, text: `${say('remote_held_windows', { p: 71 })}` } }, gpu: { ...full.gpu, temp: 91, hotspot: 107 }, ram: [62.9 * GB, 63.7 * GB, 118.4 * GB], ai: { ...full.ai, hot: true } },
    },
    asleep: {
      who: { ...who, pc: 'NOTEBOOK', cpu: 'Intel Core i7-12700H', gpu: 'NVIDIA GeForce RTX 3060 Laptop GPU', ram: '2 × 8 GB DDR4 · 3200 MT/s' },
      drive: { ...drive, name: 'KXG70ZNV1T02 NVMe KIOXIA 1024GB' },
      past: past.map(([ms, [cpu]]) => [ms, [cpu, null, null]]),
      live: { ...full, gpu: { load: null, temp: null, clock: null, power: null, hotspot: null, vram: null, asleep: true }, fps: null, ai: { ...full.ai, active: false, speed: null, spilled: false }, energy: { watts: 18.2, cost: 0.02, measured: true, missing: [] }, battery: 100, plugged: false },
    },
    blind: {
      who: { ...who, gpu: 'Intel(R) Iris(R) Xe Graphics', ram: null },
      drive: null,
      past: [],
      live: { ...full, cpu: { load: 3, temp: null, clock: 1190, power: null, why, held: { on: true, text: say('remote_held_windows', { p: 99 }) } }, gpu: { load: 1, temp: null, clock: null, power: null, why, hotspot: null, vram: null, asleep: false }, ram: [6.9 * GB, 15.7 * GB, null], net: [0, 0], disk: [null, null, null], energy: { watts: 31, cost: 0.03, measured: false, missing: ['CPU', 'GPU'] }, fps: null, ai: null, battery: 7, plugged: true },
    },
  }
}

const ANSWER = `## Undervolt

Lowering the voltage of the **graphics card** cuts heat and noise, and \`nvidia-smi\` shows the power falling. Averylongwordthatnobodywouldwritebutamodelcouldinventtobreakthelayoutofthepage goes to the next line.

1. Open the curve of the card.
2. Choose a point such as 1,850 MHz at 850 mV.
   It keeps the clock and spends less.
3. Test it with a game for 30 minutes.

- Less heat
- The same FPS, or almost

\`\`\`
nvidia-smi --query-gpu=power.draw,clocks.gr,temperature.gpu --format=csv,noheader,nounits --loop=1
\`\`\``

/** The states of each page. `play` runs inside of it, after it opened. */
const PAGES = {
  dashboard: {
    file: 'src-tauri/src/modules/remote/page.html',
    prefix: 'web_',
    hash: 'code',
    states: (lang) => ({
      connecting: { play: () => null },
      ...Object.fromEntries(Object.entries(readings(lang)).map(([name, r]) => [name, { with: r, play: ({ who, drive, past, live }) => [{ past }, { who }, { drive }, live].forEach((d) => window.__socket.onmessage({ data: JSON.stringify(d) })) }])),
      'the PC went away': { with: readings(lang).full, play: ({ who, drive, past, live }) => { [{ past }, { who }, { drive }, live].forEach((d) => window.__socket.onmessage({ data: JSON.stringify(d) })); window.__socket.onclose({ code: 4002 }) } },
      'the PC never answered': { play: () => window.__socket.onclose({ code: 1006 }) },
      'old code': { play: () => window.__socket.onclose({ code: 4001 }) },
      'screen always on': { with: readings(lang).full, play: async ({ who, drive, past, live }) => { [{ past }, { who }, { drive }, live].forEach((d) => window.__socket.onmessage({ data: JSON.stringify(d) })); document.getElementById('awake').click(); await new Promise((r) => setTimeout(r, 150)) } },
    }),
  },
  chat: {
    file: 'src-tauri/src/modules/ai/share.html',
    prefix: 'chat_',
    hash: 'code',
    states: () => ({
      start: { play: () => null },
      answering: { with: 'How do I lower the voltage of a graphics card without losing performance, and how do I know that it worked?', play: async (text) => { window.__open = true; const x = document.getElementById('text'); x.value = text; x.dispatchEvent(new Event('input')); document.getElementById('go').click(); await new Promise((r) => setTimeout(r, 60)); x.value = `${text}\n${text}`; x.dispatchEvent(new Event('input')) } },
      answered: { with: 'And now?', play: async (text) => { const x = document.getElementById('text'); x.value = text; x.dispatchEvent(new Event('input')); document.getElementById('go').click(); await new Promise((r) => setTimeout(r, 250)) } },
      'model off': { off: true, play: () => null },
    }),
  },
}

/** Runs before the page: a connection and answers that come from here. */
function pretend(answer, off) {
  window.WebSocket = class {
    constructor() {
      this.readyState = 1
      window.__socket = this
    }
    close() {}
  }
  window.fetch = async (path) => {
    if (path === '/state') return new Response(JSON.stringify({ ready: !off, model: off ? null : 'Qwen3-Coder-Next-80B-A3B-Instruct-Q4_K_M' }))
    const lines = [{ reading: [120, 480] }, ...answer.split(/(?= )/).map((text) => ({ text })), { stats: { speed: 47.9, first: 812, tokens: 412, end: 'length' } }]
    const some = window.__open ? lines.slice(0, 1) : lines
    return new Response(new ReadableStream({
      start(c) {
        c.enqueue(new TextEncoder().encode(some.map((l) => JSON.stringify(l) + '\n').join('')))
        if (!window.__open) c.close()
      },
    }))
  }
}

const { note, print } = findings()
let views = 0
let seen = 0
if (shots) mkdirSync(shots, { recursive: true })
const began = Date.now()
const browser = await launch()
/** The pages of this language, where a phone would ask for them. */
let html = {}
const server = createServer((req, res) => {
  const page = html[new URL(req.url, 'http://x').pathname.slice(1)]
  return page ? res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' }).end(page) : res.writeHead(404).end()
})
await new Promise((r) => server.listen(0, '127.0.0.1', r))
try {
  for (const lang of list('lang', 'en,pt-BR')) {
    html = Object.fromEntries(Object.entries(PAGES).map(([name, { file, prefix }]) => {
      const own = { lang, fahrenheit: false, units: UNITS, currency: lang === 'pt-BR' ? 'BRL' : 'USD', t: texts(lang, prefix) }
      return [name, source(file).replace('/* STYLE */', () => source('src-tauri/src/core/web.css')).replace('/* SCRIPT */', () => source('src-tauri/src/core/web.js')).replace('WORDS', () => JSON.stringify(own).replaceAll('<', '\\u003c'))]
    }))
    await Promise.all(Object.entries(PAGES).flatMap(([name, { prefix, hash, states }]) => Object.entries(states(lang)).map(async ([state, { with: data, off = false, play }]) => {
      const crashes = []
      const keys = Object.keys(texts('en', prefix))
      const page = await browser.open(`http://127.0.0.1:${server.address().port}/${name}#${hash}`, `window.__KEYS__ = new Set(${JSON.stringify(keys)}); (${pretend})(${JSON.stringify(ANSWER)}, ${off}); ${DRAWN}`, crashes)
      await new Promise((r) => setTimeout(r, 400))
      await page.run(play, data ?? null)
      for (const [width, height] of SIZES) {
        await page.phone(width, height, notch(width, height))
        await page.run(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(null)))))
        for (const theme of list('theme', 'dark,light')) {
          await page.run((v) => void (document.documentElement.dataset.theme !== v && document.getElementById('theme').click()), theme)
          const r = await page.run(measure)
          views++
          seen += r.texts
          for (const p of r.problems) note(`${name}, ${state}`, `${lang} ${width}x${height} ${theme}`, p)
          if (shots) await page.shot(join(shots, `${name}-${state.replaceAll(' ', '_')}-${lang}-${width}-${theme}.png`))
        }
      }
      for (const c of crashes) note(`${name}, ${state}`, lang, { rule: 'error in the page', text: c.slice(0, 300) })
      await page.close()
    })))
  }
} finally {
  await browser.close()
  server.close()
}
const problems = print()
console.log(`\n${views} views and ${seen} texts measured in ${Math.round((Date.now() - began) / 1000)} s: ${verdict(problems)}`)
process.exit(problems > 0 ? 1 : 0)
