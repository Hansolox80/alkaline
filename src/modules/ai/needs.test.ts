import { describe, expect, it } from 'vitest'
import type { AiNeed } from '@/types/ai'
import { needText, segments, speedOf } from './needs'

const GB = 1024 ** 3
const t = ((key: string, vars?: Record<string, string | number>) => [key, ...Object.values(vars ?? {})].join('|')) as never

/** Adds the parts as the backend does. */
const need = (weights: number, lookup: number, cache: number, work: number, driver: number): AiNeed => {
  const total = weights + cache + work + driver
  return { weights, lookup, cache, work, driver, total, card: total - lookup }
}
const model = need(4.6 * GB, 0.6 * GB, GB, 0.1 * GB, 0.3 * GB)

describe('bar of the memory', () => {
  it('leaves the part that stays in the RAM for the end, so that the line of the card says the truth', () => {
    const parts = segments(model)
    expect(parts.map((p) => p.id)).toEqual(['weights', 'cache', 'work', 'driver', 'lookup'])
    const sum = (list: typeof parts) => list.reduce((s, p) => s + p.bytes, 0)
    expect(sum(parts)).toBeCloseTo(model.total)
    expect(sum(parts.slice(0, 4))).toBeCloseTo(model.card)
  })

  it('has no part for the RAM in a model that goes entirely to the card', () => {
    expect(segments(need(GB, 0, GB, 0, 0)).map((p) => p.id)).toEqual(['weights', 'cache', 'work', 'driver'])
  })
})

describe('why a model fits or not', () => {
  it('shows the parts and what the card has', () => {
    // On the CPU there is no driver, and the working memory is another one.
    const cell = { quant: 'Q4_K_M', need: model, plan: { ram: 5.9 * GB } }
    expect(needText(t, cell, 5.6 * GB, false)).toBe('ai.matrix.needCard|Q4_K_M|5.4 GB|4 GB|1 GB|410 MB|5.6 GB')
    // Without a card, everything is in the RAM and there is nothing to compare.
    expect(needText(t, cell, null, false)).toBe('ai.matrix.needRam|Q4_K_M|5.9 GB|4.6 GB|1 GB|307 MB')
  })

  it('explains a model that only keeps a summary of the conversation', () => {
    expect(needText(t, { quant: 'Q4_K_M', need: model, plan: { ram: 0 } }, 5.6 * GB, true)).toContain(' ai.matrix.summary')
  })
})

describe('speed of a memory', () => {
  it('always says if it was measured or if it is the theory', () => {
    expect(speedOf(t, { value: 326.6, source: 'measured' })).toBe('ai.speed.measured|327 GB/s')
    expect(speedOf(t, { value: 336, source: 'calculated' })).toBe('ai.speed.theory|336 GB/s')
    expect(speedOf(t, { value: 336, source: 'table' })).toBe('ai.speed.theory|336 GB/s')
  })
})
