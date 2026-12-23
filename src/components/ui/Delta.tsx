import { useI18n } from '@/i18n'
import type { Delta } from '@/lib/compare'
import { num } from '@/lib/format'
import { cn } from './cn'

const TONE = { better: 'text-ok', worse: 'text-crit', same: 'text-mute' }
const WORD = { better: 'delta.better', worse: 'delta.worse', same: 'delta.same' } as const

/** Signed percentage difference. The color only shows up when the change is larger than the normal variation. */
export function DeltaText({ value, tip, className }: { value: Delta; tip?: string; className?: string }) {
  const { t } = useI18n()
  const { pct, abs, verdict } = value
  const size = Math.abs(pct ?? 0)
  const sign = size < 0.05 ? '' : pct! > 0 ? '+' : '−'
  const text = pct === null && abs > 0 ? t('delta.new') : `${sign}${num(size, sign && size < 10 ? 1 : 0)}%`
  return (
    <span className={cn('num whitespace-nowrap', TONE[verdict], className)} data-tip={tip}>
      {text}
      <span className="sr-only"> {t(WORD[verdict])}</span>
    </span>
  )
}
