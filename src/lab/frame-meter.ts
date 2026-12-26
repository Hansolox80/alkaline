/** Measures the real refresh rate from the instants of requestAnimationFrame and counts dropped frames. */
export class FrameMeter {
  dropped = 0
  private last: number | null = null
  private gaps: number[] = []

  constructor(private readonly keep = 240) {}

  /** Records a frame and returns how many screen refreshes went by since the previous one. */
  push(ts: number): number {
    const prev = this.last
    this.last = ts
    if (prev === null) return 0
    const gap = ts - prev
    // Coming back from another window doesn't count as a dropped frame.
    if (gap <= 0 || gap > 500) return 0
    this.gaps.push(gap)
    if (this.gaps.length > this.keep) this.gaps.shift()
    const hz = this.hz()
    const n = hz === null ? 1 : Math.max(1, Math.round((gap * hz) / 1000))
    if (hz !== null) this.dropped += n - 1
    return n
  }

  /** Median of the intervals; `null` until there are enough samples. */
  hz(): number | null {
    if (this.gaps.length < 30) return null
    const s = [...this.gaps].sort((a, b) => a - b)
    const mid = s[s.length >> 1]!
    // Average of the regular frames only: more precise than the median, without the effect of the dropped ones.
    const ok = s.filter((g) => Math.abs(g - mid) < mid * 0.25)
    return 1000 / (ok.reduce((a, b) => a + b, 0) / ok.length)
  }
}

/**
 * Where a block of the motion test is after moving `moved` pixels of the screen, in the pixels of the page. It always
 * stops on a whole pixel of the screen, also after going around: between two of them, the blur would be of the window.
 */
export function place(moved: number, width: number, across: number, dpr: number): number {
  const own = Math.round(width * dpr)
  return ((moved % (Math.round(across * dpr) + own)) - own) / dpr
}
