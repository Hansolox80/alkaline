import { LoaderCircle, Lock, RefreshCw, type LucideIcon } from 'lucide-react'
import type { ReactNode } from 'react'
import { useI18n } from '@/i18n'
import { errorCode, errorText, type Query } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { Button } from './Button'
import { cn } from './cn'

export function Empty({ icon: Icon, title, children, action }: { icon?: LucideIcon; title: string; children?: ReactNode; action?: ReactNode }) {
  return (
    <div className="flex flex-1 flex-col items-center justify-center gap-2 px-6 py-10 text-center text-balance">
      {Icon && <Icon size={26} strokeWidth={1.4} className="mb-1 text-mute" aria-hidden />}
      <div className="font-medium">{title}</div>
      {children && <div className="max-w-md text-[13px] text-mute">{children}</div>}
      {action && <div className="mt-3">{action}</div>}
    </div>
  )
}

export function Loading({ text, className }: { text?: string; className?: string }) {
  const { t } = useI18n()
  return (
    <div role="status" className={cn('flex flex-1 items-center justify-center gap-2.5 py-10 text-[13px] text-mute', className)}>
      <LoaderCircle size={16} className="animate-spin" aria-hidden />
      {text ?? t('state.loading')}
    </div>
  )
}

/** Error of a command. A missing Admin right becomes an invitation to Full Mode. */
export function ErrorNote({ error, onRetry }: { error: unknown; onRetry?: () => void }) {
  const { t } = useI18n()
  if (errorCode(error) === 'requires_admin') {
    return (
      <Empty
        icon={Lock}
        title={t('state.fullModeOnly')}
        action={
          <Button size="sm" onClick={() => void elevate()}>
            {t('common.restartAsAdmin')}
          </Button>
        }
      >
        {errorText(error)}
      </Empty>
    )
  }
  return (
    <Empty
      title={t('state.loadFailed')}
      action={
        onRetry && (
          <Button size="sm" icon={RefreshCw} onClick={onRetry}>
            {t('common.tryAgain')}
          </Button>
        )
      }
    >
      {errorText(error)}
    </Empty>
  )
}

/** Handles the three states of a query: loading, error or content. */
export function Resolve<T>({ q, children, loading }: { q: Query<T>; children: (d: T) => ReactNode; loading?: string }) {
  if (q.data !== undefined) return <>{children(q.data)}</>
  if (q.error) return <ErrorNote error={q.error} onRetry={() => void q.refresh()} />
  return <Loading {...(loading ? { text: loading } : {})} />
}

/** Quiet inline notice inside a screen. */
export function Note({ icon: Icon, tone = 'neutral', children, action }: { icon?: LucideIcon; tone?: 'neutral' | 'warn' | 'crit'; children: ReactNode; action?: ReactNode }) {
  return (
    <div
      className={cn(
        'flex items-center gap-3 rounded-lg border px-3.5 py-2.5 text-[13px]',
        tone === 'neutral' && 'border-line bg-pill-hover/60 text-mute',
        tone === 'warn' && 'border-line bg-pill-hover/60 text-ink',
        tone === 'crit' && 'border-crit/30 bg-pill-hover/60 text-ink',
      )}
    >
      {Icon && (
        <Icon size={16} strokeWidth={1.8} aria-hidden className={cn('shrink-0', tone === 'warn' && 'text-warn', tone === 'crit' && 'text-crit')} />
      )}
      <div className="min-w-0 flex-1">{children}</div>
      {action}
    </div>
  )
}
