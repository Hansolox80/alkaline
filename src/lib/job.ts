import { useCallback, useEffect, useRef, useState } from 'react'
import { useI18n } from '@/i18n'
import { api, errorText, useApi, type Query } from './ipc'
import { toast } from './toast'
import type { Command, Commands } from '@/types/ipc'

/** Query commands of a long job: the answer always says whether it is running. */
type JobStatus = { [K in Command]: Commands[K]['res'] extends { running: boolean } ? K : never }[Command]

const call = api as (cmd: Command, args?: unknown) => Promise<unknown>

export interface Job<S> extends Query<S> {
  running: boolean
  busy: boolean
  start: (args?: unknown) => Promise<boolean>
  stop: () => Promise<void>
}

/** The `start` / `status` / `stop` pattern. Polls quickly while it runs and stops polling when it ends. */
export function useJob<K extends JobStatus>(status: K, start: Command, stop: Command, every = 250): Job<Commands[K]['res']> {
  const { t } = useI18n()
  const [busy, setBusy] = useState(false)
  const [active, setActive] = useState(false)
  const q = useApi(status, undefined, { every: active ? every : undefined })
  const running = (q.data as { running: boolean } | undefined)?.running ?? false
  if (running !== active) setActive(running)
  const crashed = !running && !!(q.data as { crashed?: boolean } | undefined)?.crashed
  const started = useRef(false)
  useEffect(() => {
    // Only reports a test started on this screen, and only once.
    if (running) started.current = true
    if (crashed && started.current) {
      started.current = false
      toast.error(t('toast.jobCrashed'))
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
