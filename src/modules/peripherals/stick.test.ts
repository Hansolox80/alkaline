import { expect, it } from 'vitest'
import { SECTORS, circularity, coverage, driftLevel, emptyOutline, trace } from './stick'

const spin = (radius: (a: number) => number) => {
  let o = emptyOutline()
  for (let i = 0; i < SECTORS * 4; i++) {
    const a = (i / (SECTORS * 4)) * 2 * Math.PI
    o = trace(o, Math.cos(a) * radius(a), Math.sin(a) * radius(a))
  }
  return o
}

it('a perfect circle has zero error', () => {
  expect(circularity(spin(() => 1))).toBeCloseTo(0, 6)
  expect(coverage(spin(() => 1))).toBe(1)
})

it('a square travel goes past the circle', () => {
  const o = spin((a) => 1 / Math.max(Math.abs(Math.cos(a)), Math.abs(Math.sin(a))))
  expect(circularity(o)!).toBeGreaterThan(12)
})

it('there is no result before the circle is complete', () => {
  let o = emptyOutline()
  o = trace(o, 1, 0)
  o = trace(o, 0.1, 0.1)
  expect(circularity(o)).toBeNull()
})

it('classifies the drift', () => {
  expect([0.02, 0.08, 0.3].map(driftLevel)).toEqual(['none', 'light', 'bad'])
})
