/** Contas dos analógicos: circularidade e desvio em repouso. */

export const SECTORS = 48

/** Maior distância do centro alcançada em cada direção. */
export type Outline = readonly number[]
export const emptyOutline = (): Outline => new Array<number>(SECTORS).fill(0)

export function trace(o: Outline, x: number, y: number): Outline {
  const r = Math.hypot(x, y)
  // Perto do centro a direção não significa nada.
  if (r < 0.5) return o
  const i = Math.floor(((Math.atan2(y, x) / (2 * Math.PI) + 1) % 1) * SECTORS) % SECTORS
  if (r <= o[i]!) return o
  const next = [...o]
  next[i] = r
  return next
}

/** Erro médio, em %, em relação a um círculo perfeito. `null` até a volta estar completa. */
export function circularity(o: Outline): number | null {
  const seen = o.filter((r) => r > 0)
  if (seen.length < SECTORS * 0.9) return null
  return (seen.reduce((a, r) => a + Math.abs(r - 1), 0) / seen.length) * 100
}

export const coverage = (o: Outline) => o.filter((r) => r > 0).length / o.length

export type DriftLevel = 'none' | 'light' | 'bad'

/** Jogos costumam ignorar os primeiros 5 a 10% do curso (zona morta). */
export const driftLevel = (r: number): DriftLevel => (r < 0.06 ? 'none' : r < 0.12 ? 'light' : 'bad')
