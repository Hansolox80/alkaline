import type { I18n } from '@/i18n'
import { dateTime, num } from '@/lib/format'
import { gbps, tokens } from '@/modules/ai/format'
import { bound, engineOf } from '@/modules/ai/runs'
import type { Speed } from '@/types/ai'
import type { Report } from '@/types/ipc'
import type { Block } from './data'

/** What the PC does with local models: the grade, what explains it, and what was measured. */
export function aiBlocks(t: I18n['t'], s: Report['ai']): Block[] {
  const title = t('nav.ai.title')
  if ('error' in s) return [{ title, error: s.error }]
  const h = s.hardware
  const card = h.gpus.filter((g) => !g.integrated && g.speed).sort((a, b) => b.total - a.total)[0]
  const speedOf = (s: Speed) => t(s.source === 'measured' ? 'export.measured' : 'export.theory', { speed: gbps(s.value) })
  const join = (all: (string | null | undefined | false)[]) => all.filter(Boolean).join(' · ') || null
  const out: Block[] = [
    {
      title,
      rows: [
        [t('export.aiScore'), t('export.aiOf', { n: num(h.score.total) })],
        [t('export.aiMemory'), join([card?.speed && t('export.aiCard', { speed: speedOf(card.speed) }), h.ram.speed && t('export.aiRam', { speed: speedOf(h.ram.speed) })])],
        [t('export.aiTech'), join([card?.compute && 'CUDA', h.vulkan && `Vulkan ${h.vulkan.split('.').slice(0, 2).join('.')}`, ['AVX-512', 'AVX2'].find((f) => h.cpu.features.includes(f))])],
        [t('export.aiThreads'), num(h.cpu.best)],
      ],
    },
  ]
  // What ran on another PC says nothing about this one.
  const runs = s.runs.filter((r) => r.kind === 'speed' && r.speed.tg128 && r.cpu).reverse()
  if (runs.length) {
    const speed = (v: number | null) => (v ? tokens(v) : null)
    out.push({
      title: t('export.aiRuns'),
      table: {
        head: [t('common.model'), t('export.aiEngine'), t('export.aiReading'), t('export.aiWriting'), t('export.aiFirst'), 'tok/W', t('common.date')],
        body: runs.map((r) => [
          r.model,
          `${engineOf(t, r)} ${r.tag}`.trim(),
          speed(r.speed.pp2048 ?? r.speed.pp512),
          speed(r.speed.tg128),
          r.speed.ttft ? `${num(r.speed.ttft)} ms` : null,
          r.energy ? bound(r.energy.missing, '≤') + num(r.energy.perWatt, 2) : null,
          dateTime(r.ts),
        ]),
      },
    })
  }
  return out
}
