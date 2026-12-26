// Goes through every screen of alkaline, in both languages and themes and in five window sizes, and measures what is out
// of place: overlaps, cut texts, sideways scrolling, cards and buttons out of line, raw texts (the rules are in `measure.mjs`).
//
//   VITE_BRIDGE=1 npx vite build --outDir <folder> --emptyOutDir
//   alkaline.exe --devbridge 7110        and, with ALKALINE_STANDARD=1, another copy of it: alkaline.exe --devbridge 7112
//   node scripts/visual/audit.mjs <folder> --bridge 7110+7112 [--only ai.readiness,hw] [--pc laptop,desktop,busy,user,bare]
//     [--lang en,pt-BR] [--size 1040x680,1360x816@1.25] [--theme dark,light] [--clicks] [--shots <folder>] [--answers <file>]
//
// The interface is the real one and the answers come from the real program, completed with the example PCs of `pc.mjs`
// where the test machine has no hardware to read. Nothing that a click asks for reaches the program: only questions do.
// `--pc laptop+off` is the same PC with another AI program in use, by the names of `engines.mjs`, and `laptop+all` goes
// through all of them. `--clicks` also presses every button, chooses in every list, moves every slider, writes in every
// field, and measures what comes. The exit code is 1 when something is wrong.
//
// `--answers` keeps what the screens got, for `node scripts/check-contract.mjs <file>`: an example PC can't say something
// that the program never says.
import { mkdirSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { launch } from './browser.mjs'
import { GIVES } from './clicks.mjs'
import { NAMES } from './engines.mjs'
import { findings, options, verdict } from './found.mjs'
import { measure, tooltips } from './measure.mjs'
import { boot, given, refused, serve, settled as still, source, speak, unanswered } from './serve.mjs'

const words = process.argv.slice(2)
const { option, list, sizes: window } = options(words)
const ui = resolve(words[0] ?? 'dist')
const bridge = option('bridge', '7099')
const only = option('only', '')
const clicks = words.includes('--clicks')
const shots = option('shots', '')
const jobs = Number(option('jobs', '4'))
// The smallest window, a screen of 1920×1080 at 150%, the first window at 125% and at 100%, and a whole screen.
const sizes = window('1040x680,1280x672@1.5,1360x816@1.25,1360x880,1920x1080')
/** The same windows by the scale of their screen: each scale needs a browser of its own. */
const screens = [...Map.groupBy(sizes, ([, , scale]) => scale)]
const themes = list('theme', 'dark,light')
const langs = list('lang', 'en,pt-BR')

const scenarios = list('pc', 'laptop,desktop,busy,user,bare').flatMap((s) => (s.endsWith('+all') ? NAMES.map((engine) => s.replace('all', engine)) : s))

const TABS = [...source('src/modules/registry.tsx').matchAll(/tab\('([a-z.]+)'/g)].map((m) => m[1])
const SETUP_STEPS = Number(source('src/lib/setup.ts').match(/STEPS = (\d+)/)[1])
const wanted = (scene) => !only || only.split(',').some((o) => scene === o || scene.startsWith(`${o}.`) || scene.startsWith(`${o} `))
const SCENES = [...TABS, 'palette', ...Array.from({ length: SETUP_STEPS }, (_, i) => `setup ${i + 1}`)].filter(wanted)
/** The walk is split so that several windows go through it at the same time. */
const PARTS = Array.from({ length: Math.ceil(SCENES.length / 9) }, (_, i) => SCENES.slice(i * 9, i * 9 + 9))

const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

/* ───────────── The walk ───────────── */

const { note, print } = findings()
const heights = {}
/** Where the title of the screens starts, for each kind of window. */
const edges = {}
let measured = 0
let texts = 0
let tips = 0

/** Changes the theme with the button of the title bar, as a person does, so that the charts are drawn again too. */
const paint = async (theme) => {
  const root = document.documentElement
  if (root.dataset.theme === theme) return
  document.querySelector('header button:has(.lucide-sun, .lucide-moon)').click()
  await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(null))))
  if (root.dataset.theme !== theme) throw new Error(`The theme is still ${root.dataset.theme}`)
}

