import { describe, expect, it } from 'vitest'
import { HEIGHT, LAYOUTS, WIDTH, keyName, type LayoutId } from './keys'

describe.each(Object.keys(LAYOUTS) as LayoutId[])('layout %s', (id) => {
  const keys = LAYOUTS[id]
  it("doesn't repeat codes", () => {
    expect(new Set(keys.map((k) => k.code)).size).toBe(keys.length)
  })
  it("keys don't overlap and fit in the area", () => {
    for (const [i, a] of keys.entries()) {
      expect(a.x + a.w).toBeLessThanOrEqual(WIDTH + 1e-9)
      expect(a.y + a.h).toBeLessThanOrEqual(HEIGHT + 1e-9)
      for (const b of keys.slice(i + 1)) {
        const over = a.x < b.x + b.w - 1e-9 && b.x < a.x + a.w - 1e-9 && a.y < b.y + b.h - 1e-9 && b.y < a.y + a.h - 1e-9
        expect(over, `${a.label} × ${b.label}`).toBe(false)
      }
    }
  })
})

it('has the number of keys of each standard', () => {
  expect(LAYOUTS.ansi).toHaveLength(104)
  expect(LAYOUTS.abnt2).toHaveLength(107)
})

it('names the keys', () => {
  expect(keyName(0x39)).toBe('Space')
  expect(keyName(0x27)).toBe('Ç')
  expect(keyName(0x7f)).toBe('Key 0x7F')
})
