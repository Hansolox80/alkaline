import { describe, expect, it } from 'vitest'
import { HEIGHT, LAYOUTS, WIDTH, keyName, type LayoutId } from './keys'

describe.each(Object.keys(LAYOUTS) as LayoutId[])('layout %s', (id) => {
  const keys = LAYOUTS[id]
  it('não repete códigos', () => {
    expect(new Set(keys.map((k) => k.code)).size).toBe(keys.length)
  })
  it('não sobrepõe teclas e cabe na área', () => {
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

it('tem o número de teclas de cada padrão', () => {
  expect(LAYOUTS.ansi).toHaveLength(104)
  expect(LAYOUTS.abnt2).toHaveLength(107)
})

it('nomeia as teclas', () => {
  expect(keyName(0x39)).toBe('Espaço')
  expect(keyName(0x27)).toBe('Ç')
  expect(keyName(0x7f)).toBe('Tecla 0x7F')
})
