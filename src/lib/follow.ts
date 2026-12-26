import { useEffect, useRef, type UIEvent } from 'react'

/** This close to the end, in px, a person is still reading what arrives. */
const NEAR = 60

export const atEnd = (el: { scrollHeight: number; scrollTop: number; clientHeight: number }): boolean => el.scrollHeight - el.scrollTop - el.clientHeight < NEAR

/**
 * Keeps the end of a text that grows in sight, until the person scrolls up to read. `fresh` is what starts it again: a new
 * question, for example. The two results go on the element that scrolls.
 */
export function useFollow<T extends HTMLElement>(on = true, fresh?: unknown) {
  const ref = useRef<T>(null)
  const follow = useRef(true)
  useEffect(() => {
    follow.current = true
  }, [fresh])
  useEffect(() => {
    const el = ref.current
    if (el && on && follow.current) el.scrollTop = el.scrollHeight
  })
  const onScroll = (e: UIEvent<T>) => {
    follow.current = atEnd(e.currentTarget)
  }
  return { ref, onScroll }
}
