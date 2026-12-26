import { ChevronDown } from 'lucide-react'
import { useEffect, useId, useRef, type ReactNode } from 'react'
import { intentStore } from '@/lib/nav'
import { persisted, useStore } from '@/lib/store'
import { Inside } from './Card'
import { cn } from './cn'

/** Which folds are open. They stay as the person left them. */
const opened = persisted<Record<string, boolean>>('folds', {})

/** What a screen has besides the main thing, in one card: a row each, closed until someone wants it. */
export function Folds({ children }: { children: ReactNode }) {
  return <div className="card-surface flex min-w-0 flex-col divide-y divide-line-soft">{children}</div>
}

/**
 * `many` keeps the title of each card inside. What is closed isn't even mounted, so it costs nothing. `go(tab, id)` arrives
 * with the fold open.
 */
export function Fold({ id, title, hint, many = false, pinned = false, children }: { id: string; title: ReactNode; hint?: ReactNode; many?: boolean; /** Open whatever the person chose, while a search shows what it found. */ pinned?: boolean; children: ReactNode }) {
  const chosen = useStore(opened)[id] ?? false
  const open = pinned || chosen
  const body = useId()
  const row = useRef<HTMLElement>(null)
  useEffect(() => {
    if (intentStore.get() !== id) return
    intentStore.set(null)
    opened.set((o) => ({ ...o, [id]: true }))
    row.current?.scrollIntoView({ block: 'start' })
  }, [id])
  return (
    <section ref={row} className="min-w-0">
      <button
        type="button"
        aria-expanded={open}
        aria-controls={body}
        disabled={pinned}
        onClick={() => opened.set((o) => ({ ...o, [id]: !open }))}
        className="flex h-12 w-full items-center gap-4 rounded-[inherit] px-5 text-left enabled:hover:bg-pill-hover/50"
      >
        <span className="shrink-0 font-medium">{title}</span>
        <span className="min-w-0 flex-1 truncate text-[13px] text-mute">{hint}</span>
        {!pinned && <ChevronDown size={16} className={cn('shrink-0 text-faint transition-transform', open && 'rotate-180')} aria-hidden />}
      </button>
      {open && (
        <div id={body} className="flex min-w-0 flex-col gap-7 px-5 pt-2 pb-5">
          <Inside value={many ? 'many' : 'one'}>{children}</Inside>
        </div>
      )}
    </section>
  )
}
