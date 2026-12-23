import { num } from './format'
import { degrees, degreesApart, tempUnit } from './units'

/** A number with its unit, as the backend sends it. Temperatures come in °C. */
export interface Measure {
  value: number
  unit: string
}

/** Decimal places of each unit. */
const DIGITS: Record<string, number> = { pts: 0, FPS: 1, ns: 1, 'GB/s': 1, 'MB/s': 0, s: 2, 'µs': 0, GB: 1, W: 1, MHz: 0, 'MT/s': 0 }

/** Number and unit apart, to give them different weights on the screen. */
export function parts(m: Measure, apart = false): [value: string, unit: string] {
  if (m.unit === '×') return [`${num(m.value, 1)}×`, '']
  if (m.unit === '%') return [`${num(m.value)}%`, '']
  if (m.unit === '/s') return [num(m.value, m.value < 100 ? 1 : 0), '/s']
  if (m.unit === '°C') return [num((apart ? degreesApart : degrees)(m.value), 1), tempUnit()]
  const small = m.unit === 'MB/s' && m.value < 100
  return [num(m.value, small ? 1 : (DIGITS[m.unit] ?? 1)), m.unit]
}

export const metricText = (m: Measure) => parts(m).filter(Boolean).join(' ')

/** A difference with its sign, in the same unit: "−12.0 °C". */
export function signed(value: number, unit: string): string {
  const text = parts({ value: Math.abs(value), unit }, true).filter(Boolean).join(' ')
  if (/^0([,.]0+)?\D*$/.test(text)) return text
  return `${value < 0 ? '−' : '+'}${text}`
}
