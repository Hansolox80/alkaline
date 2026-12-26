import type { I18n } from '@/i18n'
import { mem, num } from '@/lib/format'
import type { AiAnswer, AiFile, AiHardware, AiRow, AiRun } from '@/types/ai'
import { kilo, speedText, tokens, wait } from './format'
import { isSpilled } from './hardware'
import { best } from './runs'
import type { TermId } from './shared'

/** The model of the examples: the most common size, in the most common format. */
export const TYPICAL = { pick: { kind: 'size', billions: 8 }, quant: 'Q4_K_M', context: 8192, batch: 512, cache: 'f16', flash: true } as const

/** What was read from this PC. */
export interface Facts {
  hardware: AiHardware
  /** The model of the examples; the same without Flash Attention, and with a large batch. */
  answer: AiAnswer
  slow: AiAnswer
  large: AiAnswer
  matrix: AiRow[]
  runs: AiRun[]
  files: AiFile[]
  /** Memory of the card at this moment, in bytes. */
  card: { used: number; total: number; shared: number }
}

/** The screen where each term is measured, chosen or solved. */
export const WHERE: Record<TermId, string> = {
  token: 'ai.bench',
  gguf: 'ai.models',
  quant: 'ai.readiness',
  kv: 'ai.readiness',
  context: 'ai.bench',
  flash: 'ai.engines',
  batch: 'ai.readiness',
  offload: 'ai.engines',
  moe: 'ai.models',
  spill: 'ai.optimize',
  cores: 'ai.optimize',
  ttft: 'ai.bench',
  tpot: 'ai.bench',
  mmap: 'ai.readiness',
  template: 'ai.models',
}

/** An example of the term with the numbers of this PC. `null` = there is no reading for it. */
export function example(t: I18n['t'], term: TermId, f: Partial<Facts>): string | null {
  const { answer: a, hardware: h, card } = f
  const measured = f.runs && best(f.runs, Infinity).sort((x, y) => (y.speed.tg128 ?? 0) - (x.speed.tg128 ?? 0))[0]
  const time = (v: number | null | undefined) => (v ? t('ai.here.time', { time: wait(t, v), model: measured!.model }) : null)
  const more = (other: AiAnswer | undefined) => (a && other && other.need.work > a.need.work ? mem(other.need.work - a.need.work) : null)
  const unmeasured = f.runs && !measured ? t('ai.here.measure') : null
  switch (term) {
    case 'token':
      return measured ? t('ai.here.token', { speed: tokens(measured.speed.tg128!), model: measured.model }) : unmeasured
    case 'ttft':
      return unmeasured ?? time(measured?.speed.ttft)
    case 'tpot':
      return unmeasured ?? time(measured?.speed.tpot)
    case 'gguf': {
      const files = f.files?.filter((x) => x.format === 'gguf')
      return files?.length ? t('ai.here.gguf', { count: files.length, size: mem(files.reduce((s, x) => s + x.bytes, 0)) }) : null
    }
    case 'template': {
      const texts = f.files?.filter((x) => x.head?.role === 'text')
      return texts?.length ? t('ai.here.template', { n: texts.filter((x) => x.head!.template).length, total: texts.length }) : null
    }
    case 'quant': {
      const size = (id: string) => a?.quants.find((q) => q.id === id)?.bytes
      const [large, small] = [size('FP16'), size('Q4_K_M')]
      if (!large || !small) return null
      const g = h?.gpus.filter((x) => x.speed && !x.integrated).sort((x, y) => y.total - x.total)[0]
      const sizes = { large: mem(large), small: mem(small) }
      return g ? t('ai.here.quantCard', { ...sizes, card: mem(g.total) }) : t('ai.here.quant', sizes)
    }
    case 'kv':
      return a ? t('ai.here.kv', { size: mem((a.need.cache / TYPICAL.context) * 1024) }) : null
    case 'context':
      return a?.longest ? t('ai.here.context', { n: kilo(a.longest) }) : null
    case 'flash': {
      const size = more(f.slow)
      return size && t('ai.here.flash', { size })
    }
    case 'batch': {
      const size = more(f.large)
      return size && t('ai.here.batch', { size })
    }
    case 'offload':
      return a && a.now.onGpu > 0 ? t('ai.here.offload', { n: a.now.onGpu, total: a.now.layers }) : null
    case 'moe': {
      const found = f.matrix?.flatMap((r) => (r.active ? r.cells.filter((c) => c.plan.tokens).map((c) => ({ name: r.name, bytes: c.bytes, speed: c.plan.tokens! })) : []))[0]
      return found ? t('ai.here.moe', { name: found.name, size: mem(found.bytes), speed: speedText(found.speed) }) : null
    }
    case 'spill':
      if (!card) return null
      return isSpilled(card.used, card.total, card.shared) ? t('ai.here.spill', { size: mem(card.shared) }) : t('ai.here.whole', { used: mem(card.used), total: mem(card.total) })
    case 'cores':
      return h ? t('ai.here.cores', { cpu: h.cpu.name, count: h.cpu.best }) : null
    case 'mmap': {
      if (!h) return null
      const free = t('ai.here.mmap', { size: mem(h.ram.free) })
      const load = a?.load?.seconds ? t('ai.here.load', { drive: a.load.drive.letter, time: num(Math.max(1, a.load.seconds)) }) : ''
      return `${free} ${load}`.trim()
    }
  }
}
