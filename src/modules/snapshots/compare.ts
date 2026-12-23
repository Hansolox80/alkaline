import { type PlainKey } from '@/i18n'
import { delta, type Delta } from '@/lib/compare'
import type { Fact, FactGroup, Snap } from '@/types/ipc'

export const GROUPS: Record<FactGroup, PlainKey> = {
  hardware: 'snapshots.hardware',
  versions: 'snapshots.versions',
  settings: 'snapshots.settings',
  idle: 'snapshots.idle',
  load: 'snapshots.load',
  scores: 'nav.bench.benchmarks.title',
}

/** Measurements first: they are what people want to compare. */
const ORDER: FactGroup[] = ['load', 'idle', 'scores', 'settings', 'versions', 'hardware']

export interface Row {
  id: string
  label: string
  a: Fact | undefined
  b: Fact | undefined
  /** Only when both sides have a number. */
  delta: Delta | null
  changed: boolean
}

export interface Block {
  group: FactGroup
  section: string
  rows: Row[]
}

/** Normal variation between two equal measurements, in the unit of the measurement itself. The rest is judged in %. */
const NOISE: Record<string, number> = { '°C': 1.5, '%': 5, GB: 0.5 }

function measure(a: Fact, b: Fact): Delta {
  // Power draw and usage swing more than a score.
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

/** Joins two snapshots row by row. Without `a`, returns only the data of `b`. */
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

/** The changes that matter most, out of the measurements where one direction is clearly better. */
export function highlights(blocks: readonly Block[], max = 4): { block: Block; row: Row }[] {
  const weight = (r: Row) => Math.abs(r.delta?.pct ?? 0)
  return blocks
    .flatMap((block) => {
      const rows = block.rows.filter((r) => r.changed && r.delta && r.b?.better)
      // One row per test, so that a benchmark with many measurements doesn't take everything.
      const per = block.group === 'scores' ? 1 : 2
      return rows.sort((x, y) => weight(y) - weight(x)).slice(0, per).map((r) => ({ block, row: r }))
    })
    .slice(0, max)
}

/** First reading whose id matches the pattern. */
export const find = (s: Snap, id: RegExp): Fact | undefined => s.facts.find((f) => id.test(f.id))
