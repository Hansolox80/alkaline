import type { Lang } from '@/i18n'

/**
 * Reads "1,234.5" and "1.234,5", whatever the language: people type the separator of their keyboard. A single separator
 * is the decimal one, except in a whole-number field or when it groups thousands the way the language does ("1,500").
 * Anything else is `NaN`.
 */
export function parseNumber(text: string, digits: number, lang: Lang): number {
  const s = text.trim().replace(/\s/g, '')
  const grouped = /^[+-]?\d{1,3}([.,])\d{3}(?:\1\d{3})*$/.exec(s)
  const thousands = lang === 'en' ? ',' : '.'
  const mark = grouped?.[1]
  if (mark && !/^[+-]?0/.test(s) && (mark === thousands || digits === 0 || s.split(mark).length > 2)) return Number(s.replaceAll(mark, ''))
  const parts = /^([+-]?(?:\d*|\d{1,3}(?:,\d{3})+(?=\.)|\d{1,3}(?:\.\d{3})+(?=,)))(?:[.,](\d*))?$/.exec(s)
  if (!parts || !/\d/.test(s)) return NaN
  return Number(`${parts[1]!.replace(/[.,]/g, '')}.${parts[2] || '0'}`)
}
