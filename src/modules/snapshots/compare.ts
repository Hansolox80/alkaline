import { delta, type Delta } from '@/lib/compare'
import type { Fact, FactGroup, Snap } from '@/types/ipc'

export const GROUPS: Record<FactGroup, string> = {
  hardware: 'Hardware',
  versions: 'Versões',
  settings: 'Ajustes',
  idle: 'Em repouso',
  load: 'Em carga',
  scores: 'Benchmarks',
}

/** Medições primeiro: é o que a pessoa quer comparar. */
const ORDER: FactGroup[] = ['load', 'idle', 'scores', 'settings', 'versions', 'hardware']

export interface Row {
  id: string
  label: string
  a: Fact | undefined
  b: Fact | undefined
  /** Só quando os dois lados têm número. */
  delta: Delta | null
  changed: boolean
}

export interface Block {
  group: FactGroup
  section: string
  rows: Row[]
}

/** Variação normal entre duas medições iguais, na unidade da própria medida. O resto é avaliado em %. */
const NOISE: Record<string, number> = { '°C': 1.5, '%': 5, GB: 0.5 }

function measure(a: Fact, b: Fact): Delta {
  // Consumo e uso oscilam mais que uma pontuação.
  const d = delta(b.value!, a.value!, b.better === 'lower', b.better ? 2 : 5)
  const limit = NOISE[b.unit ?? '']
  if (limit === undefined) return d
  return { ...d, verdict: Math.abs(d.abs) < limit ? 'same' : d.abs < 0 === (b.better === 'lower') ? 'better' : 'worse' }
}

function row(a: Fact | undefined, b: Fact | undefined): Row {
  const f = (b ?? a)!
  const both = a?.value !== undefined && b?.value !== undefined
  const d = both ? measure(a, b) : null
  const changed = d ? d.verdict !== 'same' : a?.text !== b?.text || a?.value !== b?.value
  return { id: f.id, label: f.label, a, b, delta: d, changed }
}

/** Junta dois snapshots linha a linha. Sem `a`, devolve só os dados de `b`. */
export function compareSnaps(a: Snap | null, b: Snap): Block[] {
  const before = new Map((a?.facts ?? []).map((f) => [f.id, f]))
  const seen = new Set(b.facts.map((f) => f.id))
  const all = [...b.facts, ...(a?.facts ?? []).filter((f) => !seen.has(f.id))]
  const now = new Map(b.facts.map((f) => [f.id, f]))
  const blocks: Block[] = []
  for (const group of ORDER) {
    const own = all.filter((f) => f.group === group)
    for (const section of new Set(own.map((f) => f.section ?? ''))) {
      const rows = own.filter((f) => (f.section ?? '') === section).map((f) => row(before.get(f.id), now.get(f.id)))
      blocks.push({ group, section, rows: a ? rows : rows.map((r) => ({ ...r, changed: false })) })
    }
  }
  return blocks
}

/** As mudanças que mais importam, das medições com sentido definido. */
export function highlights(blocks: readonly Block[], max = 4): { block: Block; row: Row }[] {
  const weight = (r: Row) => Math.abs(r.delta?.pct ?? 0)
  return blocks
    .flatMap((block) => {
      const rows = block.rows.filter((r) => r.changed && r.delta && r.b?.better)
      // Uma linha por teste, para um benchmark com muitas medidas não ocupar tudo.
      const per = block.group === 'scores' ? 1 : 2
      return rows.sort((x, y) => weight(y) - weight(x)).slice(0, per).map((r) => ({ block, row: r }))
    })
    .slice(0, max)
}

/** Primeira leitura cujo identificador combina com o padrão. */
export const find = (s: Snap, id: RegExp): Fact | undefined => s.facts.find((f) => id.test(f.id))
