import { useEffect, useRef, useState } from 'react'
import { cn } from '@/components/ui'
import { useI18n } from '@/i18n'
import { go, useTab } from '@/lib/nav'
import { pillarOf, titleOf } from '@/modules/registry'
import type { Brand } from '@/types/ipc'

/** Sub-tabs of the current pillar. Scrolls sideways when they don't fit. */
export function TabBar({ brand }: { brand: Brand | undefined }) {
  const { t, lang } = useI18n()
  const tab = useTab()
  const { id: pillar, tabs } = pillarOf(tab)
  const bar = useRef<HTMLDivElement>(null)

  const [edge, setEdge] = useState({ left: false, right: false })

  useEffect(() => {
    const el = bar.current
    if (!el) return
    const sync = () => {
      const left = el.scrollLeft > 2
      const right = el.scrollLeft + el.clientWidth < el.scrollWidth - 2
      setEdge((e) => (e.left === left && e.right === right ? e : { left, right }))
    }
    el.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest', inline: 'center' })
    sync()
    const ro = new ResizeObserver(sync)
    ro.observe(el)
    el.addEventListener('scroll', sync, { passive: true })
    return () => {
      ro.disconnect()
      el.removeEventListener('scroll', sync)
    }
  }, [tab, lang])
  // The edges fade to show that there are more tabs.
  const mask = edge.left || edge.right ? `linear-gradient(to right, ${edge.left ? 'transparent, #000 40px' : '#000'}, ${edge.right ? '#000 calc(100% - 40px), transparent' : '#000'})` : undefined

  return (
    <div className="flex h-[60px] shrink-0 items-center gap-4 border-b border-line pr-8 pl-6">
      <div
        ref={bar}
        role="tablist"
        aria-label={titleOf(t, pillar)}
        onWheel={(e) => {
          if (bar.current && e.deltaY) bar.current.scrollLeft += e.deltaY
        }}
        onKeyDown={(e) => {
          const d = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0
          if (!d) return
          const i = tabs.findIndex((x) => x.id === tab)
          const next = tabs[(i + d + tabs.length) % tabs.length]
          if (next) {
            go(next.id)
            bar.current?.querySelector<HTMLElement>(`[data-id="${next.id}"]`)?.focus()
          }
        }}
        style={{ maskImage: mask }}
        className="no-scrollbar flex min-w-0 items-center gap-0.5 overflow-x-auto"
      >
        {tabs.map(({ id }) => {
          const on = id === tab
          return (
            <button
              key={id}
              type="button"
              role="tab"
              data-id={id}
              aria-selected={on}
              tabIndex={on ? 0 : -1}
              onClick={() => go(id)}
              className={cn(
                'h-8 shrink-0 rounded-lg px-3 text-[13.5px] whitespace-nowrap transition-colors duration-100',
                on ? 'bg-pill font-medium text-ink' : 'text-mute hover:bg-pill-hover hover:text-ink',
              )}
            >
              {titleOf(t, id)}
            </button>
          )
        })}
      </div>
      {brand && (
        // The tabs come first: without room for both, the codename falls to a second line, which stays hidden.
        <span
          data-tip={`${brand.display} (${brand.version}, ${brand.channel})`}
          className="num flex h-5 min-w-12 flex-[1_1_3rem] flex-wrap justify-end overflow-hidden text-[13px] leading-5 whitespace-pre text-mute"
        >
          <span>{brand.short}</span>
          <span> — {brand.codename}</span>
        </span>
      )}
    </div>
  )
}
