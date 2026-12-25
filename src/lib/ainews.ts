import type { AiLive } from '@/types/ipc'

export type News = 'hot' | 'spill' | 'gone'

/** What changed in the local AI server since the previous reading. */
export function news(before: AiLive | null, now: AiLive | null): News[] {
  if (!now) return before ? ['gone'] : []
  const l: News[] = []
  if (now.hot && !before?.hot) l.push('hot')
  if (now.spilled && !before?.spilled) l.push('spill')
  return l
}
