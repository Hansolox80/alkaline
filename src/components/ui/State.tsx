import { LoaderCircle, Lock, RefreshCw, type LucideIcon } from 'lucide-react'
import type { ReactNode } from 'react'
import { errorCode, errorText, type Query } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { Button } from './Button'
import { cn } from './cn'

export function Empty({ icon: Icon, title, children, action }: { icon?: LucideIcon; title: string; children?: ReactNode; action?: ReactNode }) {
  return (
    <div className="flex flex-1 flex-col items-center justify-center gap-2 px-6 py-10 text-center">
      {Icon && <Icon size={26} strokeWidth={1.4} className="mb-1 text-mute" aria-hidden />}
      <div className="font-medium">{title}</div>
      {children && <div className="max-w-md text-[13px] text-mute">{children}</div>}
      {action && <div className="mt-3">{action}</div>}
    </div>
  )
}

export function Loading({ text = 'Carregando', className }: { text?: string; className?: string }) {
  return (
    <div role="status" className={cn('flex flex-1 items-center justify-center gap-2.5 py-10 text-[13px] text-mute', className)}>
      <LoaderCircle size={16} className="animate-spin" aria-hidden />
      {text}
    </div>
  )
}

/** Erro de um comando. Falta de Admin vira convite para o modo completo. */
export function ErrorNote({ error, onRetry }: { error: unknown; onRetry?: () => void }) {
  if (errorCode(error) === 'requires_admin') {
    return (
      <Empty
        icon={Lock}
        title="Disponível no modo completo"
        action={
          <Button size="sm" onClick={() => void elevate()}>
            Reiniciar como Admin
          </Button>
        }
      >
        {errorText(error)}
      </Empty>
    )
  }
  return (
    <Empty
      title="Não foi possível carregar"
      action={
        onRetry && (
          <Button size="sm" icon={RefreshCw} onClick={onRetry}>
            Tentar de novo
          </Button>
        )
      }
    >
      {errorText(error)}
    </Empty>
  )
}

/** Resolve os três estados de uma consulta: carregando, erro ou conteúdo. */
export function Resolve<T>({ q, children, loading }: { q: Query<T>; children: (d: T) => ReactNode; loading?: string }) {
  if (q.data !== undefined) return <>{children(q.data)}</>
  if (q.error) return <ErrorNote error={q.error} onRetry={() => void q.refresh()} />
  return <Loading {...(loading ? { text: loading } : {})} />
}

/** Aviso discreto em linha dentro de uma tela. */
export function Note({ icon: Icon, tone = 'neutral', children, action }: { icon?: LucideIcon; tone?: 'neutral' | 'warn' | 'crit'; children: ReactNode; action?: ReactNode }) {
  return (
    <div
      className={cn(
        'flex items-center gap-3 rounded-lg border px-3.5 py-2.5 text-[13px]',
        tone === 'neutral' && 'border-line bg-pill-hover/60 text-mute',
        tone === 'warn' && 'border-warn/25 bg-warn/7 text-ink',
        tone === 'crit' && 'border-crit/30 bg-crit/8 text-ink',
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
