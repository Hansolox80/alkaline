import type { I18n } from '@/i18n'
import { dateTime, mem, num, rate } from '@/lib/format'
import { TONES, type PosterContent } from '@/lib/poster'
import type { AiHardware, AiRow, AiRun } from '@/types/ai'
import { speedText, tokens } from './format'
import { largest } from './hardware'
import { speedOf } from './needs'
import { best, bound, engineOf } from './runs'

const COLORS: Record<AiHardware['score']['tier'], string> = { excellent: TONES.ok, good: TONES.ok, basic: TONES.warn, limited: TONES.crit }

/** The "ready for AI" card: what the PC has on the left, what it does on the right. */
export function posterOf(t: I18n['t'], d: { brand: string; hardware: AiHardware; matrix: AiRow[]; runs: AiRun[] }): PosterContent {
  const h = d.hardware
  const line = (...parts: (string | false | null | undefined)[]) => parts.filter(Boolean).join(' · ')
  const gpu = h.gpus.filter((g) => !g.integrated && g.speed).sort((a, b) => b.total - a.total)[0]
  const whole = gpu && largest(d.matrix, ['gpu'])
  const top = whole || largest(d.matrix, ['gpu', 'split', 'ram'])
  const cells: PosterContent['cells'] = [
    [t('ai.card.gpu'), gpu?.name ?? t('ai.card.none'), gpu ? line(mem(gpu.total, 0), gpu.speed && speedOf(t, gpu.speed)) : ''],
    [t(whole ? 'ai.card.whole' : 'ai.card.any'), top ? line(top.name, top.quant) : '—', top?.tokens ? t('ai.card.about2', { speed: speedText(top.tokens) }) : ''],
    [t('ai.card.cpu'), h.cpu.name, line(t('ai.card.cores', { n: h.cpu.best }), h.cpu.features.find((f) => f === 'AVX-512') ?? h.cpu.features.find((f) => f === 'AVX2'))],
  ]
  const measured = best(d.runs, 2).map((r): PosterContent['cells'][number] => [
    t('ai.card.measured', { model: r.quant && !r.model.includes(r.quant) ? `${r.model} ${r.quant}` : r.model }),
    tokens(r.speed.tg128 ?? 0),
    line(engineOf(t, r), (r.speed.pp2048 ?? r.speed.pp512) !== null && t('ai.card.reads', { speed: tokens((r.speed.pp2048 ?? r.speed.pp512)!) }), r.energy && t('ai.eff.perWatt', { n: bound(r.energy.missing, '≤') + num(r.energy.perWatt, r.energy.perWatt < 10 ? 2 : 1) })),
  ])
  const ram: PosterContent['cells'][number] = [t('ai.common.ram'), line(`${mem(h.ram.total, 0)} ${h.ram.kind ?? ''}`.trim(), h.ram.mts ? `${num(h.ram.mts)} MT/s` : null), h.ram.speed ? speedOf(t, h.ram.speed) : '']
  const drive: PosterContent['cells'][number] = [t('ai.card.drive'), h.drive?.model ?? t('common.notReported'), h.drive?.speed ? rate(h.drive.speed.value * 1e6) : '']
  cells.push(measured[0] ?? [t('ai.card.speed'), t('ai.card.notYet'), t('ai.card.bench')], ram, measured[1] ?? drive)
  return {
    brand: d.brand,
    score: { value: num(h.score.total), label: t(`ai.tier.${h.score.tier}`), color: COLORS[h.score.tier] },
    cells,
    foot: dateTime(Date.now()),
  }
}
