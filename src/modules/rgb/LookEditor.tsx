import { useEffect, useRef, useState } from 'react'
import { cn, Select, Slider, TextInput } from '@/components/ui'
import { labeled, t, useI18n, type PlainKey } from '@/i18n'
import { pct, temp } from '@/lib/format'
import type { RgbEffect, RgbLook } from '@/types/ipc'
import { cleanHex, toHex, toTint } from './color'

export const EFFECTS: { value: RgbEffect; label: PlainKey }[] = [
  { value: 'fixed', label: 'rgb.fixed' },
  { value: 'breathing', label: 'rgb.breathing' },
  { value: 'rainbow', label: 'rgb.rainbow' },
  { value: 'cpu_temp', label: 'rgb.cpuTemp' },
  { value: 'gpu_temp', label: 'rgb.gpuTemp' },
  { value: 'cpu_load', label: 'rgb.cpuLoad' },
  { value: 'audio', label: 'rgb.audio' },
  { value: 'off', label: 'rgb.dark' },
]

export const FIRST: RgbLook = { effect: 'fixed', color: '#FFFFFF', brightness: 80, speed: 40 }

const NONE = 'none'
const usesColor = (e: RgbEffect) => e === 'fixed' || e === 'breathing' || e === 'audio'
const usesSpeed = (e: RgbEffect) => e === 'breathing' || e === 'rainbow'
export const isAnimated = (e: RgbEffect) => e !== 'fixed' && e !== 'off'

/** Scale used by the temperature and load effects. */
function scaleOf(e: RgbEffect): string | null {
  if (e === 'cpu_temp') return t('rgb.tempScale', { cool: temp(40), hot: temp(90) })
  if (e === 'gpu_temp') return t('rgb.tempScale', { cool: temp(40), hot: temp(85) })
  if (e === 'cpu_load') return t('rgb.loadScale')
  return e === 'audio' ? t('rgb.audioScale') : null
}

/**
 * Effect, color, brightness and speed. Changes apply right away: the component follows while the control is dragged.
 * `none` is the text of the option that applies nothing.
 */
export function LookEditor({ look, none, allowed, onChange, label }: { look: RgbLook | null; none?: string; allowed?: ((e: RgbEffect) => boolean) | undefined; onChange: (l: RgbLook | null) => void; label: string }) {
  const { t } = useI18n()
  const [draft, setDraft] = useState(look)
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined)
  const key = JSON.stringify(look)
  // The backend's answer only replaces the draft when there is no change on its way.
  useEffect(() => {
    if (timer.current === undefined) setDraft(look)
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
  const scale = e && scaleOf(e)
  const options = [...(none ? [{ value: NONE as RgbEffect | typeof NONE, label: none }] : []), ...labeled(EFFECTS.filter((x) => !allowed || allowed(x.value) || x.value === e))]
  return (
    <div className="flex flex-col gap-3.5">
      <div className="flex flex-wrap items-center gap-2.5">
        <Select label={t('rgb.effectOf', { name: label })} className="min-w-52 flex-1" value={e ?? NONE} options={options} onChange={(v) => (v === NONE ? change(null, 0) : change({ ...(draft ?? FIRST), effect: v }, 0))} />
        {draft && usesColor(draft.effect) && <ColorField label={t('rgb.colorOf', { name: label })} value={draft.color} onChange={(color) => set({ color })} />}
      </div>
      {draft && draft.effect !== 'off' && (
        <div className="grid grid-cols-[auto_minmax(0,1fr)_2.75rem] items-center gap-x-3 gap-y-2.5 text-[13px]">
          <span className="text-mute">{t('rgb.brightness')}</span>
          <Slider label={t('rgb.brightnessOf', { name: label })} min={0} max={100} value={draft.brightness} onChange={(brightness) => set({ brightness })} />
          <span className="num text-right">{pct(draft.brightness)}</span>
          {usesSpeed(draft.effect) && (
            <>
              <span className="text-mute">{t('common.speed')}</span>
              <Slider label={t('rgb.speedOf', { name: label })} min={1} max={100} value={draft.speed} onChange={(speed) => set({ speed })} />
              <span className="num text-right">{pct(draft.speed)}</span>
            </>
          )}
        </div>
      )}
      {scale && <p className="text-[13px] text-mute">{scale}</p>}
    </div>
  )
}

const QUICK = ['#FFFFFF', '#FFD6A0', '#FF3B30', '#FF9500', '#34C759', '#00C7BE', '#2F7BFF', '#AF52DE']

/** Swatch that opens the hue and saturation controls. */
export function ColorField({ value, onChange, label }: { value: string; onChange: (hex: string) => void; label: string }) {
  const { t } = useI18n()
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
      if (e.key !== 'Escape') return
      box.current?.querySelector('button')?.focus()
      setOpen(false)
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
    <div
      ref={box}
      className="relative"
      onBlur={(e) => {
        // The Tab key went on to what is under the controls.
        if (e.relatedTarget && !e.currentTarget.contains(e.relatedTarget)) setOpen(false)
      }}
    >
      <button type="button" aria-label={label} aria-expanded={open} onClick={() => setOpen(!open)} className="flex h-9 items-center gap-2.5 rounded-lg border border-line bg-track px-2.5 hover:border-line-strong">
        <span className="size-4 rounded-full border border-line-strong" style={{ background: value }} />
        <span className="num text-[13px]">{value}</span>
      </button>
      {open && (
        <div className="absolute top-full right-0 z-20 mt-2 w-64 rounded-xl border border-line-strong bg-raised p-4 shadow-pop">
          <div className="mb-4 flex justify-between">
            {QUICK.map((c) => (
              <button key={c} type="button" aria-label={t('rgb.useColor', { color: c })} onClick={() => onChange(c)} className={cn('size-5 rounded-full border', c === value ? 'border-ink' : 'border-line-strong')} style={{ background: c }} />
            ))}
          </div>
          <Strip label={t('rgb.hue')} max={359} value={tint.hue} onChange={(h) => pick(h, tint.sat || 100)} background="linear-gradient(to right, #f00, #ff0, #0f0, #0ff, #00f, #f0f, #f00)" />
          <Strip label={t('rgb.saturation')} max={100} value={tint.sat} onChange={(s) => pick(hue.current, s)} background={`linear-gradient(to right, #fff, ${toHex({ hue: hue.current, sat: 100 })})`} />
          <TextInput
            aria-label={t('rgb.colorCode')}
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
