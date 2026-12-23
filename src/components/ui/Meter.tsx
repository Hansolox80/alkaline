import { cn } from './cn'

export type Tone = 'neutral' | 'ok' | 'warn' | 'crit'

const fill: Record<Tone, string> = { neutral: 'bg-fill', ok: 'bg-ok-2', warn: 'bg-warn', crit: 'bg-crit' }

/** Barra de preenchimento. `value` nulo mostra só a trilha. */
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
  const p = value === null || max <= 0 ? 0 : Math.min(100, Math.max(0, (value / max) * 100))
  return (
    <div
      role="meter"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={max}
      aria-valuenow={value ?? undefined}
      className={cn('h-2.5 w-full overflow-hidden rounded-full border border-line-soft bg-track', className)}
    >
      <div
        className={cn('h-full rounded-full transition-[width] duration-500 ease-out', fill[tone])}
        style={{ width: `${p}%` }}
      />
    </div>
  )
}

/** Tom de um valor conforme dois limites. */
export const toneFor = (v: number | null, warn: number, crit: number): Tone =>
  v === null ? 'neutral' : v >= crit ? 'crit' : v >= warn ? 'warn' : 'neutral'
