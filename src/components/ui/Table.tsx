import { Fragment, type HTMLAttributes, type ReactNode, type TdHTMLAttributes, type ThHTMLAttributes } from 'react'
import { ChevronDown, ChevronUp } from 'lucide-react'
import { cn } from './cn'

/** `end` = what `useGrowing` gives for a list of hundreds. */
export function Table({ children, className, end }: { children: ReactNode; className?: string; end?: ReactNode }) {
  return (
    <div className={cn('scroll-aside -ml-1 min-w-0 pl-1', className)}>
      <table className="w-full border-separate border-spacing-0 text-[13px] leading-5">{children}</table>
      {end}
    </div>
  )
}

export function Th({ className, right, ...rest }: { right?: boolean } & ThHTMLAttributes<HTMLTableCellElement>) {
  return (
    <th
      scope="col"
      className={cn(
        'table-head sticky top-0 z-10 border-b border-line px-3 py-2 text-[12px] font-medium whitespace-nowrap text-mute first:pl-0 last:pr-0',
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

/** Clickable header for sorting. */
export function SortTh<K extends string>({
  k,
  sort,
  onSort,
  right,
  children,
}: {
  k: K
  /** `null` = original order. */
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
        // On the baseline, it would leave room below and stand above the other headers.
        className={cn('inline-flex items-center gap-1 align-top hover:text-ink', right && 'flex-row-reverse', on && 'text-ink')}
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
      // The quietest text would lose its contrast on the lighter background.
      className={cn(
        selected ? 'row-fill [--row:--alpha(var(--pill)/70%)] [&_.text-faint]:text-mute' : onClick && 'hover:row-fill [--row:--alpha(var(--pill-hover)/60%)]',
        className,
      )}
      {...rest}
    />
  )
}

/**
 * The buttons and switches inside (`boxed`) take the place of one line of text, so they don't make the row taller. `grow`
 * takes the width that is left: its text stays in one line, and the tooltip shows what was cut. `sub` adds a quieter line
 * below a name.
 */
export function Td({ className, right, grow, sub, children, ...rest }: { right?: boolean; grow?: boolean; sub?: ReactNode } & TdHTMLAttributes<HTMLTableCellElement>) {
  // What cuts a long text leaves room around it for the ring of the focus.
  const line = (text: ReactNode, look?: string) => <div className={cn(grow ? '-m-1 truncate p-1' : 'whitespace-nowrap', look)}>{text}</div>
  return (
    <td
      className={cn(
        'border-b border-line-soft px-3 py-2 align-middle first:pl-0 last:pr-0 [&_.boxed]:-my-1 [&_.boxed]:align-top [&_.boxed[role=switch]]:-my-px',
        right && 'num text-right whitespace-nowrap',
        grow && 'w-full max-w-0',
        // Without anything to say in the second line, the name goes to the middle, and the row keeps the height of the others.
        sub !== undefined && 'h-[57px]',
        className,
      )}
      {...rest}
    >
      {sub === undefined ? (
        grow ? line(children) : children
      ) : (
        // In a column, the room around each line comes out whole. As blocks, it would be shared, and the row 4 px taller.
        <div className="flex flex-col">
          {line(children, 'font-medium')}
          {sub ? line(sub, 'text-[12.5px] text-mute') : null}
        </div>
      )}
    </td>
  )
}

/** Advice about some rows of a table, below it. Inside the cells it would make those rows taller than the others. */
export function Advice({ items }: { items: { name: string; text: string }[] }) {
  if (items.length === 0) return null
  return (
    <dl className="mt-4 grid grid-cols-[minmax(120px,max-content)_minmax(0,1fr)] gap-x-6 gap-y-2 text-[13px]">
      {items.map((x) => (
        <Fragment key={x.name}>
          <dt className="selectable font-medium">{x.name}</dt>
          <dd className="text-mute">{x.text}</dd>
        </Fragment>
      ))}
    </dl>
  )
}
