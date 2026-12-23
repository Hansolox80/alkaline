/** Math for the sticks: circularity and drift at rest. */

export const SECTORS = 48

/** Largest distance from the center reached in each direction. */
export type Outline = readonly number[]
export const emptyOutline = (): Outline => new Array<number>(SECTORS).fill(0)

export function trace(o: Outline, x: number, y: number): Outline {
  const r = Math.hypot(x, y)
  // Near the center the direction means nothing.
  if (r < 0.5) return o
  const i = Math.floor(((Math.atan2(y, x) / (2 * Math.PI) + 1) % 1) * SECTORS) % SECTORS
  if (r <= o[i]!) return o
  const next = [...o]
  next[i] = r
  return next
}

/** Average error, in %, relative to a perfect circle. `null` until the circle is complete. */
export function circularity(o: Outline): number | null {
  const seen = o.filter((r) => r > 0)
  if (seen.length < SECTORS * 0.9) return null
  return (seen.reduce((a, r) => a + Math.abs(r - 1), 0) / seen.length) * 100
}

export const coverage = (o: Outline) => o.filter((r) => r > 0).length / o.length

export type DriftLevel = 'none' | 'light' | 'bad'

/** Games usually ignore the first 5 to 10% of the travel (dead zone). */
export const driftLevel = (r: number): DriftLevel => (r < 0.06 ? 'none' : r < 0.12 ? 'light' : 'bad')
