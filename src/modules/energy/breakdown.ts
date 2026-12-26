import { num, watts } from '@/lib/format'
import type { Energy, SensorValue } from '@/types/ipc'

export interface Part {
  /**
   * `measured` has a meter. `assumed` is the base value of the parts without one, `lost` stays in the power supply, and `rest` is what
   * the battery measured beyond the parts.
   */
  kind: 'measured' | 'assumed' | 'lost' | 'rest'
  name?: string
  watts: SensorValue
}

const val = (v: SensorValue) => (v.state === 'available' ? v.value : null)

/** What only the rest tells has the decimals that the numbers around it had: "~4 W" when all of them were whole. */
export const written = (kind: Part['kind'], w: number): string =>
  kind === 'measured' ? watts(w) : `${kind === 'rest' ? '' : '~'}${num(w, 1, 0)} W`

/** The value as the screen writes it. What is left over comes from these, or the list would miss the total by 1 W. */
const shown = (w: number) => (w < 10 ? Math.round(w * 10) / 10 : Math.round(w))

/** Where the watts go. The parts add up to what the PC draws, so that nobody has to trust a number that came from nowhere. */
export function breakdown({ power, components, baseWatts }: Pick<Energy, 'power' | 'components' | 'baseWatts'>): Part[] {
  const parts: Part[] = components.map((c) => ({ kind: 'measured', name: c.name, watts: c.watts }))
  const draw = val(power.drawW)
  if (draw === null) return parts
  const measured = components.reduce((n, c) => n + shown(val(c.watts) ?? 0), 0)
  const add = (kind: Part['kind'], value: number) => {
    if (value > 0.05) parts.push({ kind, watts: { state: 'available', value } })
  }
  if (power.source === 'battery') {
    add('rest', shown(draw) - measured)
  } else {
    add('assumed', baseWatts)
    add('lost', shown(draw) - shown(baseWatts) - measured)
  }
  return parts
}
