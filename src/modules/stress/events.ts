import type { HwEvent } from '@/types/ipc'

/** The hardware errors that the result of a test doesn't tell yet: the other kinds, and the ones that came more than once. */
export function untold(events: HwEvent[], said: string): { text: string; n: number }[] {
  const times = new Map<string, number>()
  for (const e of events) times.set(e.text, (times.get(e.text) ?? 0) + 1)
  return [...times].flatMap(([text, n]) => (n > 1 || !said.includes(text) ? [{ text, n }] : []))
}
