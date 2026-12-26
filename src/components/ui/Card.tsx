import { Info } from 'lucide-react'
import { createContext, useContext, type ReactNode } from 'react'
import { cn } from './cn'

interface Props {
  title?: ReactNode
  /** Small line above the title. */
  eyebrow?: ReactNode
  subtitle?: ReactNode
  /** Explanation that would only take room on the screen: it stays in the tooltip of an icon beside the title. */
  info?: string | undefined
  action?: ReactNode
  className?: string
  bodyClass?: string
  children?: ReactNode
}

/** Set by `Fold`: its cards lose the surface and, when there is only one, the title that the fold already has. */
export const Inside = createContext<'one' | 'many' | null>(null)

export function Card({ title, eyebrow, subtitle, info, action, className, bodyClass, children }: Props) {
  const inside = useContext(Inside)
  if (inside) {
    const about = subtitle ?? info
    return (
      <Inside value={null}>
        <section className={cn('flex min-w-0 flex-col', className)}>
          {((title && inside === 'many') || about || action) && (
            <header className="mb-3 flex items-baseline justify-between gap-4">
              <div className="min-w-0">
                {title && inside === 'many' && <h3 className="-m-1 truncate p-1 font-medium">{title}</h3>}
                {about && <p className="max-w-3xl text-[13px] text-mute">{about}</p>}
              </div>
              {/* An empty text of the same size sets the baseline: whatever is in here, its center is the one of the first line. */}
              {action && <div className="flush-end flex shrink-0 items-center gap-2 text-[13px] before:leading-5 before:content-['\200b']">{action}</div>}
            </header>
          )}
          {children}
        </section>
      </Inside>
    )
  }
  return (
    <section className={cn('card-surface flex min-w-0 flex-col p-5', className)}>
      {(title || eyebrow || action) && (
        // Without room for a few words of the title, what is on its right goes to a line of its own.
        <header className={cn('mb-4 flex flex-wrap justify-between gap-x-4 gap-y-3.5', eyebrow || subtitle ? 'items-start' : 'items-center')}>
          <div className="min-w-0 grow basis-24">
            {eyebrow && <div className="text-[13px] leading-5 text-mute">{eyebrow}</div>}
            {title && (
              <div className="flex items-center gap-2">
                {/* The edge that cuts a long title leaves room for the ring of the focus, which a button or a term in it has. */}
                <h2 className="-m-1 truncate p-1 text-[15px] leading-6 font-semibold">{title}</h2>
                {info && (
                  <span tabIndex={0} role="note" aria-label={info} data-tip={info} className="shrink-0 text-faint hover:text-mute">
                    <Info size={14} aria-hidden />
                  </span>
                )}
              </div>
            )}
            {subtitle && <p className="text-[13px] text-mute">{subtitle}</p>}
          </div>
          {/* On the center of the first line, without making it taller: the titles of cards side by side stay on the same line. */}
          {action && <div className={cn('flush-end flex shrink-0 items-center gap-2', eyebrow ? 'h-5' : 'h-6')}>{action}</div>}
        </header>
      )}
      <div className={cn('flex min-h-0 flex-1 flex-col', bodyClass)}>{children}</div>
    </section>
  )
}

/** Section title inside a page, outside of cards. */
export function SectionTitle({ children, hint }: { children: ReactNode; hint?: ReactNode }) {
  return (
    <div className="mt-2 flex items-baseline gap-3">
      <h2 className="text-[15px] font-semibold">{children}</h2>
      {hint && <span className="text-[13px] text-mute">{hint}</span>}
    </div>
  )
}
