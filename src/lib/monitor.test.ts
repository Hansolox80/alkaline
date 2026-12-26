import { describe, expect, it } from 'vitest'
import { canGoFaster, refreshRate, topHz } from './monitor'

const at = (hz: number, maxHz: number, dynamicHz: number | null = null) => ({ current: { width: 2880, height: 1800, hz, bpp: 32 }, maxHz, dynamicHz })

describe('refresh rate of a monitor', () => {
  it('is the one of the signal when Windows changes it by itself', () => {
    expect(topHz(at(60, 120, 120))).toBe(120)
    expect(refreshRate(at(60, 120, 120))).toBe('60 to 120\u00a0Hz')
    expect(canGoFaster(at(60, 120, 120))).toBe(false)
  })
  it('is the fixed one in the other cases', () => {
    expect(refreshRate(at(144, 144))).toBe('144 Hz')
    expect(refreshRate(at(144, 144, 144))).toBe('144 Hz')
    expect(canGoFaster(at(60, 165))).toBe(true)
    // 59.94 Hz shows up as 59.
    expect(canGoFaster(at(59, 60))).toBe(false)
  })
  it('stays unknown in a virtual machine', () => {
    expect(refreshRate(at(1, 1))).toBe('default refresh rate')
  })
})
