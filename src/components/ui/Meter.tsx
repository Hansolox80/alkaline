import { cn } from './cn'

export type Tone = 'neutral' | 'ok' | 'warn' | 'crit'

const fill: Record<Tone, string> = { neutral: 'bg-fill', ok: 'bg-ok-2', warn: 'bg-warn', crit: 'bg-crit' }

/** Fill bar. A null `value` shows only the track. */
export function Meter({
  value,
  max = 100,
  tone = 'neutral',
  className,
  label,
}: {
  value: number | null
  max?: number
  tone?: Tone
  className?: string
  label?: string
}) {
  // In half percents: a smaller step doesn't show, and the browser would do the whole window again for it.
  const p = value === null || max <= 0 ? 0 : Math.round(Math.min(100, Math.max(0, (value / max) * 100)) * 2) / 2
  return (
    <div
      role="meter"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={value === null ? undefined : Math.round(p)}
      className={cn('h-2.5 w-full overflow-hidden rounded-full border border-line-soft bg-track', className)}
    >
      <div
        className={cn('h-full rounded-full', fill[tone])}
        style={{ width: `${p}%` }}
      />
    </div>
  )
}

/** Tone of a value according to two limits. */
export const toneFor = (v: number | null, warn: number, crit: number): Tone =>
  v === null ? 'neutral' : v >= crit ? 'crit' : v >= warn ? 'warn' : 'neutral'
