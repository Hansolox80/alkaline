/** Fritsch–Carlson tangents: the smooth curve never goes past the measured values, so it doesn't invent peaks. */
export function monotoneTangents(x: number[], y: number[]): number[] {
  const n = x.length
  if (n < 2) return new Array<number>(n).fill(0)
  const d: number[] = []
  for (let i = 0; i < n - 1; i++) d.push((y[i + 1]! - y[i]!) / (x[i + 1]! - x[i]! || 1))
  const m: number[] = [d[0]!]
  for (let i = 1; i < n - 1; i++) m.push(d[i - 1]! * d[i]! <= 0 ? 0 : (d[i - 1]! + d[i]!) / 2)
  m.push(d[n - 2]!)
  for (let i = 0; i < n - 1; i++) {
    if (d[i] === 0) {
      m[i] = 0
      m[i + 1] = 0
      continue
    }
    const a = m[i]! / d[i]!
    const b = m[i + 1]! / d[i]!
    const s = a * a + b * b
    if (s > 9) {
      const t = 3 / Math.sqrt(s)
      m[i] = t * a * d[i]!
      m[i + 1] = t * b * d[i]!
    }
  }
  return m
}

/** "Round" range that contains the data, with some slack. */
export function niceRange(lo: number, hi: number, ticks: number): { min: number; max: number; step: number } {
  if (!Number.isFinite(lo) || !Number.isFinite(hi)) return { min: 0, max: 1, step: 1 }
  const span = Math.max(hi - lo, Math.abs(hi) * 0.05, 1e-6)
  const raw = span / Math.max(1, ticks)
  const mag = 10 ** Math.floor(Math.log10(raw))
  const step = [1, 2, 5, 10].map((k) => k * mag).find((s) => s >= raw * 0.999) ?? 10 * mag
  const min = Math.floor(lo / step) * step
  const max = Math.ceil(hi / step) * step
  return { min, max: max === min ? min + step : max, step }
}

/** Decimals that write every multiple of a "round" step in full: with fewer, neighboring labels would be the same. */
export const stepDigits = (step: number): number => Math.max(0, -Math.floor(Math.log10(step) + 1e-9))

const TIME_STEPS = [1, 2, 5, 10, 15, 20, 30, 60, 120, 180, 300, 600, 900, 1800, 3600, 7200, 10800, 21600, 43200, 86400]

/** Largest "round" step, in ms, that yields at most `n` divisions in the interval. */
export function timeStep(span: number, n: number): number {
  const raw = span / 1000 / Math.max(1, n)
  return 1000 * (TIME_STEPS.find((s) => s >= raw * 0.999) ?? Math.ceil(raw / 86400) * 86400)
}

/** Longest wait between two readings that still makes one line: four times the usual one of now, and never less than 6 s. */
export function usualGap(times: number[]): number {
  const last = times.slice(-12)
  const steps = last.slice(1).map((t, i) => t - last[i]!)
  return Math.max(6000, 4 * (steps.sort((a, b) => a - b)[steps.length >> 1] ?? 0))
}

/** Splits a series into continuous stretches: null values and time jumps break the line. */
export function segments(times: number[], values: (number | null)[], maxGap: number): { x: number[]; y: number[] }[] {
  const out: { x: number[]; y: number[] }[] = []
  let cur: { x: number[]; y: number[] } | null = null
  let last = 0
  for (let i = 0; i < times.length; i++) {
    const v = values[i]
    const t = times[i]!
    if (v === null || v === undefined || !Number.isFinite(v)) {
      cur = null
      continue
    }
    if (!cur || t - last > maxGap) {
      cur = { x: [], y: [] }
      out.push(cur)
    }
    cur.x.push(t)
    cur.y.push(v)
    last = t
  }
  return out
}

/** Thins out the series keeping the minimum and maximum of each bucket, so that peaks don't disappear. */
export function decimate(times: number[], values: (number | null)[], limit: number): { t: number[]; v: (number | null)[] } {
  if (times.length <= limit) return { t: times, v: values }
  const size = Math.ceil(times.length / (limit / 2))
  const t: number[] = []
  const v: (number | null)[] = []
  for (let i = 0; i < times.length; i += size) {
    let lo = -1
    let hi = -1
    const end = Math.min(i + size, times.length)
    for (let j = i; j < end; j++) {
      const x = values[j]
      if (x === null || x === undefined) continue
      if (lo < 0 || x < values[lo]!) lo = j
      if (hi < 0 || x > values[hi]!) hi = j
    }
    if (lo < 0) {
      t.push(times[i]!)
      v.push(null)
      continue
    }
    for (const j of lo === hi ? [lo] : [Math.min(lo, hi), Math.max(lo, hi)]) {
      t.push(times[j]!)
      v.push(values[j]!)
    }
  }
  return { t, v }
}

/** Index of the moment closest to `t` in an increasing list. */
export function nearest(times: number[], t: number): number {
  let lo = 0
  let hi = times.length - 1
  while (hi - lo > 1) {
    const mid = (lo + hi) >> 1
    if (times[mid]! < t) lo = mid
    else hi = mid
  }
  return Math.abs((times[hi] ?? 0) - t) < Math.abs((times[lo] ?? 0) - t) ? hi : lo
}

/** The horizontal lines that a chart of this height shows: at most 6, all with the same distance and with room for their numbers. */
export function spaced(ticks: number[], height: number): number[] {
  const step = height / Math.max(1, ticks.length - 1)
  const every = Math.max(1, Math.ceil(ticks.length / 6), Math.ceil(16 / step))
  return ticks.filter((_, i) => i % every === 0)
}

/**
 * Where to draw a straight line so that it covers whole pixels of the screen, in CSS px: between two pixels it would be
 * wider and paler. It is as thick as a border of the same width.
 */
export function crisp(at: number, width: number, scale: number): { at: number; width: number } {
  const pixels = Math.max(1, Math.floor(width * scale))
  return { at: (Math.round(at * scale - pixels / 2) + pixels / 2) / scale, width: pixels / scale }
}

/** Left edge of the label of a point at `x`: on the side with more room, and never out of a chart that is `room` wide. */
export function labelLeft(x: number, label: number, room: number): number {
  return Math.max(0, Math.min(x > room / 2 ? x - 12 - label : x + 12, room - label))
}
