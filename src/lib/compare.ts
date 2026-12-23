/** Comparação entre duas medições da mesma coisa. */

export interface Delta {
  abs: number
  /** `null` quando o valor anterior é zero. */
  pct: number | null
  /** `same` quando a diferença é menor que a variação normal entre medições. */
  verdict: 'better' | 'worse' | 'same'
}

/** Dois testes iguais costumam variar até 2%. */
const NOISE = 2

export function delta(now: number, before: number, lowerIsBetter: boolean, noise = NOISE): Delta {
  const abs = now - before
  const pct = before === 0 ? null : (abs / Math.abs(before)) * 100
  const flat = pct === null ? abs === 0 : Math.abs(pct) < noise
  return { abs, pct, verdict: flat ? 'same' : abs > 0 !== lowerIsBetter ? 'better' : 'worse' }
}

/** Resultado comparável imediatamente anterior. A lista está em ordem de data. */
export function previous<T extends { ts: number; key: string }>(list: readonly T[], entry: T): T | null {
  return list.findLast((e) => e.key === entry.key && e.ts < entry.ts) ?? null
}
