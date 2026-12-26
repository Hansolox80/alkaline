import { CircleAlert, CircleCheck, Info, X } from 'lucide-react'
import { useLayoutEffect, useRef } from 'react'
import { useI18n } from '@/i18n'
import { useStore } from '@/lib/store'
import { dismiss, toasts } from '@/lib/toast'
import { Button, IconButton } from './Button'
import { cn } from './cn'
import { onTop } from './Tooltip'

const icons = { info: Info, ok: CircleCheck, error: CircleAlert }

export function Toasts() {
  const { t } = useI18n()
  const list = useStore(toasts)
  const box = useRef<HTMLDivElement>(null)
  const newest = list.at(-1)?.id
  // Open from the start, so that a screen reader follows it. A message that arrives with a dialog open goes above it.
  useLayoutEffect(() => {
    if (box.current && (!box.current.matches(':popover-open') || document.querySelector('dialog[open]'))) onTop(box.current)
  }, [newest])
  return (
    <div ref={box} popover="manual" aria-live="polite" className="pointer-events-none inset-auto right-5 bottom-5 w-96 overflow-visible bg-transparent text-ink">
      <div className="flex flex-col gap-2">
        {list.map((x) => {
          const Icon = icons[x.kind]
          return (
            <div
              key={x.id}
              className="flush-end animate-enter pointer-events-auto flex items-start gap-3 rounded-xl border border-line-strong bg-raised px-3.5 py-2.5 text-[13.5px] shadow-pop"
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
                  onClick={() => {
                    x.action?.run()
                    dismiss(x.id)
                  }}
                >
                  {x.action.label}
                </Button>
              )}
              <IconButton icon={X} label={t('toast.dismiss')} onClick={() => dismiss(x.id)} />
            </div>
          )
        })}
      </div>
    </div>
  )
}
