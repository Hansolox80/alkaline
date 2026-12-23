import { useCallback, useEffect, useRef, useState } from 'react'
import { api, errorText, useApi, type Query } from './ipc'
import { toast } from './toast'
import type { Command, Commands } from '@/types/ipc'

/** Comandos de consulta de um trabalho longo: a resposta sempre diz se ele está rodando. */
type JobStatus = { [K in Command]: Commands[K]['res'] extends { running: boolean } ? K : never }[Command]

const call = api as (cmd: Command, args?: unknown) => Promise<unknown>

export interface Job<S> extends Query<S> {
  running: boolean
  busy: boolean
  start: (args?: unknown) => Promise<boolean>
  stop: () => Promise<void>
}

/** Padrão `start` / `status` / `stop`. Consulta rápido enquanto roda e para de consultar quando termina. */
export function useJob<K extends JobStatus>(status: K, start: Command, stop: Command, every = 250): Job<Commands[K]['res']> {
  const [busy, setBusy] = useState(false)
  const [active, setActive] = useState(false)
  const q = useApi(status, undefined, { every: active ? every : undefined })
  const running = (q.data as { running: boolean } | undefined)?.running ?? false
  if (running !== active) setActive(running)
  const crashed = !running && !!(q.data as { crashed?: boolean } | undefined)?.crashed
  const started = useRef(false)
  useEffect(() => {
    // Só avisa sobre um teste iniciado nesta tela, e uma vez.
    if (running) started.current = true
    if (crashed && started.current) {
      started.current = false
      toast.error('Uma falha interna interrompeu o teste. Os detalhes estão em Configurações, no registro de erros.')
    }
  }, [running, crashed])
  const { refresh } = q
  const run = useCallback(
    async (args?: unknown) => {
      setBusy(true)
      try {
        await call(start, args)
        await refresh()
        return true
      } catch (e) {
        toast.error(errorText(e))
        return false
      } finally {
        setBusy(false)
      }
    },
    [start, refresh],
  )
  const cancel = useCallback(async () => {
    try {
      await call(stop)
      await refresh()
    } catch (e) {
      toast.error(errorText(e))
    }
  }, [stop, refresh])
  return { ...q, running, busy, start: run, stop: cancel }
}
