import { expect, it } from 'vitest'
import { FrameMeter, place } from './frame-meter'

it('measures the refresh rate and counts dropped frames', () => {
  const m = new FrameMeter()
  const dt = 1000 / 165
  let t = 0
  for (let i = 0; i < 100; i++) m.push((t += dt))
  expect(m.hz()).toBeCloseTo(165, 1)
  expect(m.dropped).toBe(0)
  // Two frames didn't show up.
  expect(m.push((t += dt * 3))).toBe(3)
  expect(m.dropped).toBe(2)
  expect(m.hz()).toBeCloseTo(165, 1)
})

it('ignores long pauses', () => {
  const m = new FrameMeter()
  for (let i = 0; i < 50; i++) m.push(i * 10)
  expect(m.push(60_000)).toBe(0)
  expect(m.dropped).toBe(0)
  expect(m.hz()).toBeCloseTo(100, 3)
})

it('never leaves a moving block between two pixels of the screen, also after it goes around', () => {
  let worst = 0
  for (const dpr of [1, 1.25, 1.5, 1.75, 2]) {
    // 1366 pixels at 125% are 1092.8 of the page, which the window rounds.
    for (const across of [1093, 1366, 1463, 1536, 2048]) {
      for (let moved = 0; moved < 12_000; moved += 7) {
        const x = place(moved, 220, across, dpr) * dpr
        worst = Math.max(worst, Math.abs(x - Math.round(x)))
      }
    }
  }
  expect(worst).toBeLessThan(1e-6)
})
