import type { Component, ComponentId, ComponentsStatus, ComponentTask } from '@/types/ipc'

export interface Summary {
  installed: number
  total: number
  /** What "Install all missing" installs. */
  pending: ComponentId[]
  bytes: number
  /** At least one of them makes Windows ask for permission. */
  admin: boolean
}

/** How an item is, for its label. `optional` = it isn't here, and nothing in this PC needs it. */
export const stateOf = (i: Component): Component['state'] | 'optional' => (i.state === 'missing' && !i.pending ? 'optional' : i.state)

export function summary(items: Component[]): Summary {
  const pending = items.filter((i) => i.pending)
  return {
    installed: items.filter((i) => i.state === 'installed' || i.state === 'restart' || (i.state === 'outdated' && !i.pending)).length,
    total: items.length,
    pending: pending.map((i) => i.id),
    bytes: pending.reduce((sum, i) => sum + i.bytes, 0),
    admin: pending.some((i) => i.admin),
  }
}

export const ended = (t: ComponentTask) => t.step === 'done' || t.step === 'failed' || t.step === 'canceled'

/** The task of an item that still matters: running, or with a result to show. */
export function taskOf(s: ComponentsStatus, id: ComponentId): ComponentTask | undefined {
  const task = s.tasks.find((t) => t.id === id)
  return task && (s.running || task.step === 'failed') ? task : undefined
}

/** Names of the items of the last queue that ended a certain way. */
export const names = (s: ComponentsStatus, which: (t: ComponentTask) => boolean) =>
  s.tasks.filter(which).map((t) => s.items.find((i) => i.id === t.id)?.name ?? t.id)

/** Bytes per second between two answers, smoothed: a download doesn't have a steady pace. */
export function speed(before: { done: number; at: number; rate: number } | null, done: number, at: number) {
  if (!before || done < before.done) return { done, at, rate: 0 }
  const now = ((done - before.done) / Math.max(1, at - before.at)) * 1000
  return { done, at, rate: before.rate ? before.rate * 0.8 + now * 0.2 : now }
}
