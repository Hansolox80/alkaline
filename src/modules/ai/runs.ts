import type { I18n } from '@/i18n'
import type { AiMissing, AiRun } from '@/types/ai'
import { cacheName } from './format'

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

/** The result on the screen: the chosen one, or the last test of that kind. The list goes from the oldest to the newest. */
export function shown(runs: readonly AiRun[], kind: AiRun['kind'], picked: string | null): AiRun | null {
  const same = runs.filter((r) => r.kind === kind)
  return same.find((r) => r.id === picked) ?? same.at(-1) ?? null
}

/** Parts of the PC that gave no reading of the consumption. */
export const unread = (m: AiMissing) => [m.cpu && 'CPU', m.gpu && 'GPU'].filter((x) => x !== false)

/** Mark of a number that is only a limit: a part without a reading spends more than what shows. */
export const bound = (m: AiMissing, side: '≥' | '≤') => (unread(m).length ? `${side} ` : '')

/** The engine that ran it. Only the server without a name has one that follows the language. */
export const engineOf = (t: I18n['t'], r: AiRun) => (r.runtime === 'custom' ? t('ai.rt.custom') : r.label)

/** Part of the model on the card, in percent. Only the program knows, and not all of them tell. */
const share = (r: AiRun) => (r.onCard === null ? null : Math.round(r.onCard * 100))

/** Everything that decides the speed of a benchmark, as far as it's known. */
export function options(t: I18n['t'], r: AiRun): string[] {
  const own = r.runtime === null
  const on = Math.min(r.gpuLayers, r.layers)
  const part = share(r)
  const where = own ? (on ? t('ai.run.onCard', { n: on, total: r.layers }) : t('ai.run.onCpu')) : part === null ? null : part === 100 ? t('ai.run.whole') : part ? t('ai.run.part', { pct: part }) : t('ai.run.onCpu')
  const away = !own && !r.cpu
  return [
    away ? t('ai.run.away') : where,
    own && !r.flash && t('ai.run.flashOff'),
    own && r.cache !== 'f16' && t('ai.run.cache', { format: cacheName(r.cache) }),
    r.clock && t('ai.run.clock'),
    !away && r.onAc === false && t('ai.run.battery'),
  ].filter((x) => typeof x === 'string')
}

/** What the long test ends with: the words of its result (`ai.heat.*`). Only what held the clock back takes the blame. */
export function ending(h: NonNullable<AiRun['heat']>): 'good' | 'warm' | 'warmHot' | 'throttled' | 'powered' | 'stopped' | 'unknown' {
  if (h.verdict === 'stopped') return 'stopped'
  if (h.verdict === 'good') return 'good'
  if (h.verdict === 'warm') return h.thermal ? 'warmHot' : 'warm'
  if (h.thermal) return 'throttled'
  return h.power ? 'powered' : 'unknown'
}

/** The fastest result of each model on this PC, the larger models first. */
export function best(runs: readonly AiRun[], most: number): AiRun[] {
  const speed = (r: AiRun) => r.speed.tg128 ?? 0
  const top = new Map<string, AiRun>()
  for (const r of runs) {
    if (r.kind !== 'speed' || !speed(r) || !r.cpu) continue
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

export type Change = 'model' | 'quant' | 'engine' | 'tag' | 'layers' | 'context' | 'cache' | 'flash' | 'threads' | 'power' | 'sensors' | 'clock'

/** What was different when they ran: without this, a difference of speed says nothing. */
export function changed(a: AiRun, b: AiRun): Change[] {
  const own = a.runtime === null && b.runtime === null
  // The other programs don't count layers, and some don't even say how much is on the card.
  const where = own ? (r: AiRun) => Math.min(r.gpuLayers, r.layers + 1) : share
  const told = own || (where(a) !== null && where(b) !== null)
  const counted = (e: NonNullable<AiRun['energy']>) => `${e.whole} ${unread(e.missing)}`
  const both = a.energy && b.energy
  const pairs: [Change, unknown, unknown][] = [
    ['model', a.model, b.model],
    ['quant', a.quant, b.quant],
    ['engine', a.runtime ?? a.label, b.runtime ?? b.label],
    ['tag', a.tag, b.tag],
    ['layers', told && where(a), told && where(b)],
    // The test of long conversations goes through many sizes.
    ['context', a.kind === 'context' || a.context, b.kind === 'context' || b.context],
    ['cache', own && a.cache, own && b.cache],
    ['flash', own && a.flash, own && b.flash],
    ['threads', own && a.threads, own && b.threads],
    ['power', a.onAc, b.onAc],
    // Without a reading in one of them, the consumption isn't compared.
    ['sensors', both && counted(a.energy!), both && counted(b.energy!)],
    ['clock', a.clock, b.clock],
  ]
  return pairs.filter(([, x, y]) => x !== y).map(([id]) => id)
}
