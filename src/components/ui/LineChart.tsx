import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { t, useI18n } from '@/i18n'
import { hourMinute, num, time as clockText } from '@/lib/format'
import { useStore } from '@/lib/store'
import { degrees, tempUnit, unitsStore } from '@/lib/units'
import { token, useTheme } from '@/lib/theme'
import { useCalm } from '@/lib/window'
import { crisp, decimate, labelLeft, monotoneTangents, nearest, niceRange, segments, spaced, stepDigits, timeStep, usualGap } from './chart-math'
import { Canvas } from './Canvas'
import { cn } from './cn'

export interface ChartSeries {
  id: string
  label: string
  values: (number | null)[]
  /** Color token without the dashes. By default it follows the order of the series. */
  color?: string
  /** Translucent fill below the line. */
  area?: boolean
  dash?: number[]
}

/** Dashed line across the chart. The `Legend` carries its name, where no curve crosses it. */
export interface ChartRef {
  value: number
  label: string
  /** Color token of the series that it belongs to. */
  color?: string
}

interface Props {
  times: number[]
  series: ChartSeries[]
  /** Description for screen readers. */
  label: string
  /** Height in px, or "fill" to take up the space left in the card. */
  height?: number | 'fill'
  /** Fixed limits of the Y axis. Without them, the range follows the data. */
  min?: number
  max?: number
  /** The top of the axis is never below this, or else the noise of an idle PC would look like peaks. */
  atLeast?: number
  unit?: string
  digits?: number
  /** Fixed time window in ms; the chart scrolls from right to left. */
  windowMs?: number
  yAxis?: boolean
  xAxis?: 'ago' | 'clock' | 'elapsed' | false
  /** Name of each point, when the horizontal axis isn't time. */
  names?: string[]
  refs?: ChartRef[]
  /** Marked moments. Without a tone it is only a divider, with its name written on the chart; with a tone, the name appears on hover. */
  marks?: { t: number; label: string; tone?: 'warn' | 'crit' }[]
  /** Gap without data that breaks the line. By default it follows the pace of the readings. */
  maxGap?: number
  /** Text shown while there is no data. */
  empty?: string
  className?: string
}

const MIN_WINDOW = 60_000
const DEFAULT_COLORS = ['series-1', 'series-2', 'series-3', 'series-4']
// With no hue to tell them apart, from the third series on the stroke changes too.
const DEFAULT_DASH: (number[] | undefined)[] = [undefined, undefined, [6, 4], [2, 4]]

const REF_DASH = [6, 4]

function alpha(color: string, a: number): string {
  const m = /^#([0-9a-f]{6})$/i.exec(color)
  if (!m) return color
  const n = parseInt(m[1]!, 16)
  return `rgba(${n >> 16}, ${(n >> 8) & 255}, ${n & 255}, ${a})`
}

export const seriesColor = (s: ChartSeries, i: number) => s.color ?? DEFAULT_COLORS[i % DEFAULT_COLORS.length]!

interface Geometry {
  left: number
  right: number
  top: number
  bottom: number
  t0: number
  t1: number
  min: number
  max: number
}

/** Every chart receives temperatures in °C. With the app in °F, the values and the limits are converted here. */
function useChosenUnit(p: Props): Pick<Props, 'series' | 'refs' | 'min' | 'max'> & { unit: string } {
  const { series, refs, min, max, unit = '' } = p
  const far = useStore(unitsStore).temp === 'f' && unit === '°C'
  return {
    series: useMemo(() => (far ? series.map((s) => ({ ...s, values: s.values.map((v) => (v === null ? null : degrees(v))) })) : series), [series, far]),
    refs: useMemo(() => (far ? refs?.map((r) => ({ ...r, value: degrees(r.value) })) : refs), [refs, far]),
    min: far && min !== undefined ? degrees(min) : min,
    max: far && max !== undefined ? degrees(max) : max,
    unit: far ? tempUnit() : unit,
  }
}

