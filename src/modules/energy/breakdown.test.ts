import { describe, expect, it } from 'vitest'
import type { Energy, SensorValue } from '@/types/ipc'
import { breakdown, written } from './breakdown'

const w = (value: number): SensorValue => ({ state: 'available', value })
const none: SensorValue = { state: 'unsupported' }

const energy = (over: { source?: 'battery' | 'components'; draw: SensorValue; measured: SensorValue; parts: SensorValue[]; base?: number }) =>
  ({
    power: { source: over.source ?? 'components', drawW: over.draw, measuredW: over.measured, missing: [], costHour: none, costMonth: none },
    components: over.parts.map((watts, i) => ({ name: `part ${i}`, watts })),
    baseWatts: over.base ?? 14,
  }) as Pick<Energy, 'power' | 'components' | 'baseWatts'>

const sum = (e: Parameters<typeof breakdown>[0]) => breakdown(e).reduce((n, p) => n + (p.watts.state === 'available' ? p.watts.value : 0), 0)

describe('where the watts go', () => {
  it('adds up to the number of the card when plugged in', () => {
    const e = energy({ draw: w((38 + 14) / 0.85), measured: w(38), parts: [w(28), w(10)] })
    expect(breakdown(e).map((p) => p.kind)).toEqual(['measured', 'measured', 'assumed', 'lost'])
    expect(sum(e)).toBeCloseTo(Math.round(52 / 0.85), 6)
  })

  it('on battery, the rest is what the battery saw and the parts did not say', () => {
    const e = energy({ source: 'battery', draw: w(21), measured: w(21), parts: [w(9), none] })
    expect(breakdown(e).map((p) => p.kind)).toEqual(['measured', 'measured', 'rest'])
    expect(sum(e)).toBeCloseTo(21, 6)
    // Each meter answers at its own instant: a part never shows less than nothing.
    expect(breakdown(energy({ source: 'battery', draw: w(8), measured: w(8), parts: [w(9)] })).map((p) => p.kind)).toEqual(['measured'])
  })

  it('adds up on the screen too, where the watts have no decimals', () => {
    const shown = (e: Parameters<typeof breakdown>[0]) => breakdown(e).map((p) => (p.watts.state === 'available' ? Math.round(p.watts.value) : 0))
    const battery = shown(energy({ source: 'battery', draw: w(155.6), measured: w(155.6), parts: [w(86.4), w(50.3)] }))
    expect(battery).toEqual([86, 50, 20])
    const plugged = shown(energy({ draw: w(100.4), measured: w(40.8), parts: [w(20.4), w(20.4)], base: 45 }))
    expect(plugged.reduce((a, b) => a + b)).toBe(100)
  })

  it('gives no decimals to what is only the rest of whole numbers', () => {
    const texts = (e: Parameters<typeof breakdown>[0]) => breakdown(e).map((p) => written(p.kind, p.watts.state === 'available' ? p.watts.value : 0))
    expect(texts(energy({ draw: w(49.3), measured: w(37), parts: [w(33), w(4)], base: 8 }))).toEqual(['33 W', '4.0 W', '~8 W', '~4 W'])
    expect(texts(energy({ source: 'battery', draw: w(21), measured: w(21), parts: [w(12.2), w(5.2)] }))).toEqual(['12 W', '5.2 W', '3.8 W'])
  })

  it('makes up no part when nothing was measured', () => {
    expect(breakdown(energy({ draw: none, measured: none, parts: [none] })).map((p) => p.kind)).toEqual(['measured'])
  })

  it('leaves out what is zero', () => {
    const e = energy({ draw: w(30), measured: w(30), parts: [w(30)], base: 0 })
    expect(breakdown(e).map((p) => p.kind)).toEqual(['measured'])
  })
})
