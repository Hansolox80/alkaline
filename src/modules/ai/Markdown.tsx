import { Copy } from 'lucide-react'
import { memo, useMemo } from 'react'
import { cn, IconButton } from '@/components/ui'
import { useI18n } from '@/i18n'
import { copy } from '@/lib/copy'
import { inline, parse, type Block } from './blocks'

/** An answer of a model. It becomes elements, never HTML: the text of a model can hold anything. */
export const Markdown = memo(function Markdown({ text }: { text: string }) {
  const blocks = useMemo(() => parse(text), [text])
  return (
    <div className="selectable flex min-w-0 flex-col gap-3 text-[14px] leading-[22px]">
      {blocks.map((b, i) => (
        <Piece key={i} b={b} />
      ))}
    </div>
  )
})

const DEPTH = ['', 'ml-5', 'ml-10', 'ml-15']
const LEANS = { left: 'text-left', center: 'text-center', right: 'num text-right' }

function Piece({ b }: { b: Block }) {
  const { t } = useI18n()
  switch (b.kind) {
    case 'title':
      return (
        <h3 className="mt-1 font-semibold">
          <Inline text={b.text} />
        </h3>
      )
    case 'text':
    case 'quote':
      return (
        <p className={cn('break-words whitespace-pre-line', b.kind === 'quote' && 'border-l-2 border-line-strong pl-3 text-mute')}>
          <Inline text={b.text} />
        </p>
      )
    case 'line':
      return <hr className="border-line" />
    case 'code':
      return (
        // The button has a place of its own: a long line scrolls beside it, and not under it.
        <div className="flex items-start rounded-lg border border-line bg-track">
          <pre className="min-w-0 flex-1 overflow-x-auto py-3 pl-3.5 font-mono text-[12.5px] leading-5">{b.text}</pre>
          <div className="p-2">
            <IconButton icon={Copy} label={t('ai.common.copy')} onClick={() => void copy(b.text, t('ai.common.copied'))} />
          </div>
        </div>
      )
    case 'list': {
      let n = b.start - 1
      return (
        <ul className="flex flex-col gap-1.5">
          {b.items.map((item, i) => {
            const mark = b.ordered && item.depth === 0 ? `${++n}.` : '•'
            return (
              <li key={i} className={cn('flex gap-2', DEPTH[item.depth])}>
                <span className="num min-w-4 shrink-0 text-right text-mute">{mark}</span>
                <span className="min-w-0 break-words whitespace-pre-line">
                  <Inline text={item.text} />
                </span>
              </li>
            )
          })}
        </ul>
      )
    }
    case 'table':
      return (
        <div className="overflow-x-auto">
          <table className="border-separate border-spacing-0 text-[13px]">
            <thead>
              <tr>
                {b.head.map((c, i) => (
                  <th key={i} className={cn('border-b border-line-strong py-1.5 pr-5 font-medium last:pr-0', LEANS[b.sides[i] ?? 'left'])}>
                    <Inline text={c} />
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {b.rows.map((r, i) => (
                <tr key={i}>
                  {r.map((c, j) => (
                    <td key={j} className={cn('border-b border-line-soft py-1.5 pr-5 align-top last:pr-0', LEANS[b.sides[j] ?? 'left'])}>
                      <Inline text={c} />
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )
  }
}

function Inline({ text }: { text: string }) {
  return inline(text).map((p, i) =>
    p.style === 'strong' ? (
      <strong key={i} className="font-semibold">
        {p.text}
      </strong>
    ) : p.style === 'em' ? (
      <em key={i}>{p.text}</em>
    ) : p.style === 'code' ? (
      <code key={i} className="rounded-[5px] border border-line-soft bg-track px-1 py-px font-mono text-[12.5px]">
        {p.text}
      </code>
    ) : (
      p.text
    ),
  )
}
