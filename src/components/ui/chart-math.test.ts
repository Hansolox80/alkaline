import { describe, expect, it } from 'vitest'
import { decimate, monotoneTangents, nearest, niceRange, segments, timeStep } from './chart-math'

describe('curva suave', () => {
  it('não passa dos valores medidos', () => {
    const x = [0, 1, 2, 3, 4]
    const y = [10, 10, 90, 90, 20]
    const m = monotoneTangents(x, y)
    for (let i = 0; i < x.length - 1; i++) {
      const lo = Math.min(y[i]!, y[i + 1]!)
      const hi = Math.max(y[i]!, y[i + 1]!)
      for (let k = 0; k <= 20; k++) {
        const t = k / 20
        const [h00, h10, h01, h11] = [2 * t ** 3 - 3 * t ** 2 + 1, t ** 3 - 2 * t ** 2 + t, -2 * t ** 3 + 3 * t ** 2, t ** 3 - t ** 2]
        const v = h00! * y[i]! + h10! * m[i]! + h01! * y[i + 1]! + h11! * m[i + 1]!
        expect(v).toBeGreaterThanOrEqual(lo - 1e-9)
        expect(v).toBeLessThanOrEqual(hi + 1e-9)
      }
    }
  })
  it('aceita séries curtas', () => {
    expect(monotoneTangents([], [])).toEqual([])
    expect(monotoneTangents([1], [5])).toEqual([0])
  })
})

describe('faixa do eixo', () => {
  it('é redonda e contém os dados', () => {
    const r = niceRange(41, 78, 4)
    expect(r.min).toBeLessThanOrEqual(41)
    expect(r.max).toBeGreaterThanOrEqual(78)
    expect(r.step).toBe(10)
  })
  it('sobrevive a dados constantes ou ausentes', () => {
    const r = niceRange(50, 50, 4)
    expect(r.max).toBeGreaterThan(r.min)
    expect(niceRange(Infinity, -Infinity, 4)).toEqual({ min: 0, max: 1, step: 1 })
  })
})

describe('divisões do tempo', () => {
  it('usa passos redondos', () => {
    expect(timeStep(120_000, 6)).toBe(20_000)
    expect(timeStep(120_000, 5)).toBe(30_000)
    expect(timeStep(900_000, 6)).toBe(180_000)
    expect(timeStep(300_000, 6)).toBe(60_000)
    expect(timeStep(15_000, 6)).toBe(5_000)
    expect(timeStep(3 * 86_400_000, 2)).toBe(2 * 86_400_000)
  })
})

describe('trechos', () => {
  it('quebra em nulos e em saltos de tempo', () => {
    const s = segments([0, 1, 2, 3, 100, 101], [1, 2, null, 4, 5, 6], 10)
    expect(s.map((x) => x.y)).toEqual([[1, 2], [4], [5, 6]])
  })
})

describe('redução de pontos', () => {
  it('preserva picos', () => {
    const t = Array.from({ length: 10_000 }, (_, i) => i)
    const v = t.map((i) => (i === 5003 ? 99 : 1))
    const d = decimate(t, v, 400)
    expect(d.t.length).toBeLessThanOrEqual(420)
    expect(Math.max(...(d.v as number[]))).toBe(99)
    expect([...d.t].sort((a, b) => a - b)).toEqual(d.t)
  })
})

it('acha o ponto mais próximo', () => {
  expect(nearest([0, 10, 20], 14)).toBe(1)
  expect(nearest([0, 10, 20], 16)).toBe(2)
  expect(nearest([5], 100)).toBe(0)
})
