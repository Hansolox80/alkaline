import { useEffect, useRef, useState, useSyncExternalStore } from 'react'
import { appStore } from './app'
import { api, host } from './ipc'
import { extended, following, kept, paced } from './patch'
import { createStore } from './store'
import { alone, useVisible } from './window'
import type { GpuLive, News, Point, SensorValue, Snapshot } from '@/types/ipc'

const MAX_POINTS = 900

interface Live {
  snapshot: Snapshot | null
  points: Point[]
  /** The backend stopped answering, or stopped reading. */
  stale: boolean
}

export const live = createStore<Live>({ snapshot: null, points: [], stale: false })

/** Where nothing changed, the objects are the same as before, and nobody draws them again. */
function take(snapshot: Snapshot, points: Point[], stale = false): void {
  live.set({ snapshot: snapshot.ts ? snapshot : null, points: extended(live.get().points, points, snapshot.ts, MAX_POINTS), stale })
}

/**
 * The app's only telemetry query: footer, Overview and live screens read from the same place. In the app the question is
 * asked once, and from then on the backend sends what is new. In an ordinary browser it's asked every time.
 */
export function useTelemetryLoop(): void {
  const visible = useVisible()
  useEffect(() => {
    if (!visible) return
    let alive = true
    let asking = false
    let timer: ReturnType<typeof setTimeout> | undefined
    // Somebody has just opened the window, or brought it back.
    alone.set(false)
    const wait = () => {
      const pace = appStore.get()?.config.intervalMs ?? 1000
      clearTimeout(timer)
      // A message that is this late isn't coming: asks again, for the values and for the messages.
      timer = setTimeout(() => void ask(true), host ? pace * 3 + 2000 : pace)
    }
    const ask = async (late: boolean) => {
      if (asking) return
      asking = true
      const { snapshot: old, points } = live.get()
      try {
        const r = await api('app.live', { since: points.at(-1)?.ts ?? 0, follow: !!host })
        if (alive) take(kept(old, r.snapshot), r.points, !!host && late && old?.ts === r.snapshot.ts)
      } catch {
        if (alive) live.set({ ...live.get(), stale: true })
      }
      asking = false
      if (alive) wait()
    }
    const hear = (e: Event) => {
      const news = (e as MessageEvent<News>).data
      alone.set(news.alone ?? false)
      const next = following(live.get().snapshot, news)
      if (!next) return void ask(false)
      take(next, news.points)
      wait()
    }
    host?.addEventListener('message', hear)
    void ask(false)
    return () => {
      alive = false
      clearTimeout(timer)
      host?.removeEventListener('message', hear)
      if (host) void api('app.unfollow').catch(() => {})
    }
  }, [visible])
}

/**
 * Follows one part of what is live. `pick` chooses something that is already there or a text made from it: the component is
 * drawn again only when that part changes.
 */
export function useLive<T>(pick: (l: Live) => T): T {
  return useSyncExternalStore(live.subscribe, () => pick(live.get()))
}

/** The same with a part of the last reading. `undefined` until the first one. */
export function useReading<T>(pick: (s: Snapshot) => T): T | undefined {
  return useLive(({ snapshot }) => (snapshot ? pick(snapshot) : undefined))
}

/** The points for a chart of many minutes, where a reading is less than a pixel: new ones only every `pace` ms. */
export function usePoints(pace: number): Point[] {
  const shown = useRef<Point[]>([])
  return useLive(({ points }) => (shown.current = paced(shown.current, points, pace)))
}

export function primaryGpu(s: Snapshot | null): GpuLive | undefined {
  return s?.gpus[s.primaryGpu]
}

export const val = (v: SensorValue | undefined | null): number | null => (v?.state === 'available' ? v.value : null)

/** 1 s clock for relative texts ("5 s ago"). Pauses while the window is hidden. */
export function useNow(ms = 1000): number {
  const [now, set] = useState(() => Date.now())
  const visible = useVisible()
  useEffect(() => {
    if (!visible) return
    set(Date.now())
    const t = setInterval(() => set(Date.now()), ms)
    return () => clearInterval(t)
  }, [ms, visible])
  return now
}
