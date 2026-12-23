import type { GL } from './context'

/**
 * Envia quadros no ritmo da GPU, sem depender da taxa do monitor. Mantém poucos quadros na fila: o bastante
 * para a GPU nunca ficar parada, mas sem acumular atraso.
 */
export class Pump {
  private readonly queue: WebGLSync[] = []
  private readonly channel = new MessageChannel()
  private timer: ReturnType<typeof setTimeout> | undefined
  private last = 0
  private running = false

  constructor(
    private readonly gl: GL,
    /** Desenha um quadro. */
    private readonly draw: () => void,
    /** Um quadro ficou pronto. `ms` é o tempo desde o anterior. */
    private readonly done: (ms: number, now: number) => void,
    /** `precise` consulta a GPU sem intervalo: mede quadros curtos, mas ocupa um núcleo da CPU. */
    private readonly opts: { inflight: number; precise: boolean },
  ) {
    this.channel.port1.onmessage = this.step
  }

  start() {
    this.running = true
    this.last = performance.now()
    this.step()
  }

  stop() {
    this.running = false
    clearTimeout(this.timer)
    this.channel.port1.close()
    for (const s of this.queue) this.gl.deleteSync(s)
    this.queue.length = 0
  }

  private readonly step = () => {
    const { gl } = this
    if (!this.running || gl.isContextLost()) return
    while (this.queue.length && gl.getSyncParameter(this.queue[0]!, gl.SYNC_STATUS) === gl.SIGNALED) {
      gl.deleteSync(this.queue.shift()!)
      const now = performance.now()
      const ms = now - this.last
      this.last = now
      this.done(ms, now)
      if (!this.running) return
    }
    while (this.queue.length < this.opts.inflight) {
      this.draw()
      const s = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0)
      if (!s) return
      this.queue.push(s)
      gl.flush()
    }
    if (this.opts.precise) this.channel.port2.postMessage(0)
    else this.timer = setTimeout(this.step, 1)
  }
}
