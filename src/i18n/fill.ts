/** `{name}` or `{name|one|many}`. */
const SLOT = /\{(\w+)(?:\|([^{}|]*)\|([^{}|]*))?\}/g

export type Piece<V> = string | { name: string; value: V }

/** Names used by a message, in order and without repetition. */
export function slots(text: string): string[] {
  return [...new Set([...text.matchAll(SLOT)].map((m) => m[1]!))]
}

/** Plain text, or the place of a value. `words` = the ones for one and for many, chosen by a number. */
type Part = string | { name: string; count: boolean; words: [one: string, many: string] | null }

function cut(text: string): Part[] {
  const found = [...text.matchAll(SLOT)]
  const counts = new Set(found.filter((m) => m[2] !== undefined).map((m) => m[1]!))
  const out: Part[] = []
  let at = 0
  for (const m of found) {
    if (m.index > at) out.push(text.slice(at, m.index))
    at = m.index + m[0].length
    out.push({ name: m[1]!, count: counts.has(m[1]!), words: m[2] === undefined ? null : [m[2], m[3]!] })
  }
  if (at < text.length) out.push(text.slice(at))
  return out
}

/** The messages in use, already cut: on the live screens, the same few get new values at each reading. */
const ready = new Map<string, Part[]>()

function parts(text: string): Part[] {
  let p = ready.get(text)
  if (!p) {
    if (ready.size >= 64) ready.clear()
    ready.set(text, (p = cut(text)))
  }
  return p
}

/** A number that is already a text counts by its digits: "1.000" in Portuguese is a thousand, and "0,1" isn't one either. */
const isOne = (value: unknown) => (typeof value === 'number' ? Math.abs(value) === 1 : String(value).replace(/\D/g, '') === '1')

/**
 * Splits a message into plain text and values. `{count|game|games}` picks the word for the number, and a number used that way
 * is a count: `format` receives it to add the separators of the language. Other numbers go in exactly as they are.
 */
export const pieces = <V>(text: string, vars: Readonly<Record<string, V>>, format: (n: number) => string): Piece<V>[] =>
  parts(text).map((p) => {
    if (typeof p === 'string') return p
    const value = vars[p.name]!
    if (p.words) return p.words[isOne(value) ? 0 : 1]
    return p.count && typeof value === 'number' ? format(value) : { name: p.name, value }
  })

export const fill = (text: string, vars: Readonly<Record<string, string | number>>, format: (n: number) => string): string =>
  pieces(text, vars, format)
    .map((p) => (typeof p === 'string' ? p : String(p.value)))
    .join('')

/** The backend has the same list, in `core/fmt.rs`. */
export const UNITS = ['B', 'KB', 'MB', 'GB', 'TB', 'GiB', 'KB/s', 'MB/s', 'GB/s', 'Kb/s', 'Mb/s', 'Gb/s', 'GT/s', 'MT/s', 'Hz', 'kHz', 'MHz', 'GHz', 'mW', 'W', 'Wh', 'mWh', 'kWh', 'mV', 'V', 'A', '°C', '°F', 'µs', 'ms', 'ns', 's', 'min', 'h', 'd', 'RPM', 'FPS', 'tok/s', 'tok/W', 'TBW', 'bits', 'pts']

const GAP = new RegExp(`(?<=\\d) (?=(?:${UNITS.join('|')})(?![\\p{L}\\d/]))|(?<=[≈~]) (?=\\d)`, 'gu')

/** A number and its unit stay in the same line: "2.30 GHz" never ends one with "2.30". `after` = something else comes right before. */
export const together = (text: string, after = false): string => (after ? `0${text}`.replace(GAP, '\u00a0').slice(1) : text.replace(GAP, '\u00a0'))
