import { describe, expect, it } from 'vitest'
import type { AiRun } from '@/types/ai'
import { best, bound, changed, compare, ending, engineOf, main, most, options, shown, unread } from './runs'

const run = (r: Partial<AiRun>): AiRun => ({
  id: 'a',
  ts: 1000,
  kind: 'speed',
  runtime: null,
  clock: false,
  model: 'Qwen3.5-4B-Q4_K_M',
  quant: 'Q4_K_M',
  arch: 'qwen3',
  params: 4e9,
  bytes: 2.5e9,
  backend: 'cuda13',
  label: 'CUDA 13',
  tag: 'b13368',
  context: 8192,
  gpuLayers: 37,
  layers: 36,
  cpuMoe: 0,
  threads: 8,
  onCard: null,
  cache: 'f16',
  flash: true,
  gpu: 'RTX 3060',
  cpu: 'i7-11800H',
  onAc: true,
  load: 3,
  vram: 3e9,
  ram: null,
  speed: { pp512: 1500, pp2048: null, tg128: 60, tg512: null, ttft: 350, tpot: 16.6, p95: 18, p99: 25 },
  energy: null,
  curve: [],
  heat: null,
  ...r,
})
const sample = (t: number, gpu: number | null) => ({ t, speed: 50, gpu, hotspot: null, memory: null, cpu: null, mhz: null, watts: null })
const heat = (o: Partial<NonNullable<AiRun['heat']>>) => ({ seconds: 300, first: 60, last: 48, thermal: null, power: null, verdict: 'warm' as const, samples: [], ...o })
const energy = (o: Partial<NonNullable<AiRun['energy']>>) => ({ watts: 60, rest: 20, whole: false, missing: { cpu: false, gpu: false }, perWatt: 1, kwhMillion: 0.2, ...o })
const point = (context: number, writing: number, vram: number | null = null) => ({ context, reading: writing * 20, writing, vram, shared: null, layers: 37, onCard: null })
/** A test in a program of the person, that doesn't tell the layers, the cache or the threads. */
const theirs = (r: Partial<AiRun> = {}) => run({ runtime: 'ollama', label: 'Ollama', tag: '0.21.3', backend: null, gpuLayers: 0, layers: 0, threads: 0, flash: false, onCard: 1, ...r })
/** The key and its values, instead of the text of a language. */
const t = ((key: string, vars?: Record<string, string | number>) => [key, ...Object.values(vars ?? {})].join('|')) as never

describe('comparison of two benchmarks', () => {
  it('only compares what both have measured', () => {
    const rows = compare(run({}), run({ speed: { ...run({}).speed, tg128: 75, pp512: null }, vram: null }))
    expect(rows.map((r) => r.id)).toEqual(['tg128', 'ttft', 'tpot', 'p95', 'p99', 'load'])
    expect(rows[0]).toMatchObject({ a: 60, b: 75, lower: false })
    expect(rows.find((r) => r.id === 'ttft')?.lower).toBe(true)
  })

  it('pairs the conversations of the same size', () => {
    const a = run({ kind: 'context', curve: [point(2048, 60, 3e9), point(4096, 50, 3.4e9), point(8192, 30)] })
    const b = run({ kind: 'context', curve: [point(4096, 55, 3.2e9), point(8192, 40)] })
    expect(compare(a, b).filter((r) => r.id === 'writing').map((r) => [r.context, r.a, r.b])).toEqual([
      [4096, 50, 55],
      [8192, 30, 40],
    ])
    expect(compare(a, b).filter((r) => r.id === 'memory').map((r) => r.context)).toEqual([4096])
  })

  it('compares the ends and the highest temperature of the long test', () => {
    const a = run({ kind: 'sustained', heat: heat({ samples: [sample(1, 70), sample(2, 83)] }) })
    const b = run({ kind: 'sustained', heat: heat({ last: 59, samples: [sample(1, 66), sample(2, null)] }) })
    const rows = Object.fromEntries(compare(a, b).map((r) => [r.id, [r.a, r.b]]))
    expect(rows).toMatchObject({ first: [60, 60], last: [48, 59], gpu: [83, 66] })
  })

  it('says what changed between them', () => {
    expect(changed(run({}), run({}))).toEqual([])
    expect(changed(run({}), run({ backend: 'vulkan', label: 'Vulkan', flash: false, onAc: false }))).toEqual(['engine', 'flash', 'power'])
    // The number of layers only matters when part of the model is out of the card.
    expect(changed(run({ gpuLayers: 37 }), run({ gpuLayers: 999 }))).toEqual([])
    expect(changed(run({ gpuLayers: 37 }), run({ gpuLayers: 20 }))).toEqual(['layers'])
    expect(changed(run({}), run({ quant: 'Q8_0', model: 'Qwen3.5-4B-Q8_0' }))).toEqual(['model', 'quant'])
  })

  it('does not invent a difference in what the other programs keep to themselves', () => {
    expect(changed(theirs(), theirs())).toEqual([])
    expect(changed(run({}), theirs())).toEqual(['engine', 'tag'])
    // Part of the model left the card.
    expect(changed(theirs(), theirs({ onCard: 0.62 }))).toEqual(['layers'])
    expect(changed(theirs(), theirs({ onCard: 0.998 }))).toEqual([])
    expect(changed(theirs({ onCard: null }), theirs())).toEqual([])
    expect(changed(theirs(), theirs({ clock: true }))).toEqual(['clock'])
    // The name of a server without a name changes with the language of the app.
    expect(changed(theirs({ runtime: 'custom', label: 'Server' }), theirs({ runtime: 'custom', label: 'Servidor' }))).toEqual([])
  })

  it('warns when the consumption of the two did not count the same parts', () => {
    const all = run({ energy: energy({}) })
    expect(changed(all, run({ energy: energy({ missing: { cpu: true, gpu: false } }) }))).toEqual(['sensors'])
    expect(changed(all, run({ energy: energy({ whole: true }) }))).toEqual(['sensors'])
    expect(changed(all, run({ energy: energy({ watts: 80 }) }))).toEqual([])
    // Without a reading in one of them, there is no consumption to compare.
    expect(changed(all, run({ energy: null }))).toEqual([])
  })
})

