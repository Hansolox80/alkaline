import { describe, expect, it } from 'vitest'
import { delta, previous } from './compare'

describe('delta', () => {
  it('understands when lower is better', () => {
    expect(delta(110, 100, false)).toEqual({ abs: 10, pct: 10, verdict: 'better' })
    expect(delta(110, 100, true).verdict).toBe('worse')
    expect(delta(80, 100, true)).toEqual({ abs: -20, pct: -20, verdict: 'better' })
  })
  it('ignores the normal variation between measurements', () => {
    expect(delta(101.5, 100, false).verdict).toBe('same')
    expect(delta(5, 0, false)).toEqual({ abs: 5, pct: null, verdict: 'better' })
    expect(delta(0, 0, false).verdict).toBe('same')
  })
})

it('finds the previous comparable result', () => {
  const list = [
    { ts: 1, key: 'a' },
    { ts: 2, key: 'b' },
    { ts: 3, key: 'a' },
    { ts: 4, key: 'a' },
  ]
  expect(previous(list, list[3]!)?.ts).toBe(3)
  expect(previous(list, list[2]!)?.ts).toBe(1)
  expect(previous(list, list[1]!)).toBeNull()
})
