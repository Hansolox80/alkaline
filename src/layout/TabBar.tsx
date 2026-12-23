import { useEffect, useRef } from 'react'
import { cn } from '@/components/ui'
import { go, useTab } from '@/lib/nav'
import { pillarOf } from '@/modules/registry'

/** Sub-abas do pilar atual. Rola na horizontal quando não cabem. */
export function TabBar({ version }: { version: string }) {
  const tab = useTab()
  const { tabs, title } = pillarOf(tab)
  const bar = useRef<HTMLDivElement>(null)

  useEffect(() => {
    bar.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest', inline: 'center' })
  }, [tab])

  return (
    <div className="flex h-[60px] shrink-0 items-center gap-4 border-b border-line pr-8 pl-6">
      <div
        ref={bar}
        role="tablist"
        aria-label={title}
        onWheel={(e) => {
          if (bar.current && e.deltaY) bar.current.scrollLeft += e.deltaY
        }}
        onKeyDown={(e) => {
          const d = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0
          if (!d) return
          const i = tabs.findIndex((t) => t.id === tab)
          const next = tabs[(i + d + tabs.length) % tabs.length]
          if (next) {
            go(next.id)
            bar.current?.querySelector<HTMLElement>(`[data-id="${next.id}"]`)?.focus()
          }
        }}
        className="no-scrollbar flex min-w-0 flex-1 items-center gap-1 overflow-x-auto"
      >
        {tabs.map((t) => {
          const on = t.id === tab
          return (
            <button
              key={t.id}
              type="button"
              role="tab"
              data-id={t.id}
              aria-selected={on}
              tabIndex={on ? 0 : -1}
              onClick={() => go(t.id)}
              className={cn(
                'h-8 shrink-0 rounded-lg px-3 text-[13.5px] whitespace-nowrap transition-colors duration-100',
                on ? 'bg-pill font-medium text-ink' : 'text-mute hover:bg-pill-hover hover:text-ink',
              )}
            >
              {t.title}
            </button>
          )
        })}
      </div>
      <span className="num shrink-0 text-[13px] text-mute">v{version}</span>
    </div>
  )
}
