// Uses every screen of alkaline with the real mouse and the real keyboard. `audit.mjs` measures where things are and presses
// them by code, which sees none of this: whether something covers a button, where the focus goes with a dialog and after it,
// whether the Tab key reaches everything, with its ring whole and in sight, and what the tooltips say meanwhile.
//
//   node scripts/visual/input.mjs <folder> --bridge 7110+7112 [--only ai.readiness,hw] [--pc laptop,desktop,busy,user,bare]
//     [--lang en,pt-BR] [--size 1040x680,1360x880] [--jobs 4]
//
// The folder, the program at each port and the example PCs are the ones of `audit.mjs`. The exit code is 1 when something is wrong.
import { resolve } from 'node:path'
import { launch } from './browser.mjs'
import { findings, options, verdict } from './found.mjs'
import { go, TABS, unfold } from './screens.mjs'
import { boot, serve, settled, speak } from './serve.mjs'

const words = process.argv.slice(2)
const { option, list, sizes } = options(words)
const ui = resolve(words[0] ?? 'dist')
const bridge = option('bridge', '7099')
const only = option('only', '')
const jobs = Number(option('jobs', '4'))
const tabs = TABS.filter((t) => !only || only.split(',').some((o) => t === o || t.startsWith(`${o}.`)))
const PARTS = Array.from({ length: Math.ceil(tabs.length / 6) }, (_, i) => tabs.slice(i * 6, i * 6 + 6))
/** While it's open, the test of the keyboard keeps every key for itself. */
const TAKES_KEYS = ['net.keyboard']

const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const { note, print } = findings()
const counted = { screens: 0, steps: 0, presses: 0, dialogs: 0 }

/** What the page needs to answer the questions of the walk. */
const helpers = () => {
  const FIELDS = ':is(button, input, select, textarea, a[href], [role="slider"], [tabindex="0"])'
  window.said = (e) => (e ? `${e.localName}${e.getAttribute('role') ? `[${e.getAttribute('role')}]` : ''} "${(e.getAttribute('aria-label') ?? e.innerText ?? '').replace(/\s+/g, ' ').trim().slice(0, 50)}"` : 'nothing')
  const there = (e) => !e.matches(':disabled') && e.getClientRects().length > 0 && getComputedStyle(e).visibility !== 'hidden'
  window.controls = () => [...document.querySelectorAll(`main ${FIELDS}`)].filter(there)
  /** A notice stays over the corner of the window for a while. */
  window.closeNotices = () => document.querySelectorAll('[popover][aria-live] button:last-child').forEach((b) => b.click())
  /** What is over the middle of a control, when it isn't the control. */
  window.over = (e) => {
    const box = e.closest('label') ?? e
    box.scrollIntoView({ block: 'center' })
    const r = box.getBoundingClientRect()
    const at = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2)
    // What a button opens over the screen stays there until the person leaves it.
    return at && (box.contains(at) || at.contains(box) || at.closest('[aria-expanded="true"] + .absolute')) ? null : said(at)
  }
  /** Is some of it on the screen, whatever is around it? */
  window.inSight = (e) => {
    const r = e.getBoundingClientRect()
    const shows = (q) => Math.min(r.right, q.right) - Math.max(r.left, q.left) > 1 && Math.min(r.bottom, q.bottom) - Math.max(r.top, q.top) > 1
    for (let p = e.parentElement; p; p = p.parentElement) if (getComputedStyle(p).overflowY !== 'visible' && !shows(p.getBoundingClientRect())) return false
    return true
  }
  /** What only cuts what doesn't fit, but went along with the focus and stayed there: nobody can bring it back with the mouse. */
  window.away = () => [...document.querySelectorAll('main *')].filter((e) => (e.scrollLeft && getComputedStyle(e).overflowX === 'hidden') || (e.scrollTop && getComputedStyle(e).overflowY === 'hidden')).map(said)
  /** What cuts the ring of the focus, which goes around the control. */
  window.ring = (e) => {
    const { outlineStyle, outlineWidth, outlineOffset } = getComputedStyle(e)
    // A point of a chart draws its own.
    if (outlineStyle === 'none') return e.querySelector('[class*="focus-visible"]') ? null : 'has no ring'
    const by = parseFloat(outlineWidth) + parseFloat(outlineOffset)
    const r = e.getBoundingClientRect()
    for (let p = e.parentElement; p; p = p.parentElement) {
      const { overflowX, overflowY } = getComputedStyle(p)
      if (overflowX === 'visible' && overflowY === 'visible') continue
      const q = p.getBoundingClientRect()
      const [left, top] = [q.left + p.clientLeft, q.top + p.clientTop]
      const cut = [left - r.left + by, top - r.top + by, r.right + by - left - p.clientWidth, r.bottom + by - top - p.clientHeight]
      const most = Math.max(...cut)
      // Taller or wider than what scrolls, it can't show whole.
      if (most > 0.6 && r.height + 2 * by <= p.clientHeight && r.width + 2 * by <= p.clientWidth + 0.6) return `its ring is cut by ${Math.round(most * 10) / 10} px at the edge of ${p.localName}.${String(p.className).split(' ').slice(0, 3).join('.')}`
    }
    return null
  }
  document.addEventListener('click', (e) => (window.pressed = e.isTrusted ? e.target : null), true)
}

