import { Copy } from 'lucide-react'
import { useI18n } from '@/i18n'
import { copy } from '@/lib/copy'
import { useFollow } from '@/lib/follow'
import { IconButton } from './Button'
import { cn } from './cn'

/** What another program wrote, line by line. The newest one stays in sight, and a button copies all of them. */
export function Lines({ lines, className }: { lines: readonly string[]; className?: string }) {
  const { t } = useI18n()
  const end = useFollow<HTMLOListElement>()
  return (
    <div className="relative rounded-lg border border-line bg-track">
      <ol
        {...end}
        // The bar and the 2 px beside it make the margin of the other side. The button stays clear of the words and of the bar.
        className={cn('flex flex-col gap-0.5 overflow-y-auto py-3 pr-10 pl-3 font-mono text-[12px] leading-5 break-all text-mute select-text [scrollbar-gutter:stable]', className)}
      >
        {lines.map((line, n) => (
          <li key={n}>{line}</li>
        ))}
      </ol>
      <div className="absolute top-2 right-3">
        <IconButton icon={Copy} label={t('common.copyLog')} onClick={() => void copy(lines.join('\n'), t('common.logCopied'))} />
      </div>
    </div>
  )
}
