import { useLayoutEffect, type ComponentProps, type RefObject } from 'react'

/** A canvas that gives its picture back the moment it leaves the screen, not when the browser next cleans its memory. */
export function Canvas({ ref, ...rest }: ComponentProps<'canvas'> & { ref: RefObject<HTMLCanvasElement | null> }) {
  useLayoutEffect(() => {
    const canvas = ref.current
    return () => void (canvas && Object.assign(canvas, { width: 0, height: 0 }))
  }, [ref])
  return <canvas ref={ref} {...rest} />
}
