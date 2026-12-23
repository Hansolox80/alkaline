import { Layers, Power, PowerOff } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { Badge, Button, Card, Checkbox, cn, Note, Page, Segmented, sensorReason, SettingRow, Slider, Term, Toggle } from '@/components/ui'
import { useI18n, type PlainKey } from '@/i18n'
import { setConfig, useConfig } from '@/lib/app'
import { num, pct } from '@/lib/format'
import { api, errorText, liveFrame, useApi, useVisible } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { useSnapshot } from '@/lib/telemetry'
import { toast } from '@/lib/toast'
import type { OverlayConfig, OverlayField, OverlayMetric, OverlayStatus } from '@/types/ipc'

const METRICS: { id: OverlayMetric; label: PlainKey }[] = [
  { id: 'fps', label: 'blackbox.fps' },
  { id: 'frametime', label: 'overlay.frametime' },
  { id: 'low1', label: 'overlay.lows' },
  { id: 'graph', label: 'overlay.graph' },
  { id: 'cpu', label: 'cpu.name' },
  { id: 'gpu', label: 'gpu.name' },
  { id: 'ram', label: 'ram.name' },
  { id: 'vram', label: 'vram.name' },
]
const FIELDS: { id: OverlayField; label: PlainKey }[] = [
  { id: 'load', label: 'blackbox.usage' },
  { id: 'temp', label: 'sensors.temperature' },
  { id: 'power', label: 'sensors.power' },
  { id: 'clock', label: 'sensors.clock' },
]
const CORNERS: { id: OverlayConfig['corner']; label: PlainKey; at: string }[] = [
  { id: 'tl', label: 'overlay.tl', at: 'top-1.5 left-1.5' },
  { id: 'tr', label: 'overlay.tr', at: 'top-1.5 right-1.5' },
  { id: 'bl', label: 'overlay.bl', at: 'bottom-1.5 left-1.5' },
  { id: 'br', label: 'overlay.br', at: 'bottom-1.5 right-1.5' },
]

/** Keeps the fixed order of the options, not the order of the clicks. */
function toggled<T extends string>(all: { id: T }[], now: T[], id: T, on: boolean): T[] {
  return all.map((x) => x.id).filter((x) => (x === id ? on : now.includes(x)))
}

export default function OverlayPage() {
  const { t, rich } = useI18n()
  const [status, setStatus] = useState<OverlayStatus | null>(null)
  const q = useApi('overlay.status', undefined, { every: 1000 })
  const s = status ?? q.data ?? null
  // Each new answer from the backend replaces the one from the last click.
  useEffect(() => setStatus(null), [q.data])
  const c = useConfig()?.overlay
  const cpuTemp = useSnapshot()?.cpu.temp

  const act = async (cmd: 'overlay.set' | 'overlay.hotkey', on: boolean) => {
    try {
      setStatus(await api(cmd, { on }))
      if (cmd === 'overlay.hotkey') await setConfig({ overlay: { hotkey: on } })
    } catch (e) {
      toast.error(errorText(e))
    }
  }
  if (!c) return null
  const set = (patch: Partial<OverlayConfig>) => void setConfig({ overlay: patch })
  return (
    <Page
      title={t('nav.games.overlay.title')}
      subtitle={rich('overlay.subtitle', { panel: <Term k="Overlay">{t('overlay.panelWord')}</Term> })}
      action={
        <Button variant={s?.on ? undefined : 'primary'} icon={s?.on ? PowerOff : Power} disabled={!s} onClick={() => void act('overlay.set', !s?.on)}>
          {s?.on ? t('overlay.turnOff') : t('overlay.turnOn')}
        </Button>
      }
    >
      {s?.on && s.fpsError && (
        <Note
          tone="warn"
          action={
            s.fpsError.code === 'requires_admin' && (
              <Button size="sm" onClick={() => void elevate()}>
                {t('common.restartAsAdmin')}
              </Button>
            )
          }
        >
          {t('overlay.noFps', { why: s.fpsError.message })}
        </Note>
      )}
      <div className="grid items-start gap-5 xl:grid-cols-[minmax(0,1fr)_minmax(0,1.05fr)]">
        <div className="flex min-w-0 flex-col gap-5">
          <Card title={t('palette.themeHint')}>
            <SettingRow title={t('overlay.position')} hint={t(CORNERS.find((x) => x.id === c.corner)!.label)}>
              <Corners value={c.corner} onChange={(corner) => set({ corner })} />
            </SettingRow>
            <SettingRow title={t('common.size')}>
              <Segmented
                label={t('common.size')}
                value={c.size}
                onChange={(size) => set({ size })}
                options={[
                  { value: 'small', label: t('overlay.small') },
                  { value: 'medium', label: t('overlay.medium') },
                  { value: 'large', label: t('overlay.large') },
                ]}
              />
            </SettingRow>
            <Opacity value={c.opacity} onCommit={(opacity) => set({ opacity })} />
          </Card>
          <Card title={t('overlay.what')}>
            <div className="grid grid-cols-2 gap-x-6 gap-y-2.5">
              {METRICS.map((m) => (
                <Choice key={m.id} label={t(m.label)} checked={c.metrics.includes(m.id)} onChange={(on) => set({ metrics: toggled(METRICS, c.metrics, m.id, on) })} />
              ))}
            </div>
            <h3 className="mt-5 mb-2.5 text-[13px] text-mute">{t('overlay.inRows')}</h3>
            <div className="grid grid-cols-2 gap-x-6 gap-y-2.5">
              {FIELDS.map((f) => (
                <Choice key={f.id} label={t(f.label)} checked={c.fields.includes(f.id)} disabled={!c.metrics.includes('cpu') && !c.metrics.includes('gpu')} onChange={(on) => set({ fields: toggled(FIELDS, c.fields, f.id, on) })} />
              ))}
            </div>
            {cpuTemp && cpuTemp.state !== 'available' && c.metrics.includes('cpu') && c.fields.includes('temp') && <p className="mt-4 text-[13px] text-mute">{t('overlay.noCpuTemp', { why: sensorReason(cpuTemp).replace(/\.?$/, '.') })}</p>}
          </Card>
        </div>
        <div className="flex min-w-0 flex-col gap-5">
          <Preview c={c} />
          <Card title={t('overlay.shortcut')} action={s?.hotkeyTaken && <Badge tone="warn">{t('overlay.taken')}</Badge>}>
            <SettingRow title="Ctrl + Shift + O" hint={s?.hotkeyTaken ? t('overlay.takenHint') : t('overlay.shortcutHint')}>
              <Toggle label={t('overlay.shortcutLabel')} checked={c.hotkey} onChange={(on) => void act('overlay.hotkey', on)} />
            </SettingRow>
          </Card>
        </div>
      </div>
      <Note icon={Layers}>
        {t('overlay.borderless')}
      </Note>
    </Page>
  )
}

