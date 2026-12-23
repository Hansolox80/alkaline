import { LoaderCircle, type LucideIcon } from 'lucide-react'
import type { ButtonHTMLAttributes, ReactNode } from 'react'
import { cn } from './cn'

type Variant = 'primary' | 'secondary' | 'ghost' | 'danger'

interface Props extends ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: Variant
  size?: 'sm' | 'md'
  icon?: LucideIcon
  busy?: boolean
  children?: ReactNode
  tip?: string
}

const styles: Record<Variant, string> = {
  primary: 'bg-ink text-canvas border-transparent hover:opacity-90',
  secondary: 'bg-pill text-ink border-line hover:border-line-strong',
  ghost: 'border-transparent text-mute hover:bg-pill-hover hover:text-ink',
  danger: 'border-line bg-pill text-crit hover:border-crit/50',
}

export function Button({
  variant = 'secondary',
  size = 'md',
  icon: Icon,
  busy,
  children,
  className,
  disabled,
  tip,
  ...rest
}: Props) {
  return (
    <button
      type="button"
      disabled={disabled || busy}
      data-tip={tip}
      className={cn(
        'inline-flex shrink-0 items-center justify-center gap-2 rounded-lg border font-medium whitespace-nowrap transition-[background,border-color,opacity] duration-150 disabled:opacity-45',
        size === 'sm' ? 'h-7 px-2.5 text-[12.5px]' : 'h-9 px-3.5 text-[13.5px]',
        styles[variant],
        className,
      )}
      {...rest}
    >
      {busy ? <LoaderCircle size={15} className="animate-spin" /> : Icon && <Icon size={size === 'sm' ? 14 : 16} strokeWidth={1.75} />}
      {children}
    </button>
  )
}

export function IconButton({
  icon: Icon,
  label,
  className,
  size = 16,
  ...rest
}: { icon: LucideIcon; label: string; size?: number } & ButtonHTMLAttributes<HTMLButtonElement>) {
  return (
    <button
      type="button"
      aria-label={label}
      data-tip={label}
      className={cn(
        'inline-flex size-8 shrink-0 items-center justify-center rounded-lg text-mute transition-colors hover:bg-pill-hover hover:text-ink disabled:opacity-45',
        className,
      )}
      {...rest}
    >
      <Icon size={size} strokeWidth={1.75} />
    </button>
  )
}
