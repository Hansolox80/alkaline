import { Flame, MemoryStick } from 'lucide-react'
import { Button, Note } from '@/components/ui'
import { useI18n } from '@/i18n'
import { mem, temp } from '@/lib/format'
import { go, useTab } from '@/lib/nav'
import type { AiServer } from '@/types/ai'

/** The server is too hot or its model spilled to the RAM, with the reason and what to do. */
export function ServerAlerts({ s }: { s: Pick<AiServer, 'hot' | 'spill'> | undefined }) {
  const { t } = useI18n()
  const here = useTab() === 'ai.optimize'
  if (!s?.hot && !s?.spill) return null
  return (
    <div className="flex flex-col gap-2" role="alert">
      {s.hot && (
        <Note
          tone="crit"
          icon={Flame}
          action={
            !here && (
              <Button size="sm" onClick={() => go('ai.optimize')}>
                {t('ai.guard.see')}
              </Button>
            )
          }
        >
          {t(s.hot.gpu ? 'ai.guard.hotGpu' : 'ai.guard.hotCpu', { temp: temp(s.hot.temp), limit: temp(s.hot.limit) })}
        </Note>
      )}
      {s.spill && (
        <Note tone="warn" icon={MemoryStick}>
          {t('ai.spill.now', { size: mem(s.spill) })} {t('ai.spill.fix')}
        </Note>
      )}
    </div>
  )
}
