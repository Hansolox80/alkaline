/** A place in an object, such as "gpus.0.temp", and what is there now. */
export type Change = [path: string, value: unknown]

type Node = Record<string, unknown>

/** Applies what changed over an old value. What didn't change stays the same object, and the screens that use it stay still. */
export function patched<T extends object>(old: T, changes: readonly Change[]): T {
  if (!changes.length) return old
  const mine = new Set<unknown>()
  const copy = (x: unknown): Node => {
    if (mine.has(x)) return x as Node
    const c = Array.isArray(x) ? [...(x as unknown[])] : { ...(x as Node) }
    mine.add(c)
    return c as Node
  }
  const root = copy(old)
  for (const [path, value] of changes) {
    const keys = path.split('.')
    const last = keys.pop()!
    let at = root
    for (const k of keys) at = at[k] = copy(at[k])
    at[last] = value
  }
  return root as T
}

/** The next reading, from what changed since the one of `base`. `null` = that isn't the one that is here. */
export const following = <T extends { ts: number }>(old: T | null, news: { base: number; changes: readonly Change[] }): T | null =>
  old?.ts === news.base ? patched(old, news.changes) : null

/**
 * The points of a chart with the new ones after them, `max` at most. `now` is when the last reading was made: before the last
 * point, it means that the clock of Windows was set back, and the old times don't fit any more.
 */
export function extended<P extends { ts: number }>(old: P[], more: readonly P[], now: number, max: number): P[] {
  const kept = now < (old.at(-1)?.ts ?? 0) ? [] : old
  const last = kept.at(-1)?.ts ?? 0
  const news = more.filter((p) => p.ts > last)
  return news.length ? [...kept, ...news].slice(-max) : kept
}

/** The points that a chart shows: the ones of now, but only after `pace` ms, when its picture moves by a pixel. */
export function paced<P extends { ts: number }>(shown: P[], now: P[], pace: number): P[] {
  const ahead = (now.at(-1)?.ts ?? 0) - (shown.at(-1)?.ts ?? 0)
  return shown.length && ahead >= 0 && ahead < pace ? shown : now
}

const isNode = (x: unknown): x is Node => typeof x === 'object' && x !== null && !Array.isArray(x)

/** The new answer, made of the parts of the old one that are still the same. If nothing changed, it's the old one itself. */
export function kept<T>(old: unknown, now: T): T {
  if (Array.isArray(old) && Array.isArray(now)) {
    const out = now.map((v: unknown, i) => kept(old[i] as unknown, v))
    return (old.length === out.length && out.every((v, i) => v === old[i]) ? old : out) as T
  }
  if (!isNode(old) || !isNode(now)) return now
  const keys = Object.keys(now)
  const out: Node = {}
  for (const k of keys) out[k] = kept(old[k], now[k])
  return (Object.keys(old).length === keys.length && keys.every((k) => k in old && Object.is(out[k], old[k])) ? old : out) as T
}
