import { describe, expect, it } from 'vitest'
import type { AiAnswer, AiFile, AiHardware, AiPlan, AiRow, AiRun } from '@/types/ai'
import { example, type Facts } from './glossary'

const GB = 1024 ** 3
/** The key and its values, instead of the text of a language. */
const t = ((key: string, vars?: Record<string, string | number>) => [key, ...Object.values(vars ?? {})].join('|')) as never

const plan = (onGpu: number): AiPlan => ({ fit: 'split', onGpu, layers: 33, cpuMoe: 0, share: 1, vram: 0, ram: 0, tokens: [21, 34] })
const answer = (work: number, longest: number | null): AiAnswer =>
  ({
    need: { weights: 4.6 * GB, cache: GB, work: work * GB, driver: 0, total: 0 },
    longest,
    now: plan(25),
    quants: [
      { id: 'FP16', bytes: 14.9 * GB },
      { id: 'Q4_K_M', bytes: 4.6 * GB },
    ],
    load: { drive: { letter: 'C:' }, seconds: 8.4, again: null },
    ramFree: 7.5 * GB,
  }) as never
const hardware = (gpu: boolean): AiHardware =>
  ({ gpus: gpu ? [{ total: 6 * GB, integrated: false, speed: { value: 336 } }] : [], ram: { free: 7.5 * GB }, cpu: { name: 'i7-11800H', best: 8 } }) as never
const run = (tg128: number, model: string): AiRun =>
  ({ kind: 'speed', model, quant: 'Q4_K_M', params: 4e9, ts: 1, cpu: 'i7-11800H', speed: { tg128, ttft: 210, tpot: 17.2 } }) as never
const file = (bytes: number, template: boolean, format = 'gguf'): AiFile => ({ format, bytes, problem: null, head: format === 'gguf' ? { role: 'text', template } : null }) as never

const all: Facts = {
  hardware: hardware(true),
  answer: answer(0.13, 5120),
  slow: answer(0.58, 4096),
  large: answer(0.53, 2048),
  matrix: [
    { name: 'Llama 8B', active: null, cells: [{ quant: 'Q4_K_M', bytes: 5 * GB, plan: plan(33) }] },
    { name: 'gpt-oss 20B', active: 3.6, cells: [{ quant: 'MXFP4', bytes: 11.3 * GB, plan: plan(25) }] },
  ] as AiRow[],
  runs: [run(40, 'Small'), run(58, 'Qwen')],
  files: [file(2 * GB, true), file(3 * GB, false), file(GB, false, 'onnx')],
  card: { used: 1.2 * GB, total: 6 * GB, shared: 0.1 * GB },
}

describe('examples of the glossary', () => {
  it('use the numbers of this PC', () => {
    const says = (k: Parameters<typeof example>[1]) => example(t, k, all)
    expect(says('token')).toBe('ai.here.token|58 tok/s|Qwen')
    expect(says('gguf')).toBe('ai.here.gguf|2|5 GB')
    expect(says('quant')).toBe('ai.here.quantCard|14.9 GB|4.6 GB|6 GB')
    expect(says('kv')).toBe('ai.here.kv|128 MB')
    expect(says('context')).toBe('ai.here.context|5K')
    expect(says('flash')).toBe('ai.here.flash|461 MB')
    expect(says('batch')).toBe('ai.here.batch|410 MB')
    expect(says('offload')).toBe('ai.here.offload|25|33')
    expect(says('moe')).toBe('ai.here.moe|gpt-oss 20B|11.3 GB|21–34 tok/s')
    expect(says('spill')).toBe('ai.here.whole|1.2 GB|6 GB')
    expect(says('cores')).toBe('ai.here.cores|i7-11800H|8')
    expect(says('template')).toBe('ai.here.template|1|2')
    expect(says('ttft')).toContain('ai.here.time|')
    expect(says('mmap')).toBe('ai.here.mmap|7.5 GB ai.here.load|C:|8')
  })

  it('see the spill at the moment it happens', () => {
    expect(example(t, 'spill', { card: { used: 5.8 * GB, total: 6 * GB, shared: 1.4 * GB } })).toBe('ai.here.spill|1.4 GB')
  })

  it('say nothing, or how to find out, without a reading', () => {
    for (const k of ['gguf', 'quant', 'kv', 'context', 'flash', 'batch', 'offload', 'moe', 'spill', 'cores', 'mmap', 'template'] as const) expect(example(t, k, {}), k).toBeNull()
    // Before the first benchmark there is no speed to show.
    for (const k of ['token', 'ttft', 'tpot'] as const) expect(example(t, k, { runs: [] }), k).toBe('ai.here.measure')
    // Without a card, nothing is compared with its memory.
    const cpu = { ...all, hardware: hardware(false), answer: { ...answer(0.1, null), now: { ...plan(0), fit: 'ram' as const } } }
    expect(example(t, 'quant', cpu)).toBe('ai.here.quant|14.9 GB|4.6 GB')
    expect(example(t, 'context', cpu)).toBeNull()
    expect(example(t, 'offload', cpu)).toBeNull()
  })
})
