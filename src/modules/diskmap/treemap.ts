/** Distributes areas into blocks as square as possible (the "squarified" algorithm, Bruls and others, 2000). */
export interface Rect {
  x: number
  y: number
  w: number
  h: number
}

/** `sizes` in descending order. Returns one rectangle for each, in the same order. */
export function squarify(sizes: readonly number[], box: Rect): Rect[] {
  const total = sizes.reduce((a, b) => a + b, 0)
  const out: Rect[] = []
  if (total <= 0 || box.w <= 0 || box.h <= 0) return sizes.map(() => ({ x: box.x, y: box.y, w: 0, h: 0 }))
  const scale = (box.w * box.h) / total
  let { x, y, w, h } = box
  let i = 0
  while (i < sizes.length) {
    const side = Math.min(w, h)
    let end = i + 1
    let sum = sizes[i]! * scale
    let worst = ratio(sizes[i]! * scale, sum, side)
    // One more joins the row while the worst shape improves.
    while (end < sizes.length) {
      const next = sum + sizes[end]! * scale
      const r = Math.max(ratio(sizes[i]! * scale, next, side), ratio(sizes[end]! * scale, next, side))
      if (r > worst) break
      sum = next
      worst = r
      end++
    }
    const thick = side > 0 ? sum / side : 0
    let at = 0
    for (; i < end; i++) {
      const len = thick > 0 ? (sizes[i]! * scale) / thick : 0
      out.push(w >= h ? { x, y: y + at, w: thick, h: len } : { x: x + at, y, w: len, h: thick })
      at += len
    }
    if (w >= h) {
      x += thick
      w = Math.max(0, w - thick)
    } else {
      y += thick
      h = Math.max(0, h - thick)
    }
  }
  return out
}

/** The same, with `gap` px between the blocks. There is none after the last ones: together they end where the box does. */
export function spread(sizes: readonly number[], box: Pick<Rect, 'w' | 'h'>, gap: number): Rect[] {
  return squarify(sizes, { x: 0, y: 0, w: box.w + gap, h: box.h + gap }).map((r) => ({ ...r, w: Math.max(0, r.w - gap), h: Math.max(0, r.h - gap) }))
}

/** Ratio of the block of area `a` in a row of area `sum` leaning on the side `side`. 1 is a square. */
function ratio(a: number, sum: number, side: number): number {
  if (a <= 0) return Infinity
  const thick = sum / side
  const len = a / thick
  return Math.max(thick / len, len / thick)
}

/** Room for the padding and the border of a block, in px. */
const FRAME = 14
const wide = (letters: number, font: number) => letters * font * 0.6

/** Whether a name in this block can be recognized. The tooltip always has the whole name. */
export function readable(name: string, width: number, font: number): boolean {
  const n = name.length
  return width > 46 && width - FRAME >= wide(Math.max(n * 0.42, Math.min(n * 0.65, 12)), font)
}

/** Whether the size also fits, without taking room from the name. */
export const fitsBeside = (name: string, width: number, font: number) => width - FRAME >= wide(name.length, font) + 8 + 5.2 * font
