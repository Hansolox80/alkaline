// Stands between the interface and the program in the visual checks: the interface is the real one, and the answers come from
// the real program, completed with the example PCs of `pc.mjs` where the test machine has no hardware to read. Nothing that a
// click asks for reaches the program: only questions do.
import { existsSync, readFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { extname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { GIVES, twins } from './clicks.mjs'
import { ask, EXAMPLES, patch, PCS } from './pc.mjs'

export const source = (file) => readFileSync(fileURLToPath(new URL(`../../${file}`, import.meta.url)), 'utf8')

/**
 * `desktop` has the sidebar collapsed. `user` = the same PC as most people open alkaline, without Administrator. `bare` = a
 * PC that reports nothing: what the program itself answers on the machine of the tests. `crowded` = hundreds of sensors,
 * games, programs and drivers.
 * Each one uses another AI program (see `engines.mjs`), and a name such as `laptop+off` chooses it.
 */
const ALL = {
  laptop: { pc: PCS.laptop, engine: 'ollama' },
  desktop: { pc: PCS.desktop, engine: 'remote', collapsed: true },
  busy: { pc: PCS.laptop, engine: 'loading', busy: true },
  crowded: { pc: PCS.desktop, engine: 'many', crowd: 400 },
  user: { pc: PCS.desktop, engine: 'locked', elevated: false },
  bare: { pc: null, elevated: false },
}
export function scenarioOf(name) {
  const [pc, engine] = name.split('+')
  if (!ALL[pc]) throw new Error(`There is no example PC "${pc}"`)
  return engine ? { ...ALL[pc], engine } : ALL[pc]
}
/** What only reads. Everything else is answered here, and never reaches the program. */
const QUESTIONS = new Set([...JSON.parse(source('scripts/contract-steps.json')).map((s) => s.cmd), 'library.detail', 'diskmap.view', 'ai.commands', 'ai.inspect', 'sensors.history', 'blackbox.incident'].filter((c) => !/Start$|Stop$|\.start$|\.stop$|testDns|lagStart/.test(c)))
const TWINS = twins(QUESTIONS, EXAMPLES)
const answers = new Map()
/** Actions that would need an example answer. */
export const unanswered = new Set()
/** Questions that an example PC should answer, and the machine of the tests can't: the screen would show only the error. */
export const refused = new Map()
/** Everything that the screens got, once each, by command. */
export const given = new Map()

async function question(bridge, cmd, args, lang, hardware) {
  const key = `${bridge} ${lang} ${cmd} ${JSON.stringify(args)} ${JSON.stringify(hardware)}`
  if (!answers.has(key))
    answers.set(
      key,
      fetch(`http://127.0.0.1:${bridge}/api`, { method: 'POST', body: JSON.stringify({ cmd, args, pc: hardware }) })
        .then(async (r) => ({ ok: r.ok, body: await r.json() }))
        .catch(() => ({ ok: false, body: { code: 'error', message: 'The program did not answer' } })),
    )
  return answers.get(key)
}

/** A color or a box in the middle of a transition would be measured as if it stayed like that. */
const STILL = '<style>*, ::before, ::after { transition: none !important; animation: none !important }</style>'
const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.woff2': 'font/woff2', '.svg': 'image/svg+xml', '.png': 'image/png' }

/** As the program does with its settings: what is inside of a group and wasn't sent stays. */
const group = (v) => v !== null && typeof v === 'object' && !Array.isArray(v)
const merged = (old, now) => (group(old) && group(now) ? { ...old, ...Object.fromEntries(Object.entries(now).map(([k, v]) => [k, merged(old[k], v)])) } : now)

/**
 * Serves the interface of the folder `ui`, answered by the program at the port `bridge`: `7110`, or `7110+7112` when there is
 * another copy of it, open without Administrator, for the PCs of ordinary accounts. `hardware` replaces the one of the example
 * PC in the sums of local AI.
 */
export function serve(ui, bridges, scenario, lang, hardware) {
  const { pc, busy = false, crowd = 0, engine = null, elevated = true, collapsed = false } = scenarioOf(scenario)
  const [full, ordinary = full] = String(bridges).split('+')
  const bridge = elevated ? full : ordinary
  const state = { asked: 0, last: 0 }
  /** What the clicks changed in each status. */
  const changed = new Map()
  let config = null
  const server = createServer(async (req, res) => {
    const { pathname } = new URL(req.url, 'http://x')
    if (pathname.startsWith('/frame/')) {
      const r = await fetch(`http://127.0.0.1:${bridge}${pathname}`).catch(() => null)
      return r?.ok ? res.end(Buffer.from(await r.arrayBuffer())) : res.writeHead(404).end()
    }
    if (pathname !== '/api') {
      const file = pathname === '/' ? 'index.html' : pathname
      if (!existsSync(join(ui, file))) return res.writeHead(404).end()
      res.setHeader('content-type', TYPES[extname(file)] ?? 'application/octet-stream')
      const content = readFileSync(join(ui, file))
      return res.end(file === 'index.html' ? String(content).replace('</head>', `${STILL}</head>`) : content)
    }
    state.asked++
    let text = ''
    for await (const part of req) text += part
    const { cmd, args } = JSON.parse(text)
    // An action gives back the status that its screen reads, with what the click changed.
    const twin = TWINS.get(cmd)
    const asked = QUESTIONS.has(cmd) || cmd === 'app.info' ? cmd : twin
    let { ok, body } = asked ? await question(bridge, asked, twin ? null : pc ? ask(pc, cmd, args) : args, lang, hardware ?? pc?.ai) : { ok: true, body: null }
    const example = patch(pc, twin ?? cmd, ok ? body : null, args, { lang, busy, crowd, engine, elevated })
    if (example !== null) [ok, body] = [true, example]
    if (twin && body && !Array.isArray(body)) {
      const now = { ...changed.get(twin) }
      for (const [k, v] of Object.entries(args ?? {})) if (k in body && typeof v === typeof body[k] && typeof v !== 'object') now[k] = v
      changed.set(twin, now)
    }
    if (body && changed.has(twin ?? cmd)) body = { ...body, ...changed.get(twin ?? cmd) }
    if (pc && !ok && (elevated || body.code !== 'requires_admin')) refused.set(cmd, body.message)
    if (ok && body === null && cmd !== 'app.setConfig' && !/\bnull$|^void$/.test(GIVES.get(cmd))) unanswered.add(cmd)
    if (cmd === 'app.info') {
      config ??= { ...body.config, language: lang, sidebarCollapsed: collapsed, onboarding_completed: true }
      body = { ...body, elevated, config }
    }
    if (cmd === 'app.setConfig') body = config = merged(config, args)
    state.asked--
    state.last = Date.now()
    const sent = JSON.stringify(body)
    if (ok) given.set(cmd, (given.get(cmd) ?? new Set()).add(sent))
    res.writeHead(ok ? 200 : 400, { 'content-type': 'application/json' }).end(sent)
  })
  return new Promise((done) => server.listen(0, '127.0.0.1', () => done({ port: server.address().port, state, close: () => server.close() })))
}


/** The program answers in its own language, so two languages can't be asked at the same time. */
export async function speak(bridges, language) {
  for (const bridge of String(bridges).split('+')) {
    const r = await fetch(`http://127.0.0.1:${bridge}/api`, { method: 'POST', body: JSON.stringify({ cmd: 'app.setConfig', args: { language } }) })
    if (!r.ok) throw new Error(`The program refused the language: ${await r.text()}`)
  }
}

/** What the program tells the interface when it opens, and the keys of the dictionary, to find one shown as it is. */
const KEYS = ['src/i18n/en.ts', 'src/i18n/ai/en.ts'].flatMap((f) => [...source(f).matchAll(/^ {2}'([\w.]+)':/gm)].map((m) => m[1]))
export const boot = (scenario, lang, more = {}) => {
  const first = { tab: 'overview.panel', lang, theme: 'dark', elevated: scenarioOf(scenario).elevated ?? true, units: { temp: 'c', currency: lang === 'pt-BR' ? 'BRL' : 'USD', symbol: null }, ...more }
  return `window.__ALKALINE__ = ${JSON.stringify(first)}; window.__KEYS__ = new Set(${JSON.stringify(KEYS)})`
}

/** Until the answers arrived and the screen stopped changing. The readings of each second don't count. */
export async function settled(page, state, least = 120) {
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
  const quiet = () => state.asked === 0 && Date.now() - state.last >= 80
  await sleep(least)
  // A screen that arrives late asks its questions late, so the two are looked at until both are still.
  for (let round = 0; round < 10; round++) {
    for (let i = 0; i < 1000 && !quiet(); i++) await sleep(20)
    await page.run(async () => {
      await document.fonts.ready
      let last = performance.now()
      const watch = new MutationObserver((all) => {
        if (all.some((m) => m.addedNodes.length > 0 && [...m.addedNodes].some((n) => n.nodeType === 1))) last = performance.now()
      })
      watch.observe(document.body, { childList: true, subtree: true })
      const loading = () => [...document.querySelectorAll('main [role="status"], dialog[open] [role="status"]')].some((e) => e.querySelector('.animate-spin'))
      for (let i = 0; i < 200 && (performance.now() - last < 100 || loading()); i++) await new Promise((r) => setTimeout(r, 20))
      watch.disconnect()
    })
    if (state.asked === 0) return
  }
}
