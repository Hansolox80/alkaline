import { describe, expect, it } from 'vitest'
import type { AiHardware, AiRun } from '@/types/ai'
import { aiBlocks } from './ai'

/** The key and its values, instead of the text of a language. */
const t = ((key: string, vars?: Record<string, string | number>) => [key, ...Object.values(vars ?? {})].join('|')) as never

const hardware = {
  gpus: [
    { integrated: true, total: 8e9, speed: { value: 41 }, compute: null },
    { integrated: false, total: 6e9, speed: { value: 336, source: 'calculated' }, compute: [8, 6] },
  ],
  ram: { speed: { value: 41.2, source: 'measured' } },
  cpu: { best: 8, features: ['AVX2', 'AVX-512'] },
  vulkan: '1.4.329',
  score: { total: 68.4 },
} as unknown as AiHardware
const run = (kind: AiRun['kind'], model: string, tg128: number | null) =>
  ({ kind, runtime: null, model, label: 'CUDA 13', tag: 'b13368', cpu: 'i7-11800H', ts: 0, speed: { pp512: 1200.4, pp2048: null, tg128, ttft: 210.3 }, energy: null }) as AiRun

describe('AI in the report of the PC', () => {
  it('brings the score, the speed of the memory and the measured speeds', () => {
    const [sheet, bench, ...rest] = aiBlocks(t, { hardware, runs: [run('speed', 'Qwen', 58.3), run('sustained', 'Qwen', 50), run('speed', 'Broken', null)] })
    expect(rest).toEqual([])
    expect(sheet!.rows).toEqual([
      ['export.aiScore', 'export.aiOf|68'],
      // Where the number comes from goes with it: a calculated speed was never measured.
      ['export.aiMemory', 'export.aiCard|export.theory|336\u00a0GB/s · export.aiRam|export.measured|41\u00a0GB/s'],
      ['export.aiTech', 'CUDA · Vulkan 1.4 · AVX-512'],
      ['export.aiThreads', '8'],
    ])
    // Only the test of speed fills the table, and only when it reached the end.
    expect(bench!.table!.body.map((r) => r.slice(0, 6))).toEqual([['Qwen', 'CUDA 13 b13368', '1,200 tok/s', '58 tok/s', '210 ms', null]])
  })

  it('leaves out what ran on another PC', () => {
    const there = { ...run('speed', 'There', 200), runtime: 'vllm' as const, label: 'vLLM', cpu: '' }
    const all = aiBlocks(t, { hardware, runs: [run('speed', 'Here', 40), there] })
    expect(all[1]!.table!.body.map((r) => r[0])).toEqual(['Here'])
    expect(aiBlocks(t, { hardware, runs: [there] })).toHaveLength(1)
  })

  it('puts the last measurement at the top', () => {
    const all = aiBlocks(t, { hardware, runs: [run('speed', 'Before', 40), run('speed', 'Now', 50)] })
    expect(all[1]!.table!.body.map((r) => r[0])).toEqual(['Now', 'Before'])
  })

  it('does not call the tokens per watt exact when a part had no reading', () => {
    const energy = (cpu: boolean) => ({ watts: 60, rest: 20, whole: false, missing: { cpu, gpu: false }, perWatt: 1.504, kwhMillion: null })
    const all = aiBlocks(t, { hardware, runs: [{ ...run('speed', 'Whole', 40), energy: energy(false) }, { ...run('speed', 'Part', 50), energy: energy(true) }] })
    expect(all[1]!.table!.body.map((r) => r[5])).toEqual(['≤ 1.50', '1.50'])
  })

  it('says nothing about benchmarks that were never run, and explains an error', () => {
    const bare = { ...hardware, gpus: [], vulkan: null, ram: { speed: null }, cpu: { best: 4, features: ['AVX2'] } } as unknown as AiHardware
    const all = aiBlocks(t, { hardware: bare, runs: [] })
    expect(all).toHaveLength(1)
    expect(all[0]!.rows!.map((r) => r[1])).toEqual(['export.aiOf|68', null, 'AVX2', '4'])
    expect(aiBlocks(t, { error: 'broken' })).toEqual([{ title: 'nav.ai.title', error: 'broken' }])
  })
})
