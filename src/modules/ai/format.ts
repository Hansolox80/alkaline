import type { I18n } from '@/i18n'
import { num } from '@/lib/format'
import type { AiCache, Range } from '@/types/ai'

const digits = (v: number) => (v < 10 ? 1 : 0)
/** "23 to 36" becomes "23–36 tok/s". An estimate is always a range. */
export const speedText = (r: Range) => `${num(r[0], digits(r[0]))}–${num(r[1], digits(r[1]))} tok/s`
/** A measured speed. */
export const tokens = (v: number) => `${num(v, digits(v))} tok/s`
/** 8192 → "8K" */
export const kilo = (n: number) => (n >= 1024 && n % 1024 === 0 ? `${num(n / 1024)}K` : num(n))
export const million = (v: number) => (v >= 1e9 ? `${num(v / 1e9, 1, 0)} B` : `${num(v / 1e6, 0)} M`)
export const gbps = (v: number) => `${num(v, v < 10 ? 1 : 0)} GB/s`
/** Milliseconds as a person reads them. */
export const wait = (t: I18n['t'], ms: number) => (ms < 1000 ? t('ai.ms', { n: num(ms, ms < 10 ? 1 : 0) }) : t('ai.seconds', { n: num(ms / 1000, ms < 10_000 ? 2 : 1) }))
/** Time to open a model. Past two minutes, nobody counts the seconds. */
export const seconds = (s: number) => (s < 120 ? `${num(s, digits(s))} s` : `${num(s / 60)} min`)
/** Names of the formats of the conversation in the memory. */
export const cacheName = (c: AiCache) => ({ f16: 'FP16', q8: 'Q8_0', q4: 'Q4_0' })[c]
