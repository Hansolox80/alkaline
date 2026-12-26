import { useEffect, useRef, useState, type KeyboardEvent, type MouseEvent, type PointerEvent } from 'react'
import { cn } from '@/components/ui'
import { useI18n } from '@/i18n'
import { num, temp } from '@/lib/format'
import { degrees } from '@/lib/units'
import { addPoint, movePoint, percentAt, removePoint, T_MAX, T_MIN, type Point } from './curve'

const PAD = { left: 40, right: 16, top: 14, bottom: 26 }
/** With more room in the card, the chart grows with it. */
const MIN_HEIGHT = 300
const T_TICKS = [20, 30, 40, 50, 60, 70, 80, 90, 100]
const P_TICKS = [0, 25, 50, 75, 100]

export interface Live {
  /** Temperature read and the one in effect after the hysteresis. */
  temp: number | null
  held: number | null
  percent: number | null
}

/** Curve editor: drag the points, use the arrow keys or double-click to add one. */
export function CurveEditor({
  points,
  selected,
  onSelect,
  onChange,
  onEnd,
  live,
  hysteresis,
}: {
  points: Point[]
  selected: number
  onSelect: (i: number) => void
  /** On every movement. */
  onChange: (p: Point[]) => void
  /** When the point is released. */
  onEnd: (p: Point[]) => void
  live: Live | null
  hysteresis: number
}) {
  const { t } = useI18n()
  const svg = useRef<SVGSVGElement>(null)
  const dots = useRef<(SVGGElement | null)[]>([])
  const [{ width, height }, setSize] = useState({ width: 0, height: MIN_HEIGHT })
  const [drag, setDrag] = useState<number | null>(null)

  useEffect(() => {
    const el = svg.current
    if (!el) return
    const ro = new ResizeObserver(([e]) => e && setSize({ width: Math.floor(e.contentRect.width), height: Math.floor(e.contentRect.height) }))
    ro.observe(el)
    return () => ro.disconnect()
  }, [])

  const w = Math.max(1, width - PAD.left - PAD.right)
  const h = height - PAD.top - PAD.bottom
  const x = (t: number) => PAD.left + ((Math.min(T_MAX, Math.max(T_MIN, t)) - T_MIN) / (T_MAX - T_MIN)) * w
  const y = (p: number) => PAD.top + (1 - p / 100) * h
  const at = (e: { clientX: number; clientY: number }): Point => {
    const r = svg.current!.getBoundingClientRect()
    return [T_MIN + ((e.clientX - r.left - PAD.left) / w) * (T_MAX - T_MIN), (1 - (e.clientY - r.top - PAD.top) / h) * 100]
  }

  const path = [`M${PAD.left},${y(points[0]![1])}`, ...points.map(([t, p]) => `L${x(t)},${y(p)}`), `L${PAD.left + w},${y(points.at(-1)![1])}`].join('')

  const move = (e: PointerEvent, i: number) => {
    if (drag !== i) return
    const [t, p] = at(e)
    onChange(movePoint(points, i, t, p))
  }
  const release = (i: number) => {
    if (drag !== i) return
    setDrag(null)
    onEnd(points)
  }
  const key = (e: KeyboardEvent, i: number) => {
    const [t, p] = points[i]!
    const by = e.shiftKey ? 5 : 1
    const keys: Record<string, () => Point[]> = {
      ArrowLeft: () => movePoint(points, i, t - by, p),
      ArrowRight: () => movePoint(points, i, t + by, p),
      ArrowUp: () => movePoint(points, i, t, p + by),
      ArrowDown: () => movePoint(points, i, t, p - by),
      Delete: () => removePoint(points, i),
    }
    const next = keys[e.key]?.()
    if (!next) return
    e.preventDefault()
    if (next.length < points.length) {
      const near = Math.min(i, next.length - 1)
      onSelect(near)
      dots.current[near]?.focus()
    }
    onEnd(next)
  }
  const add = (e: MouseEvent) => {
    const r = addPoint(points, at(e))
    if (!r) return
    onSelect(r.index)
    onEnd(r.points)
  }

  const shown = drag ?? selected
  const tip = points[shown]
  const held = live?.held ?? live?.temp ?? null
  return (
    <svg ref={svg} style={{ minHeight: MIN_HEIGHT }} className="block max-h-[460px] w-full flex-1 touch-none" onDoubleClick={add}>
      {width > 0 && (
        <>
          {P_TICKS.map((p) => (
            <g key={p}>
              <line x1={PAD.left} x2={PAD.left + w} y1={y(p)} y2={y(p)} className="stroke-line-soft" />
              <text x={PAD.left - 8} y={y(p) + 4} textAnchor="end" className="num fill-mute text-[11px]">
                {p}%
              </text>
            </g>
          ))}
          {T_TICKS.map((c) => (
            <text key={c} x={x(c)} y={height - 7} textAnchor="middle" className="num fill-mute text-[11px]">
              {num(degrees(c))}°
            </text>
          ))}
          {held !== null && (
            <>
              {/* While the temperature stays in this range, the speed doesn't change. */}
              <rect x={x(held - hysteresis)} width={Math.max(0, x(held) - x(held - hysteresis))} y={PAD.top} height={h} className="fill-fill/10" />
              <line x1={x(held)} x2={x(held)} y1={PAD.top} y2={PAD.top + h} strokeDasharray="3 4" className="stroke-fill" />
            </>
          )}
          <path d={`${path}V${y(0)}H${PAD.left}Z`} className="fill-fill/12" />
          <path d={path} fill="none" strokeWidth={2} strokeLinejoin="round" className="stroke-fill-2" />
          {held !== null && <circle cx={x(held)} cy={y(live?.percent ?? percentAt(points, held))} r={4.5} strokeWidth={2} className="fill-canvas stroke-ink" />}
          {points.map(([c, p], i) => (
            <g
              key={i}
              ref={(el) => {
                dots.current[i] = el
              }}
              role="slider"
              tabIndex={0}
              aria-label={t('fans.pointOf', { n: i + 1, total: points.length })}
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={p}
              aria-valuetext={`${temp(c)}, ${p}%`}
              className="group cursor-grab outline-none active:cursor-grabbing"
              onFocus={() => onSelect(i)}
              onKeyDown={(e) => key(e, i)}
              onDoubleClick={(e) => e.stopPropagation()}
              onPointerDown={(e) => {
                e.currentTarget.setPointerCapture(e.pointerId)
                onSelect(i)
                setDrag(i)
              }}
              onPointerMove={(e) => move(e, i)}
              onPointerUp={() => release(i)}
              onPointerCancel={() => release(i)}
            >
              <circle cx={x(c)} cy={y(p)} r={16} className="fill-transparent" />
              <circle cx={x(c)} cy={y(p)} r={11} className="fill-transparent stroke-transparent group-focus-visible:stroke-fill" strokeWidth={2} />
              <circle cx={x(c)} cy={y(p)} r={6} strokeWidth={2} className={cn('stroke-ink', shown === i ? 'fill-ink' : 'fill-canvas group-hover:fill-fill-2')} />
            </g>
          ))}
          {drag !== null && tip && (
            <g pointerEvents="none" transform={`translate(${Math.min(PAD.left + w - 84, Math.max(PAD.left, x(tip[0]) - 42))} ${y(tip[1]) < 60 ? y(tip[1]) + 18 : y(tip[1]) - 42})`}>
              <rect width={84} height={26} rx={7} className="fill-raised stroke-line-strong" />
              <text x={42} y={17} textAnchor="middle" className="num fill-ink text-[12px] font-medium">
                {num(degrees(tip[0]))}° → {num(tip[1])}%
              </text>
            </g>
          )}
        </>
      )}
    </svg>
  )
}
