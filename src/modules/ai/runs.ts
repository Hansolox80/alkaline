import type { AiRun } from '@/types/ai'

type Sample = NonNullable<AiRun['heat']>['samples'][number]

/** Highest value of a reading during the long test. */
export function most(samples: readonly Sample[], key: Exclude<keyof Sample, 't'>): number | null {
  return samples.reduce<number | null>((top, s) => {
    const v = s[key]
    return v === null || (top !== null && top >= v) ? top : v
  }, null)
}

const average = (v: (number | null)[]) => {
  const known = v.filter((x) => x !== null)
  return known.length ? known.reduce((a, b) => a + b, 0) / known.length : null
}

/** The speed that sums up a benchmark, in tokens per second. */
export function main(r: AiRun): number | null {
  if (r.kind === 'speed') return r.speed.tg128
  if (r.kind === 'context') return r.curve.at(-1)?.writing ?? null
  return r.heat?.last ?? null
}

/** The fastest result of each model, the larger models first. */
export function best(runs: readonly AiRun[], most: number): AiRun[] {
  const speed = (r: AiRun) => r.speed.tg128 ?? 0
  const top = new Map<string, AiRun>()
  for (const r of runs) {
    if (r.kind !== 'speed' || !speed(r)) continue
    const id = `${r.model}|${r.quant ?? ''}`
    const before = top.get(id)
    if (!before || speed(r) > speed(before)) top.set(id, r)
  }
  return [...top.values()].sort((a, b) => b.params - a.params || speed(b) - speed(a)).slice(0, most)
}

/** What each measurement is, for its name, its unit and its better side. */
export const MEASURES = {
  tg128: { unit: 'speed', lower: false },
  tg512: { unit: 'speed', lower: false },
  pp512: { unit: 'speed', lower: false },
  pp2048: { unit: 'speed', lower: false },
  ttft: { unit: 'ms', lower: true },
  tpot: { unit: 'ms', lower: true },
  p95: { unit: 'ms', lower: true },
  p99: { unit: 'ms', lower: true },
  perWatt: { unit: 'perWatt', lower: false },
  kwhMillion: { unit: 'kwh', lower: true },
  writing: { unit: 'speed', lower: false },
  reading: { unit: 'speed', lower: false },
  memory: { unit: 'bytes', lower: true },
  first: { unit: 'speed', lower: false },
  last: { unit: 'speed', lower: false },
  gpu: { unit: 'temp', lower: true },
  hotspot: { unit: 'temp', lower: true },
  cpu: { unit: 'temp', lower: true },
  thermal: { unit: 'pct', lower: true },
  watts: { unit: 'watts', lower: true },
  load: { unit: 'seconds', lower: true },
  vram: { unit: 'bytes', lower: true },
  ram: { unit: 'bytes', lower: true },
} as const
export type MeasureId = keyof typeof MEASURES
export type MeasureUnit = (typeof MEASURES)[MeasureId]['unit']

export interface Row {
  id: MeasureId
  /** Size of the conversation, in the measurements that exist for each one. */
  context: number | null
  a: number
  b: number
  lower: boolean
}

/** Each measurement of a benchmark, in the order of the screen. */
function measures(r: AiRun): [MeasureId, number | null, number | null][] {
  const { speed: s, energy: e, heat: h } = r
  return [
    ['tg128', null, s.tg128],
    ['tg512', null, s.tg512],
    ['pp512', null, s.pp512],
    ['pp2048', null, s.pp2048],
    ['ttft', null, s.ttft],
    ['tpot', null, s.tpot],
    ['p95', null, s.p95],
    ['p99', null, s.p99],
    ['perWatt', null, e?.perWatt ?? null],
    ['kwhMillion', null, e?.kwhMillion ?? null],
    ...r.curve.map((p): [MeasureId, number, number] => ['writing', p.context, p.writing]),
    ...r.curve.map((p): [MeasureId, number, number] => ['reading', p.context, p.reading]),
    ...r.curve.map((p): [MeasureId, number, number | null] => ['memory', p.context, p.vram]),
    ['first', null, h?.first ?? null],
    ['last', null, h?.last ?? null],
    ['gpu', null, h && most(h.samples, 'gpu')],
    ['hotspot', null, h && most(h.samples, 'hotspot')],
    ['cpu', null, h && most(h.samples, 'cpu')],
    ['thermal', null, h?.thermal ?? null],
    ['watts', null, h && average(h.samples.map((x) => x.watts))],
    ['load', null, r.load || null],
    // In the test of long conversations, the memory of each size is already in the list.
    ['vram', null, r.kind === 'context' ? null : r.vram],
    ['ram', null, r.ram],
  ]
}

/** The measurements that both have. */
export function compare(a: AiRun, b: AiRun): Row[] {
  const other = measures(b)
  return measures(a).flatMap(([id, context, va]) => {
    const vb = other.find((m) => m[0] === id && m[1] === context)?.[2] ?? null
    return va === null || vb === null ? [] : [{ id, context, a: va, b: vb, lower: MEASURES[id].lower }]
  })
}

export type Change = 'model' | 'quant' | 'engine' | 'tag' | 'layers' | 'context' | 'cache' | 'flash' | 'threads' | 'power'

/** What was different when they ran: without this, a difference of speed says nothing. */
export function changed(a: AiRun, b: AiRun): Change[] {
  const onCard = (r: AiRun) => Math.min(r.gpuLayers, r.layers + 1)
  const pairs: [Change, unknown, unknown][] = [
    ['model', a.model, b.model],
    ['quant', a.quant, b.quant],
    ['engine', a.label, b.label],
    ['tag', a.tag, b.tag],
    ['layers', onCard(a), onCard(b)],
    // The test of long conversations goes through many sizes.
    ['context', a.kind === 'context' || a.context, b.kind === 'context' || b.context],
    ['cache', a.cache, b.cache],
    ['flash', a.flash, b.flash],
    ['threads', a.threads, b.threads],
    ['power', a.onAc, b.onAc],
  ]
  return pairs.filter(([, x, y]) => x !== y).map(([id]) => id)
}

/** The most useful one to compare with: the latest of the same model, or else the latest of the same test. */
export function partner(list: readonly AiRun[], r: AiRun): AiRun | null {
  const same = list.filter((x) => x.kind === r.kind && x.id !== r.id)
  return same.findLast((x) => x.model === r.model) ?? same.at(-1) ?? null
}