/** One window that goes through some of the screens, in the sizes of one scale. */
async function walk(browser, [scale, windows], scenario, lang, scenes) {
  const crashes = []
  const server = await serve(ui, bridge, scenario, lang)
  const url = `http://127.0.0.1:${server.port}/?bridge=${server.port}`
  const open = (more) => browser.open(url, boot(scenario, lang, more), crashes)
  let page = await open()
  const settled = (least) => still(page, server.state, least)

  /** Measures what is on the screen in every size and theme. */
  const look = async (scene) => {
    for (const [i, [width, height]] of windows.entries()) {
      const size = `${width}x${height}${scale === 1 ? '' : `@${scale}`}`
      await page.size(width, height)
      await page.run(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(null)))))
      // Each size starts with the theme that the one before ended with.
      for (const theme of i % 2 ? themes.toReversed() : themes) {
        await page.run(paint, theme)
        const r = await page.run(measure)
        measured++
        texts += r.texts
        for (const p of r.problems) note(scene, `${scenario} ${lang} ${size} ${theme}`, p)
        // From one screen to the other, only what is in them changes.
        const left = scene.includes('.') ? await page.run(() => document.querySelector('main h1')?.getBoundingClientRect().left) : undefined
        const first = left === undefined ? undefined : (edges[`${scenario} ${size}`] ??= { left, scene })
        if (first && Math.abs(first.left - left) > 0.5) note(scene, `${scenario} ${lang} ${size} ${theme}`, { rule: 'title in another place', text: `${left} px from the left, and ${first.left} in ${first.scene}` })
        // The first screen fits in the first window, also on a laptop at 125%.
        const past = scene === 'overview.panel' && width >= 1360 && height >= 816 ? await page.run(() => ((m) => m.scrollHeight - m.clientHeight)(document.querySelector('main'))) : 0
        if (past > 0) note(scene, `${scenario} ${lang} ${size} ${theme}`, { rule: "doesn't fit the first window", text: `${past} px more than it shows` })
        for (const [kind, all] of Object.entries(r.sizes)) for (const [h, sample] of Object.entries(all)) ((heights[kind] ??= {})[h] ??= { sample, scenes: new Set() }).scenes.add(scene)
        if (shots) await page.shot(join(shots, `${scene.replace(/[^\w.-]+/g, '_')}-${scenario}-${lang}-${size}-${theme}.png`))
      }
      // The smallest window is where a tooltip has less room.
      if (windows[i] === sizes[0]) {
        const r = await page.run(tooltips)
        tips += r.count
        for (const p of r.problems) note(scene, `${scenario} ${lang} ${size}`, p)
        await page.run(() => document.querySelectorAll('main, main *, dialog[open] *').forEach((e) => (e.scrollTop = 0)))
      }
    }
    for (const c of crashes.splice(0)) note(scene, `${scenario} ${lang}`, { rule: 'error in the page', text: c.slice(0, 300) })
  }

  const go = (tab) =>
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

  /** Opens everything that is folded. A list that keeps only one row open stops by itself. */
  const unfold = () =>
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

  await page.size(...windows[0])
  await settled(500)
  for (const tab of scenes.filter((x) => x.includes('.'))) {
    if (!(await go(tab))) note(tab, `${scenario} ${lang}`, { rule: 'screen not found', text: tab })
    await settled()
    await look(tab)
    if ((await unfold()) > 0) {
      await settled(250)
      await look(`${tab} (open)`)
    }
    // A click changes the same things in every scale.
    if (clicks && scale === screens[0][0]) {
      await pick(tab)
      await use(tab)
    }
  }

  /**
   * Moves what isn't a button and measures what changes: each list to its longest option and to the last one, each slider to
   * both ends, each search to words that nothing has. Then everything goes back to what it was.
   */
  async function pick(tab) {
    const FIELDS = 'main select:not(:disabled), main input[type="range"]:not(:disabled), main label > svg + input'
    const fields = await page.run((what) => [...document.querySelectorAll(what)].map((f) => {
      if (f.type === 'range') return { was: f.value, to: [f.min, f.max].filter((v) => v !== f.value) }
      if (!f.options) return { was: f.value, to: ['zzzz'] }
      const all = [...f.options].map((o) => ({ value: o.value, text: o.textContent }))
      const longest = [...all].sort((a, b) => b.text.length - a.text.length)[0]
      return { was: f.value, to: [...new Set([longest?.value, all.at(-1)?.value])].filter((v) => v !== undefined && v !== f.value) }
    }), FIELDS)
    const move = (n, value) =>
      page.run((what, n, value) => {
        const f = document.querySelectorAll(what)[n]
        if (!f) return null
        Object.getOwnPropertyDescriptor(Object.getPrototypeOf(f), 'value').set.call(f, value)
        f.dispatchEvent(new Event(f.options ? 'change' : 'input', { bubbles: true }))
        return `${f.getAttribute('aria-label')}: ${f.selectedOptions?.[0]?.textContent ?? value}`.slice(0, 60)
      }, FIELDS, n, value)
    for (const [n, { was, to }] of fields.entries()) {
      for (const value of to) {
        const chosen = await move(n, value)
        if (!chosen) break
        await settled(120)
        await look(`${tab} > ${chosen}`)
        await back(tab)
      }
      await move(n, was)
      await settled()
    }
  }

  /** Closes what a click opened, and returns when it led to another screen. */
  async function back(tab) {
    const state = await page.run(() => ({ dialog: Boolean(document.querySelector('dialog[open]')), tab: document.querySelector('[role="tab"][aria-selected="true"]')?.dataset.id }))
    if (state.dialog) {
      await page.key('Escape', 'Escape')
      await sleep(60)
    }
    // A click can lead out of the screens, such as to the setup.
    if (!state.tab) {
      await page.close()
      page = await open()
      await page.size(...windows[0])
      await settled(500)
    }
    if (state.tab !== tab || (await page.run(() => Boolean(document.querySelector('dialog[open]'))))) {
      await page.run((id) => void document.querySelector(`[data-id="${id}"]`)?.click(), tab)
      await go(tab)
      await settled()
      await unfold()
      await settled()
    }
  }

  /**
   * Presses each button once and writes in each field, and measures what comes, until there's nothing new on the screen. The
   * ones that change what the screen shows wait for the others, or half of it would be gone before anyone pressed it.
   */
  async function use(tab) {
    const known = new Set()
    while (known.size < 250) {
      const done = await page.run((known) => {
        // The rows of the PC with hundreds of everything are the same few again, with a number in front.
        const label = (e) => ((e.localName === 'button' && e.innerText.trim()) || e.getAttribute('aria-label') || '?').replace(/^\d+ (?=.{8})/, '')
        const name = (e) => `${e.getAttribute('role') ?? ''} ${label(e)}`.trim().slice(0, 40)
        const next = (what) => [...document.querySelectorAll(what)].find((e) => !known.includes(name(e)))
        const button = 'main button:not([aria-expanded]):not(:disabled)'
        const e = next(`${button}:not([role="radio"], [role="tab"])`) ?? next('main :is(textarea, input[type="text"]:not([inputmode], label > svg + input), input[type="password"]):not(:disabled)') ?? next(button)
        if (!e) return null
        const said = name(e)
        const field = e.localName !== 'button'
        if (!field) e.click()
        else {
          // A long one, with a long word, so that the field also shows its bar.
          const more = `\n\nhttps://example.com/${'a-long-address-without-any-space/'.repeat(5)}${'\nIt also happens with the lid open'.repeat(9)}`
          const text = `Why does the fan of this PC speed up when nothing is open?${e.localName === 'textarea' ? more : ''}`
          Object.getOwnPropertyDescriptor(Object.getPrototypeOf(e), 'value').set.call(e, e.maxLength > 0 ? text.slice(0, e.maxLength) : text)
          e.dispatchEvent(new Event('input', { bubbles: true }))
        }
        return { said, field }
      }, [...known])
      if (!done) return
      known.add(done.said)
      // What depends on a text waits until the person stops typing.
      await settled(done.field ? 450 : 120)
      await look(`${tab} > ${done.said}`)
      await back(tab)
    }
  }

  /**
   * The button that changes the theme, whose words change with each press, with the real mouse and the real keyboard. It
   * explains itself under the pointer and with the focus of the keyboard, is quiet out of them and after a click, also when
   * the focus comes back to it alone, and never says what it was before.
   */
  async function explain() {
    const button = 'header button:has(.lucide-sun, .lucide-moon)'
    const now = () =>
      page.run((what) => {
        const b = document.querySelector(what)
        const r = b.getBoundingClientRect()
        return { x: r.left + r.width / 2, y: r.top + r.height / 2, label: b.dataset.tip, focus: document.activeElement === b, tip: document.querySelector('[role="tooltip"]')?.textContent ?? null }
      }, button)
    const { x, y } = await now()
    const mouse = (type) => page.mouse(type, x, y)
    const steps = [
      ['under the pointer', true, () => mouse('mouseMoved')],
      ['with the pointer out of the window', false, () => page.mouse('mouseMoved', x, -20)],
      ['under the pointer again', true, () => mouse('mouseMoved')],
      ['pressed', false, () => mouse('mousePressed')],
      ['after the click', false, () => mouse('mouseReleased')],
      ['with the focus back after a click', false, () => page.run((what) => ['blur', 'focus'].forEach((f) => document.querySelector(what)[f]()), button)],
      ['with the focus of the keyboard', true, async () => {
        await page.key('Tab', 'Tab', 8)
        await page.key('Tab', 'Tab')
      }],
      ['after a press of the keyboard', true, () => page.key('Enter', 'Enter')],
    ]
    const words = []
    for (const [when, explained, act] of steps) {
      await act()
      await sleep(400)
      const { label, focus, tip } = await now()
      words.push(label)
      const problem = tip !== (explained ? label : null) ? `shows ${tip ? `"${tip}"` : 'nothing'}` : when.includes('keyboard') && !focus ? 'lost the focus' : null
      if (problem) note('title bar', `${scenario} ${lang}`, { rule: 'tooltip of a button', text: `${when}, "${label}" ${problem}` })
    }
    // Two presses, one of the mouse and one of the keyboard: the words change twice, and end as they began.
    if (words.at(0) !== words.at(-1) || words.every((w) => w === words[0])) note('title bar', `${scenario} ${lang}`, { rule: 'tooltip of a button', text: `the presses of the check didn't work: ${words.join(', ')}` })
    await page.mouse('mouseMoved', 0, 0)
  }

  if (scenes.includes('palette')) {
    await go('overview.panel')
    await settled()
    await page.key('k', 'KeyK', 2)
    await settled(150)
    await look('palette')
    await page.key('Escape', 'Escape')
    await explain()
  }
  await page.close()
  for (const scene of scenes.filter((x) => x.startsWith('setup'))) {
    page = await open({ setup: Number(scene.split(' ')[1]) })
    await page.size(...windows[0])
    await settled(500)
    await look(scene)
    await page.close()
  }
  server.close()
}

