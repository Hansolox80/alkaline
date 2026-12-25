/** Rules about the hardware that the screens of this pillar share. */

import type { AiFit, AiHardware, AiPlan, AiRow } from '@/types/ai'

const MB = 1024 ** 2

/** The card is full and the driver put part of what it held in the RAM. The same rule as the warning of the server (`server.rs`). */
export const isSpilled = (used: number | null, total: number | null, shared: number | null): boolean => used !== null && total !== null && shared !== null && total > 0 && used / total > 0.92 && shared > 512 * MB

export interface Core {
  fast: boolean
  threads: number
}

/** Every core of the CPU, the fast ones first. In CPUs with a single type, all of them are fast. */
export function coreMap(c: Pick<AiHardware['cpu'], 'cores' | 'threads' | 'pCores' | 'eCores'>): Core[] {
  const fast = c.pCores || c.cores
  // Only the fast cores have a second thread.
  const threads = Math.max(1, Math.round((c.threads - c.eCores) / Math.max(1, fast)))
  return [...Array.from({ length: fast }, () => ({ fast: true, threads })), ...Array.from({ length: c.eCores }, () => ({ fast: false, threads: 1 }))]
}

/** The largest model of the matrix that runs in one of these ways, in the best format that still does. */
export function largest(rows: readonly AiRow[], fits: readonly AiFit[]): { name: string; quant: string; tokens: AiPlan['tokens'] } | null {
  const able = rows.filter((r) => r.cells.some((c) => fits.includes(c.plan.fit))).sort((a, b) => b.billions - a.billions)[0]
  const cell = able?.cells.findLast((c) => fits.includes(c.plan.fit))
  return able && cell ? { name: able.name, quant: cell.quant, tokens: cell.plan.tokens } : null
}
