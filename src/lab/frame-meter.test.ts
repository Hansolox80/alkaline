import { expect, it } from 'vitest'
import { FrameMeter } from './frame-meter'

it('mede a taxa e conta quadros perdidos', () => {
  const m = new FrameMeter()
  const dt = 1000 / 165
  let t = 0
  for (let i = 0; i < 100; i++) m.push((t += dt))
  expect(m.hz()).toBeCloseTo(165, 1)
  expect(m.dropped).toBe(0)
  // Dois quadros não apareceram.
  expect(m.push((t += dt * 3))).toBe(3)
  expect(m.dropped).toBe(2)
  expect(m.hz()).toBeCloseTo(165, 1)
})

it('ignora pausas longas', () => {
  const m = new FrameMeter()
  for (let i = 0; i < 50; i++) m.push(i * 10)
  expect(m.push(60_000)).toBe(0)
  expect(m.dropped).toBe(0)
  expect(m.hz()).toBeCloseTo(100, 3)
})
