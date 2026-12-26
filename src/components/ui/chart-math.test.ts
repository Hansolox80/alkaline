import { describe, expect, it } from 'vitest'
import { besideMark, close, crisp, decimate, firstIn, labelLeft, monotoneTangents, nearest, niceRange, spaced, stepDigits, stretches, timeStep, usualGap } from './chart-math'

describe('smooth curve', () => {
  it("doesn't go past the measured values", () => {
    const x = [0, 1, 2, 3, 4]
    const y = [10, 10, 90, 90, 20]
    const m = monotoneTangents(x, y)
    for (let i = 0; i < x.length - 1; i++) {
      const lo = Math.min(y[i]!, y[i + 1]!)
      const hi = Math.max(y[i]!, y[i + 1]!)
      for (let k = 0; k <= 20; k++) {
        const t = k / 20
        const [h00, h10, h01, h11] = [2 * t ** 3 - 3 * t ** 2 + 1, t ** 3 - 2 * t ** 2 + t, -2 * t ** 3 + 3 * t ** 2, t ** 3 - t ** 2]
        const v = h00! * y[i]! + h10! * m[i]! + h01! * y[i + 1]! + h11! * m[i + 1]!
        expect(v).toBeGreaterThanOrEqual(lo - 1e-9)
        expect(v).toBeLessThanOrEqual(hi + 1e-9)
      }
    }
  })
  it('accepts short series', () => {
    expect(monotoneTangents([], [])).toEqual([])
    expect(monotoneTangents([1], [5])).toEqual([0])
  })
})

describe('axis range', () => {
  it('is round and contains the data', () => {
    const r = niceRange(41, 78, 4)
    expect(r.min).toBeLessThanOrEqual(41)
    expect(r.max).toBeGreaterThanOrEqual(78)
    expect(r.step).toBe(10)
  })
  it('survives constant or missing data', () => {
    const r = niceRange(50, 50, 4)
    expect(r.max).toBeGreaterThan(r.min)
    expect(niceRange(Infinity, -Infinity, 4)).toEqual({ min: 0, max: 1, step: 1 })
  })
  it('writes each label with the decimals of the step, so that no two are the same', () => {
    expect([500, 10, 5, 2, 1].map(stepDigits)).toEqual([0, 0, 0, 0, 0])
    expect([0.5, 0.2, 0.1, 0.05, 0.01, 0.005].map(stepDigits)).toEqual([1, 1, 1, 2, 2, 3])
    for (const hi of [0.0003, 0.004, 0.02, 0.3, 1.4, 7, 40, 900, 12_000]) {
      const { min, max, step } = niceRange(0, hi, 4)
      const labels: string[] = []
      for (let v = min; v <= max + step / 1000; v += step) labels.push(v.toFixed(stepDigits(step)))
      expect(new Set(labels).size, `up to ${hi}: ${labels}`).toBe(labels.length)
    }
  })
})

describe('time divisions', () => {
  it('uses round steps', () => {
    expect(timeStep(120_000, 6)).toBe(20_000)
    expect(timeStep(120_000, 5)).toBe(30_000)
    expect(timeStep(900_000, 6)).toBe(180_000)
    expect(timeStep(300_000, 6)).toBe(60_000)
    expect(timeStep(15_000, 6)).toBe(5_000)
    expect(timeStep(3 * 86_400_000, 2)).toBe(2 * 86_400_000)
  })
})

it('a line ends at a missing value and at a jump in time', () => {
  expect(stretches([0, 1, 2, 3, 100, 101], [1, 2, null, 4, 5, 6], 10)).toEqual([
    [0, 2],
    [3, 4],
    [4, 6],
  ])
  expect(stretches([0, 1, 2], [NaN, 5, null], 10)).toEqual([[1, 2]])
  expect(stretches([], [], 10)).toEqual([])
})

it('a chart of the last minutes begins one point before them, so that its line comes from outside', () => {
  const t = [0, 10, 20, 30, 40]
  expect([-5, 0, 5, 10, 11, 40, 99].map((from) => firstIn(t, from))).toEqual([0, 0, 0, 0, 1, 3, 4])
  expect(firstIn([], 7)).toBe(0)
})

describe('point reduction', () => {
  it('keeps peaks', () => {
    const t = Array.from({ length: 10_000 }, (_, i) => i)
    const v = t.map((i) => (i === 5003 ? 99 : 1))
    const d = decimate(t, v, 400)
    expect(d.t.length).toBeLessThanOrEqual(420)
    expect(Math.max(...(d.v as number[]))).toBe(99)
    expect([...d.t].sort((a, b) => a - b)).toEqual(d.t)
  })

  it('keeps the same points while the chart scrolls, or else the old part of the curve would move at each reading', () => {
    const t = Array.from({ length: 1000 }, (_, i) => 1_700_000_000_000 + i * 1000 + ((i * 37) % 11))
    const v = t.map((_, i) => 50 + 20 * Math.sin(i / 7) + ((i * 7919) % 13))
    const shown = [0, 1, 2, 3, 4, 5].map((from) => decimate(t.slice(from, from + 900), v.slice(from, from + 900), 375).t.filter((x) => x > t[30]! && x < t[870]!))
    expect(shown[0]!.length).toBeGreaterThan(100)
    for (const s of shown) expect(s).toEqual(shown[0])
  })
})

