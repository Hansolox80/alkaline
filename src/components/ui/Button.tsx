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
        'boxed inline-flex shrink-0 items-center justify-center gap-2 rounded-lg border font-medium whitespace-nowrap transition-[background,border-color,opacity] duration-150 disabled:opacity-45',
        size === 'sm' ? 'h-7 px-2.5 text-[12.5px]' : 'h-9 px-3.5 text-[13.5px]',
        variant === 'ghost' && (size === 'sm' ? 'bare [--bare:11px]' : 'bare [--bare:15px]'),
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

/** As tall as what is beside it: `md` with inputs and normal buttons, `sm` with small buttons and texts, `xs` inside a chip. */
export function IconButton({
  icon: Icon,
  label,
  className,
  size = 'sm',
  ...rest
}: { icon: LucideIcon; label: string; size?: 'xs' | 'sm' | 'md' } & ButtonHTMLAttributes<HTMLButtonElement>) {
  return (
    <button
      type="button"
      aria-label={label}
      data-tip={label}
      className={cn(
        'boxed bare inline-flex shrink-0 items-center justify-center rounded-lg text-mute transition-colors hover:bg-pill-hover hover:text-ink disabled:opacity-45',
        { xs: 'size-6 [--bare:5.5px]', sm: 'size-7 [--bare:6.5px]', md: 'size-9 [--bare:10px]' }[size],
        className,
      )}
      {...rest}
    >
      <Icon size={{ xs: 13, sm: 15, md: 16 }[size]} strokeWidth={1.75} />
    </button>
  )
}
