import { describe, expect, it } from 'vitest'
import type { AiFit, AiRow } from '@/types/ai'
import { coreMap, isSpilled, largest } from './hardware'

const GB = 1024 ** 3

describe('spill to the RAM', () => {
  it('needs a full card and more than half a gigabyte in the RAM', () => {
    expect(isSpilled(5.9 * GB, 6 * GB, 2 * GB)).toBe(true)
    expect(isSpilled(5.9 * GB, 6 * GB, 0.3 * GB)).toBe(false)
    expect(isSpilled(3 * GB, 6 * GB, 2 * GB)).toBe(false)
  })

  it('says nothing without all the readings', () => {
    expect(isSpilled(null, 6 * GB, 2 * GB)).toBe(false)
    expect(isSpilled(5.9 * GB, null, 2 * GB)).toBe(false)
    expect(isSpilled(5.9 * GB, 6 * GB, null)).toBe(false)
  })
})

describe('map of the cores', () => {
  const map = (cores: number, threads: number, pCores = 0, eCores = 0) => {
    const l = coreMap({ cores, threads, pCores, eCores })
    return [l.filter((c) => c.fast).length, l.filter((c) => !c.fast).length, l[0]?.threads, l.at(-1)?.threads]
  }

  it('shows the two threads of each core when they exist', () => {
    expect(map(8, 16)).toEqual([8, 0, 2, 2])
    expect(map(6, 6)).toEqual([6, 0, 1, 1])
  })

  it('separates the fast from the efficient ones', () => {
    // Core i7-12700H: 6 fast cores with two threads and 8 efficient ones with one.
    expect(map(14, 20, 6, 8)).toEqual([6, 8, 2, 1])
    // Core Ultra 9 285K: no core has a second thread.
    expect(map(24, 24, 8, 16)).toEqual([8, 16, 1, 1])
  })
})

describe('largest model', () => {
  const plan = (fit: AiFit) => ({ fit, onGpu: 0, layers: 32, cpuMoe: 0, share: 1, vram: 0, ram: 0, tokens: [20, 30] as [number, number] })
  const need = { weights: 0, lookup: 0, cache: 0, work: 0, driver: 0, total: 0, card: 0 }
  const row = (name: string, billions: number, ...fits: [string, AiFit][]): AiRow => ({ id: name, name, billions, active: null, summary: false, cells: fits.map(([quant, fit]) => ({ quant, bytes: 0, need, plan: plan(fit) })) })
  const rows = [row('Four', 4, ['Q4_K_M', 'gpu'], ['Q8_0', 'gpu']), row('Nine', 9, ['Q4_K_M', 'gpu'], ['Q8_0', 'split']), row('Fourteen', 14, ['Q4_K_M', 'split'], ['Q8_0', 'split']), row('Seventy', 70, ['Q4_K_M', 'no'])]

  it('that stays whole on the card, in the best format that still does', () => {
    expect(largest(rows, ['gpu'])).toMatchObject({ name: 'Nine', quant: 'Q4_K_M' })
    expect(largest(rows.slice(0, 1), ['gpu'])).toMatchObject({ name: 'Four', quant: 'Q8_0' })
  })

  it('that runs in some way, or none', () => {
    expect(largest(rows, ['gpu', 'split', 'ram'])).toMatchObject({ name: 'Fourteen' })
    expect(largest(rows.slice(3), ['gpu', 'split', 'ram'])).toBeNull()
  })
})
