import { describe, expect, it } from 'vitest'
import { BACKGROUND_MS, hold, pace } from './window'

describe('what a chart shows', () => {
  const first = { value: 'a', at: 1000 }

  it('is always the newest with the window in front', () => {
    expect(hold(first, 'b', 1001, true)).toEqual({ value: 'b', at: 1001 })
  })

  it('changes only once in a while with the window behind another', () => {
    expect(hold(first, 'b', 2000, false)).toBe(first)
    expect(hold(first, 'c', 1000 + BACKGROUND_MS, false)).toEqual({ value: 'c', at: 1000 + BACKGROUND_MS })
  })
})

describe('what Windows takes longer to answer', () => {
  it('is asked less often with nobody at the PC', () => {
    expect(pace(5000, false)).toBe(5000)
    expect(pace(5000, true)).toBe(30_000)
  })
})
