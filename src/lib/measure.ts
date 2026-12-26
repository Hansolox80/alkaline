import { num } from './format'
import { degrees, tempUnit } from './units'

/** A number with its unit, as the backend sends it. Temperatures come in °C. */
export interface Measure {
  value: number
  unit: string
}

/** Decimal places of each unit. */
const DIGITS: Record<string, number> = { pts: 0, ns: 1, 'GB/s': 1, s: 2, 'µs': 0, MHz: 0, 'MT/s': 0, '%': 0 }

/** The number that the screen shows and its decimal places. */
function shown(m: Measure): [value: number, digits: number] {
  const slow = m.unit === '/s' || m.unit === 'MB/s'
  const digits = slow ? (m.value < 100 ? 1 : 0) : (DIGITS[m.unit] ?? 1)
  return [m.unit === '°C' ? degrees(m.value) : m.value, digits]
}

function write(value: number, digits: number, unit: string): [value: string, unit: string] {
  if (unit === 'MT/s') return [String(Math.round(value)), unit]
  const n = num(value, digits)
  if (unit === '×' || unit === '%') return [n + unit, '']
  return [n, unit === '°C' ? tempUnit() : unit]
}

/** Number and unit apart, to give them different weights on the screen. */
export const parts = (m: Measure) => write(...shown(m), m.unit)

export const metricText = (m: Measure) => parts(m).filter(Boolean).join(' ')

/**
 * The difference between two numbers of the screen, with its sign: "−12.0 °C". It comes from what is written there: 11.4
 * and 11.3 are 0.1 apart, even when the readings were 11.351 and 11.349.
 */
export function gap(now: number, before: number, unit: string): string {
  const [b, a] = [now, before].map((value) => {
    const [v, digits] = shown({ value, unit })
    return { value: Number(v.toFixed(digits)), digits }
  }) as [{ value: number; digits: number }, { value: number; digits: number }]
  const digits = Math.max(a.digits, b.digits)
  const apart = Number((b.value - a.value).toFixed(digits))
  const text = write(Math.abs(apart), digits, unit).filter(Boolean).join(' ')
  return apart === 0 ? text : `${apart < 0 ? '−' : '+'}${text}`
}
