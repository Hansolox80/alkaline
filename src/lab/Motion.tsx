import { useEffect, useRef, useState } from 'react'
import { useI18n } from '@/i18n'
import { num } from '@/lib/format'
import { FrameMeter } from './frame-meter'

/** Speeds in pixels per second. */
export const SPEEDS = [480, 960, 1440, 1920]

const LANES = [1, 2, 4]
const WIDTH = 220

/**
 * Moving blocks synchronized with the screen. The displacement per frame is a whole number of pixels, so that the
 * image stays sharp and any trail comes from the monitor. The lower lanes simulate half and a quarter of the refresh
 * rate.
 */
export function Motion({ step }: { step: number }) {
  const { t } = useI18n()
  const speed = SPEEDS[step]!
  const blocks = useRef<(HTMLDivElement | null)[]>([])
  const [info, setInfo] = useState<{ hz: number; dropped: number; px: number } | null>(null)

  useEffect(() => {
    const meter = new FrameMeter()
    let frame = 0
    let raf = 0
    let shown = 0
    const tick = (ts: number) => {
      raf = requestAnimationFrame(tick)
      const advanced = meter.push(ts)
      const hz = meter.hz()
      if (hz === null) return
      // Dropped frames also advance the position, so that the speed doesn't change.
      frame += advanced
      const px = Math.max(1, Math.round(speed / hz))
      const dpr = window.devicePixelRatio || 1
      const span = window.innerWidth * dpr + WIDTH * dpr
      LANES.forEach((every, i) => {
        const el = blocks.current[i]
        const f = Math.floor(frame / every) * every
        if (el) el.style.transform = `translate3d(${(((f * px) % span) - WIDTH * dpr) / dpr}px, 0, 0)`
      })
      if (ts - shown > 500) {
        shown = ts
        setInfo({ hz, dropped: meter.dropped, px })
      }
    }
    raf = requestAnimationFrame(tick)
    return () => cancelAnimationFrame(raf)
  }, [speed])

  return (
    <div className="flex h-full flex-col bg-[#7a7a7a]">
      {LANES.map((every, i) => (
        <div key={every} className="relative flex flex-1 items-center overflow-hidden border-b border-black/25">
          <span className="num absolute top-4 left-6 text-[15px] font-medium text-black/70">{info ? t('lab.framesPerSecond', { n: num(info.hz / every) }) : t('lab.measuringRate')}</span>
          <div
            ref={(el) => {
              blocks.current[i] = el
            }}
            className="absolute left-0 will-change-transform"
            style={{ width: WIDTH, transform: 'translate3d(-400px,0,0)' }}
          >
            <Block />
          </div>
        </div>
      ))}
      {info && (
        <span className="num absolute top-4 right-6 text-[13px] text-black/60">
          {t('lab.motionInfo', { hz: num(info.hz, 2), px: num(info.px), dropped: num(info.dropped) })}
        </span>
      )}
    </div>
  )
}

/** High-contrast edges, thin lines and pure colors: each part reveals one type of trail. */
function Block() {
  return (
    <svg width={WIDTH} height="112" viewBox="0 0 220 112" shapeRendering="crispEdges">
      <rect width="220" height="112" fill="#000" />
      <rect x="4" y="4" width="212" height="104" fill="#fff" />
      <rect x="14" y="14" width="40" height="40" fill="#000" />
      <rect x="24" y="24" width="20" height="20" fill="#fff" />
      {[0, 1, 2, 3, 4, 5, 6, 7].map((i) => (
        <rect key={i} x={66 + i * 4} y="14" width="2" height="40" fill="#000" />
      ))}
      {[0, 1, 2, 3, 4].map((i) => (
        <rect key={i} x={106 + i * 8} y="14" width="4" height="40" fill="#000" />
      ))}
      <rect x="156" y="14" width="16" height="40" fill="#f00" />
      <rect x="172" y="14" width="16" height="40" fill="#0f0" />
      <rect x="188" y="14" width="16" height="40" fill="#00f" />
      <text x="110" y="90" textAnchor="middle" fontSize="28" fontWeight="700" fontFamily="Inter, Segoe UI, sans-serif" fill="#000" shapeRendering="auto">
        alkaline
      </text>
    </svg>
  )
}
