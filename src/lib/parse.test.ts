import { describe, expect, it } from 'vitest'
import { parseNumber } from './parse'

describe('numbers typed by a person', () => {
  it('takes a comma or a point as the decimal separator in both languages', () => {
    for (const lang of ['en', 'pt-BR'] as const) {
      expect(parseNumber('0.17', 2, lang)).toBe(0.17)
      expect(parseNumber('0,85', 2, lang)).toBe(0.85)
      expect(parseNumber(' 12 ', 2, lang)).toBe(12)
      expect(parseNumber('-3,5', 1, lang)).toBe(-3.5)
      expect(parseNumber('.5', 1, lang)).toBe(0.5)
      expect(parseNumber('5,', 1, lang)).toBe(5)
      expect(parseNumber('0,125', 3, lang)).toBe(0.125)
    }
  })
  it('reads thousands the way the language writes them', () => {
    expect(parseNumber('1,500', 2, 'en')).toBe(1500)
    expect(parseNumber('1.500', 2, 'en')).toBe(1.5)
    expect(parseNumber('1.500', 2, 'pt-BR')).toBe(1500)
    expect(parseNumber('1,500', 2, 'pt-BR')).toBe(1.5)
  })
  it('settles the doubt when both separators show up or the field has no decimals', () => {
    for (const lang of ['en', 'pt-BR'] as const) {
      expect(parseNumber('1,234.5', 1, lang)).toBe(1234.5)
      expect(parseNumber('1.234,5', 1, lang)).toBe(1234.5)
      expect(parseNumber('1.500', 0, lang)).toBe(1500)
      expect(parseNumber('1,234,567', 2, lang)).toBe(1234567)
    }
  })
  it('refuses what is not a number', () => {
    for (const text of ['', '-', '.', 'abc', '1.2.3', '1,23,456', '12 V', '1e5']) expect(parseNumber(text, 2, 'en'), text).toBeNaN()
  })
})
