import { describe, expect, it } from 'vitest'
import { cleanHex, toHex, toTint } from './color'

describe('cores', () => {
  it('lê códigos com e sem o jogo da velha', () => {
    expect(cleanHex(' ff8000 ')).toBe('#FF8000')
    expect(cleanHex('#0af0aF')).toBe('#0AF0AF')
    expect(cleanHex('#FFF')).toBeNull()
    expect(cleanHex('azul')).toBeNull()
  })
  it('converte matiz e saturação', () => {
    expect(toHex({ hue: 0, sat: 100 })).toBe('#FF0000')
    expect(toHex({ hue: 120, sat: 100 })).toBe('#00FF00')
    expect(toHex({ hue: 240, sat: 50 })).toBe('#8080FF')
    expect(toHex({ hue: 90, sat: 0 })).toBe('#FFFFFF')
  })
  it('vai e volta sem mudar a cor', () => {
    for (const hue of [0, 30, 75, 140, 210, 285, 359]) {
      for (const sat of [25, 60, 100]) {
        const t = toTint(toHex({ hue, sat }))
        expect(Math.abs(t.hue - hue)).toBeLessThanOrEqual(1)
        expect(Math.abs(t.sat - sat)).toBeLessThanOrEqual(1)
      }
    }
  })
  it('guarda o matiz quando a cor é branca', () => {
    expect(toTint('#FFFFFF', 200)).toEqual({ hue: 200, sat: 0 })
  })
})
