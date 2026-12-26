import { describe, expect, it } from 'vitest'
import { opensThis } from './start'

describe('opening with Windows', () => {
  it('is about this copy, and not about another one that is installed', () => {
    const other = { path: 'C:\\Program Files\\alkaline\\alkaline.exe', exists: true }
    expect(opensThis({ mode: 'normal', other: null })).toBe(true)
    expect(opensThis({ mode: 'full', other: null })).toBe(true)
    expect(opensThis({ mode: 'full', other })).toBe(false)
    expect(opensThis({ mode: 'off', other: null })).toBe(false)
    expect(opensThis(undefined)).toBe(false)
  })
})