if (shots) mkdirSync(shots, { recursive: true })
const began = Date.now()
const browsers = await Promise.all(screens.map(([scale]) => launch(scale)))
try {
  for (const lang of langs) {
    await speak(bridge, lang)
    const queue = scenarios.flatMap((s) => PARTS.flatMap((scenes) => screens.map((screen, i) => [browsers[i], screen, s, lang, scenes])))
    await Promise.all(Array.from({ length: jobs }, async () => {
      for (let part; (part = queue.shift()); ) await walk(...part)
    }))
  }
} finally {
  await Promise.all(browsers.map((b) => b.close()))
}

if (option('answers', '')) writeFileSync(option('answers', ''), [...given].flatMap(([cmd, all]) => [...all].map((a) => `### ${cmd} (0 ms)\n${a}\n`)).join(''))
for (const [cmd, why] of refused) note(cmd, 'the audit itself', { rule: 'no example answer', text: `the program refused: ${why}` })
for (const cmd of unanswered) note(cmd, 'the audit itself', { rule: 'no example answer', text: `write one in clicks.mjs: ${GIVES.get(cmd)}` })
const problems = print()
console.log('\nHeights of each kind of control, in px:')
for (const [kind, all] of Object.entries(heights)) console.log(`  ${kind}: ${Object.entries(all).sort(([a], [b]) => a - b).map(([h, { sample, scenes }]) => `${h} (${scenes.size} screens, "${sample.slice(0, 24)}")`).join(', ')}`)
console.log(`\n${measured} views, ${texts} texts and ${tips} tooltips measured in ${Math.round((Date.now() - began) / 1000)} s: ${verdict(problems)}`)
process.exit(problems > 0 ? 1 : 0)