export function LineChart(newest: Props) {
  const props = useCalm(newest)
  const { times, label, height: wanted = 200, digits = 0, atLeast, windowMs, yAxis = true, xAxis = 'ago', names, marks, maxGap = usualGap(times), empty, className } = props
  const { series, refs, min, max, unit } = useChosenUnit(props)
  const { t, lang } = useI18n()
  const canvas = useRef<HTMLCanvasElement>(null)
  const tip = useRef<HTMLDivElement>(null)
  const geo = useRef<Geometry | null>(null)
  /** Pixels of the screen that the canvas takes. With the scale at 125%, a rounded CSS size is one off, and the browser would stretch the picture. */
  const [pixels, setPixels] = useState({ across: 0, down: 0 })
  const scale = window.devicePixelRatio || 1
  const [width, height] = [pixels.across / scale, pixels.down / scale]
  const [hover, setHover] = useState<number | null>(null)
  const theme = useTheme()
  const tipId = useId()

  useEffect(() => {
    const el = canvas.current
    if (!el) return
    const ro = new ResizeObserver(([e]) => {
      const box = e?.devicePixelContentBoxSize[0]
      if (box) setPixels((was) => (was.across === box.inlineSize && was.down === box.blockSize ? was : { across: box.inlineSize, down: box.blockSize }))
    })
    ro.observe(el, { box: 'device-pixel-content-box' })
    return () => ro.disconnect()
  }, [])

  const range = useMemo(() => {
    let lo = Infinity
    let hi = -Infinity
    const from = windowMs && times.length ? times.at(-1)! - windowMs : -Infinity
    for (const s of series) {
      s.values.forEach((v, i) => {
        if (v === null || !Number.isFinite(v) || (times[i] ?? 0) < from) return
        if (v < lo) lo = v
        if (v > hi) hi = v
      })
    }
    for (const r of refs ?? []) hi = Math.max(hi, r.value)
    if (atLeast !== undefined) hi = Math.max(hi, atLeast)
    const nice = niceRange(min ?? lo, max ?? hi, 4)
    return { min: min ?? nice.min, max: max ?? nice.max, step: nice.step, empty: lo === Infinity }
  }, [times, series, min, max, atLeast, windowMs, refs])

  useEffect(() => {
    const c = canvas.current
    const g = c?.getContext('2d')
    if (!c || !g || width < 10) return
    // A new size is a new surface, even when it's the same size again.
    if (c.width !== pixels.across || c.height !== pixels.down) {
      c.width = pixels.across
      c.height = pixels.down
    }
    g.save()
    g.setTransform(scale, 0, 0, scale, 0, 0)
    g.clearRect(0, 0, width, height)
    g.font = '11px Inter, "Segoe UI", sans-serif'
    const { min: y0, max: y1, step } = range
    const bottom = height - (xAxis ? 22 : 3)
    const top = 8
    const all: number[] = []
    for (let v = y0; v <= y1 + step / 1000; v += step) all.push(v)
    const ticks = spaced(all, bottom - top)
    const texts = ticks.map((t) => num(t, stepDigits(step)) + (unit === '%' ? '%' : unit.startsWith('°') ? '°' : ''))
    const labels = yAxis && !range.empty
    const left = labels ? Math.max(...texts.map((t) => g.measureText(t).width)) + 12 : 0
    const right = width - 5
    const t1 = times.at(-1) ?? 0
    // While there is little data, the window follows it: a curve squeezed into a corner says nothing.
    const t0 = windowMs ? t1 - Math.min(windowMs, Math.max(MIN_WINDOW, t1 - (times[0] ?? t1))) : (times[0] ?? 0)
    geo.current = { left, right, top, bottom, t0, t1, min: y0, max: y1 }
    const X = (t: number) => left + ((t - t0) / (t1 - t0 || 1)) * (right - left)
    const Y = (v: number) => bottom - ((v - y0) / (y1 - y0 || 1)) * (bottom - top)
    // Outline in the color of the card: the text stays readable over the curve.
    const outlined = (text: string, x: number, y: number) => {
      g.textBaseline = 'alphabetic'
      g.textAlign = 'left'
      g.strokeStyle = token('card-bottom')
      g.lineWidth = 4
      g.lineJoin = 'round'
      g.strokeText(text, x, y)
      g.fillStyle = token('mute')
      g.fillText(text, x, y)
    }

    g.strokeStyle = token('line')
    g.fillStyle = token('mute')
    g.textBaseline = 'middle'
    g.textAlign = 'right'
    g.setLineDash([4, 5])
    ticks.forEach((t, i) => {
      const { at: y, width } = crisp(Y(t), 1, scale)
      g.lineWidth = width
      g.beginPath()
      g.moveTo(left, y)
      g.lineTo(right, y)
      g.stroke()
      if (labels) g.fillText(texts[i]!, left - 8, y)
    })
    g.setLineDash([])

    const below = (text: string, t: number) => {
      const half = g.measureText(text).width / 2
      g.textAlign = 'center'
      g.fillText(text, Math.min(right - half, Math.max(left + half, X(t))), height - 5)
    }
    g.textBaseline = 'alphabetic'
    if (names) names.forEach((text, i) => below(text, times[i]!))
    else if (xAxis && t1 > t0) {
      const step = timeStep(t1 - t0, Math.max(2, Math.min(6, Math.floor((right - left) / 110))))
      // "How long ago" counts from the end; the other axes count from the start or from the full hour.
      const list: number[] = []
      if (xAxis === 'ago') for (let t = t1; t >= t0 - 1; t -= step) list.push(t)
      else for (let t = xAxis === 'elapsed' ? t0 : Math.ceil(t0 / step) * step; t <= t1 + 1; t += step) list.push(t)
      for (const t of list) below(xLabel(xAxis, t, t0, t1), t)
    }

    g.save()
    g.beginPath()
    g.rect(left, 0, right - left + 5, bottom + 2)
    g.clip()
    g.lineJoin = 'round'
    g.lineCap = 'round'
    series.forEach((s, si) => {
      const color = token(seriesColor(s, si))
      const d = decimate(times, s.values, Math.max(200, (right - left) * 1.5))
      for (const seg of segments(d.t, d.v, maxGap)) {
        const xs = seg.x.map(X)
        const ys = seg.y.map(Y)
        if (xs.at(-1)! < left) continue
        if (xs.length === 1) {
          g.fillStyle = color
          g.beginPath()
          g.arc(xs[0]!, ys[0]!, 1.5, 0, Math.PI * 2)
          g.fill()
          continue
        }
        const m = monotoneTangents(xs, ys)
        const path = new Path2D()
        path.moveTo(xs[0]!, ys[0]!)
        for (let i = 0; i < xs.length - 1; i++) {
          const h = (xs[i + 1]! - xs[i]!) / 3
          path.bezierCurveTo(xs[i]! + h, ys[i]! + m[i]! * h, xs[i + 1]! - h, ys[i + 1]! - m[i + 1]! * h, xs[i + 1]!, ys[i + 1]!)
        }
        if (s.area) {
          const fill = new Path2D(path)
          fill.lineTo(xs.at(-1)!, bottom)
          fill.lineTo(xs[0]!, bottom)
          fill.closePath()
          const grad = g.createLinearGradient(0, Math.min(...ys), 0, bottom)
          grad.addColorStop(0, alpha(color, 0.2))
          grad.addColorStop(1, alpha(color, 0.01))
          g.fillStyle = grad
          g.fill(fill)
        }
        g.strokeStyle = color
        g.lineWidth = 2
        g.setLineDash(s.dash ?? DEFAULT_DASH[si] ?? [])
        g.stroke(path)
        g.setLineDash([])
        // With few points, each one is a measurement of its own.
        if (names) {
          g.fillStyle = color
          xs.forEach((x, i) => {
            g.beginPath()
            g.arc(x, ys[i]!, 3, 0, Math.PI * 2)
            g.fill()
          })
        }
      }
    })

    for (const mk of marks ?? []) {
      const x = X(mk.t)
      if (x < left || x > right) continue
      g.strokeStyle = token(mk.tone ?? 'line-strong')
      g.lineWidth = 1.5
      g.beginPath()
      g.moveTo(x, top)
      g.lineTo(x, bottom)
      g.stroke()
      if (!mk.tone) outlined(mk.label, x + 6, top + 9)
    }
    g.restore()

    for (const r of refs ?? []) {
      const y = Math.round(Y(r.value)) + 0.5
      g.strokeStyle = token(r.color ?? 'mute')
      g.lineWidth = 1.5
      g.setLineDash(REF_DASH)
      g.beginPath()
      g.moveTo(left, y)
      g.lineTo(right, y)
      g.stroke()
      g.setLineDash([])
    }

    if (hover !== null && times[hover] !== undefined) {
      const x = X(times[hover]!)
      const line = crisp(x, 1, scale)
      g.strokeStyle = token('line-strong')
      g.lineWidth = line.width
      g.beginPath()
      g.moveTo(line.at, top)
      g.lineTo(line.at, bottom)
      g.stroke()
      series.forEach((s, si) => {
        const v = s.values[hover]
        if (v === null || v === undefined) return
        g.beginPath()
        g.arc(x, Y(v), 4, 0, Math.PI * 2)
        g.fillStyle = token(seriesColor(s, si))
        g.strokeStyle = token('card-bottom')
        g.lineWidth = 2
        g.fill()
        g.stroke()
      })
    }
    g.restore()
  }, [times, series, pixels, scale, width, height, range, unit, windowMs, yAxis, xAxis, names, refs, marks, maxGap, hover, theme, lang])

  const pick = (clientX: number) => {
    const r = geo.current
    const box = canvas.current?.getBoundingClientRect()
    if (!r || !box || !times.length || range.empty) return
    const p = (clientX - box.left - r.left) / (r.right - r.left)
    if (p < -0.02 || p > 1.02) return setHover(null)
    setHover(nearest(times, r.t0 + Math.min(1, Math.max(0, p)) * (r.t1 - r.t0)))
  }

  const g = geo.current
  const at = hover !== null ? times[hover] : undefined
  const tipX = g && at !== undefined ? g.left + ((at - g.t0) / (g.t1 - g.t0 || 1)) * (g.right - g.left) : 0
  // Only now, still before it is painted, the label has a width.
  useLayoutEffect(() => {
    if (tip.current) tip.current.style.left = `${labelLeft(tipX, tip.current.offsetWidth, width)}px`
  })
  // Near a marked moment, the legend says what it is.
  const near = g && at !== undefined ? (marks ?? []).filter((m) => m.tone && Math.abs(m.t - at) * (g.right - g.left) <= 8 * (g.t1 - g.t0 || 1)) : []
  const last = series
    .map((s) => {
      const v = s.values.findLast((x) => x !== null)
      return `${s.label}: ${v === undefined || v === null ? t('chart.noData') : num(v, digits) + ' ' + unit}`
    })
    .join('; ')

  return (
    <div className={cn('relative w-full min-w-0', wanted === 'fill' && 'flex-1', className)} style={wanted === 'fill' ? undefined : { height: wanted }}>
      <Canvas
        ref={canvas}
        role="img"
        aria-label={`${label}. ${last}`}
        aria-describedby={at !== undefined ? tipId : undefined}
        tabIndex={0}
        // Round corners all the time would cost a mask in each frame, and only the ring of the focus shows them.
        className={cn('block h-full w-full focus-visible:rounded-md', wanted === 'fill' && 'absolute inset-0 min-h-20')}
        onPointerMove={(e) => pick(e.clientX)}
        onPointerLeave={() => setHover(null)}
        onBlur={() => setHover(null)}
        onKeyDown={(e) => {
          if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return
          e.preventDefault()
          const step = (e.key === 'ArrowLeft' ? -1 : 1) * (e.shiftKey ? 10 : 1)
          setHover((h) => Math.min(times.length - 1, Math.max(0, (h ?? times.length - 1) + step)))
        }}
      />
      {range.empty && (
        <div className="pointer-events-none absolute inset-0 flex items-center justify-center text-[13px] text-mute">
          {empty ?? t('chart.empty')}
        </div>
      )}
      {at !== undefined && hover !== null && (
        <div ref={tip} id={tipId} className="pointer-events-none absolute top-1 z-20 rounded-lg border border-line-strong bg-raised px-3 py-2 text-[12.5px] whitespace-nowrap shadow-pop">
          <div className="num mb-1 text-mute">{names?.[hover] ?? (xAxis === 'elapsed' ? elapsed(at - (g?.t0 ?? 0)) : clockText(at))}</div>
          {series.map((s, i) => {
            const v = s.values[hover]
            if ((v === null || v === undefined) && series.some((o) => typeof o.values[hover] === 'number')) return null
            return (
              <div key={s.id} className="flex items-center gap-2">
                <span className="h-0.5 w-3 rounded-full" style={{ background: `var(--${seriesColor(s, i)})` }} />
                <span className="num font-semibold">{v === null || v === undefined ? '—' : `${num(v, digits)} ${unit}`}</span>
                <span className="text-mute">{s.label}</span>
              </div>
            )
          })}
          {near.slice(0, 3).map((m) => (
            <div key={`${m.t}-${m.label}`} className="mt-1 flex items-center gap-2 font-medium">
              <span className="mx-[3px] size-1.5 rounded-full" style={{ background: `var(--${m.tone})` }} />
              {m.label}
            </div>
          ))}
        </div>
      )}
    </div>
  )
}

