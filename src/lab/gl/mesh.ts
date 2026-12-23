/** Malhas geradas por código, com posição e normal intercaladas. */

export interface Mesh {
  /** x, y, z, nx, ny, nz por vértice. */
  data: Float32Array
  index: Uint32Array
}

class Builder {
  private readonly v: number[] = []
  private readonly i: number[] = []

  vertex(p: number[], n: number[]): number {
    const l = Math.hypot(n[0]!, n[1]!, n[2]!) || 1
    this.v.push(p[0]!, p[1]!, p[2]!, n[0]! / l, n[1]! / l, n[2]! / l)
    return this.v.length / 6 - 1
  }

  /** Quadrilátero a, b, c, d no sentido anti-horário visto de fora. */
  quad(a: number, b: number, c: number, d: number) {
    this.i.push(a, b, c, a, c, d)
  }

  tri(a: number, b: number, c: number) {
    this.i.push(a, b, c)
  }

  build(): Mesh {
    return { data: new Float32Array(this.v), index: new Uint32Array(this.i) }
  }
}

/** Gira um perfil (x ao longo do eixo, r de raio) em volta do eixo X. Com `flat`, cada face lateral é plana. */
export function lathe(profile: [x: number, r: number][], segments: number, flat = false): Mesh {
  const b = new Builder()
  for (let k = 0; k + 1 < profile.length; k++) {
    const [x0, r0] = profile[k]!
    const [x1, r1] = profile[k + 1]!
    const [nx, nr] = [r0 - r1, x1 - x0]
    for (let s = 0; s < segments; s++) {
      const a0 = (s / segments) * 2 * Math.PI
      const a1 = ((s + 1) / segments) * 2 * Math.PI
      const mid = (a0 + a1) / 2
      const at = (x: number, r: number, a: number) => {
        const n = flat ? mid : a
        return b.vertex([x, r * Math.cos(a), r * Math.sin(a)], [nx, nr * Math.cos(n), nr * Math.sin(n)])
      }
      b.quad(at(x0, r0, a0), at(x0, r0, a1), at(x1, r1, a1), at(x1, r1, a0))
    }
  }
  return b.build()
}

/** Pá de turbina: perfil de asa torcido, com a raiz em y = 0 e a ponta em y = 1. */
export function blade(around: number, along: number): Mesh {
  const b = new Builder()
  const point = (u: number, v: number): number[] => {
    const a = u * 2 * Math.PI
    const chord = 0.5 * (1 - 0.35 * v)
    const c = Math.cos(a)
    // Bordo de ataque arredondado e bordo de fuga fino.
    const thick = 0.085 * (1 - 0.45 * v) * Math.sin(a) * (0.62 + 0.38 * c)
    const camber = 0.13 * (1 - c * c)
    const twist = 0.95 - 0.75 * v
    const [x, z] = [c * chord * 0.5, thick + camber * chord]
    return [x * Math.cos(twist) - z * Math.sin(twist), v, x * Math.sin(twist) + z * Math.cos(twist)]
  }
  const e = 1e-3
  for (let j = 0; j <= along; j++) {
    for (let i = 0; i <= around; i++) {
      const [u, v] = [i / around, j / along]
      const [p, du, dv] = [point(u, v), point(u + e, v), point(u, v + e)]
      const [tu, tv] = [du.map((x, k) => x - p[k]!), dv.map((x, k) => x - p[k]!)] as [number[], number[]]
      const n = [tv[1]! * tu[2]! - tv[2]! * tu[1]!, tv[2]! * tu[0]! - tv[0]! * tu[2]!, tv[0]! * tu[1]! - tv[1]! * tu[0]!]
      b.vertex(p, n)
    }
  }
  const row = around + 1
  for (let j = 0; j < along; j++) {
    for (let i = 0; i < around; i++) {
      const a = j * row + i
      b.quad(a, a + row, a + row + 1, a + 1)
    }
  }
  const tip = Array.from({ length: around }, (_, i) => b.vertex(point(i / around, 1), [0, 1, 0]))
  for (let i = 1; i + 1 < around; i++) b.tri(tip[0]!, tip[i + 1]!, tip[i]!)
  return b.build()
}

/** Raio externo do dente em função da posição dentro do passo, de 0 a 1. */
function tooth(f: number, root: number, top: number): number {
  const ramp = (a: number, z: number) => Math.min(1, Math.max(0, (f - a) / (z - a)))
  return root + (top - root) * (ramp(0.1, 0.28) - ramp(0.62, 0.8))
}

/** Engrenagem no plano YZ com furo, dentes chanfrados e alívio entre o cubo e a coroa. Raio médio 1. */
export function gear(teeth: number, width: number, hole: number): Mesh {
  const b = new Builder()
  const per = 20
  const total = teeth * per
  const m = 1.1 / teeth
  const bevel = m * 0.35
  const outline = (i: number, inset: number) => {
    const f = (i % per) / per
    const a = (i / total) * 2 * Math.PI
    const r = tooth(f, 1 - m * 1.25, 1 + m) - inset
    return [r * Math.cos(a), r * Math.sin(a)] as [number, number]
  }
  const h = width / 2
  const ring = (radius: number) => (i: number) => {
    const a = (i / total) * 2 * Math.PI
    return [radius * Math.cos(a), radius * Math.sin(a)] as [number, number]
  }
  type Loop = { x: number; at: (i: number) => [number, number] }
  const rim = 1 - m * 1.25 - 0.09
  const hub = hole + 0.16
  const deep = h * 0.45
  const side: Loop[] = [
    { x: h, at: ring(hole) },
    { x: h, at: ring(hub) },
    { x: deep, at: ring(hub + 0.02) },
    { x: deep, at: ring(rim - 0.02) },
    { x: h, at: ring(rim) },
    { x: h, at: (i) => outline(i, bevel) },
    { x: h - bevel, at: (i) => outline(i, 0) },
  ]
  const mirrored = side.map((l) => ({ ...l, x: -l.x })).reverse()
  const loops = [...side, ...mirrored, side[0]!]
  for (let k = 0; k + 1 < loops.length; k++) {
    const [p, q] = [loops[k]!, loops[k + 1]!]
    for (let i = 0; i < total; i++) {
      const c = [p.at(i), q.at(i), q.at(i + 1), p.at(i + 1)]
      const x = [p.x, q.x, q.x, p.x]
      const v = c.map((c, j) => [x[j]!, c[0], c[1]])
      const [e, f] = [v[1]!.map((n, j) => n - v[0]![j]!), v[3]!.map((n, j) => n - v[0]![j]!)] as [number[], number[]]
      let n = [e[1]! * f[2]! - e[2]! * f[1]!, e[2]! * f[0]! - e[0]! * f[2]!, e[0]! * f[1]! - e[1]! * f[0]!]
      if (Math.hypot(...n) < 1e-9) n = [Math.sign(p.x), 0, 0]
      const [a, d, g, j] = v.map((v) => b.vertex(v, n)) as [number, number, number, number]
      b.quad(a, d, g, j)
    }
  }
  return b.build()
}
