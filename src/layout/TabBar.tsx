import { ChevronDown } from 'lucide-react'
import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from 'react'
import { cn } from '@/components/ui'
import { useI18n } from '@/i18n'
import { fitting } from '@/lib/fit'
import { go, useTab } from '@/lib/nav'
import { pillarOf, titleOf, type TabId } from '@/modules/registry'
import type { Brand } from '@/types/ipc'

const GAP = 2
/** Between the tabs and the version. */
const SPACE = 16

const look = (on: boolean) =>
  cn('h-8 shrink-0 rounded-lg px-3 text-[13.5px] whitespace-nowrap transition-colors duration-100', on ? 'bg-pill font-medium text-ink' : 'text-mute hover:bg-pill-hover hover:text-ink')

/** Sub-tabs of the current pillar. The ones that don't fit in the window go to a menu at the end. */
export function TabBar({ brand }: { brand: Brand | undefined }) {
  const { t, lang } = useI18n()
  const tab = useTab()
  const { id: pillar, tabs } = pillarOf(tab)
  const bar = useRef<HTMLDivElement>(null)
  const more = useRef<HTMLButtonElement>(null)
  const version = useRef<HTMLSpanElement>(null)
  const follow = useRef(false)
  const chosen = tabs.findIndex((x) => x.id === tab)
  const [shown, setShown] = useState<readonly number[]>(() => tabs.map((_, i) => i))

  useLayoutEffect(() => {
    const row = bar.current?.parentElement
    if (!row || !bar.current || !more.current || !version.current) return
    const { current: el } = bar
    const { current: button } = more
    const { current: short } = version
    const sync = () => {
      // From the edge of the window: what doesn't fit yet pushes the version out of it.
      const end = row.getBoundingClientRect().right - parseFloat(getComputedStyle(row).paddingRight) - short.offsetWidth - SPACE
      const widths = [...el.children].map((x) => x.getBoundingClientRect().width)
      const next = fitting(widths, chosen, end - el.getBoundingClientRect().left, GAP, button.offsetWidth)
      setShown((now) => (now.length === next.length && now.every((x, i) => x === next[i]) ? now : next))
    }
    sync()
    // The window, the sidebar, the language and the font that finishes loading change the widths.
    const ro = new ResizeObserver(sync)
    for (const x of [row, short, button, ...el.children]) ro.observe(x)
    return () => ro.disconnect()
  }, [chosen, pillar, lang, brand])

  // After an arrow key the focus goes along, once the tab is in sight.
  useEffect(() => {
    if (!follow.current) return
    follow.current = false
    bar.current?.querySelector<HTMLElement>('[aria-selected="true"]')?.focus()
  }, [tab, shown])

  const hidden = tabs.filter((_, i) => !shown.includes(i))
  return (
    <div className="relative flex h-[60px] shrink-0 items-center border-b border-line pr-8 pl-6">
      <div
        ref={bar}
        role="tablist"
        aria-label={titleOf(t, pillar)}
        onKeyDown={(e) => {
          const d = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0
          const next = d && tabs[(chosen + d + tabs.length) % tabs.length]
          if (!next) return
          follow.current = true
          go(next.id)
        }}
        style={{ gap: GAP }}
        className="relative flex shrink-0 items-center"
      >
        {tabs.map(({ id }, i) => {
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
              // Out of sight, but still measured: it comes back as soon as there is room.
              className={cn(look(on), !shown.includes(i) && 'invisible absolute left-0')}
            >
              {titleOf(t, id)}
            </button>
          )
        })}
      </div>
      <More button={more} tabs={hidden.map((x) => x.id)} />
      <span
        data-tip={brand && `${brand.display} (${brand.version}, ${brand.channel})`}
        // The tabs come first: without room for both, the codename falls to a second line, which stays hidden.
        className="num ml-4 flex h-5 min-w-0 flex-1 flex-wrap justify-end overflow-hidden text-[13px] leading-5 whitespace-pre text-mute"
      >
        <span ref={version}>{brand?.short}</span>
        {brand && <span> — {brand.codename}</span>}
      </span>
    </div>
  )
}

/** The tabs without room in the bar. Without any, the button keeps only its width, for the bar to know it. */
function More({ button, tabs }: { button: RefObject<HTMLButtonElement | null>; tabs: TabId[] }) {
  const { t } = useI18n()
  const [open, setOpen] = useState(false)
  const list = useRef<HTMLDivElement>(null)
  const none = tabs.length === 0
  if (none && open) setOpen(false)

  useEffect(() => {
    if (!open) return
    list.current?.querySelector('button')?.focus()
    const away = (e: PointerEvent) => {
      const at = e.target as Node
      if (!list.current?.contains(at) && !button.current?.contains(at)) setOpen(false)
    }
    document.addEventListener('pointerdown', away)
    return () => document.removeEventListener('pointerdown', away)
  }, [open, button])

  return (
    <div className={cn('shrink-0', none ? 'invisible absolute left-0' : 'relative')} style={{ marginLeft: GAP }}>
      <button
        ref={button}
        type="button"
        aria-haspopup="menu"
        aria-expanded={open}
        tabIndex={none ? -1 : 0}
        onClick={() => setOpen((o) => !o)}
        className={cn(look(false), 'inline-flex items-center gap-1.5')}
      >
        {t('nav.more')}
        <ChevronDown size={14} className={cn('transition-transform', open && 'rotate-180')} aria-hidden />
      </button>
      {open && (
        <div
          ref={list}
          role="menu"
          onKeyDown={(e) => {
            const d = e.key === 'ArrowDown' ? 1 : e.key === 'ArrowUp' ? -1 : 0
            if (e.key === 'Escape' || e.key === 'Tab') {
              setOpen(false)
              button.current?.focus()
            }
            if (!d) return
            e.preventDefault()
            const items = [...e.currentTarget.children] as HTMLElement[]
            items[(items.indexOf(document.activeElement as HTMLElement) + d + items.length) % items.length]?.focus()
          }}
          className="animate-fade absolute top-full left-0 z-40 mt-1.5 flex min-w-44 flex-col rounded-xl border border-line-strong bg-raised p-1.5 shadow-pop"
        >
          {tabs.map((id) => (
            <button
              key={id}
              type="button"
              role="menuitem"
              onClick={() => {
                setOpen(false)
                go(id)
              }}
              className="flex h-8 shrink-0 items-center rounded-lg px-3 text-left text-[13.5px] whitespace-nowrap text-mute hover:bg-pill-hover hover:text-ink"
            >
              {titleOf(t, id)}
            </button>
          ))}
        </div>
      )}
    </div>
  )
}
