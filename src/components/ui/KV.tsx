import type { ReactNode } from 'react'
import { useI18n } from '@/i18n'
import { cn } from './cn'

export type Row = [label: ReactNode, value: ReactNode]

/** List of label/value pairs. Missing values show up as "Not reported". */
export function KV({ rows, cols = 1, className }: { rows: (Row | false | null | undefined)[]; cols?: 1 | 2 | 3; className?: string }) {
  const { t } = useI18n()
  return (
    <dl
      className={cn(
        'grid gap-x-10',
        cols === 2 && 'lg:grid-cols-2',
        cols === 3 && 'lg:grid-cols-2 xl:grid-cols-3',
        className,
      )}
    >
      {rows
        .filter((r): r is Row => Boolean(r))
        .map(([k, v], i) => (
          <div key={i} className={cn('flex min-w-0 items-baseline justify-between gap-4 border-b border-line-soft py-[7px]', cols === 1 && 'last:border-0 last:pb-0')}>
            <dt className="shrink-0 text-mute">{k}</dt>
            {/* A button beside the value doesn't make its row taller than the others. */}
            <dd className="num selectable min-w-0 text-right text-balance wrap-anywhere [&_.boxed]:-my-1">
              {v === null || v === undefined || v === '' ? <span className="text-mute">{t('common.notReported')}</span> : v}
            </dd>
          </div>
        ))}
    </dl>
  )
}
