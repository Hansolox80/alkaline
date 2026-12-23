import type { ReactNode } from 'react'
import { cn } from './cn'

interface Props {
  title?: ReactNode
  /** Linha pequena acima do título. */
  eyebrow?: ReactNode
  subtitle?: ReactNode
  action?: ReactNode
  className?: string
  bodyClass?: string
  children?: ReactNode
}

export function Card({ title, eyebrow, subtitle, action, className, bodyClass, children }: Props) {
  return (
    <section className={cn('card-surface flex min-w-0 flex-col p-5', className)}>
      {(title || eyebrow || action) && (
        <header className="mb-4 flex items-start justify-between gap-4">
          <div className="min-w-0">
            {eyebrow && <div className="text-[13px] text-mute">{eyebrow}</div>}
            {title && <h2 className="truncate text-[15px] leading-6 font-semibold">{title}</h2>}
            {subtitle && <p className="text-[13px] text-mute">{subtitle}</p>}
          </div>
          {action && <div className="flex shrink-0 items-center gap-2">{action}</div>}
        </header>
      )}
      <div className={cn('flex min-h-0 flex-1 flex-col', bodyClass)}>{children}</div>
    </section>
  )
}

/** Título de seção dentro de uma página, fora de cartões. */
export function SectionTitle({ children, hint }: { children: ReactNode; hint?: ReactNode }) {
  return (
    <div className="mt-2 flex items-baseline gap-3">
      <h2 className="text-[15px] font-semibold">{children}</h2>
      {hint && <span className="text-[13px] text-mute">{hint}</span>}
    </div>
  )
}
