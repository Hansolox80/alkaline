import { describe, expect, it } from 'vitest'
import page from '../../../src-tauri/src/modules/remote/page.html?raw'

type Point = [number, number]

/** One function of the page of the phone, which has no build of its own. */
const find = (name: string) => {
  const code = page.slice(page.indexOf(`const ${name} = `)).split(/\n(?=\n)/)[0]!
  return new Function('MINUTE', `${code}\nreturn ${name}`)(60000) as (list: Point[], now: Point) => Point[]
}

describe('chart of the phone', () => {
  const grow = find('grow')
  const MINUTE = 60000
  const at = (list: Point[]) => list.map((p) => p[0] / MINUTE)

  it('keeps the last 15 minutes', () => {
    let list: Point[] = []
    for (let m = 1; m <= 20; m++) list = grow(list, [m * MINUTE, 50])
    expect(at(list)).toEqual(Array.from({ length: 16 }, (_, i) => i + 5))
    // The same reading again doesn't count twice.
    expect(grow(list, [20 * MINUTE, 50])).toHaveLength(16)
  })

  it('goes on when the clock of the PC goes back', () => {
    const list = grow(grow(grow([], [100 * MINUTE, 50]), [101 * MINUTE, 51]), [41 * MINUTE, 52])
    expect(at(list)).toEqual([41])
    expect(at(grow(list, [42 * MINUTE, 53]))).toEqual([41, 42])
  })
})

describe('times below the chart of the phone', () => {
  /** As wide as they are drawn: 5.5 px a letter. */
  const wide = (text: string) => text.length * 5.5
  const code = page.slice(page.indexOf('const times = ')).split(/\n(?=\n)/)[0]!
  const times = new Function('MINUTE', 'took', 't', `${code}\nreturn times`)(60000, (ms: number) => (ms % 60000 ? `${Math.floor(ms / 60000)} min 30 s` : `${ms / 60000} min`), () => 'now') as (span: number, from: number, to: number, wide: (text: string) => number) => { text: string; x: number }[]

  it.each([240, 300, 360, 480, 640, 648, 655, 700, 760, 900, 1200])('never touch each other in %i px', (width) => {
    for (const minutes of [1, 2.2, 5, 9.7, 15]) {
      const all = times(minutes * 60000, 30, 30 + width, wide).sort((a, b) => a.x - b.x)
      expect(all.length).toBeGreaterThan(1)
      expect(all.at(-1)!.text).toBe('now')
      expect(all[0]!.x - wide(all[0]!.text) / 2).toBeGreaterThanOrEqual(30)
      expect(all.at(-1)!.x + wide('now') / 2).toBeLessThanOrEqual(30 + width)
      const gaps = all.slice(1).map((b, i) => b.x - wide(b.text) / 2 - (all[i]!.x + wide(all[i]!.text) / 2))
      expect(Math.min(...gaps)).toBeGreaterThanOrEqual(10)
    }
  })
})
