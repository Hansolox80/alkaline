import type { HTMLAttributes, ReactNode, TdHTMLAttributes, ThHTMLAttributes } from 'react'
import { ChevronDown, ChevronUp } from 'lucide-react'
import { cn } from './cn'

export function Table({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <div className={cn('min-w-0 overflow-auto', className)}>
      <table className="w-full border-separate border-spacing-0 text-[13px]">{children}</table>
    </div>
  )
}

export function Th({ className, right, ...rest }: { right?: boolean } & ThHTMLAttributes<HTMLTableCellElement>) {
  return (
    <th
      scope="col"
      className={cn(
        'sticky top-0 z-10 border-b border-line bg-(--card-bottom) px-3 py-2 text-[12px] font-medium whitespace-nowrap text-mute first:pl-1 last:pr-1',
        right ? 'text-right' : 'text-left',
        className,
      )}
      {...rest}
    />
  )
}

export interface Sort<K extends string> {
  key: K
  desc: boolean
}

/** Cabeçalho clicável de ordenação. */
export function SortTh<K extends string>({
  k,
  sort,
  onSort,
  right,
  children,
}: {
  k: K
  /** `null` = ordem original. */
  sort: Sort<K> | null
  onSort: (s: Sort<K>) => void
  right?: boolean
  children: ReactNode
}) {
  const on = sort?.key === k
  const Icon = sort?.desc ? ChevronDown : ChevronUp
  return (
    <Th right={right ?? false} aria-sort={on ? (sort.desc ? 'descending' : 'ascending') : 'none'}>
      <button
        type="button"
        onClick={() => onSort({ key: k, desc: on ? !sort.desc : Boolean(right) })}
        className={cn('inline-flex items-center gap-1 hover:text-ink', right && 'flex-row-reverse', on && 'text-ink')}
      >
        {children}
        <Icon size={13} className={on ? '' : 'invisible'} aria-hidden />
      </button>
    </Th>
  )
}

export function Tr({ className, onClick, selected, ...rest }: { selected?: boolean } & HTMLAttributes<HTMLTableRowElement>) {
  return (
    <tr
      onClick={onClick}
      className={cn(selected ? 'bg-pill/70' : onClick && 'hover:bg-pill-hover', className)}
      {...rest}
    />
  )
}

export function Td({ className, right, ...rest }: { right?: boolean } & TdHTMLAttributes<HTMLTableCellElement>) {
  return (
    <td
      className={cn('border-b border-line-soft px-3 py-2 align-middle first:pl-1 last:pr-1', right && 'num text-right whitespace-nowrap', className)}
      {...rest}
    />
  )
}
