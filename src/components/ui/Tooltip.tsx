import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { GLOSSARY, type Term as TermKey } from '@/lib/glossary'
import { cn } from './cn'

interface Tip {
  text: string
  rect: DOMRect
}

/**
 * Um único tooltip para o app inteiro. Qualquer elemento com `data-tip` ganha explicação ao passar o
 * mouse ou focar pelo teclado, sem custo por componente.
 */
export function TooltipHost() {
  const [tip, setTip] = useState<Tip | null>(null)
  const box = useRef<HTMLDivElement>(null)
  const [pos, setPos] = useState({ x: 0, y: 0 })

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined
    const find = (t: EventTarget | null) => (t instanceof Element ? t.closest<HTMLElement>('[data-tip]') : null)
    let current: HTMLElement | null = null
    const show = (e: Event) => {
      const el = find(e.target)
      if (el === current) return
      current = el
      clearTimeout(timer)
      if (!el?.dataset.tip) {
        setTip(null)
        return
      }
      timer = setTimeout(
        () => el.isConnected && setTip({ text: el.dataset.tip ?? '', rect: el.getBoundingClientRect() }),
        e.type === 'focusin' ? 0 : 280,
      )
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
      className="animate-fade pointer-events-none fixed z-[90] max-w-72 rounded-lg border border-line-strong bg-raised px-3 py-2 text-[12.5px] leading-snug text-ink shadow-pop"
    >
      {tip.text}
    </div>,
    document.body,
  )
}

/** Sigla ou termo técnico com explicação. */
export function Term({ k, children, className }: { k: TermKey; children?: ReactNode; className?: string }) {
  return (
    <span
      tabIndex={0}
      data-tip={GLOSSARY[k]}
      className={cn('underline decoration-faint decoration-dotted underline-offset-[3px]', className)}
    >
      {children ?? k}
    </span>
  )
}