async function walk(browser, [width, height], scenario, lang, part, first) {
  const errors = []
  const server = await serve(ui, bridge, scenario, lang)
  const page = await browser.open(`http://127.0.0.1:${server.port}/?bridge=${server.port}`, boot(scenario, lang), errors)
  await page.size(width, height)
  const still = (least) => settled(page, server.state, least)
  await still(500)
  await page.run(helpers)
  const at = `${scenario} ${lang} ${width}x${height}`
  const say = (scene, rule, text) => note(scene, at, { rule, text })
  const tip = () => page.run(() => document.querySelector('[role="tooltip"]')?.textContent ?? null)

  /** Under the mouse, each control has to be the one that answers. */
  const reach = async (tab) => {
    await page.run(() => window.closeNotices())
    await still(80)
    for (const { name, by } of await page.run(() => window.controls().map((e) => ({ name: said(e), by: over(e) })).filter((x) => x.by))) say(tab, 'covered', `${name} is under ${by}`)
  }

  /** From the tab of the screen, the Tab key goes through all of it, and leaves. */
  const keys = async (tab) => {
    const any = await page.run(() => {
      document.querySelector('main').scrollTop = 0
      window.reached = new Set()
      // Of a group of choices, the Tab key only stops at the chosen one.
      window.wanted = window.controls().filter((e) => e.tabIndex >= 0 && e.type !== 'radio')
      document.querySelector('[role="tab"][aria-selected="true"]').focus()
      return window.wanted.length > 0
    })
    if (!any) return
    let [last, inside] = [null, false]
    for (let i = 0; i < 400; i++) {
      await page.key('Tab', 'Tab')
      counted.steps++
      const now = await page.run(async () => {
        // A long list grows as the focus gets near its end.
        for (let i = 0; i < 3; i++) await new Promise((r) => requestAnimationFrame(r))
        const e = document.activeElement
        if (!e?.closest('main')) return null
        const again = window.reached.has(e)
        window.reached.add(e)
        return { name: said(e), again, seen: window.inSight(e), ring: window.ring(e) }
      })
      if (!now) {
        if (inside) break
        // The tabs, and what is beside them.
        if (i > 30) return say(tab, 'keyboard', 'the Tab key never gets to the screen')
        continue
      }
      inside = true
      if (now.again) return say(tab, 'keyboard', `the Tab key goes round after ${last}`)
      last = now.name
      if (!now.seen) say(tab, 'keyboard', `${now.name} has the focus out of sight`)
      else if (now.ring) say(tab, 'keyboard', `${now.name}: ${now.ring}`)
    }
    for (const name of await page.run(() => window.away())) say(tab, 'keyboard', `the focus leaves ${name} out of place`)
    const missed = await page.run(() => window.wanted.filter((e) => e.isConnected && !e.matches(':disabled') && !window.reached.has(e)).map(said))
    for (const name of missed) say(tab, 'keyboard', `the Tab key doesn't stop at ${name}`)
  }

  /** Back to the screen, when a press led to another one or to the setup, whose first button skips it. */
  const home = async (tab) => {
    const at = await page.run(() => document.querySelector('[role="tab"][aria-selected="true"]')?.dataset.id)
    if (at === tab) return false
    if (!at) await page.run(() => document.querySelector('footer button')?.click())
    await still(400)
    await go(page, tab)
    await still()
    await unfold(page)
    await still()
    return true
  }

  /** Presses each button, and follows the focus: on the button, or into the dialog that opens and back. */
  const press = async (tab) => {
    const known = new Set()
    while (known.size < 80) {
      const found = await page.run((known) => {
        // The rows of a long list are the same few again, with another number.
        const name = (e) => said(e).replace(/\d+/g, '#')
        const e = window.controls().find((b) => b.localName === 'button' && !b.hasAttribute('aria-expanded') && !known.includes(name(b)))
        if (!e) return null
        window.closeNotices()
        e.scrollIntoView({ block: 'center' })
        window.target = e
        window.pressed = null
        const r = e.getBoundingClientRect()
        return { name: name(e), x: r.left + r.width / 2, y: r.top + r.height / 2 }
      }, [...known])
      if (!found && !(await home(tab))) return
      if (!found) continue
      const { name, x, y } = found
      known.add(name)
      counted.presses++
      for (const type of ['mouseMoved', 'mousePressed', 'mouseReleased']) await page.mouse(type, x, y)
      // Longer than a tooltip takes to come.
      await still(320)
      const now = await page.run(() => {
        const box = document.querySelector('dialog[open]')
        const field = box?.querySelector('[data-first], input[type="text"]:enabled, textarea:enabled')
        const at = document.activeElement
        return {
          arrived: !window.target.isConnected || (window.pressed !== null && window.target.contains(window.pressed)),
          dialog: Boolean(box), inside: Boolean(at?.closest('dialog[open]')), focus: said(at),
          field: field && field !== at ? said(field) : null,
          lost: at === document.body && window.target.isConnected && !window.target.matches(':disabled'),
        }
      })
      if (!now.arrived) say(tab, 'press', `${name} didn't get it`)
      else if (now.lost) say(tab, 'press', `after it, ${name} has no focus`)
      const words = await tip()
      if (words) say(tab, 'press', `after ${name}, the tooltip "${words.slice(0, 40)}" shows up`)
      if (now.dialog) {
        counted.dialogs++
        if (!now.inside) say(tab, 'dialog', `${name} opens one, and the focus stays in ${now.focus}`)
        else if (now.field) say(tab, 'dialog', `of ${name}: the focus starts in ${now.focus}, and not in ${now.field}`)
        await page.key('Escape', 'Escape')
        await still(80)
        const after = await page.run(() => {
          const open = document.querySelector('dialog[open]')
          open?.close()
          const { target } = window
          return { open: Boolean(open), back: !target.isConnected || target.matches(':disabled') || document.activeElement === target, focus: said(document.activeElement) }
        })
        if (after.open) say(tab, 'dialog', `Esc doesn't close the one of ${name}`)
        else if (!after.back) say(tab, 'dialog', `after the one of ${name}, the focus goes to ${after.focus}`)
      }
      await home(tab)
    }
  }

  /**
   * The button that changes the theme, whose words change with each press. It explains itself under the pointer and with the
   * focus of the keyboard, is quiet out of them and after a click, also when the focus comes back to it alone, and never says
   * what it was before.
   */
  const explain = async () => {
    const button = 'header button:has(.lucide-sun, .lucide-moon)'
    const now = () =>
      page.run((what) => {
        const b = document.querySelector(what)
        const r = b.getBoundingClientRect()
        return { x: r.left + r.width / 2, y: r.top + r.height / 2, label: b.dataset.tip, focus: document.activeElement === b }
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
    const labels = []
    for (const [when, explained, act] of steps) {
      await act()
      await sleep(400)
      const [{ label, focus }, words] = [await now(), await tip()]
      labels.push(label)
      if (words !== (explained ? label : null)) say('title bar', 'tooltip', `${when}, "${label}" shows ${words ? `"${words}"` : 'nothing'}`)
      if (when.includes('keyboard') && !focus) say('title bar', 'tooltip', `${when}, "${label}" lost the focus`)
    }
    // Two presses, one of the mouse and one of the keyboard: the words change twice, and end as they began.
    if (labels.at(0) !== labels.at(-1) || labels.every((l) => l === labels[0])) say('title bar', 'press', `the button of the theme said ${labels.join(', ')}`)
    await page.mouse('mouseMoved', 0, 0)
  }

  /** Ctrl+K opens the search, the arrows choose, Enter goes there, and Esc gives the focus back. */
  const search = async () => {
    const state = () => page.run(() => ({ open: Boolean(document.querySelector('dialog[open] [role="combobox"]')), typing: document.activeElement?.getAttribute('role') === 'combobox', chosen: document.querySelector('dialog[open] [aria-selected="true"]')?.innerText.split('\n')[0], focus: document.activeElement === window.before, title: document.querySelector('main h1')?.innerText }))
    await page.run(() => {
      window.before = document.querySelector('[role="tab"][aria-selected="true"]')
      window.before.focus()
    })
    await page.key('k', 'KeyK', 2)
    await still(120)
    if (!(await state()).typing) say('search', 'keyboard', "Ctrl+K doesn't lead to its field")
    await page.key('Escape', 'Escape')
    await sleep(80)
    const closed = await state()
    if (closed.open || !closed.focus) say('search', 'keyboard', closed.open ? "Esc doesn't close it" : 'after Esc, the focus is lost')
    await page.key('k', 'KeyK', 2)
    await still(120)
    for (let i = 0; i < 3; i++) await page.key('ArrowDown', 'ArrowDown')
    const { chosen } = await state()
    await page.key('Enter', 'Enter')
    await still(200)
    const { open, title } = await state()
    if (open || title !== chosen) say('search', 'keyboard', `Enter on "${chosen}" leads to "${title}"`)
  }

  /** The tabs that don't fit are in a menu, which the keyboard opens, goes through and closes. */
  const more = async () => {
    const button = '[aria-haspopup="menu"]'
    if (!(await page.run((what) => document.querySelector(what)?.tabIndex === 0, button))) return
    const state = () => page.run((what) => ({ open: Boolean(document.querySelector('[role="menu"]')), at: [...document.querySelectorAll('[role="menuitem"]')].indexOf(document.activeElement), back: document.activeElement === document.querySelector(what) }), button)
    await page.run((what) => document.querySelector(what).focus(), button)
    await page.key('Enter', 'Enter')
    await sleep(80)
    if ((await state()).at !== 0) say('menu of the tabs', 'keyboard', "it doesn't open on its first item")
    await page.key('ArrowDown', 'ArrowDown')
    await page.key('ArrowUp', 'ArrowUp')
    if ((await state()).at !== 0) say('menu of the tabs', 'keyboard', "the arrows don't go through it")
    await page.key('Escape', 'Escape')
    await sleep(80)
    const { open, back } = await state()
    if (open || !back) say('menu of the tabs', 'keyboard', open ? "Esc doesn't close it" : 'after Esc, the focus is lost')
  }

  for (const tab of part) {
    if (!(await go(page, tab))) say(tab, 'screen not found', tab)
    await still()
    if (tab === part[0] && !TAKES_KEYS.includes(tab)) await more()
    await unfold(page)
    await still()
    counted.screens++
    await reach(tab)
    if (!TAKES_KEYS.includes(tab)) await keys(tab)
    await press(tab)
    for (const e of errors.splice(0)) say(tab, 'error in the page', e.slice(0, 300))
  }
  if (first) {
    await go(page, 'overview.panel')
    await still()
    await explain()
    await search()
  }
  await page.close()
  server.close()
}

const began = Date.now()
const browser = await launch()
try {
  for (const lang of list('lang', 'en,pt-BR')) {
    await speak(bridge, lang)
    const queue = list('pc', 'laptop,desktop,busy,user,bare').flatMap((pc) => sizes('1040x680,1360x880').flatMap((size) => PARTS.map((part, i) => [size, pc, lang, part, i === 0])))
    await Promise.all(Array.from({ length: jobs }, async () => {
      for (let next; (next = queue.shift()); ) await walk(browser, ...next)
    }))
  }
} finally {
  await browser.close()
}
const problems = print()
const { screens, steps, presses, dialogs } = counted
console.log(`\n${screens} screens, ${steps} steps of the Tab key, ${presses} presses and ${dialogs} dialogs in ${Math.round((Date.now() - began) / 1000)} s: ${verdict(problems)}`)
process.exit(problems > 0 ? 1 : 0)
