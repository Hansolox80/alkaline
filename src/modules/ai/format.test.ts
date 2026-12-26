import { describe, expect, test } from 'vitest'
import { seconds } from './format'

describe('the time that a model takes to open', () => {
  test('has decimals only when they matter', () => {
    expect(seconds(1.23)).toBe('1.2 s')
    expect(seconds(41.6)).toBe('42 s')
    expect(seconds(119)).toBe('119 s')
  })

  test('becomes minutes when nobody would count the seconds', () => {
    expect(seconds(120)).toBe('2 min')
    expect(seconds(1122)).toBe('19 min')
  })
})
