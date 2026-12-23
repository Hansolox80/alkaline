/** Comparison between two measurements of the same thing. */

export interface Delta {
  abs: number
  /** `null` when the previous value is zero. */
  pct: number | null
  /** `same` when the difference is smaller than the normal variation between measurements. */
  verdict: 'better' | 'worse' | 'same'
}

/** Two identical runs usually vary by up to 2%. */
const NOISE = 2

export function delta(now: number, before: number, lowerIsBetter: boolean, noise = NOISE): Delta {
  const abs = now - before
  const pct = before === 0 ? null : (abs / Math.abs(before)) * 100
  const flat = pct === null ? abs === 0 : Math.abs(pct) < noise
  return { abs, pct, verdict: flat ? 'same' : abs > 0 !== lowerIsBetter ? 'better' : 'worse' }
}

/** The comparable result right before this one. The list is in date order. */
export function previous<T extends { ts: number; key: string }>(list: readonly T[], entry: T): T | null {
  return list.findLast((e) => e.key === entry.key && e.ts < entry.ts) ?? null
}
