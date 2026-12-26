import { CircleAlert, CircleCheck, CircleHelp, Info, TriangleAlert, type LucideIcon } from 'lucide-react'
import type { ReactNode } from 'react'
import { useI18n, type PlainKey } from '@/i18n'
import type { Severity } from '@/types/ipc'
import { cn } from './cn'

export type BadgeTone = 'ok' | 'warn' | 'crit' | 'neutral'

const tones: Record<BadgeTone, string> = {
  ok: 'text-ink border-line bg-pill-hover',
  warn: 'text-warn border-line bg-pill-hover',
  crit: 'text-crit border-line bg-pill-hover',
  neutral: 'text-mute border-line bg-pill-hover',
}

export function Badge({ tone = 'neutral', icon: Icon, children, tip }: { tone?: BadgeTone; icon?: LucideIcon; children: ReactNode; tip?: string }) {
  return (
    <span
      data-tip={tip}
      className={cn(
        // Taller than a line of text, but it doesn't push the lines around it away.
        '-my-0.5 inline-flex h-6 shrink-0 items-center gap-1.5 rounded-full border px-2.5 text-[12px] font-medium whitespace-nowrap',
        tones[tone],
      )}
    >
      {Icon && <Icon size={13} strokeWidth={2} aria-hidden />}
      {children}
    </span>
  )
}

const sev: Record<Severity, { icon: LucideIcon; cls: string; label: PlainKey }> = {
  critical: { icon: CircleAlert, cls: 'text-crit', label: 'state.critical' },
  warn: { icon: TriangleAlert, cls: 'text-warn', label: 'state.warn' },
  info: { icon: Info, cls: 'text-fill-2', label: 'state.info' },
  unknown: { icon: CircleHelp, cls: 'text-faint', label: 'state.unknown' },
  ok: { icon: CircleCheck, cls: 'text-ok-2', label: 'state.ok' },
}

export function SeverityIcon({ severity, size = 16 }: { severity: Severity; size?: number }) {
  const { t } = useI18n()
  const { icon: Icon, cls, label } = sev[severity]
  return <Icon size={size} strokeWidth={1.9} className={cn('shrink-0', cls)} aria-label={t(label)} />
}
