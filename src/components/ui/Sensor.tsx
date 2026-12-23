import { Lock } from 'lucide-react'
import type { ReactNode } from 'react'
import { elevate } from '@/lib/nav'
import type { SensorValue } from '@/types/ipc'
import { cn } from './cn'

interface Props {
  value: SensorValue | undefined | null
  format: (v: number) => ReactNode
  /** Mostra o motivo por extenso em vez de só no tooltip. */
  verbose?: boolean
  className?: string
}

const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1)

/** Texto do estado quando não há leitura. */
export function sensorReason(v: SensorValue | undefined | null): string {
  switch (v?.state) {
    case 'requires_admin':
      return 'Disponível no modo completo (Administrador)'
    case 'unsupported':
      return 'Este hardware não informa este dado'
    case 'unavailable':
      return cap(v.value)
    default:
      return 'Aguardando leitura'
  }
}

/** Única forma de exibir leitura de sensor: os quatro estados têm aparência própria. */
export function SensorText({ value, format, verbose, className }: Props) {
  if (value?.state === 'available') return <span className={cn('num', className)}>{format(value.value)}</span>
  if (value?.state === 'requires_admin') {
    return (
      <button
        type="button"
        onClick={() => void elevate()}
        data-tip="Exige o modo completo. Clique para reabrir como Administrador."
        className={cn('inline-flex items-center gap-1 text-mute hover:text-ink', className)}
      >
        <Lock size={12} strokeWidth={2} aria-hidden />
        <span className="text-[12.5px] font-normal">{verbose ? 'Requer Admin' : 'Admin'}</span>
      </button>
    )
  }
  const why = sensorReason(value)
  return (
    <span data-tip={why} tabIndex={0} className={cn('text-mute', className)}>
      {verbose ? <span className="text-[12.5px] font-normal">{why}</span> : '—'}
    </span>
  )
}

/** Número de destaque de um cartão. Sem leitura, o motivo aparece por extenso em tamanho de texto. */
export function BigSensor({ value, format }: { value: SensorValue | undefined | null; format: (v: number) => ReactNode }) {
  if (!value || value.state === 'available') return <SensorText value={value} format={format} />
  return (
    <span className="inline-flex min-h-10 items-center text-[14px] leading-5 font-normal tracking-normal">
      <SensorText value={value} format={format} verbose />
    </span>
  )
}