const elapsed = (ms: number) => {
  const s = Math.round(ms / 1000)
  return s < 60 ? `${s} s` : `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`
}

function xLabel(kind: 'ago' | 'clock' | 'elapsed', at: number, t0: number, t1: number): string {
  if (kind === 'clock') return hourMinute(at)
  if (kind === 'elapsed') return elapsed(at - t0)
  const s = Math.round((t1 - at) / 1000)
  if (s <= 0) return t('chart.now')
  return s < 120 && s % 60 ? `−${s} s` : `−${num(s / 60, 1, 0)} min`
}

/** Legend with the same stroke as the lines. */
export function Legend({ series, refs, format }: { series: ChartSeries[]; refs?: ChartRef[]; format?: (v: number) => string }) {
  return (
    <div className="flex flex-wrap items-center gap-x-5 gap-y-1 text-[13px] text-mute">
      {series.map((s, i) => {
        const v = s.values.at(-1)
        return (
          <span key={s.id} className="inline-flex items-center gap-2">
            <Stroke color={seriesColor(s, i)} width={2.5} dash={s.dash ?? DEFAULT_DASH[i]} />
            {s.label}
            {format && v !== null && v !== undefined && <span className="num text-ink">{format(v)}</span>}
          </span>
        )
      })}
      {refs?.map((r) => (
        <span key={r.label} className="inline-flex items-center gap-2">
          <Stroke color={r.color ?? 'mute'} width={1.5} dash={[4, 3]} />
          {r.label}
        </span>
      ))}
    </div>
  )
}

function Stroke({ color, width, dash }: { color: string; width: number; dash: number[] | undefined }) {
  return (
    <svg width="16" height="8" aria-hidden>
      <line x1="1" x2="15" y1="4" y2="4" stroke={`var(--${color})`} strokeWidth={width} strokeLinecap={width > 2 ? 'round' : 'butt'} strokeDasharray={dash?.join(' ')} />
    </svg>
  )
}
