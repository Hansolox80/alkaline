import { useEffect, useReducer, useRef, useSyncExternalStore } from 'react'
import { createStore, useStore } from './store'

const on = (target: () => EventTarget, ...events: string[]) => (f: () => void) => {
  const at = target()
  for (const e of events) at.addEventListener(e, f)
  return () => {
    for (const e of events) at.removeEventListener(e, f)
  }
}

const onVisible = on(() => document, 'visibilitychange')
const onFocus = on(() => window, 'focus', 'blur')

/** True while the window is visible. Minimized, everything that polls the backend pauses. */
export const useVisible = (): boolean => useSyncExternalStore(onVisible, () => !document.hidden)

/** True while the person is using the window, and not another one in front of it or beside it. */
export const useFocused = (): boolean => useSyncExternalStore(onFocus, () => document.hasFocus())

/** Nobody touched the PC for a minute. Only the app can know it, and it says so with each reading. */
export const alone = createStore(false)

/**
 * Without the focus, or with nobody at the PC, the charts are drawn only this often. The window may still be watched, on a
 * second monitor or from far away: the numbers go on at the pace that the person chose.
 */
export const BACKGROUND_MS = 5000

/** How often to ask for what Windows takes longer to answer, like the list of programs: rarely with nobody at the PC. */
export const pace = (every: number, left: boolean): number => (left ? every * 6 : every)

export const usePace = (every: number): number => pace(every, useStore(alone))

interface Held<T> {
  value: T
  at: number
}

/** The newest value while the window is in use. Otherwise, the last one stays for a while. */
export const hold = <T>(last: Held<T>, value: T, now: number, used: boolean): Held<T> =>
  used || now - last.at >= BACKGROUND_MS ? { value, at: now } : last

/** What is expensive to draw follows this instead of each change. When the person comes back, so does the newest value. */
export function useCalm<T>(value: T): T {
  const focused = useFocused()
  const left = useStore(alone)
  const [, redraw] = useReducer((n: number) => n + 1, 0)
  const last = useRef<Held<T>>({ value, at: performance.now() })
  const held = hold(last.current, value, performance.now(), focused && !left)
  last.current = held
  const late = held.value !== value
  // The last change before everything stops isn't left out.
  useEffect(() => {
    if (!late) return
    const timer = setTimeout(redraw, held.at + BACKGROUND_MS - performance.now())
    return () => clearTimeout(timer)
  }, [late, held.at])
  return held.value
}
