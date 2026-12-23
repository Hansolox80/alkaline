import type { ReactNode } from 'react'
import type { Tone } from './Meter'

const stroke: Record<Tone, string> = { neutral: 'var(--fill)', ok: 'var(--ok-2)', warn: 'var(--warn)', crit: 'var(--crit)' }

/** Anel de ocupação de 0 a 100%. */
export function Donut({ value, size = 92, tone = 'neutral', children, label }: { value: number | null; size?: number; tone?: Tone; children?: ReactNode; label: string }) {
  const w = 8
  const r = (size - w) / 2
  const len = 2 * Math.PI * r
  const p = value === null ? 0 : Math.min(100, Math.max(0, value)) / 100
  return (
    <div className="relative shrink-0" style={{ width: size, height: size }} role="img" aria-label={label}>
      <svg width={size} height={size} className="-rotate-90">
        <circle cx={size / 2} cy={size / 2} r={r} fill="none" stroke="var(--track)" strokeWidth={w} />
        {p > 0 && (
          <circle
            cx={size / 2}
            cy={size / 2}
            r={r}
            fill="none"
            stroke={stroke[tone]}
            strokeWidth={w}
            strokeLinecap="round"
            strokeDasharray={`${len * p} ${len}`}
            className="transition-[stroke-dasharray] duration-500"
          />
        )}
      </svg>
      <div className="absolute inset-0 flex flex-col items-center justify-center text-center leading-tight">{children}</div>
    </div>
  )
}
