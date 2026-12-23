import { useState } from 'react'
import type { Autostart } from '@/types/ipc'
import { fail } from './fail'
import { api, useApi } from './ipc'

/** Opening with Windows. Nothing is written until the person asks. */
export function useAutostart() {
  const q = useApi('app.autostart')
  const [busy, setBusy] = useState(false)
  const mode = q.data?.mode ?? 'off'
  /** The app changed folders, and Windows no longer finds it. */
  const moved = q.data?.moved ?? false
  const set = async (next: Autostart['mode']) => {
    if (next === mode && !moved) return
    setBusy(true)
    try {
      await api('app.setAutostart', { mode: next })
    } catch (e) {
      fail(e)
    }
    await q.refresh()
    setBusy(false)
  }
  return { mode, on: mode !== 'off', moved, busy, set }
}
