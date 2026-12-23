import { CircleAlert, CircleCheck, Info, X } from 'lucide-react'
import { useI18n } from '@/i18n'
import { useStore } from '@/lib/store'
import { dismiss, toasts } from '@/lib/toast'
import { Button, IconButton } from './Button'
import { cn } from './cn'

const icons = { info: Info, ok: CircleCheck, error: CircleAlert }

export function Toasts() {
  const { t } = useI18n()
  const list = useStore(toasts)
  return (
    <div aria-live="polite" className="pointer-events-none fixed right-5 bottom-5 z-[80] flex w-96 flex-col gap-2">
      {list.map((x) => {
        const Icon = icons[x.kind]
        return (
          <div
            key={x.id}
            className="animate-enter pointer-events-auto flex items-start gap-3 rounded-xl border border-line-strong bg-raised py-2.5 pr-2 pl-3.5 text-[13.5px] shadow-pop"
          >
            <Icon
              size={17}
              strokeWidth={1.9}
              aria-hidden
              className={cn('mt-1.5 shrink-0', x.kind === 'ok' ? 'text-ok-2' : x.kind === 'error' ? 'text-crit' : 'text-fill-2')}
            />
            <div className="selectable min-w-0 flex-1 py-1 break-words">{x.text}</div>
            {x.action && (
              <Button
                size="sm"
                className="mt-0.5"
                onClick={() => {
                  x.action?.run()
                  dismiss(x.id)
                }}
              >
                {x.action.label}
              </Button>
            )}
            <IconButton icon={X} label={t('toast.dismiss')} size={14} className="size-7" onClick={() => dismiss(x.id)} />
          </div>
        )
      })}
    </div>
  )
}
