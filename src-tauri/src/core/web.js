'use strict'
// What the pages opened on the phone have in common: texts, numbers and the choice between light and dark.
const $ = (id) => document.getElementById(id)
/** The code of the QR code. What comes after the # stays in the browser: it goes out only where the page sends it. */
const code = location.hash.slice(1)
/** Texts, language and units of the app. */
let words = WORDS

/** A number and its unit stay in the same line, as in the app: "850 mV" never ends one with "850". */
const GAP = new RegExp(`(\\d) (?=(?:${words.units.join('|')})(?![\\p{L}\\d/]))|([≈~]) (?=\\d)`, 'gu')
const together = (text) => text.replace(GAP, '$1$2\u00a0')
/** `{n|token|tokens}` is the word for the number, as in the texts of the app. */
const t = (key, args = {}) => together(words.t[key].replace(/\{(\w+)(?:\|([^|}]*)\|([^}]*))?\}/g, (_, a, one, many) => (one === undefined ? args[a] : String(args[a]) === '1' ? one : many)))
const num = (v, d = 0) => (Math.abs(v) < 0.5 / 10 ** d ? 0 : v).toLocaleString(words.lang, { minimumFractionDigits: d, maximumFractionDigits: d })

function el(tag, name, text) {
  const e = document.createElement(tag)
  if (name) e.className = name
  if (text) e.textContent = text
  return e
}

/** Writes the fixed texts, in the language of the app. */
function speak() {
  document.documentElement.lang = words.lang
  for (const e of document.querySelectorAll('[data-t]')) e.textContent = t(e.dataset.t)
  for (const e of document.querySelectorAll('[data-label]')) e.setAttribute('aria-label', t(e.dataset.label))
}

/** Choices kept on this device. A private window has nowhere to keep them. */
const kept = {
  get(name) { try { return localStorage[name] } catch { return undefined } },
  set(name, value) { try { localStorage[name] = value } catch { /* only for this visit */ } },
}

const SUN = 'M12 8a4 4 0 1 0 0 8 4 4 0 1 0 0-8M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M6.3 17.7l-1.4 1.4M19.1 4.9l-1.4 1.4'
const MOON = 'M21 12.5a9 9 0 1 1-9.5-9.5c.4 0 .6.5.4.8a6 6 0 0 0 8.3 8.3c.3-.2.8 0 .8.4'

/** Dark like the app, until the person chooses. The button shows what comes next, as in the title bar. */
function theme(v) {
  document.documentElement.dataset.theme = v
  $('theme').querySelector('path').setAttribute('d', v === 'light' ? MOON : SUN)
  document.querySelector('meta[name=theme-color]').content = v === 'light' ? '#eceef1' : '#1f2327'
}
theme(kept.get('theme') === 'light' ? 'light' : 'dark')
$('theme').addEventListener('click', () => {
  theme(document.documentElement.dataset.theme === 'light' ? 'dark' : 'light')
  kept.set('theme', document.documentElement.dataset.theme)
})
