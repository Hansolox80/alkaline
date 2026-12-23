/** Mede a taxa real da tela pelos instantes do requestAnimationFrame e conta quadros perdidos. */
export class FrameMeter {
  dropped = 0
  private last: number | null = null
  private gaps: number[] = []

  constructor(private readonly keep = 240) {}

  /** Registra um quadro e devolve quantas atualizações da tela se passaram desde o anterior. */
  push(ts: number): number {
    const prev = this.last
    this.last = ts
    if (prev === null) return 0
    const gap = ts - prev
    // Voltar de outra janela não conta como quadro perdido.
    if (gap <= 0 || gap > 500) return 0
    this.gaps.push(gap)
    if (this.gaps.length > this.keep) this.gaps.shift()
    const hz = this.hz()
    const n = hz === null ? 1 : Math.max(1, Math.round((gap * hz) / 1000))
    if (hz !== null) this.dropped += n - 1
    return n
  }

  /** Mediana dos intervalos; `null` até haver amostras suficientes. */
  hz(): number | null {
    if (this.gaps.length < 30) return null
    const s = [...this.gaps].sort((a, b) => a - b)
    const mid = s[s.length >> 1]!
    // Média só dos quadros regulares: mais precisa que a mediana, sem o efeito dos perdidos.
    const ok = s.filter((g) => Math.abs(g - mid) < mid * 0.25)
    return 1000 / (ok.reduce((a, b) => a + b, 0) / ok.length)
  }
}
