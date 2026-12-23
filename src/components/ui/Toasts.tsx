import { CircleAlert, CircleCheck, Info, X } from 'lucide-react'
import { useStore } from '@/lib/store'
import { dismiss, toasts } from '@/lib/toast'
import { Button, IconButton } from './Button'
import { cn } from './cn'

const icons = { info: Info, ok: CircleCheck, error: CircleAlert }

export function Toasts() {
  const list = useStore(toasts)
  return (
    <div aria-live="polite" className="pointer-events-none fixed right-5 bottom-5 z-[80] flex w-96 flex-col gap-2">
      {list.map((t) => {
        const Icon = icons[t.kind]
        return (
          <div
            key={t.id}
            className="animate-enter pointer-events-auto flex items-start gap-3 rounded-xl border border-line-strong bg-raised py-2.5 pr-2 pl-3.5 text-[13.5px] shadow-pop"
          >
            <Icon
              size={17}
              strokeWidth={1.9}
              aria-hidden
              className={cn('mt-1.5 shrink-0', t.kind === 'ok' ? 'text-ok-2' : t.kind === 'error' ? 'text-crit' : 'text-fill-2')}
            />
            <div className="selectable min-w-0 flex-1 py-1 break-words">{t.text}</div>
            {t.action && (
              <Button
                size="sm"
                className="mt-0.5"
                onClick={() => {
                  t.action?.run()
                  dismiss(t.id)
                }}
              >
                {t.action.label}
              </Button>
            )}
            <IconButton icon={X} label="Fechar aviso" size={14} className="size-7" onClick={() => dismiss(t.id)} />
          </div>
        )
      })}
    </div>
  )
}
