import { useEffect, useState } from 'react'
import { api, useVisible } from './ipc'
import { createStore, useStore } from './store'
import { appStore } from './app'
import type { GpuLive, Point, SensorValue, Snapshot } from '@/types/ipc'

const MAX_POINTS = 900

interface Live {
  snapshot: Snapshot | null
  points: Point[]
  /** O backend parou de responder. */
  stale: boolean
}

export const live = createStore<Live>({ snapshot: null, points: [], stale: false })

/** Consulta única do app inteiro: rodapé, Visão Geral e telas ao vivo leem do mesmo lugar. */
export function useTelemetryLoop(): void {
  const visible = useVisible()
  useEffect(() => {
    if (!visible) return
    let alive = true
    let timer: ReturnType<typeof setTimeout> | undefined
    const tick = async () => {
      const cur = live.get()
      try {
        const since = cur.points.at(-1)?.ts ?? 0
        const r = await api('app.live', { since })
        if (!alive) return
        // Só troca a lista quando chega ponto novo, para não redesenhar gráficos à toa.
        const points = r.points.length ? [...cur.points, ...r.points].slice(-MAX_POINTS) : cur.points
        if (r.snapshot.ts !== cur.snapshot?.ts || cur.stale) {
          live.set({ snapshot: r.snapshot.ts ? r.snapshot : null, points, stale: false })
        }
      } catch {
        if (alive && !cur.stale) live.set({ ...cur, stale: true })
      }
      if (alive) timer = setTimeout(tick, appStore.get()?.config.intervalMs ?? 1000)
    }
    void tick()
    return () => {
      alive = false
      clearTimeout(timer)
    }
  }, [visible])
}

export const useLive = () => useStore(live)
export const useSnapshot = () => useStore(live).snapshot

export function primaryGpu(s: Snapshot | null): GpuLive | undefined {
  return s?.gpus[s.primaryGpu]
}

export const val = (v: SensorValue | undefined | null): number | null => (v?.state === 'available' ? v.value : null)

/** Relógio de 1 s para textos relativos ("há 5 s"). Pausa com a janela oculta. */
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
