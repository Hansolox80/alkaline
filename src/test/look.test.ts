import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'

const read = (file: string) => readFileSync(new URL(`../${file}`, import.meta.url), 'utf8')
const app = read('index.css')
const report = read('modules/export/html.ts')
const picture = read('lib/poster.ts')

/** Colors by name. `#fff` and `.08` are the short forms of `#ffffff` and `0.08`. */
const colors = (text: string, name: RegExp) =>
  Object.fromEntries(
    [...text.matchAll(name)].map((m) => [m[1]!, m[2]!.replace(/\s/g, '').replace(/^#fff$/, '#ffffff').replace(/\b0\./g, '.')]),
  )
const after = (text: string, start: string) => {
  const from = text.indexOf(start)
  expect(from, start).toBeGreaterThan(-1)
  return text.slice(from, text.indexOf('}', from))
}
const CSS = /--([\w-]+):\s*([^;}]+)/g
const dark = colors(after(app, "[data-theme='dark'] {"), CSS)
const light = colors(after(app, "[data-theme='light'] {"), CSS)

/** The page of the phone has its own test, in `core/web.rs`. */
it('what is saved as a file has the colors of the app', () => {
  const shared = (mine: Record<string, string>, theme: Record<string, string>) => {
    const names = Object.keys(mine).filter((k) => k in theme)
    expect(names).toEqual(expect.arrayContaining(['ink', 'mute', 'ok', 'warn', 'crit']))
    expect(Object.fromEntries(names.map((k) => [k, mine[k]]))).toEqual(Object.fromEntries(names.map((k) => [k, theme[k]])))
  }
  shared(colors(after(report, ':root{color-scheme:dark'), CSS), dark)
  shared(colors(after(report, ':root{color-scheme:light'), CSS), light)
  shared(colors(after(picture, 'export const TONES'), /(\w+): '(#[^']+)'/g), dark)
})
