import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { useI18n } from '@/i18n'
import { termName, termText, type Term as TermKey } from '@/lib/glossary'
import { cn } from './cn'

interface Tip {
  text: string
  rect: DOMRect
  /** Where there is no room above, such as in the collapsed sidebar. */
  beside: boolean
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
 * the keyboard, at no cost per component. Text cut off for lack of space shows its full version. With
 * `data-tip-side="right"` it shows up beside the element. It is a popover: only so it stays on top of an open dialog.
 */
export function TooltipHost() {
  const [tip, setTip] = useState<Tip | null>(null)
  const box = useRef<HTMLDivElement>(null)
  const [pos, setPos] = useState({ x: 0, y: 0 })

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined
    const find = (t: EventTarget | null) => (t instanceof Element ? (t.closest<HTMLElement>('[data-tip]') ?? t.closest<HTMLElement>('.truncate')) : null)
    let current: HTMLElement | null = null
    /** A click moves the focus too, and so does a dialog that closes after one. Only with the keyboard the focus asks for words. */
    let clicked = false
    /** Where the mouse was pressed. What comes under it by itself, such as a dialog, is quiet too, until the mouse goes to something else. */
    let at = { x: -1, y: -1 }
    // What it says may change while it's being read, as in a button that turns something on and off.
    const words = new MutationObserver(() => {
      const text = current && said(current)
      setTip((t) => (t && text ? { ...t, text } : null))
    })
    const hide = () => {
      current = null
      clearTimeout(timer)
      words.disconnect()
      setTip(null)
    }
    const show = (e: Event) => {
      if (e.type === 'focusin' && clicked) return
      const el = find(e.target)
      if (el === current) return
      hide()
      current = el
      const still = e instanceof MouseEvent && e.clientX === at.x && e.clientY === at.y
      if (!el || still || !said(el)) return
      const open = () => {
        const text = el.isConnected && said(el)
        if (!text) return
        words.observe(el, { attributeFilter: ['data-tip'] })
        setTip({ text, rect: el.getBoundingClientRect(), beside: el.dataset.tipSide === 'right' })
      }
      timer = setTimeout(open, e.type === 'focusin' ? 0 : 280)
    }
    // From the title bar, the mouse goes straight to another window.
    const leave = (e: MouseEvent) => {
      if (!e.relatedTarget) hide()
    }
    const press = (e: MouseEvent) => {
      hide()
      at = { x: e.clientX, y: e.clientY }
      // Whoever pressed it knows what it does: it stays quiet until the mouse goes somewhere else.
      current = find(e.target)
      clicked = true
    }
    // Alt+Tab takes the person to another program, and the focus comes back alone afterwards.
    const type = (e: KeyboardEvent) => {
      if (!e.altKey && !e.ctrlKey && !e.metaKey) clicked = false
    }
    document.addEventListener('mouseover', show)
    document.addEventListener('mouseout', leave)
    document.addEventListener('focusin', show)
    document.addEventListener('focusout', hide)
    document.addEventListener('mousedown', press)
    document.addEventListener('keydown', type, true)
    document.addEventListener('wheel', hide, { passive: true })
    return () => {
      hide()
      document.removeEventListener('mouseover', show)
      document.removeEventListener('mouseout', leave)
      document.removeEventListener('focusin', show)
      document.removeEventListener('focusout', hide)
      document.removeEventListener('mousedown', press)
      document.removeEventListener('keydown', type, true)
      document.removeEventListener('wheel', hide)
    }
  }, [])

  useLayoutEffect(() => {
    if (!tip || !box.current) return
    onTop(box.current)
    const b = box.current.getBoundingClientRect()
    if (tip.beside) {
      setPos({ x: tip.rect.right + 10, y: tip.rect.top + tip.rect.height / 2 - b.height / 2 })
      return
    }
    const x = Math.min(Math.max(8, tip.rect.left + tip.rect.width / 2 - b.width / 2), innerWidth - b.width - 8)
    const above = tip.rect.top - b.height - 8
    setPos({ x, y: above > 8 ? above : tip.rect.bottom + 8 })
  }, [tip])

  if (!tip) return null
  return createPortal(
    <div
      ref={box}
      popover="manual"
      role="tooltip"
      style={{ left: pos.x, top: pos.y }}
      className="animate-fade pointer-events-none inset-auto w-max max-w-80 overflow-visible rounded-lg border border-line-strong bg-raised px-3 py-2 text-[12.5px] leading-snug wrap-anywhere whitespace-pre-line text-ink shadow-pop"
    >
      {tip.text}
    </div>,
    document.body,
  )
}

/** Puts a popover above everything, also above a dialog that opened after it. */
export function onTop(el: HTMLElement) {
  if (el.matches(':popover-open')) el.hidePopover()
  el.showPopover()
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
