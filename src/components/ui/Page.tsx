import type { ReactNode } from 'react'
import { cn } from './cn'

/** Cards one below the other, beside another column. The last one takes the room that is left, so that both end together. */
export function Column({ children }: { children: ReactNode }) {
  return <div className="flex min-w-0 flex-col gap-5 [&>:last-child]:grow">{children}</div>
}

/** Standard header and breathing room of every screen. With `fill` it's at least as tall as the window, for a part that takes the room that is left. */
export function Page({ title, subtitle, action, fill, children }: { title: string; subtitle?: ReactNode; action?: ReactNode; fill?: boolean; children: ReactNode }) {
  return (
    <div className={cn('animate-enter mx-auto flex w-full max-w-[1480px] flex-col gap-5 px-[22px] pt-7 pb-10', fill && 'flex-1')}>
      <header className="flex items-end justify-between gap-6">
        <div className="min-w-0">
          <h1 className="text-[26px] leading-8 font-semibold tracking-[-0.01em]">{title}</h1>
          {subtitle && <p className="mt-1 text-[14px] text-mute">{subtitle}</p>}
        </div>
        {action && <div className="flex shrink-0 items-center gap-2">{action}</div>}
      </header>
      {children}
    </div>
  )
}
