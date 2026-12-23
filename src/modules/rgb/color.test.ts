import { describe, expect, it } from 'vitest'
import { cleanHex, toHex, toTint } from './color'

describe('colors', () => {
  it('reads codes with and without the hash sign', () => {
    expect(cleanHex(' ff8000 ')).toBe('#FF8000')
    expect(cleanHex('#0af0aF')).toBe('#0AF0AF')
    expect(cleanHex('#FFF')).toBeNull()
    expect(cleanHex('blue')).toBeNull()
  })
  it('converts hue and saturation', () => {
    expect(toHex({ hue: 0, sat: 100 })).toBe('#FF0000')
    expect(toHex({ hue: 120, sat: 100 })).toBe('#00FF00')
    expect(toHex({ hue: 240, sat: 50 })).toBe('#8080FF')
    expect(toHex({ hue: 90, sat: 0 })).toBe('#FFFFFF')
  })
  it('goes back and forth without changing the color', () => {
    for (const hue of [0, 30, 75, 140, 210, 285, 359]) {
      for (const sat of [25, 60, 100]) {
        const t = toTint(toHex({ hue, sat }))
        expect(Math.abs(t.hue - hue)).toBeLessThanOrEqual(1)
        expect(Math.abs(t.sat - sat)).toBeLessThanOrEqual(1)
      }
    }
  })
  it('keeps the hue when the color is white', () => {
    expect(toTint('#FFFFFF', 200)).toEqual({ hue: 200, sat: 0 })
  })
})