describe('points close together', () => {
  it('need no curve: it would leave the straight lines by a pixel or less', () => {
    const y = Array.from({ length: 400 }, (_, i) => 40 + 30 * Math.sin(i / 9) + ((i * 7919) % 5))
    const x = y.map((_, i) => i * 4)
    expect(close(x.length, x.at(-1)!)).toBe(true)
    const m = monotoneTangents(x, y)
    let far = 0
    for (let i = 0; i < x.length - 1; i++)
      for (let u = 0; u <= 1; u += 0.05) {
        const [d, h] = [y[i + 1]! - y[i]!, x[i + 1]! - x[i]!]
        const curve = (2 * u ** 3 - 3 * u ** 2 + 1) * y[i]! + (u ** 3 - 2 * u ** 2 + u) * h * m[i]! + (3 * u ** 2 - 2 * u ** 3) * y[i + 1]! + (u ** 3 - u ** 2) * h * m[i + 1]!
        far = Math.max(far, Math.abs(curve - (y[i]! + d * u)) / Math.hypot(1, d / h))
      }
    expect(far).toBeLessThan(1)
  })

  it('are only the ones of a full chart, and not the ones of the first minute', () => {
    expect(close(300, 771)).toBe(true)
    expect(close(60, 771)).toBe(false)
    expect(close(2, 771)).toBe(false)
  })
})

it('finds the nearest point', () => {
  expect(nearest([0, 10, 20], 14)).toBe(1)
  expect(nearest([0, 10, 20], 16)).toBe(2)
  expect(nearest([5], 100)).toBe(0)
})

it('the lines of a chart keep the same distance and leave room for their numbers', () => {
  const five = [20, 40, 60, 80, 100]
  expect(spaced(five, 200)).toEqual(five)
  // A short chart has fewer of them.
  expect(spaced(five, 50)).toEqual([20, 60, 100])
  // And never two of them closer than the others at the top.
  expect(spaced([0, 20, 40, 60, 80, 100], 50)).toEqual([0, 40, 80])
  expect(spaced([0, 10, 20, 30, 40, 50, 60, 70], 400)).toEqual([0, 20, 40, 60])
  expect(spaced([0], 50)).toEqual([0])
})

it('the label of a point stays inside the chart, on the side with more room', () => {
  expect(labelLeft(100, 120, 800)).toBe(112)
  expect(labelLeft(700, 120, 800)).toBe(568)
  // A long name in a small chart: no side has room for it, so it covers the line instead of leaving the card.
  expect(labelLeft(186, 209, 380)).toBe(171)
  expect(labelLeft(194, 209, 380)).toBe(0)
  // Wider than the chart itself: at least it starts where the chart does.
  expect(labelLeft(50, 209, 100)).toBe(0)
})

it('the name of a divider stays inside the chart', () => {
  expect(besideMark(100, 60, 40, 800)).toBe(106)
  // A phase that has just begun has its mark at the edge.
  expect(besideMark(795, 60, 40, 800)).toBe(729)
  expect(besideMark(734, 60, 40, 800)).toBe(740)
  expect(besideMark(735, 60, 40, 800)).toBe(669)
  // With no room on either side, it starts where the chart does.
  expect(besideMark(70, 60, 40, 120)).toBe(40)
})

describe('a break in the line', () => {
  const every = (ms: number, n = 40) => Array.from({ length: n }, (_, i) => i * ms)
  it('follows the pace of the readings', () => {
    expect(usualGap(every(1000))).toBe(6000)
    expect(usualGap(every(5010))).toBe(20_040)
    expect(usualGap([])).toBe(6000)
    expect(usualGap([7])).toBe(6000)
  })
  it("doesn't take a pause for the pace", () => {
    const slept = [...every(1000), ...every(1000).map((t) => t + 8 * 3_600_000)]
    expect(usualGap(slept)).toBe(6000)
    // The pace was changed: what counts is the one of now.
    expect(usualGap([...every(1000), ...every(5000).map((t) => t + 45_000)])).toBe(20_000)
  })
})

describe('a thin line of a chart', () => {
  it('covers whole pixels of the screen in every scale', () => {
    for (const scale of [1, 1.25, 1.5, 1.75, 2, 3])
      for (let y = 8; y < 60; y += 0.37) {
        const line = crisp(y, 1, scale)
        const edges = [line.at - line.width / 2, line.at + line.width / 2].map((e) => e * scale)
        for (const e of edges) expect(Math.abs(e - Math.round(e)), `${y} at ${scale}`).toBeLessThan(1e-6)
        expect(Math.abs(line.at - y) * scale).toBeLessThanOrEqual(0.5 + 1e-6)
      }
  })

  it('is as thick as the borders of the cards: a border of 1 px has one pixel at 125% and at 150%, and two at 200%', () => {
    expect([1, 1.25, 1.5, 2].map((scale) => crisp(10, 1, scale).width * scale)).toEqual([1, 1, 1, 2])
  })
})
