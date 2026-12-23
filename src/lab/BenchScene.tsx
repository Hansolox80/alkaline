import { useEffect, useRef, useState } from 'react'
import { api } from '@/lib/ipc'
import { num, timer } from '@/lib/format'
import type { BenchQuality, BenchSceneOptions } from '@/types/ipc'
import { SceneBar, SceneMessage } from './SceneBar'
import { createContext, rendererName } from './gl/context'
import { Machine } from './gl/machine'
import { Pump } from './gl/pump'

const BEAT_MS = 500
/** Aquecimento, fora da medição: o clock da GPU sobe e os shaders terminam de carregar. */
const WARM = 3
const QUALITY: Record<BenchQuality, string> = { low: 'Baixo', medium: 'Médio', high: 'Alto', ultra: 'Ultra' }

/** Benchmark de GPU. A cena é desenhada na resolução escolhida, sem depender do tamanho da janela nem do monitor. */
export default function BenchScene({ options }: { options: unknown }) {
  const { width, height, quality, seconds } = options as BenchSceneOptions
  const canvas = useRef<HTMLCanvasElement>(null)
  const [stats, setStats] = useState({ fps: 0, left: seconds })
  const [message, setMessage] = useState<string | null>('Preparando a cena. O driver pode levar alguns segundos.')

  useEffect(() => {
    const el = canvas.current!
    let alive = true
    let renderer = ''
    let error: string | null = null
    let pump: Pump | undefined
    let raf = 0
    let count = 0
    let since = performance.now()
    let clock = -WARM
    let finished = false
    const times: number[] = []
    let dispose = () => {}

    const beat = async (frames: number[] = []) => {
      const now = performance.now()
      const fps = (count * 1000) / Math.max(1, now - since)
      count = 0
      since = now
      if (alive) setStats({ fps, left: Math.max(0, seconds - Math.max(0, clock)) })
      try {
        const go = await api('bench.beat', { renderer, fps, progress: Math.max(0, clock) / seconds, frames, error })
        if (!go) pump?.stop()
      } catch {
        // O próximo sinal tenta de novo.
      }
    }

    const run = async () => {
      const gl = createContext(el)
      el.addEventListener('webglcontextlost', (e) => {
        e.preventDefault()
        if (!alive) return
        error = 'lost'
        setMessage('A GPU parou de responder.')
        void beat()
      })
      renderer = rendererName(gl)
      const machine = await Machine.create(gl, width, height, quality)
      if (!alive) return
      const fit = () => {
        el.width = Math.max(64, Math.round(el.clientWidth * devicePixelRatio))
        el.height = Math.max(64, Math.round(el.clientHeight * devicePixelRatio))
      }
      fit()
      const ro = new ResizeObserver(fit)
      ro.observe(el)
      const t0 = performance.now()
      pump = new Pump(
        gl,
        () => machine.draw((performance.now() - t0) / 1000),
        (ms, now) => {
          count++
          clock = (now - t0) / 1000 - WARM
          if (clock <= 0) return
          if (clock <= seconds) times.push(ms)
          else if (!finished) {
            finished = true
            pump?.stop()
            setMessage('Pronto')
            void beat(times.map((t) => Math.round(t * 1000) / 1000))
          }
        },
        { inflight: 2, precise: true },
      )
      pump.start()
      setMessage(null)
      const paint = () => {
        machine.show(el.width, el.height)
        raf = requestAnimationFrame(paint)
      }
      raf = requestAnimationFrame(paint)
      dispose = () => {
        ro.disconnect()
        cancelAnimationFrame(raf)
        pump?.stop()
        gl.getExtension('WEBGL_lose_context')?.loseContext()
      }
      if (import.meta.env.DEV) Object.assign(window, { __machine: machine })
    }

    const id = setInterval(() => !finished && void beat(), BEAT_MS)
    // No modo estrito do React a página monta duas vezes: o adiamento evita criar dois contextos.
    const boot = setTimeout(() => {
      run().catch((e: unknown) => {
        error = e instanceof Error ? e.message : String(e)
        setMessage(error)
        void beat()
      })
    }, 0)
    return () => {
      alive = false
      clearInterval(id)
      clearTimeout(boot)
      dispose()
    }
  }, [width, height, quality, seconds])

  const close = () => void api('bench.stop').catch(() => undefined)
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === 'Escape' && close()
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  }, [])

  return (
    <div className="flex h-full flex-col bg-black">
      <SceneBar
        title="Benchmark da GPU"
        onClose={close}
        items={[
          ['Resolução', `${width}×${height}`],
          ['Qualidade', QUALITY[quality]],
          ['Restante', timer(stats.left)],
          ['FPS', num(stats.fps)],
        ]}
      />
      <div className="flex min-h-0 flex-1 items-center justify-center">
        <div className="relative max-h-full w-full" style={{ aspectRatio: `${width} / ${height}` }}>
          <canvas ref={canvas} className="block h-full w-full" />
          {message && <SceneMessage>{message}</SceneMessage>}
        </div>
      </div>
    </div>
  )
}
