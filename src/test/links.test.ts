import { expect, it } from 'vitest'
import { PILLARS, TABS, findTab } from '@/modules/registry'

const read = (files: Record<string, unknown>) => Object.entries(files as Record<string, string>).filter(([f]) => !/\.test\.tsx?$/.test(f))
const ui = read(import.meta.glob('/src/**/*.{ts,tsx}', { query: '?raw', import: 'default', eager: true }))
const rust = read(import.meta.glob('/src-tauri/src/**/*.rs', { query: '?raw', import: 'default', eager: true }))
const scripts = read(import.meta.glob('/scripts/**/*.mjs', { query: '?raw', import: 'default', eager: true }))

const ID = `(?:${PILLARS.map((p) => p.id).join('|')})\\.[a-z]+`

/** What each file points to, for the ways of writing a link that it uses. */
const links = (files: [string, string][], ways: RegExp[]) =>
  files.flatMap(([file, text]) => ways.flatMap((w) => [...text.matchAll(w)].map((m) => ({ file, to: m[1]! }))))
const broken = (l: { file: string; to: string }[]) => l.filter((x) => !findTab(x.to)).map((x) => `${x.file} → ${x.to}`)

it('the settings have a place of their own, at the end of the sidebar', () => {
  expect(PILLARS.at(-1)?.id).toBe('settings')
  expect(PILLARS.at(-1)?.tabs.map((x) => x.id)).toEqual(['settings.general', 'settings.components', 'settings.permissions', 'settings.about'])
  expect(TABS.map((x) => x.id)).not.toContain('tools.settings')
})

it('every link of the interface leads to a screen', () => {
  const found = links(ui, [new RegExp(`\\bgo\\([^)]*?'(${ID})'`, 'g'), new RegExp(`\\btab(?:=|: )["'](${ID})["']`, 'g')])
  expect(found.length).toBeGreaterThan(20)
  expect(broken(found)).toEqual([])
})

it('every link that the backend sends leads to a screen', () => {
  const senders = rust.filter(([f]) => /\/(checks|guides|assistant\/mod|app|config)\.rs$/.test(f))
  const found = links(senders, [new RegExp(`"(${ID})"`, 'g')])
  expect(found.length).toBeGreaterThan(50)
  expect(broken(found)).toEqual([])
})

it('the scripts that test the real app visit every screen', () => {
  const found = links(scripts, [new RegExp(`\\bgo\\('(${ID})'`, 'g')])
  expect(broken(found)).toEqual([])
  const tour = scripts.find(([f]) => f.endsWith('/hw/tour.mjs'))![1]
  expect(TABS.map((x) => x.id).filter((id) => !new RegExp(`\\b${id}\\b`).test(tour))).toEqual([])
})
