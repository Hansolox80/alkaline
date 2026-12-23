import { describe, expect, it } from 'vitest'
import type { Fact, Snap } from '@/types/ipc'
import { compareSnaps, highlights } from './compare'

const snap = (facts: Fact[]): Snap => ({ id: '1', ts: 1, name: 'x', note: '', facts, remarks: [] })
const temp = (id: string, value: number): Fact => ({ id, group: 'load', section: 'CPU for 1 min', label: 'Temperature', value, unit: '°C', better: 'lower' })
const text = (id: string, t: string): Fact => ({ id, group: 'versions', label: id, text: t })

describe('snapshot comparison', () => {
  it('matches the items by id and keeps the ones that exist on one side only', () => {
    const v = compareSnaps(snap([text('bios', '1.0'), text('old', 'a')]), snap([text('bios', '1.1'), text('recent', 'b')]))
    expect(v).toHaveLength(1)
    expect(v[0]!.rows.map((r) => [r.id, r.a?.text, r.b?.text, r.changed])).toEqual([
      ['bios', '1.0', '1.1', true],
      ['recent', undefined, 'b', true],
      ['old', 'a', undefined, true],
    ])
  })

  it('ignores temperature differences smaller than the normal variation', () => {
    const [b] = compareSnaps(snap([temp('t1', 40), temp('t2', 90)]), snap([temp('t1', 41.2), temp('t2', 78)]))
    expect(b!.rows.map((r) => [r.changed, r.delta!.verdict])).toEqual([
      [false, 'same'],
      [true, 'better'],
    ])
    expect(b!.rows[1]!.delta!.abs).toBe(-12)
  })

  it('power draw is neither good nor bad and only counts above 5%', () => {
    const w = (v: number): Fact => ({ id: 'w', group: 'load', label: 'Power draw', value: v, unit: 'W' })
    expect(compareSnaps(snap([w(100)]), snap([w(104)]))[0]!.rows[0]!.changed).toBe(false)
    const big = compareSnaps(snap([w(100)]), snap([w(120)]))
    expect(big[0]!.rows[0]!.changed).toBe(true)
    expect(highlights(big)).toEqual([])
  })

  it('without the first snapshot there is no change to show', () => {
    expect(compareSnaps(null, snap([text('bios', '1.0')]))[0]!.rows[0]!.changed).toBe(false)
  })

  it('highlights one measurement per benchmark', () => {
    const s = (id: string, value: number): Fact => ({ id, group: 'scores', section: 'Render', label: id, value, unit: 'pts', better: 'higher' })
    const v = compareSnaps(snap([s('a', 100), s('b', 100)]), snap([s('a', 110), s('b', 130)]))
    expect(highlights(v).map((h) => h.row.id)).toEqual(['b'])
  })
})
