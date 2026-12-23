import { useEffect, useRef, useState } from 'react'
import { useI18n, type PlainKey } from '@/i18n'
import { api } from '@/lib/ipc'
import { num, timer } from '@/lib/format'
import type { BenchQuality, BenchSceneOptions } from '@/types/ipc'
import { SceneBar, SceneMessage } from './SceneBar'
import { createContext, rendererName } from './gl/context'
import { Machine } from './gl/machine'
import { Pump } from './gl/pump'

const BEAT_MS = 500
/** Warm-up, outside the measurement: the GPU clock rises and the shaders finish loading. */
const WARM = 3
const QUALITY: Record<BenchQuality, PlainKey> = { low: 'estimate.low', medium: 'estimate.medium', high: 'estimate.high', ultra: 'estimate.ultra' }

/** GPU benchmark. The scene is drawn at the chosen resolution, regardless of the size of the window and of the monitor. */
export default function BenchScene({ options }: { options: unknown }) {
  const { t } = useI18n()
  const { width, height, quality, seconds } = options as BenchSceneOptions
  const canvas = useRef<HTMLCanvasElement>(null)
  const [stats, setStats] = useState({ fps: 0, left: seconds })
  const [message, setMessage] = useState<string | null>(t('lab.preparing'))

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
        // The next beat tries again.
      }
    }

    const run = async () => {
      const gl = createContext(el)
      el.addEventListener('webglcontextlost', (e) => {
        e.preventDefault()
        if (!alive) return
        error = 'lost'
        setMessage(t('lab.gpuLost'))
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
            setMessage(t('lab.done'))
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
    // In React's strict mode the page mounts twice: deferring avoids creating two contexts.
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
        title={t('lab.benchTitle')}
        onClose={close}
        items={[
          [t('system.resolution'), `${width}×${height}`],
          [t('estimate.quality'), t(QUALITY[quality])],
          [t('stability.remaining'), timer(stats.left)],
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
