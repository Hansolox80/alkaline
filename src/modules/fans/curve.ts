/** Geometry of the fan curve. Mirrors the rules of `fans/curve.rs`. */

export type Point = [number, number]

export const T_MIN = 20
export const T_MAX = 100
export const MAX_POINTS = 12

const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v))

/** Speed requested at a temperature. Outside the points, the first or the last one applies. */
export function percentAt(points: readonly Point[], t: number): number {
  const i = points.findIndex((p) => p[0] >= t)
  if (i < 0) return points.at(-1)?.[1] ?? 100
  if (i === 0) return points[0]![1]
  const [t0, p0] = points[i - 1]!
  const [t1, p1] = points[i]!
  return p0 + ((p1 - p0) * (t - t0)) / (t1 - t0)
}

/** Moves a point without passing its neighbors: the speed never drops when the temperature rises. */
export function movePoint(points: readonly Point[], i: number, t: number, p: number): Point[] {
  const prev = points[i - 1]
  const next = points[i + 1]
  const nt = clamp(Math.round(t), prev ? prev[0] + 1 : T_MIN, next ? next[0] - 1 : T_MAX)
  const np = clamp(Math.round(p), prev?.[1] ?? 0, next?.[1] ?? 100)
  return points.map((x, k) => (k === i ? [nt, np] : x))
}

/** Adds a point. Without a position, splits the widest temperature gap in half. Returns the new index. */
export function addPoint(points: readonly Point[], at?: Point): { points: Point[]; index: number } | null {
  if (points.length >= MAX_POINTS) return null
  let t: number
  let p: number
  if (at) {
    t = clamp(Math.round(at[0]), T_MIN, T_MAX)
    p = at[1]
  } else {
    const edges = [T_MIN, ...points.map((x) => x[0]), T_MAX]
    let k = 1
    for (let i = 2; i < edges.length; i++) if (edges[i]! - edges[i - 1]! > edges[k]! - edges[k - 1]!) k = i
    t = Math.round((edges[k]! + edges[k - 1]!) / 2)
    p = percentAt(points, t)
  }
  if (points.some((x) => x[0] === t)) return null
  const index = points.filter((x) => x[0] < t).length
  const list: Point[] = [...points.slice(0, index), [t, 0], ...points.slice(index)]
  return { points: movePoint(list, index, t, p), index }
}

export const removePoint = (points: readonly Point[], i: number): Point[] => (points.length > 2 ? points.filter((_, k) => k !== i) : [...points])
