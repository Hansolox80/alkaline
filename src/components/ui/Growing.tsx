import { useEffect, useRef, useState, type ReactNode } from 'react'
import { flushSync } from 'react-dom'

/** Rows that a long list has at first, and how many more come each time its end gets near the window. */
const PART = 50

/**
 * How many rows of a list of hundreds are on the page: the first ones, and more as its end (`end`, right after the last row)
 * comes near. All of them at once would cost memory, and work at each new reading, for rows that nobody is looking at.
 */
export function useGrowing(total: number): [most: number, end: ReactNode] {
  const [most, setMost] = useState(PART)
  const grow = (end: Element) => {
    // What comes after the list goes down. When the keyboard is there, the window goes along.
    const at = document.activeElement
    const after = at && end.compareDocumentPosition(at) & Node.DOCUMENT_POSITION_FOLLOWING && at.getBoundingClientRect().bottom <= innerHeight
    flushSync(() => setMost(most + PART))
    if (after) at.scrollIntoView({ block: 'nearest' })
  }
  // With a key, each part has an observer of its own: one that is already near the window wouldn't tell again.
  return [most, total > most && <End key={most} onNear={grow} />]
}

function End({ onNear }: { onNear: (end: Element) => void }) {
  const ref = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const watch = new IntersectionObserver(([e]) => e?.isIntersecting && onNear(e.target), { scrollMargin: '600px' })
    watch.observe(ref.current!)
    return () => watch.disconnect()
  })
  return <div ref={ref} aria-hidden />
}
