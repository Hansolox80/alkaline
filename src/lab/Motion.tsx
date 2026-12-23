import { useEffect, useRef, useState } from 'react'
import { num } from '@/lib/format'
import { FrameMeter } from './frame-meter'

/** Velocidades em pixels por segundo. */
export const SPEEDS = [480, 960, 1440, 1920]

const LANES = [1, 2, 4]
const WIDTH = 220

/**
 * Blocos em movimento sincronizados com a tela. O deslocamento por quadro é um número inteiro de pixels, para que a
 * imagem fique nítida e qualquer rastro venha do monitor. As faixas de baixo simulam metade e um quarto da taxa.
 */
export function Motion({ step }: { step: number }) {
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
      // Quadros perdidos também avançam a posição, para a velocidade não mudar.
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
          <span className="num absolute top-4 left-6 text-[15px] font-medium text-black/70">{info ? `${num(info.hz / every)} quadros por segundo` : 'Medindo a taxa da tela'}</span>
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
          {num(info.hz, 2)} Hz medidos · {num(info.px)} px por quadro · {num(info.dropped)} quadros perdidos
        </span>
      )}
    </div>
  )
}

/** Bordas de alto contraste, linhas finas e cores puras: cada parte revela um tipo de rastro. */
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
