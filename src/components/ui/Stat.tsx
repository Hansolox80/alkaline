import type { ReactNode } from 'react'
import type { Tone } from './Meter'
import { cn } from './cn'

const tones: Record<Tone, string> = { neutral: '', ok: 'text-ok', warn: 'text-warn', crit: 'text-crit' }

/** Número de destaque com rótulo. */
export function Stat({ label, value, hint, tone = 'neutral', size = 'md' }: { label: ReactNode; value: ReactNode; hint?: ReactNode; tone?: Tone; size?: 'md' | 'lg' }) {
  return (
    <div className="min-w-0">
      <div className="text-[13px] text-mute">{label}</div>
      <div className={cn('num mt-0.5 font-semibold tracking-[-0.01em]', size === 'lg' ? 'text-[34px] leading-10' : 'text-[22px] leading-8', tones[tone], value === '—' && 'text-faint')}>{value}</div>
      {hint && <div className="num text-[12.5px] text-mute">{hint}</div>}
    </div>
  )
}
