import { num } from './format'

/** Número com unidade, como o backend envia. */
export interface Measure {
  value: number
  unit: string
}

/** Casas decimais de cada unidade. */
const DIGITS: Record<string, number> = { pts: 0, FPS: 1, ns: 1, 'GB/s': 1, 'MB/s': 0, s: 2, 'µs': 0, GB: 1, '°C': 1, W: 1, MHz: 0, 'MT/s': 0 }

/** Número e unidade separados, para dar pesos diferentes na tela. */
export function parts(m: Measure): [value: string, unit: string] {
  if (m.unit === '×') return [`${num(m.value, 1)}×`, '']
  if (m.unit === '%') return [`${num(m.value)}%`, '']
  if (m.unit === '/s') return [num(m.value, m.value < 100 ? 1 : 0), '/s']
  const small = m.unit === 'MB/s' && m.value < 100
  return [num(m.value, small ? 1 : (DIGITS[m.unit] ?? 1)), m.unit]
}

export const metricText = (m: Measure) => parts(m).filter(Boolean).join(' ')

/** Diferença com sinal, na mesma unidade: "−12,0 °C". */
export function signed(value: number, unit: string): string {
  const text = metricText({ value: Math.abs(value), unit })
  if (/^0([,.]0+)?\D*$/.test(text)) return text
  return `${value < 0 ? '−' : '+'}${text}`
}
