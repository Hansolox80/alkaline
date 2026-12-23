import { useEffect, useRef, useState } from 'react'
import { TooltipHost } from '@/components/ui/Tooltip'
import { SensorText } from '@/components/ui'
import { useI18n } from '@/i18n'
import { api } from '@/lib/ipc'
import { num, temp, timer, watts } from '@/lib/format'
import type { StressHud } from '@/types/ipc'
import { SceneBar, SceneMessage } from './SceneBar'
import { createContext, rendererName } from './gl/context'
import { Pump } from './gl/pump'
import { Torus } from './gl/torus'
import { Verifier } from './gl/verify'

const BEAT_MS = 500
const VERIFY_MS = 1000

/** Window of the GPU stress test. The backend decides when to stop; here it only draws and reports the pace. */
export default function StressScene() {
  const { t } = useI18n()
  const canvas = useRef<HTMLCanvasElement>(null)
  const [hud, setHud] = useState<StressHud | null>(null)
  const [stats, setStats] = useState({ fps: 0, checks: 0 })
  const [message, setMessage] = useState<string | null>(t('lab.preparing'))

  useEffect(() => {
    const el = canvas.current!
    let alive = true
    let renderer = ''
    let error: string | null = null
    let pump: Pump | undefined
    let verifier: Verifier | undefined
    let raf = 0
    let frames = 0
    let since = performance.now()
    let dispose = () => {}

    const beat = async () => {
      const now = performance.now()
      const sec = (now - since) / 1000
      const fps = sec > 0 ? frames / sec : 0
      frames = 0
      since = now
      if (alive) setStats({ fps, checks: verifier?.checks ?? 0 })
      try {
        const h = await api('stress.beat', { renderer, fps, frameMs: fps > 0 ? 1000 / fps : 0, checks: verifier?.checks ?? 0, artifacts: verifier?.errors ?? 0, error })
        if (!alive) return
        setHud(h)
        if (!h && fps > 0) pump?.stop()
      } catch {
        // Without an answer from the backend, the next beat tries again.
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
      gl.getExtension('EXT_color_buffer_float')
      const fit = () => {
        const s = Math.min(1, 2560 / (el.clientWidth * devicePixelRatio || 1))
        el.width = Math.max(64, Math.round(el.clientWidth * devicePixelRatio * s))
        el.height = Math.max(64, Math.round(el.clientHeight * devicePixelRatio * s))
      }
      fit()
      const torus = await Torus.create(gl, el.width, el.height)
      verifier = await Verifier.create(gl)
      if (!alive) return
      const check = verifier
      const ro = new ResizeObserver(() => {
        fit()
        torus.resize(el.width, el.height)
      })
      ro.observe(el)
      const t0 = performance.now()
      let nextCheck = t0
      pump = new Pump(
        gl,
        () => {
          const now = performance.now()
          if (now >= nextCheck) {
            nextCheck = now + VERIFY_MS
            check.request()
          }
          torus.draw((now - t0) / 1000)
        },
        (ms) => {
          frames++
          torus.measured(ms)
          check.poll()
        },
        { inflight: 3, precise: false },
      )
      pump.start()
      setMessage(null)
      const paint = () => {
        torus.show()
        raf = requestAnimationFrame(paint)
      }
      raf = requestAnimationFrame(paint)
      dispose = () => {
        ro.disconnect()
        cancelAnimationFrame(raf)
        pump?.stop()
        gl.getExtension('WEBGL_lose_context')?.loseContext()
      }
      if (import.meta.env.DEV) Object.assign(window, { __torus: torus, __verify: check })
    }

    const id = setInterval(() => void beat(), BEAT_MS)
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
  }, [])

  const close = () => void api('stress.stop').catch(() => undefined)
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === 'Escape' && close()
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  }, [])

  return (
    <div className="flex h-full flex-col bg-black">
      <SceneBar
        title={t('lab.stressTitle')}
        onClose={close}
        items={[
          ...(hud
            ? ([
                [t('common.time'), hud.seconds ? `${timer(hud.elapsed)} / ${timer(hud.seconds)}` : timer(hud.elapsed)],
                ['GPU', <SensorText value={hud.gpuTemp} format={temp} />],
                [t('sensors.power'), <SensorText value={hud.gpuW} format={watts} />],
                ['CPU', <SensorText value={hud.cpuTemp} format={temp} />],
              ] as [string, React.ReactNode][])
            : []),
          ['FPS', num(stats.fps)],
          [t('lab.checks'), num(stats.checks)],
        ]}
      />
      <div className="relative min-h-0 flex-1">
        <canvas ref={canvas} className="block h-full w-full" />
        {message && <SceneMessage>{message}</SceneMessage>}
      </div>
      <TooltipHost />
    </div>
  )
}
