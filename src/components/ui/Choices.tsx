import { Check } from 'lucide-react'
import type { ReactNode } from 'react'
import { Badge } from './Badge'
import { cn } from './cn'

export interface Choice<T extends string> {
  value: T
  title: ReactNode
  hint?: ReactNode
  /** Short label next to the title, such as "Recommended". */
  badge?: string
  /** Drawing above the title. */
  picture?: ReactNode
  /** Language of the texts, when it isn't the one of the screen. */
  lang?: string
}

/** A choice between a few cards. Arrow keys move it, as in any group of radio buttons. */
export function Choices<T extends string>({ options, value, onChange, label }: { options: readonly Choice<T>[]; value: T; onChange: (v: T) => void; label: string }) {
  return (
    <div
      role="radiogroup"
      aria-label={label}
      className="grid grid-cols-2 gap-3"
      onKeyDown={(e) => {
        const d = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key]
        if (!d) return
        e.preventDefault()
        const i = (options.findIndex((o) => o.value === value) + d + options.length) % options.length
        onChange(options[i]!.value)
        e.currentTarget.querySelectorAll<HTMLElement>('[role="radio"]')[i]?.focus()
      }}
    >
      {options.map((o) => {
        const on = o.value === value
        return (
          <button
            key={o.value}
            type="button"
            role="radio"
            aria-checked={on}
            lang={o.lang}
            tabIndex={on ? 0 : -1}
            onClick={() => onChange(o.value)}
            className={cn(
              'flex min-w-0 flex-col gap-3 rounded-xl border p-4 text-left transition-colors duration-150',
              on ? 'border-fill bg-pill-hover/50' : 'border-line hover:border-line-strong',
            )}
          >
            {o.picture}
            <span className={cn('flex w-full gap-3', o.hint ? 'items-start' : 'items-center')}>
              <span
                className={cn(
                  'flex size-[18px] shrink-0 items-center justify-center rounded-full border transition-colors duration-150',
                  Boolean(o.hint) && 'mt-0.5',
                  on ? 'border-transparent bg-fill-2 text-canvas' : 'border-line-strong bg-track text-transparent',
                )}
              >
                <Check size={12} strokeWidth={3} aria-hidden />
              </span>
              <span className="min-w-0 flex-1">
                <span className="flex items-center justify-between gap-2 text-[14px] leading-[22px] font-medium">
                  {o.title}
                  {o.badge && <Badge>{o.badge}</Badge>}
                </span>
                {o.hint && <span className="mt-0.5 block text-[13px] leading-[18px] text-mute">{o.hint}</span>}
              </span>
            </span>
          </button>
        )
      })}
    </div>
  )
}
