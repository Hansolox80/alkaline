import { ArrowRight } from 'lucide-react'
import { useState } from 'react'
import { cn } from '@/components/ui'
import { useI18n } from '@/i18n'
import type { ChangeLine } from '@/types/ipc'

/**
 * What changes in Windows: the name of each thing, its value before and its value after. A long list shows the first `most`
 * and opens on request.
 */
export function Diff({ lines, most = Infinity, className }: { lines: (ChangeLine & { drifted?: boolean })[]; most?: number; className?: string }) {
  const { t } = useI18n()
  const [all, setAll] = useState(false)
  // A button that would only hide one line isn't worth its place.
  const cut = !all && lines.length > most + 1
  return (
    <div className={cn('min-w-0 text-[12.5px] leading-5', className)}>
      <dl className="num" data-raw>
        {(cut ? lines.slice(0, most) : lines).map((l, i) => (
          <div key={i} className="flex min-w-0 items-baseline justify-between gap-4">
            <dt className="min-w-0 flex-1 truncate text-mute" data-tip={l.place ? `${l.place}\\${l.what}` : undefined}>
              {l.what}
            </dt>
            <dd className="flex max-w-[62%] min-w-0 items-baseline gap-1.5">
              <span className="min-w-0 truncate text-mute">{l.before}</span>
              <ArrowRight size={11} className="shrink-0 self-center text-faint" aria-hidden />
              <span className={cn('min-w-0 truncate', l.drifted ? 'text-warn' : 'text-ink')}>{l.after}</span>
            </dd>
          </div>
        ))}
      </dl>
      {cut && (
        <button type="button" onClick={() => setAll(true)} className="text-mute hover:text-ink">
          {t('restore.moreLines', { n: lines.length - most })}
        </button>
      )}
    </div>
  )
}
