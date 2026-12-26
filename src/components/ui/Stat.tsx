import type { ReactNode } from 'react'
import type { Tone } from './Meter'
import { cn } from './cn'

const tones: Record<Tone, string> = { neutral: '', ok: 'text-ok', warn: 'text-warn', crit: 'text-crit' }

/** Headline number with a label. Several of them side by side go inside `Stats`. */
export function Stat({ label, value, hint, tone = 'neutral', size = 'md' }: { label: ReactNode; value: ReactNode; hint?: ReactNode; tone?: Tone; size?: 'md' | 'lg' }) {
  return (
    <div className="row-span-3 grid min-w-0 grid-rows-subgrid content-start pb-(--below,0px)">
      <div className="self-end text-[13px] text-mute">{label}</div>
      <div className={cn('num mt-0.5 self-baseline font-semibold tracking-[-0.01em]', size === 'lg' ? 'text-[34px] leading-10' : 'text-[22px] leading-8', tones[tone], value === '—' && 'text-faint')}>{value}</div>
      {hint && <div className="num text-[12.5px] text-balance text-mute">{hint}</div>}
    </div>
  )
}

/**
 * Headline numbers side by side. In each row of the grid the labels end together, the numbers are level and the hints start
 * together, however many lines each of them takes.
 */
export function Stats({ className, children }: { className: string; children: ReactNode }) {
  // The space between the rows belongs to the numbers, because a gap would also open between a label and its number.
  return <div className={cn('-mb-6 grid gap-x-6 [--below:24px]', className)}>{children}</div>
}
