import { describe, expect, it } from 'vitest'
import { extended, following, kept, paced, patched } from './patch'

const before = {
  ts: 1000,
  cpu: { name: 'i7', load: { state: 'available', value: 12 }, cores: [10, 14] },
  gpus: [
    { id: 'a', temp: { state: 'available', value: 50 } },
    { id: 'b', temp: { state: 'unsupported' } },
  ],
  net: { down: 5 },
  fps: null as { process: string } | null,
}

describe('what changed between two readings', () => {
  it('is applied over the last one', () => {
    const now = patched(before, [
      ['ts', 2000],
      ['cpu.load', { state: 'available', value: 30 }],
      ['cpu.cores', [28, 32]],
      ['gpus.0.temp', { state: 'available', value: 51 }],
      ['fps', { process: 'game.exe' }],
    ])
    expect(now).toEqual({
      ts: 2000,
      cpu: { name: 'i7', load: { state: 'available', value: 30 }, cores: [28, 32] },
      gpus: [
        { id: 'a', temp: { state: 'available', value: 51 } },
        { id: 'b', temp: { state: 'unsupported' } },
      ],
      net: { down: 5 },
      fps: { process: 'game.exe' },
    })
    // Who has the old reading keeps seeing it.
    expect(before.cpu.load.value).toBe(12)
    expect(before.gpus[0]!.temp.value).toBe(50)
  })

  it('leaves the rest as the same objects, so that nothing else is drawn again', () => {
    const now = patched(before, [
      ['ts', 2000],
      ['gpus.0.temp', { state: 'available', value: 51 }],
    ])
    expect(now.cpu).toBe(before.cpu)
    expect(now.net).toBe(before.net)
    expect(now.gpus[1]).toBe(before.gpus[1])
    expect(now.gpus).not.toBe(before.gpus)
    expect(now.gpus[0]).not.toBe(before.gpus[0])
    expect(patched(before, [])).toBe(before)
  })
})

describe('a message of the backend', () => {
  const news = { base: 1000, changes: [['ts', 2000]] as [string, unknown][] }

  it('goes over the reading that it continues', () => {
    expect(following(before, news)).toEqual({ ...before, ts: 2000 })
  })

  it('is no use when something in between is missing, or before the first reading', () => {
    expect(following({ ...before, ts: 900 }, news)).toBeNull()
    expect(following(null, news)).toBeNull()
  })
})

describe('the points of the charts', () => {
  const at = (...ts: number[]) => ts.map((ts) => ({ ts }))
  const old = at(10, 11, 12)

  it('go on with the new ones, without the oldest', () => {
    expect(extended(old, at(13, 14), 14, 4)).toEqual(at(11, 12, 13, 14))
  })

  it('never repeat one, when an answer and a message bring the same', () => {
    expect(extended(old, at(12, 13), 13, 9)).toEqual(at(10, 11, 12, 13))
    expect(extended(old, at(12), 12, 9)).toBe(old)
  })

  it('start again when the clock of Windows is set back', () => {
    expect(extended(old, [], 5, 9)).toEqual([])
    expect(extended(old, at(5), 5, 9)).toEqual(at(5))
  })
})

describe('the same answer again', () => {
  const old = { on: true, apps: [{ name: 'a', use: 1 }, { name: 'b', use: 2 }], last: null }

  it('is the same object, and the screen stays still', () => {
    expect(kept(old, structuredClone(old))).toBe(old)
    expect(kept([1, 2], [1, 2, 3])).toEqual([1, 2, 3])
    expect(kept('a', 'a')).toBe('a')
  })

  it('brings the new parts and keeps the others', () => {
    const now = kept(old, { on: true, apps: [{ name: 'a', use: 1 }, { name: 'b', use: 9 }], last: null })
    expect(now).toEqual({ on: true, apps: [{ name: 'a', use: 1 }, { name: 'b', use: 9 }], last: null })
    expect(now).not.toBe(old)
    expect(now.apps[0]).toBe(old.apps[0])
    // A list that got shorter, a field that is gone and a value that became an object are all news.
    expect(kept(old, { ...old, apps: [old.apps[0]!] }).apps).toEqual([old.apps[0]])
    expect(kept<object>({ a: 1, b: 2 }, { a: 1 })).toEqual({ a: 1 })
    expect(kept<object>({ a: null }, { a: { b: 1 } })).toEqual({ a: { b: 1 } })
    expect(kept<object>({ a: 1, b: undefined }, { a: 1, c: undefined })).toEqual({ a: 1, c: undefined })
  })
})

it('a chart of many minutes gets its points only when its picture would move', () => {
  const at = (...ts: number[]) => ts.map((x) => ({ ts: x }))
  const shown = at(1000, 2000)
  expect(paced(shown, at(1000, 2000, 3000), 3000)).toBe(shown)
  expect(paced(shown, at(1000, 2000, 3000, 4000), 3000)).toBe(shown)
  const late = at(2000, 3000, 4000, 5000)
  expect(paced(shown, late, 3000)).toBe(late)
  // The first points, and the ones after the clock of Windows was set back, don't wait.
  expect(paced([], shown, 3000)).toBe(shown)
  const back = at(500)
  expect(paced(shown, back, 3000)).toBe(back)
  expect(paced(shown, [], 3000)).toEqual([])
})