describe('how a benchmark ran, in one line', () => {
  it('has the choices of alkaline when it opened the model', () => {
    expect(options(t, run({}))).toEqual(['ai.run.onCard|36|36'])
    expect(options(t, run({ gpuLayers: 0, flash: false, cache: 'q8', onAc: false }))).toEqual(['ai.run.onCpu', 'ai.run.flashOff', 'ai.run.cache|Q8_0', 'ai.run.battery'])
  })

  it('only says what the other programs tell', () => {
    expect(options(t, theirs())).toEqual(['ai.run.whole'])
    expect(options(t, theirs({ onCard: 0.62 }))).toEqual(['ai.run.part|62'])
    expect(options(t, theirs({ onCard: 0 }))).toEqual(['ai.run.onCpu'])
    expect(options(t, theirs({ onCard: null, clock: true }))).toEqual(['ai.run.clock'])
    // On another PC, neither the card nor the battery of this one matter.
    expect(options(t, theirs({ cpu: '', onCard: null, onAc: false }))).toEqual(['ai.run.away'])
  })

  it('names the engine in the language of the moment', () => {
    expect([engineOf(t, run({})), engineOf(t, theirs())]).toEqual(['CUDA 13', 'Ollama'])
    expect(engineOf(t, theirs({ runtime: 'custom', label: 'Servidor' }))).toBe('ai.rt.custom')
  })
})

describe('numbers of one benchmark', () => {
  it('sums each kind up in one speed', () => {
    expect(main(run({}))).toBe(60)
    expect(main(run({ kind: 'context', curve: [point(2048, 60), point(4096, 50)] }))).toBe(50)
    expect(main(run({ kind: 'sustained', heat: heat({}) }))).toBe(48)
    expect(main(run({ speed: { ...run({}).speed, tg128: null } }))).toBeNull()
  })

  it('names the parts that had no reading of the consumption', () => {
    expect(unread({ cpu: false, gpu: false })).toEqual([])
    expect(unread({ cpu: true, gpu: true })).toEqual(['CPU', 'GPU'])
    // The number is then a limit, and not the consumption.
    expect([bound({ cpu: false, gpu: false }, '≥'), bound({ cpu: false, gpu: true }, '≥')]).toEqual(['', '≥ '])
  })

  it('finds the highest reading and accepts its absence', () => {
    expect(most([sample(1, 70), sample(2, null), sample(3, 81)], 'gpu')).toBe(81)
    expect(most([sample(1, null)], 'gpu')).toBeNull()
  })
})

describe('the result on the screen', () => {
  // The list comes from the oldest to the newest.
  const all = [run({ id: 'old' }), run({ id: 'new' }), run({ id: 'hot', kind: 'sustained', heat: heat({}) })]

  it('is the chosen one, or the last test of that kind', () => {
    expect(shown(all, 'speed', null)?.id).toBe('new')
    expect(shown(all, 'speed', 'old')?.id).toBe('old')
    expect(shown(all, 'sustained', 'old')?.id).toBe('hot')
    expect(shown(all, 'context', null)).toBeNull()
  })
})

describe('the end of the long test', () => {
  const of = (verdict: NonNullable<AiRun['heat']>['verdict'], thermal: number | null, power: number | null) => ending(heat({ verdict, thermal, power }))

  it('blames only what held the clock back', () => {
    // On a laptop, the power limit is always there. It only matters when speed was lost.
    expect(of('good', 0, 95)).toBe('good')
    expect([of('warm', 0, 95), of('warm', 2, 0)]).toEqual(['warm', 'warmHot'])
    expect(of('throttled', 40, 10)).toBe('throttled')
    expect(of('throttled', 0, 80)).toBe('powered')
    expect([of('throttled', 0, 0), of('throttled', null, null)]).toEqual(['unknown', 'unknown'])
    expect(of('stopped', 0, 95)).toBe('stopped')
  })
})

describe('best speeds of this PC', () => {
  const speed = (tg128: number | null) => ({ ...run({}).speed, tg128 })

  it('keep the fastest result of each model, the larger models first', () => {
    const l = [
      run({ id: 'small', model: 'Small', params: 1e9, speed: speed(140) }),
      run({ id: 'slow', model: 'Large', params: 8e9, speed: speed(30) }),
      run({ id: 'fast', model: 'Large', params: 8e9, backend: 'vulkan', speed: speed(41) }),
      run({ id: 'middle', model: 'Middle', params: 4e9, speed: speed(60) }),
    ]
    expect(best(l, 2).map((r) => r.id)).toEqual(['fast', 'middle'])
    expect(best(l, 9).map((r) => r.id)).toEqual(['fast', 'middle', 'small'])
  })

  it('leave out what ran on another PC', () => {
    expect(best([run({ id: 'here' }), run({ id: 'there', model: 'Huge', runtime: 'vllm', cpu: '' })], 3).map((r) => r.id)).toEqual(['here'])
  })

  it('leave out the other tests and the ones without a writing speed', () => {
    expect(best([run({ kind: 'sustained', heat: heat({}) }), run({ id: 'b', speed: speed(null) })], 3)).toEqual([])
  })
})
