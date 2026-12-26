import { expect, test } from 'vitest'
import { fitsBeside, readable, spread, squarify, type Rect } from './treemap'

const area = (r: Rect) => r.w * r.h

test('fills the box and respects the proportions', () => {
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
    // Example from the original paper: no block goes past 3 to 1.
    expect(Math.max(r.w / r.h, r.h / r.w)).toBeLessThan(3)
  }
})

test('the gap is only between blocks: together they end where the box does', () => {
  const box = { w: 600, h: 400 }
  const l = spread([6, 6, 4, 3, 2, 2, 1], box, 2)
  expect(Math.min(...l.map((r) => r.x))).toBe(0)
  expect(Math.min(...l.map((r) => r.y))).toBe(0)
  expect(Math.max(...l.map((r) => r.x + r.w))).toBeCloseTo(600, 6)
  expect(Math.max(...l.map((r) => r.y + r.h))).toBeCloseTo(400, 6)
  for (const [i, a] of l.entries())
    for (const b of l.slice(i + 1)) {
      const beside = Math.max(b.x - (a.x + a.w), a.x - (b.x + b.w))
      const below = Math.max(b.y - (a.y + a.h), a.y - (b.y + b.h))
      expect(Math.max(beside, below)).toBeGreaterThanOrEqual(2 - 1e-6)
    }
  // Narrower than the gap, a block has no size instead of a negative one.
  expect(spread([1000, 1], { w: 40, h: 40 }, 2).every((r) => r.w >= 0 && r.h >= 0)).toBe(true)
})

test("blocks don't overlap", () => {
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

test("empty or zeroed input doesn't break it", () => {
  expect(squarify([], { x: 0, y: 0, w: 10, h: 10 })).toEqual([])
  expect(squarify([0, 0], { x: 0, y: 0, w: 10, h: 10 }).every((r) => area(r) === 0)).toBe(true)
  expect(squarify([1], { x: 0, y: 0, w: 0, h: 10 })).toHaveLength(1)
})

test('a name is written only where enough of it can be read', () => {
  // Short names need most of their letters, and long ones say enough with their beginning.
  expect(readable('NVIDIA Corporation', 60, 11.5)).toBe(false)
  expect(readable('NVIDIA Corporation', 100, 11.5)).toBe(true)
  expect(readable('Steam', 48, 11.5)).toBe(true)
  expect(readable('Microsoft.WindowsAppRuntime.1.5_5001.275', 90, 11.5)).toBe(false)
  expect(readable('Microsoft.WindowsAppRuntime.1.5_5001.275', 130, 11.5)).toBe(true)
  // A sliver has no room for any name.
  expect(readable('x', 30, 11.5)).toBe(false)
})

test('the size stands beside the name only where the whole name still fits', () => {
  expect(fitsBeside('Program Files', 118, 12.5)).toBe(false)
  expect(fitsBeside('Program Files', 190, 12.5)).toBe(true)
})
