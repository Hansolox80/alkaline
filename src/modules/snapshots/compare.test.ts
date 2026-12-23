import { describe, expect, it } from 'vitest'
import type { Fact, Snap } from '@/types/ipc'
import { compareSnaps, highlights } from './compare'

const snap = (facts: Fact[]): Snap => ({ id: '1', ts: 1, name: 'x', note: '', facts, remarks: [] })
const temp = (id: string, value: number): Fact => ({ id, group: 'load', section: 'CPU por 1 min', label: 'Temperatura', value, unit: '°C', better: 'lower' })
const text = (id: string, t: string): Fact => ({ id, group: 'versions', label: id, text: t })

describe('comparação de snapshots', () => {
  it('casa os itens pelo identificador e mantém os que só existem em um lado', () => {
    const v = compareSnaps(snap([text('bios', '1.0'), text('velho', 'a')]), snap([text('bios', '1.1'), text('novo', 'b')]))
    expect(v).toHaveLength(1)
    expect(v[0]!.rows.map((r) => [r.id, r.a?.text, r.b?.text, r.changed])).toEqual([
      ['bios', '1.0', '1.1', true],
      ['novo', undefined, 'b', true],
      ['velho', 'a', undefined, true],
    ])
  })

  it('ignora diferenças de temperatura menores que a variação normal', () => {
    const [b] = compareSnaps(snap([temp('t1', 40), temp('t2', 90)]), snap([temp('t1', 41.2), temp('t2', 78)]))
    expect(b!.rows.map((r) => [r.changed, r.delta!.verdict])).toEqual([
      [false, 'same'],
      [true, 'better'],
    ])
    expect(b!.rows[1]!.delta!.abs).toBe(-12)
  })

  it('consumo não é bom nem ruim e só conta acima de 5%', () => {
    const w = (v: number): Fact => ({ id: 'w', group: 'load', label: 'Consumo', value: v, unit: 'W' })
    expect(compareSnaps(snap([w(100)]), snap([w(104)]))[0]!.rows[0]!.changed).toBe(false)
    const big = compareSnaps(snap([w(100)]), snap([w(120)]))
    expect(big[0]!.rows[0]!.changed).toBe(true)
    expect(highlights(big)).toEqual([])
  })

  it('sem o primeiro snapshot não há mudança a mostrar', () => {
    expect(compareSnaps(null, snap([text('bios', '1.0')]))[0]!.rows[0]!.changed).toBe(false)
  })

  it('destaca uma medida por benchmark', () => {
    const s = (id: string, value: number): Fact => ({ id, group: 'scores', section: 'Render', label: id, value, unit: 'pts', better: 'higher' })
    const v = compareSnaps(snap([s('a', 100), s('b', 100)]), snap([s('a', 110), s('b', 130)]))
    expect(highlights(v).map((h) => h.row.id)).toEqual(['b'])
  })
})
