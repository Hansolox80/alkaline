/** Distribui áreas em blocos o mais quadrados possível (algoritmo "squarified", Bruls e outros, 2000). */
export interface Rect {
  x: number
  y: number
  w: number
  h: number
}

/** `sizes` em ordem decrescente. Devolve um retângulo para cada um, na mesma ordem. */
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
    // Entra mais um na fileira enquanto o pior formato melhora.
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

/** Proporção do bloco de área `a` em uma fileira de área `sum` encostada no lado `side`. 1 é um quadrado. */
function ratio(a: number, sum: number, side: number): number {
  if (a <= 0) return Infinity
  const thick = sum / side
  const len = a / thick
  return Math.max(thick / len, len / thick)
}
