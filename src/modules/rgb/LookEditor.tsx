import { useEffect, useRef, useState } from 'react'
import { cn, Select, Slider, TextInput } from '@/components/ui'
import { pct } from '@/lib/format'
import type { RgbEffect, RgbLook } from '@/types/ipc'
import { cleanHex, toHex, toTint } from './color'

export const EFFECTS: { value: RgbEffect; label: string }[] = [
  { value: 'fixed', label: 'Cor fixa' },
  { value: 'breathing', label: 'Respiração' },
  { value: 'rainbow', label: 'Arco-íris' },
  { value: 'cpu_temp', label: 'Temperatura da CPU' },
  { value: 'gpu_temp', label: 'Temperatura da GPU' },
  { value: 'cpu_load', label: 'Carga da CPU' },
  { value: 'audio', label: 'Áudio' },
  { value: 'off', label: 'Apagado' },
]

export const FIRST: RgbLook = { effect: 'fixed', color: '#FFFFFF', brightness: 80, speed: 40 }

const NONE = 'none'
const usesColor = (e: RgbEffect) => e === 'fixed' || e === 'breathing' || e === 'audio'
const usesSpeed = (e: RgbEffect) => e === 'breathing' || e === 'rainbow'
export const isAnimated = (e: RgbEffect) => e !== 'fixed' && e !== 'off'

/** Escala usada pelos efeitos de temperatura e de carga. */
const SCALE: Partial<Record<RgbEffect, string>> = {
  cpu_temp: 'Azul até 40 °C, verde e âmbar no caminho, vermelho a partir de 90 °C.',
  gpu_temp: 'Azul até 40 °C, verde e âmbar no caminho, vermelho a partir de 85 °C.',
  cpu_load: 'Azul com a CPU parada, vermelho a 100%.',
  audio: 'O brilho acompanha o volume que sai na caixa ou no fone.',
}

/**
 * Efeito, cor, brilho e velocidade. As mudanças valem na hora: enquanto a pessoa arrasta, o componente acompanha.
 * `none` = texto da opção que não aplica nada.
 */
export function LookEditor({ look, none, allowed, onChange, label }: { look: RgbLook | null; none?: string; allowed?: ((e: RgbEffect) => boolean) | undefined; onChange: (l: RgbLook | null) => void; label: string }) {
  const [draft, setDraft] = useState(look)
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined)
  const key = JSON.stringify(look)
  // A resposta do backend só substitui o rascunho quando não há mudança a caminho.
  useEffect(() => {
    if (timer.current === undefined) setDraft(look)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key])
  const last = useRef(onChange)
  last.current = onChange
  useEffect(() => () => clearTimeout(timer.current), [])
  const change = (l: RgbLook | null, wait: number) => {
    setDraft(l)
    clearTimeout(timer.current)
    timer.current = setTimeout(() => {
      timer.current = undefined
      last.current(l)
    }, wait)
  }
  const set = (patch: Partial<RgbLook>) => change({ ...(draft ?? FIRST), ...patch }, 90)
  const e = draft?.effect
  const options = [...(none ? [{ value: NONE as RgbEffect | typeof NONE, label: none }] : []), ...EFFECTS.filter((x) => !allowed || allowed(x.value) || x.value === e)]
  return (
    <div className="flex flex-col gap-3.5">
      <div className="flex flex-wrap items-center gap-2.5">
        <Select label={`Efeito: ${label}`} className="min-w-52 flex-1" value={e ?? NONE} options={options} onChange={(v) => (v === NONE ? change(null, 0) : change({ ...(draft ?? FIRST), effect: v }, 0))} />
        {draft && usesColor(draft.effect) && <ColorField label={`Cor: ${label}`} value={draft.color} onChange={(color) => set({ color })} />}
      </div>
      {draft && draft.effect !== 'off' && (
        <div className="grid grid-cols-[auto_minmax(0,1fr)_2.75rem] items-center gap-x-3 gap-y-2.5 text-[13px]">
          <span className="text-mute">Brilho</span>
          <Slider label={`Brilho: ${label}`} min={0} max={100} value={draft.brightness} onChange={(brightness) => set({ brightness })} />
          <span className="num text-right">{pct(draft.brightness)}</span>
          {usesSpeed(draft.effect) && (
            <>
              <span className="text-mute">Velocidade</span>
              <Slider label={`Velocidade: ${label}`} min={1} max={100} value={draft.speed} onChange={(speed) => set({ speed })} />
              <span className="num text-right">{pct(draft.speed)}</span>
            </>
          )}
        </div>
      )}
      {e && SCALE[e] && <p className="text-[13px] text-mute">{SCALE[e]}</p>}
    </div>
  )
}

