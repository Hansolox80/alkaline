import { expect, it } from 'vitest'
import { DB_MIN, SWEEP, gainOf, levels, noiseLevel, sweepAt, toDb } from './sound'

it('measures the level in dBFS', () => {
  const full = Float32Array.from({ length: 4800 }, (_, i) => Math.sin((i / 48) * 2 * Math.PI))
  const l = levels(full)
  expect(toDb(l.peak)).toBeCloseTo(0, 1)
  expect(toDb(l.rms)).toBeCloseTo(-3.01, 1)
  expect(toDb(0)).toBe(DB_MIN)
  expect(levels(new Float32Array(0)).rms).toBe(0)
})

it('classifies the noise', () => {
  expect([-80, -60, -45, -20].map(noiseLevel)).toEqual(['great', 'good', 'fair', 'loud'])
})

it('the sweep covers the whole hearing range on a logarithmic scale', () => {
  expect(sweepAt(0)).toBe(20)
  expect(sweepAt(SWEEP.seconds)).toBeCloseTo(20_000, 3)
  expect(sweepAt(SWEEP.seconds / 2)).toBeCloseTo(Math.sqrt(20 * 20_000), 3)
  expect(sweepAt(99)).toBeCloseTo(20_000, 3)
})

it('the volume never goes past the safe level', () => {
  expect(gainOf(0)).toBe(0)
  expect(gainOf(100)).toBeLessThanOrEqual(0.6)
})
