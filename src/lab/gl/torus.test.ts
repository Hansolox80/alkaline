import { describe, expect, it } from 'vitest'
import { adapt } from './torus'

/** Simula uma GPU cujo tempo é proporcional a camadas × área. */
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

describe('ajuste de carga', () => {
  it('converge para cerca de 16 ms em placas rápidas e lentas', () => {
    for (const cost of [0.6, 3, 12, 60, 160]) {
      const r = settle(cost)
      expect(r.ms, `custo ${cost}`).toBeGreaterThan(8)
      expect(r.ms, `custo ${cost}`).toBeLessThan(28)
      expect(r.worst).toBeLessThan(50)
    }
  })
  it('usa resolução cheia quando a placa aguenta', () => {
    expect(settle(3).scale).toBe(1)
    expect(settle(160).passes).toBe(1)
  })
})
