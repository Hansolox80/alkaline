import { expect, it } from 'vitest'
import type { HwEvent } from '@/types/ipc'
import { untold } from './events'

const events = (...texts: string[]): HwEvent[] => texts.map((text, ts) => ({ ts, text }))
const said = "Corrected error inside the CPU. The system isn't stable under load."

it('the only error of a test was already told by its result', () => {
  expect(untold(events('Corrected error inside the CPU'), said)).toEqual([])
  expect(untold([], said)).toEqual([])
})

it('an error that came many times is written once, with how many', () => {
  expect(untold(events(...Array<string>(40).fill('Corrected error inside the CPU')), said)).toEqual([{ text: 'Corrected error inside the CPU', n: 40 }])
})

it('the others are listed in the order in which they came', () => {
  const all = events('Corrected error inside the CPU', 'Corrected error on the PCIe bus', 'Corrected error in RAM', 'Corrected error on the PCIe bus')
  expect(untold(all, said)).toEqual([
    { text: 'Corrected error on the PCIe bus', n: 2 },
    { text: 'Corrected error in RAM', n: 1 },
  ])
})
