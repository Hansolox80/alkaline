/** Where the memory of a model goes, in the words and in the order of the screens. */

import type { I18n } from '@/i18n'
import { mem } from '@/lib/format'
import type { AiNeed, Speed } from '@/types/ai'
import { gbps } from './format'

export const PARTS = [
  { id: 'weights', color: 'series-1' },
  { id: 'cache', color: 'series-2' },
  { id: 'work', color: 'series-3' },
  { id: 'driver', color: 'series-4' },
] as const

export interface Segment {
  id: (typeof PARTS)[number]['id'] | 'lookup'
  color: string
  bytes: number
}

/** The bar, from left to right: first what has to fit on the card and, at the end, what stays in the RAM anyway. */
export function segments(n: AiNeed): Segment[] {
  const parts: Segment[] = PARTS.map((p) => ({ ...p, bytes: p.id === 'weights' ? n.weights - n.lookup : n[p.id] }))
  if (n.lookup > 0) parts.push({ id: 'lookup', color: 'series-1', bytes: n.lookup })
  return parts
}

/** Why a model fits or doesn't: two of the same size can need very different amounts for the conversation. */
export function needText(t: I18n['t'], c: { quant: string; need: AiNeed; plan: { ram: number } }, usable: number | null, summary: boolean): string {
  const { need: n, quant } = c
  const cache = mem(n.cache)
  const text =
    usable === null
      ? t('ai.matrix.needRam', { quant, ram: mem(c.plan.ram), weights: mem(n.weights), cache, work: mem(c.plan.ram - n.weights - n.cache) })
      : t('ai.matrix.needCard', { quant, card: mem(n.card), weights: mem(n.weights - n.lookup), cache, work: mem(n.work + n.driver), usable: mem(usable) })
  return summary ? `${text} ${t('ai.matrix.summary')}` : text
}

/** The speed of a memory, always saying if it was measured or if it's only the theory. */
export const speedOf = (t: I18n['t'], s: Speed) => t(s.source === 'measured' ? 'ai.speed.measured' : 'ai.speed.theory', { speed: gbps(s.value) })
