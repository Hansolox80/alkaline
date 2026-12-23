import { describe, expect, it } from 'vitest'
import { addPoint, MAX_POINTS, movePoint, percentAt, removePoint, T_MAX, T_MIN, type Point } from './curve'

const C: Point[] = [
  [40, 20],
  [60, 40],
  [80, 100],
]

describe('fan curve', () => {
  it('interpolates between the points and holds at the ends', () => {
    expect(percentAt(C, 10)).toBe(20)
    expect(percentAt(C, 50)).toBe(30)
    expect(percentAt(C, 70)).toBe(70)
    expect(percentAt(C, 95)).toBe(100)
    expect(percentAt([], 50)).toBe(100)
  })

  it("doesn't let a point pass its neighbors or create a drop", () => {
    expect(movePoint(C, 1, 90, 10)[1]).toEqual([79, 20])
    expect(movePoint(C, 1, 10, 120)[1]).toEqual([41, 100])
    expect(movePoint(C, 0, -50, 80)[0]).toEqual([T_MIN, 40])
    expect(movePoint(C, 2, 500, 0)[2]).toEqual([T_MAX, 40])
  })

  it('adds on top of the curve, in the widest gap', () => {
    const r = addPoint(C)!
    expect(r.points).toHaveLength(4)
    expect(r.points[r.index]).toEqual([30, 20])
    const click = addPoint(C, [70, 55])!
    expect(click.index).toBe(2)
    expect(click.points[2]).toEqual([70, 55])
    // A click below the curve can't create a drop.
    expect(addPoint(C, [70, 5])!.points[2]).toEqual([70, 40])
  })

  it('refuses a repeated temperature and a full curve', () => {
    expect(addPoint(C, [60, 90])).toBeNull()
    const full = Array.from({ length: MAX_POINTS }, (_, i): Point => [T_MIN + i * 5, i * 5])
    expect(addPoint(full)).toBeNull()
  })

  it('keeps at least two points', () => {
    expect(removePoint(C, 1)).toHaveLength(2)
    expect(removePoint(C.slice(0, 2), 0)).toHaveLength(2)
  })
})
