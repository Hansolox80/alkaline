import { useState } from 'react'
import type { Autostart } from '@/types/ipc'
import { fail } from './fail'
import { api, useApi } from './ipc'
import { opensThis } from './start'

/** Opening with Windows. Nothing is written until the person asks. */
export function useAutostart() {
  const q = useApi('app.autostart')
  const [busy, setBusy] = useState(false)
  const mode = q.data?.mode ?? 'off'
  const other = q.data?.other ?? null
  const set = async (next: Autostart['mode']) => {
    if (next === mode && !other) return
    setBusy(true)
    try {
      await api('app.setAutostart', { mode: next })
    } catch (e) {
      fail(e)
    }
    await q.refresh()
    setBusy(false)
  }
  return { mode, on: opensThis(q.data), other, busy, set }
}
