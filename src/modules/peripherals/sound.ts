/** Sons de teste e medidas de nível, sem dependências da tela. */

export const DB_MIN = -96

export function levels(samples: Float32Array): { rms: number; peak: number } {
  let sum = 0
  let peak = 0
  for (const v of samples) {
    sum += v * v
    peak = Math.max(peak, Math.abs(v))
  }
  return { rms: Math.sqrt(sum / (samples.length || 1)), peak }
}

/** dB em relação ao máximo que o microfone consegue registrar (dBFS). */
export const toDb = (v: number) => (v > 0 ? Math.max(DB_MIN, 20 * Math.log10(v)) : DB_MIN)

export type NoiseLevel = 'great' | 'good' | 'fair' | 'loud'
export const noiseLevel = (db: number): NoiseLevel => (db < -65 ? 'great' : db < -52 ? 'good' : db < -42 ? 'fair' : 'loud')

/** A percepção de volume é logarítmica: metade do controle deve soar como metade do volume. */
export const gainOf = (volume: number) => (volume / 100) ** 2 * 0.6

export type Side = 'left' | 'right' | 'both'

/** Entrada ligada só aos canais escolhidos, sem vazar para o outro lado. */
function route(ctx: AudioContext, side: Side, gain: number): { input: GainNode; stop: () => void } {
  const input = ctx.createGain()
  const merger = ctx.createChannelMerger(2)
  input.gain.value = gain
  if (side !== 'right') input.connect(merger, 0, 0)
  if (side !== 'left') input.connect(merger, 0, 1)
  merger.connect(ctx.destination)
  return {
    input,
    stop: () => {
      input.disconnect()
      merger.disconnect()
    },
  }
}

/** Duas notas curtas de um lado só. */
export function chime(ctx: AudioContext, side: Side, gain: number): void {
  const out = route(ctx, side, gain)
  const t = ctx.currentTime + 0.03
  ;[523.25, 783.99].forEach((f, i) => {
    const osc = ctx.createOscillator()
    const env = ctx.createGain()
    const at = t + i * 0.22
    osc.frequency.value = f
    env.gain.setValueAtTime(0, at)
    env.gain.linearRampToValueAtTime(1, at + 0.012)
    env.gain.exponentialRampToValueAtTime(0.001, at + 0.5)
    osc.connect(env).connect(out.input)
    osc.start(at)
    osc.stop(at + 0.55)
    if (i === 1) osc.onended = out.stop
  })
}

export interface Tone {
  setFrequency: (hz: number) => void
  setGain: (g: number) => void
  stop: () => void
}

const FADE = 0.03

/** Tom contínuo. Entradas e saídas suaves evitam estalos que pareceriam defeito da caixa. */
export function tone(ctx: AudioContext, hz: number, gain: number): Tone {
  const out = route(ctx, 'both', 0)
  const osc = ctx.createOscillator()
  osc.frequency.value = hz
  osc.connect(out.input)
  osc.start()
  out.input.gain.setTargetAtTime(gain, ctx.currentTime, FADE)
  osc.onended = out.stop
  return {
    setFrequency: (f) => osc.frequency.setTargetAtTime(f, ctx.currentTime, 0.015),
    setGain: (g) => out.input.gain.setTargetAtTime(g, ctx.currentTime, FADE),
    stop: () => {
      out.input.gain.setTargetAtTime(0, ctx.currentTime, FADE)
      osc.stop(ctx.currentTime + FADE * 6)
    },
  }
}

export const SWEEP = { from: 20, to: 20_000, seconds: 15 }

export const sweepAt = (sec: number) => SWEEP.from * (SWEEP.to / SWEEP.from) ** Math.min(1, Math.max(0, sec / SWEEP.seconds))

export function sweep(ctx: AudioContext, gain: number, onEnd: () => void): Tone {
  const t = tone(ctx, SWEEP.from, gain)
  const out = ctx.currentTime
  // A rampa exponencial percorre cada oitava no mesmo tempo, como o ouvido percebe.
  const timer = setInterval(() => {
    const s = ctx.currentTime - out
    t.setFrequency(sweepAt(s))
    if (s >= SWEEP.seconds) {
      clearInterval(timer)
      t.stop()
      onEnd()
    }
  }, 20)
  return {
    ...t,
    stop: () => {
      clearInterval(timer)
      t.stop()
    },
  }
}
