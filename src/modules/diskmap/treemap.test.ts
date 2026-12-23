import { expect, test } from 'vitest'
import { squarify, type Rect } from './treemap'

const area = (r: Rect) => r.w * r.h

test('preenche a caixa e respeita as proporções', () => {
  const sizes = [6, 6, 4, 3, 2, 2, 1]
  const box = { x: 10, y: 20, w: 600, h: 400 }
  const l = squarify(sizes, box)
  expect(l).toHaveLength(sizes.length)
  expect(l.reduce((t, r) => t + area(r), 0)).toBeCloseTo(240_000, 3)
  l.forEach((r, i) => expect(area(r)).toBeCloseTo((sizes[i]! / 24) * 240_000, 3))
  for (const r of l) {
    expect(r.x).toBeGreaterThanOrEqual(10 - 1e-6)
    expect(r.y).toBeGreaterThanOrEqual(20 - 1e-6)
    expect(r.x + r.w).toBeLessThanOrEqual(610 + 1e-6)
    expect(r.y + r.h).toBeLessThanOrEqual(420 + 1e-6)
    // Exemplo do artigo original: nenhum bloco passa de 3 para 1.
    expect(Math.max(r.w / r.h, r.h / r.w)).toBeLessThan(3)
  }
})

test('blocos não se sobrepõem', () => {
  const l = squarify([50, 30, 10, 5, 3, 2], { x: 0, y: 0, w: 300, h: 500 })
  for (let i = 0; i < l.length; i++) {
    for (let j = i + 1; j < l.length; j++) {
      const [a, b] = [l[i]!, l[j]!]
      const w = Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x)
      const h = Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y)
      expect(w > 1e-6 && h > 1e-6).toBe(false)
    }
  }
})

test('entradas vazias ou zeradas não quebram', () => {
  expect(squarify([], { x: 0, y: 0, w: 10, h: 10 })).toEqual([])
  expect(squarify([0, 0], { x: 0, y: 0, w: 10, h: 10 }).every((r) => area(r) === 0)).toBe(true)
  expect(squarify([1], { x: 0, y: 0, w: 0, h: 10 })).toHaveLength(1)
})
