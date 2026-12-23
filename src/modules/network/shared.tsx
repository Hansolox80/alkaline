import type { Tone } from '@/components/ui'
import { num, pct } from '@/lib/format'
import type { PingStats } from '@/types/ipc'

export const ms = (v: number | null) => (v === null ? '—' : v < 10 ? `${num(v, 1)} ms` : `${num(v)} ms`)

/** Limits used in online games: up to 60 ms is comfortable; above 120 ms the delay is noticeable. */
export const pingTone = (v: number | null): Tone => (v === null ? 'neutral' : v >= 120 ? 'crit' : v >= 60 ? 'warn' : 'neutral')
export const jitterTone = (v: number | null): Tone => (v === null ? 'neutral' : v >= 30 ? 'crit' : v >= 10 ? 'warn' : 'neutral')
export const lossTone = (s: PingStats): Tone => (s.lossPct >= 3 ? 'crit' : s.lossPct >= 0.5 ? 'warn' : 'neutral')
export const loss = (s: PingStats) => (s.sent ? pct(s.lossPct, s.lossPct > 0 && s.lossPct < 10 ? 1 : 0) : '—')

export const toneText: Record<Tone, string | undefined> = { neutral: undefined, ok: 'text-ok', warn: 'text-warn', crit: 'text-crit' }
