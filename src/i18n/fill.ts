/** `{name}` or `{name|one|many}`. */
const SLOT = /\{(\w+)(?:\|([^{}|]*)\|([^{}|]*))?\}/g

export type Piece<V> = string | { name: string; value: V }

/** Names used by a message, in order and without repetition. */
export function slots(text: string): string[] {
  return [...new Set([...text.matchAll(SLOT)].map((m) => m[1]!))]
}

/**
 * Splits a message into plain text and values. `{count|game|games}` picks the word for the number, and a number used that way
 * is a count: `format` receives it to add the separators of the language. Other numbers go in exactly as they are.
 */
export function pieces<V>(text: string, vars: Readonly<Record<string, V>>, format: (n: number) => string): Piece<V>[] {
  const counts = new Set([...text.matchAll(SLOT)].filter((m) => m[2] !== undefined).map((m) => m[1]!))
  const out: Piece<V>[] = []
  let at = 0
  for (const m of text.matchAll(SLOT)) {
    if (m.index > at) out.push(text.slice(at, m.index))
    at = m.index + m[0].length
    const name = m[1]!
    const value = vars[name]!
    if (m[2] !== undefined) out.push(Math.abs(Number(value)) === 1 ? m[2] : m[3]!)
    else if (typeof value === 'number' && counts.has(name)) out.push(format(value))
    else out.push({ name, value })
  }
  if (at < text.length) out.push(text.slice(at))
  return out
}

export const fill = (text: string, vars: Readonly<Record<string, string | number>>, format: (n: number) => string): string =>
  pieces(text, vars, format)
    .map((p) => (typeof p === 'string' ? p : String(p.value)))
    .join('')
