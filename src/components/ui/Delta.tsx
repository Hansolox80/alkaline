import type { Delta } from '@/lib/compare'
import { num } from '@/lib/format'
import { cn } from './cn'

const TONE = { better: 'text-ok', worse: 'text-crit', same: 'text-mute' }
const WORD = { better: 'melhor', worse: 'pior', same: 'sem mudança relevante' }

/** Diferença percentual com sinal. A cor só aparece quando a mudança é maior que a variação normal. */
export function DeltaText({ value, tip, className }: { value: Delta; tip?: string; className?: string }) {
  const { pct, abs, verdict } = value
  const size = Math.abs(pct ?? 0)
  const sign = size < 0.05 ? '' : pct! > 0 ? '+' : '−'
  const text = pct === null && abs > 0 ? 'novo' : `${sign}${num(size, sign && size < 10 ? 1 : 0)}%`
  return (
    <span className={cn('num whitespace-nowrap', TONE[verdict], className)} data-tip={tip}>
      {text}
      <span className="sr-only"> {WORD[verdict]}</span>
    </span>
  )
}