function Choice({ label, checked, onChange, disabled }: { label: string; checked: boolean; onChange: (v: boolean) => void; disabled?: boolean }) {
  return (
    <label className={cn('flex items-center gap-2.5', disabled && 'opacity-45')}>
      <Checkbox label={label} checked={checked} onChange={onChange} disabled={disabled} />
      {label}
    </label>
  )
}

/** Thumbnail of the screen with the four corners. */
function Corners({ value, onChange }: { value: OverlayConfig['corner']; onChange: (v: OverlayConfig['corner']) => void }) {
  const { t } = useI18n()
  return (
    <div role="radiogroup" aria-label={t('overlay.position')} className="relative h-[72px] w-32 rounded-lg border border-line-strong bg-track">
      {CORNERS.map((c) => (
        <button
          key={c.id}
          type="button"
          role="radio"
          aria-checked={value === c.id}
          aria-label={t(c.label)}
          data-tip={t(c.label)}
          onClick={() => onChange(c.id)}
          className={cn('absolute h-6 w-10 rounded-md border transition-colors', c.at, value === c.id ? 'border-transparent bg-fill-2' : 'border-line-strong bg-chosen/60 hover:bg-chosen')}
        />
      ))}
    </div>
  )
}

function Opacity({ value, onCommit }: { value: number; onCommit: (v: number) => void }) {
  const { t } = useI18n()
  const [v, setV] = useState(value)
  useEffect(() => setV(value), [value])
  return (
    <SettingRow title={t('overlay.opacity')} hint={t('overlay.opacityHint')}>
      <Slider className="w-40" label={t('overlay.opacity')} min={0.2} max={1} step={0.05} value={v} onChange={setV} onCommit={onCommit} />
      <span className="num w-10 text-right">{pct(v * 100)}</span>
    </SettingRow>
  )
}

/** The backend draws the preview at twice the size, so that it stays sharp on scaled displays. */
const SHARP = 2

/** The same image that goes to the screen, with the readings of this moment. */
function Preview({ c }: { c: OverlayConfig }) {
  const { t } = useI18n()
  const canvas = useRef<HTMLCanvasElement>(null)
  const [dims, setDims] = useState<{ w: number; h: number } | null>(null)
  const visible = useVisible()
  // Any adjustment redraws right away.
  const key = JSON.stringify([c.size, c.opacity, c.metrics, c.fields])
  useEffect(() => {
    if (!visible) return
    let alive = true
    let timer: ReturnType<typeof setTimeout> | undefined
    const draw = async () => {
      try {
        const img = await liveFrame('overlay')
        const el = canvas.current
        if (!alive || !el) return
        if (img) {
          if (el.width !== img.width || el.height !== img.height) Object.assign(el, { width: img.width, height: img.height })
          el.getContext('2d')?.putImageData(img, 0, 0)
        }
        setDims((d) => (img ? (d?.w === img.width && d.h === img.height ? d : { w: img.width, h: img.height }) : null))
      } catch {
        // A lost image doesn't matter: the next one follows right after.
      }
      if (alive) timer = setTimeout(() => void draw(), 1000)
    }
    void draw()
    return () => {
      alive = false
      clearTimeout(timer)
    }
  }, [visible, key])
  const at = { tl: 'items-start justify-start', tr: 'items-start justify-end', bl: 'items-end justify-start', br: 'items-end justify-end' }[c.corner]
  const real = (window.devicePixelRatio || 1) / SHARP
  return (
    <Card title={t('common.preview')} subtitle={dims ? t('overlay.realSize', { w: num(dims.w * real), h: num(dims.h * real) }) : undefined}>
      <div className={cn('overlay-scene flex h-[300px] overflow-hidden rounded-lg p-4', at)}>
        <canvas ref={canvas} role="img" aria-label={t('overlay.previewLabel')} className={cn('max-w-none', !dims && 'invisible')} style={dims ? { width: dims.w / SHARP, height: dims.h / SHARP } : undefined} />
        {!dims && <span className="absolute self-center text-[13px] text-mute">{t('overlay.pickOne')}</span>}
      </div>
    </Card>
  )
}