const QUICK = ['#FFFFFF', '#FFD6A0', '#FF3B30', '#FF9500', '#34C759', '#00C7BE', '#2F7BFF', '#AF52DE']

/** Amostra que abre os ajustes de matiz e saturação. */
export function ColorField({ value, onChange, label }: { value: string; onChange: (hex: string) => void; label: string }) {
  const [open, setOpen] = useState(false)
  const [text, setText] = useState(value)
  const box = useRef<HTMLDivElement>(null)
  const hue = useRef(0)
  const tint = toTint(value, hue.current)
  if (tint.sat > 0) hue.current = tint.hue
  useEffect(() => setText(value), [value])
  useEffect(() => {
    if (!open) return
    const outside = (e: PointerEvent) => {
      if (!box.current?.contains(e.target as Node)) setOpen(false)
    }
    const esc = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(false)
    }
    document.addEventListener('pointerdown', outside)
    document.addEventListener('keydown', esc)
    return () => {
      document.removeEventListener('pointerdown', outside)
      document.removeEventListener('keydown', esc)
    }
  }, [open])
  const pick = (hueNow: number, sat: number) => {
    hue.current = hueNow
    onChange(toHex({ hue: hueNow, sat }))
  }
  const commit = () => {
    const c = cleanHex(text)
    if (c) onChange(c)
    else setText(value)
  }
  return (
    <div ref={box} className="relative">
      <button type="button" aria-label={label} aria-expanded={open} onClick={() => setOpen(!open)} className="flex h-9 items-center gap-2.5 rounded-lg border border-line bg-track px-2.5 hover:border-line-strong">
        <span className="size-4 rounded-full border border-line-strong" style={{ background: value }} />
        <span className="num text-[13px]">{value}</span>
      </button>
      {open && (
        <div className="absolute top-full right-0 z-20 mt-2 w-64 rounded-xl border border-line-strong bg-raised p-4 shadow-pop">
          <div className="mb-4 flex justify-between">
            {QUICK.map((c) => (
              <button key={c} type="button" aria-label={`Usar ${c}`} onClick={() => onChange(c)} className={cn('size-5 rounded-full border', c === value ? 'border-ink' : 'border-line-strong')} style={{ background: c }} />
            ))}
          </div>
          <Strip label="Matiz" max={359} value={tint.hue} onChange={(h) => pick(h, tint.sat || 100)} background="linear-gradient(to right, #f00, #ff0, #0f0, #0ff, #00f, #f0f, #f00)" />
          <Strip label="Saturação" max={100} value={tint.sat} onChange={(s) => pick(hue.current, s)} background={`linear-gradient(to right, #fff, ${toHex({ hue: hue.current, sat: 100 })})`} />
          <TextInput
            aria-label="Código da cor"
            className="num mt-1 w-full"
            maxLength={7}
            value={text}
            onChange={(e) => setText(e.target.value)}
            onBlur={commit}
            onKeyDown={(e) => {
              if (e.key === 'Enter') commit()
            }}
          />
        </div>
      )}
    </div>
  )
}

function Strip({ label, max, value, onChange, background }: { label: string; max: number; value: number; onChange: (v: number) => void; background: string }) {
  return (
    <label className="mb-3 block text-[12.5px] text-mute">
      {label}
      <input type="range" aria-label={label} min={0} max={max} value={value} onChange={(e) => onChange(Number(e.target.value))} className="color-strip mt-1.5" style={{ background }} />
    </label>
  )
}
