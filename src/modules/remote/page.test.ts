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
