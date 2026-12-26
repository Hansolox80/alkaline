import { Lock } from 'lucide-react'
import type { ReactNode } from 'react'
import { t, useI18n } from '@/i18n'
import { elevate } from '@/lib/nav'
import { useReading } from '@/lib/telemetry'
import type { SensorValue, Snapshot } from '@/types/ipc'
import { cn } from './cn'

interface Props {
  value: SensorValue | undefined | null
  format: (v: number) => ReactNode
  /** Shows the reason in full instead of only in the tooltip. */
  verbose?: boolean
  className?: string
}

const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1)

/** Text of the state when there is no reading. */
export function sensorReason(v: SensorValue | undefined | null): string {
  switch (v?.state) {
    case 'requires_admin':
      return t('sensor.requiresAdmin')
    case 'unsupported':
      return t('sensor.unsupported')
    case 'unavailable':
      return cap(v.value)
    default:
      return t('sensor.waiting')
  }
}

/** The only way to show a sensor reading: each of the four states has its own look. */
export function SensorText({ value, format, verbose, className }: Props) {
  const { t } = useI18n()
  if (value?.state === 'available') return <span className={cn('num whitespace-nowrap', className)}>{format(value.value)}</span>
  if (value?.state === 'requires_admin') {
    return (
      <button
        type="button"
        onClick={() => void elevate()}
        data-tip={t('sensor.adminTip')}
        // On the line of the words around it: with the lock as the first of the line, it would make the line taller.
        className={cn('inline-flex items-baseline gap-1 text-mute hover:text-ink', className)}
      >
        <Lock size={12} strokeWidth={2} aria-hidden className="self-center" />
        <span className="text-[12.5px] font-normal">{verbose ? t('sensor.requiresAdminShort') : t('sensor.admin')}</span>
      </button>
    )
  }
  const why = sensorReason(value)
  return (
    <span data-tip={why} tabIndex={0} className={cn('text-mute', className)}>
      {verbose ? <span className="block text-[12.5px] font-normal">{why}</span> : '—'}
    </span>
  )
}

/**
 * A sensor of the last reading that follows itself: the rest of the card isn't drawn again with it. Neither is this text,
 * while the number behind it moves less than what is written.
 */
export function LiveText({ of, format, className }: { of: (s: Snapshot) => SensorValue | undefined; format: (v: number) => string; className?: string }) {
  const now = useReading((s) => {
    const v = of(s)
    return v?.state === 'available' ? format(v.value) : v
  })
  if (typeof now === 'string') return <span className={cn('num whitespace-nowrap', className)}>{now}</span>
  return <SensorText value={now} format={format} {...(className && { className })} />
}

/**
 * Headline number of a card. Without a reading, the reason appears in full at text size. `lines` is the room for it, the
 * same as the number's: a reason takes up to two lines, and the card keeps its size.
 */
export function BigSensor({ value, format, lines = 'min-h-10 text-[14px] leading-5' }: { value: SensorValue | undefined | null; format: (v: number) => ReactNode; lines?: string }) {
  if (!value || value.state === 'available') return <SensorText value={value} format={format} />
  return (
    <span className={cn('inline-flex min-w-0 items-center self-center font-normal tracking-normal whitespace-normal', lines)}>
      <SensorText value={value} format={format} verbose />
    </span>
  )
}
