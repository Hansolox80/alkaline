import { describe, expect, it } from 'vitest'
import { adapt } from './torus'

/** Simulates a GPU whose time is proportional to layers × area. */
function settle(costMs: number, base = 1) {
  let s = { passes: 1, scale: 0.3 }
  let worst = 0
  for (let i = 0; i < 60; i++) {
    const ms = Math.max(base, costMs * s.passes * s.scale ** 2)
    worst = Math.max(worst, ms)
    s = adapt(ms, s.passes, s.scale)
  }
  return { ...s, ms: costMs * s.passes * s.scale ** 2, worst }
}

describe('load adjustment', () => {
  it('settles at about 16 ms on fast and slow cards', () => {
    for (const cost of [0.6, 3, 12, 60, 160]) {
      const r = settle(cost)
      expect(r.ms, `cost ${cost}`).toBeGreaterThan(8)
      expect(r.ms, `cost ${cost}`).toBeLessThan(28)
      expect(r.worst).toBeLessThan(50)
    }
  })
  it('uses full resolution when the card can take it', () => {
    expect(settle(3).scale).toBe(1)
    expect(settle(160).passes).toBe(1)
  })
})
