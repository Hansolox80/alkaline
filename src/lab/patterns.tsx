/** Padrões estáticos dos testes de monitor. */

const HUES = ['255 255 255', '255 0 0', '0 255 0', '0 0 255']

export function Gradient({ step }: { step: number }) {
  const bands = step === 0 ? 256 : 32
  return (
    <div className="flex h-full flex-col">
      {HUES.map((rgb) => (
        <div key={rgb} className="flex flex-1">
          {Array.from({ length: bands }, (_, i) => {
            const k = i / (bands - 1)
            const [r, g, b] = rgb.split(' ').map((c) => Math.round(Number(c) * k))
            return <span key={i} className="flex-1" style={{ background: `rgb(${r} ${g} ${b})` }} />
          })}
        </div>
      ))}
    </div>
  )
}

/** Quadrados a 1, 2, 3... níveis de distância do preto ou do branco. */
export function Contrast({ step }: { step: number }) {
  const dark = step === 0
  const base = dark ? 0 : 255
  const levels = Array.from({ length: 20 }, (_, i) => i + 1)
  return (
    <div className="grid h-full grid-cols-5 grid-rows-4 gap-[3vh] p-[6vh]" style={{ background: `rgb(${base} ${base} ${base})` }}>
      {levels.map((l) => {
        const v = dark ? l : 255 - l
        return (
          <div key={l} className="num flex items-end justify-end p-3 text-[13px]" style={{ background: `rgb(${v} ${v} ${v})`, color: dark ? '#4a4a4a' : '#b5b5b5' }}>
            {v}
          </div>
        )
      })}
    </div>
  )
}
