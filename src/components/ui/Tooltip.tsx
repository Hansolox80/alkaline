import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { useI18n } from '@/i18n'
import { termName, termText, type Term as TermKey } from '@/lib/glossary'
import { cn } from './cn'

interface Tip {
  text: string
  rect: DOMRect
}

/** A list doesn't tell whether its choice fits: its text is measured, and comes back when it was cut. */
function cutChoice(list: HTMLSelectElement): string | null {
  const text = list.selectedOptions[0]?.label ?? ''
  const { font, paddingLeft, paddingRight } = getComputedStyle(list)
  const pen = document.createElement('canvas').getContext('2d')
  if (!pen) return null
  pen.font = font
  return pen.measureText(text).width > list.clientWidth - parseFloat(paddingLeft) - parseFloat(paddingRight) ? text : null
}

/** What to say about an element: its explanation, or the text that didn't fit. */
function said(el: HTMLElement): string | null {
  if (el.dataset.tip) return el.dataset.tip
  if (el instanceof HTMLSelectElement) return cutChoice(el)
  return el.scrollWidth > el.clientWidth ? el.innerText : null
}

/**
 * A single tooltip for the whole app. Any element with `data-tip` gets an explanation when hovered or focused with
 * the keyboard, at no cost per component. Text cut off for lack of space shows its full version.
 */
export function TooltipHost() {
  const [tip, setTip] = useState<Tip | null>(null)
  const box = useRef<HTMLDivElement>(null)
  const [pos, setPos] = useState({ x: 0, y: 0 })

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined
    const find = (t: EventTarget | null) => (t instanceof Element ? (t.closest<HTMLElement>('[data-tip]') ?? t.closest<HTMLElement>('.truncate')) : null)
    let current: HTMLElement | null = null
    const show = (e: Event) => {
      const el = find(e.target)
      if (el === current) return
      current = el
      clearTimeout(timer)
      const text = el && said(el)
      if (!text) {
        setTip(null)
        return
      }
      timer = setTimeout(() => el.isConnected && setTip({ text, rect: el.getBoundingClientRect() }), e.type === 'focusin' ? 0 : 280)
    }
    const hide = () => {
      current = null
      clearTimeout(timer)
      setTip(null)
    }
    document.addEventListener('mouseover', show)
    document.addEventListener('focusin', show)
    document.addEventListener('focusout', hide)
    document.addEventListener('mousedown', hide)
    document.addEventListener('wheel', hide, { passive: true })
    return () => {
      clearTimeout(timer)
      document.removeEventListener('mouseover', show)
      document.removeEventListener('focusin', show)
      document.removeEventListener('focusout', hide)
      document.removeEventListener('mousedown', hide)
      document.removeEventListener('wheel', hide)
    }
  }, [])

  useLayoutEffect(() => {
    if (!tip || !box.current) return
    const b = box.current.getBoundingClientRect()
    const x = Math.min(Math.max(8, tip.rect.left + tip.rect.width / 2 - b.width / 2), innerWidth - b.width - 8)
    const above = tip.rect.top - b.height - 8
    setPos({ x, y: above > 8 ? above : tip.rect.bottom + 8 })
  }, [tip])

  if (!tip) return null
  return createPortal(
    <div
      ref={box}
      role="tooltip"
      style={{ left: pos.x, top: pos.y }}
      className="animate-fade pointer-events-none fixed z-[90] max-w-80 rounded-lg whitespace-pre-line border border-line-strong bg-raised px-3 py-2 text-[12.5px] leading-snug text-ink shadow-pop"
    >
      {tip.text}
    </div>,
    document.body,
  )
}

/** Acronym or technical term with an explanation. */
export function Term({ k, children, className }: { k: TermKey; children?: ReactNode; className?: string }) {
  useI18n()
  return (
    <span
      tabIndex={0}
      data-tip={termText(k)}
      className={cn('underline decoration-faint decoration-dotted underline-offset-[3px]', className)}
    >
      {children ?? termName(k)}
    </span>
  )
}
