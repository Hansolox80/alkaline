import { useEffect } from 'react'
import { t } from '@/i18n'
import type { AiLive } from '@/types/ipc'
import { news, type News } from './ainews'
import { api } from './ipc'
import { go } from './nav'
import { live } from './telemetry'
import { toast } from './toast'

/** Warns, on any screen, that the local AI server is too hot, that it spilled to the RAM or that it closed by itself. */
export function useAiWarnings(): void {
  useEffect(() => {
    let before: AiLive | null = null
    // Each warning appears once for each time that the server is turned on.
    const said = new Set<News>()
    return live.subscribe(() => {
      const { snapshot, stale } = live.get()
      if (!snapshot || stale) return
      const now = snapshot.ai
      const list = news(before, now)
      before = now
      for (const n of list) {
        if (n === 'gone') {
          said.clear()
          void explain()
        } else if (!said.has(n)) {
          said.add(n)
          toast.error(t(`aiwatch.${n}`), { label: t('aiwatch.see'), run: () => go('ai.optimize') })
        }
      }
    })
  }, [])
}

/** Closed by the person, it needs no explanation. */
async function explain(): Promise<void> {
  const s = await api('ai.server').catch(() => null)
  if (s?.phase === 'failed' && s.error) toast.error(s.error, { label: t('aiwatch.see'), run: () => go('ai.engines') })
}
