import { describe, expect, it } from 'vitest'
import { blade, gear, lathe, type Mesh } from './mesh'

/** Volume com sinal: positivo quando todas as faces apontam para fora. */
function volume({ data, index }: Mesh): number {
  let v = 0
  for (let i = 0; i < index.length; i += 3) {
    const [a, b, c] = [0, 1, 2].map((k) => [...data.subarray(index[i + k]! * 6, index[i + k]! * 6 + 3)]) as [number[], number[], number[]]
    v += (a[0]! * (b[1]! * c[2]! - b[2]! * c[1]!) - a[1]! * (b[0]! * c[2]! - b[2]! * c[0]!) + a[2]! * (b[0]! * c[1]! - b[1]! * c[0]!)) / 6
  }
  return v
}

/** Parte dos triângulos cuja normal média concorda com a ordem dos vértices. */
function agree({ data, index }: Mesh): number {
  let [ok, all] = [0, 0]
  for (let i = 0; i < index.length; i += 3) {
    const at = (k: number, o: number) => [...data.subarray(index[i + k]! * 6 + o, index[i + k]! * 6 + o + 3)]
    const [a, b, c] = [at(0, 0), at(1, 0), at(2, 0)]
    const [e, f] = [b.map((v, j) => v - a[j]!), c.map((v, j) => v - a[j]!)] as [number[], number[]]
    const n = [e[1]! * f[2]! - e[2]! * f[1]!, e[2]! * f[0]! - e[0]! * f[2]!, e[0]! * f[1]! - e[1]! * f[0]!]
    if (Math.hypot(...n) < 1e-10) continue
    const m = at(0, 3).map((v, j) => v + at(1, 3)[j]! + at(2, 3)[j]!)
    all++
    if (n[0]! * m[0]! + n[1]! * m[1]! + n[2]! * m[2]! > 0) ok++
  }
  return ok / all
}

describe('malhas', () => {
  it('cilindro fechado tem volume e normais certos', () => {
    const m = lathe([[-1, 0], [-1, 1], [1, 1], [1, 0]], 256)
    expect(volume(m)).toBeCloseTo(2 * Math.PI, 2)
    expect(agree(m)).toBe(1)
  })
  it('engrenagem é um sólido fechado virado para fora', () => {
    const m = gear(24, 0.4, 0.3)
    expect(volume(m)).toBeGreaterThan(0.5)
    expect(agree(m)).toBe(1)
    expect(m.data.every(Number.isFinite)).toBe(true)
  })
  it('pá tem normais para fora', () => {
    const m = blade(24, 20)
    expect(agree(m)).toBeGreaterThan(0.97)
    expect(Math.max(...m.data.filter((_, i) => i % 6 === 1))).toBeCloseTo(1, 5)
  })
})
