import { Layers, Power, PowerOff } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { Badge, Button, Card, Checkbox, cn, Note, Page, Segmented, sensorReason, SettingRow, Slider, Term, Toggle } from '@/components/ui'
import { setConfig, useConfig } from '@/lib/app'
import { num, pct } from '@/lib/format'
import { api, errorText, liveFrame, useApi, useVisible } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { useSnapshot } from '@/lib/telemetry'
import { toast } from '@/lib/toast'
import type { OverlayConfig, OverlayField, OverlayMetric, OverlayStatus } from '@/types/ipc'

const METRICS: { id: OverlayMetric; label: string }[] = [
  { id: 'fps', label: 'FPS' },
  { id: 'frametime', label: 'Frametime' },
  { id: 'low1', label: '1% e 0,1% low' },
  { id: 'graph', label: 'Gráfico de quadros' },
  { id: 'cpu', label: 'CPU' },
  { id: 'gpu', label: 'GPU' },
  { id: 'ram', label: 'RAM' },
  { id: 'vram', label: 'VRAM' },
]
const FIELDS: { id: OverlayField; label: string }[] = [
  { id: 'load', label: 'Uso' },
  { id: 'temp', label: 'Temperatura' },
  { id: 'power', label: 'Consumo' },
  { id: 'clock', label: 'Clock' },
]
const CORNERS: { id: OverlayConfig['corner']; label: string; at: string }[] = [
  { id: 'tl', label: 'Superior esquerdo', at: 'top-1.5 left-1.5' },
  { id: 'tr', label: 'Superior direito', at: 'top-1.5 right-1.5' },
  { id: 'bl', label: 'Inferior esquerdo', at: 'bottom-1.5 left-1.5' },
  { id: 'br', label: 'Inferior direito', at: 'bottom-1.5 right-1.5' },
]

/** Mantém a ordem fixa das opções, não a dos cliques. */
function toggled<T extends string>(all: { id: T }[], now: T[], id: T, on: boolean): T[] {
  return all.map((x) => x.id).filter((x) => (x === id ? on : now.includes(x)))
}

export default function OverlayPage() {
  const [status, setStatus] = useState<OverlayStatus | null>(null)
  const q = useApi('overlay.status', undefined, { every: 1000 })
  const s = status ?? q.data ?? null
  // Cada resposta nova do backend substitui a do último clique.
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
      title="Overlay"
      subtitle={
        <>
          FPS, temperaturas e uso por cima do jogo, em um <Term k="Overlay">painel</Term> que não recebe cliques
        </>
      }
      action={
        <Button variant={s?.on ? undefined : 'primary'} icon={s?.on ? PowerOff : Power} disabled={!s} onClick={() => void act('overlay.set', !s?.on)}>
          {s?.on ? 'Desligar overlay' : 'Ligar overlay'}
        </Button>
      }
    >
      {s?.on && s.fpsError && (
        <Note
          tone="warn"
          action={
            s.fpsError.code === 'requires_admin' && (
              <Button size="sm" onClick={() => void elevate()}>
                Reiniciar como Admin
              </Button>
            )
          }
        >
          O overlay está ligado, mas sem FPS: {s.fpsError.message}
        </Note>
      )}
      <div className="grid items-start gap-5 xl:grid-cols-[minmax(0,1fr)_minmax(0,1.05fr)]">
        <div className="flex min-w-0 flex-col gap-5">
          <Card title="Aparência">
            <SettingRow title="Posição" hint={CORNERS.find((x) => x.id === c.corner)?.label}>
              <Corners value={c.corner} onChange={(corner) => set({ corner })} />
            </SettingRow>
            <SettingRow title="Tamanho">
              <Segmented
                label="Tamanho"
                value={c.size}
                onChange={(size) => set({ size })}
                options={[
                  { value: 'small', label: 'Pequeno' },
                  { value: 'medium', label: 'Médio' },
                  { value: 'large', label: 'Grande' },
                ]}
              />
            </SettingRow>
            <Opacity value={c.opacity} onCommit={(opacity) => set({ opacity })} />
          </Card>
          <Card title="O que mostrar">
            <div className="grid grid-cols-2 gap-x-6 gap-y-2.5">
              {METRICS.map((m) => (
                <Choice key={m.id} label={m.label} checked={c.metrics.includes(m.id)} onChange={(on) => set({ metrics: toggled(METRICS, c.metrics, m.id, on) })} />
              ))}
            </div>
            <h3 className="mt-5 mb-2.5 text-[13px] text-mute">Nas linhas de CPU e GPU</h3>
            <div className="grid grid-cols-2 gap-x-6 gap-y-2.5">
              {FIELDS.map((f) => (
                <Choice key={f.id} label={f.label} checked={c.fields.includes(f.id)} disabled={!c.metrics.includes('cpu') && !c.metrics.includes('gpu')} onChange={(on) => set({ fields: toggled(FIELDS, c.fields, f.id, on) })} />
              ))}
            </div>
            {cpuTemp && cpuTemp.state !== 'available' && c.metrics.includes('cpu') && c.fields.includes('temp') && <p className="mt-4 text-[13px] text-mute">A temperatura da CPU não aparece no overlay agora. {sensorReason(cpuTemp).replace(/\.?$/, '.')}</p>}
          </Card>
        </div>
        <div className="flex min-w-0 flex-col gap-5">
          <Preview c={c} />
          <Card title="Atalho" action={s?.hotkeyTaken && <Badge tone="warn">Em uso por outro programa</Badge>}>
            <SettingRow title="Ctrl + Shift + O" hint={s?.hotkeyTaken ? 'Outro programa já usa esta combinação. Feche-o e ligue o atalho de novo.' : 'Liga e desliga o overlay de dentro do jogo.'}>
              <Toggle label="Atalho Ctrl + Shift + O" checked={c.hotkey} onChange={(on) => void act('overlay.hotkey', on)} />
            </SettingRow>
          </Card>
        </div>
      </div>
      <Note icon={Layers}>
        Use o jogo em janela sem bordas. Em tela cheia exclusiva, alguns jogos cobrem qualquer painel. O alkaline não injeta código no jogo, então o overlay não interfere no anti-cheat.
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

/** Miniatura da tela com os quatro cantos. */
function Corners({ value, onChange }: { value: OverlayConfig['corner']; onChange: (v: OverlayConfig['corner']) => void }) {
  return (
    <div role="radiogroup" aria-label="Posição" className="relative h-[72px] w-32 rounded-lg border border-line-strong bg-track">
      {CORNERS.map((c) => (
        <button
          key={c.id}
          type="button"
          role="radio"
          aria-checked={value === c.id}
          aria-label={c.label}
          data-tip={c.label}
          onClick={() => onChange(c.id)}
          className={cn('absolute h-6 w-10 rounded-md border transition-colors', c.at, value === c.id ? 'border-transparent bg-fill-2' : 'border-line-strong bg-chosen/60 hover:bg-chosen')}
        />
      ))}
    </div>
  )
}

function Opacity({ value, onCommit }: { value: number; onCommit: (v: number) => void }) {
  const [v, setV] = useState(value)
  useEffect(() => setV(value), [value])
  return (
    <SettingRow title="Opacidade do fundo" hint="O texto continua sempre legível.">
      <Slider className="w-40" label="Opacidade do fundo" min={0.2} max={1} step={0.05} value={v} onChange={setV} onCommit={onCommit} />
      <span className="num w-10 text-right">{pct(v * 100)}</span>
    </SettingRow>
  )
}

/** O backend desenha a prévia no dobro do tamanho, para ficar nítida em telas com escala. */
const SHARP = 2

/** A mesma imagem que vai para a tela, com as leituras deste momento. */
function Preview({ c }: { c: OverlayConfig }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const [dims, setDims] = useState<{ w: number; h: number } | null>(null)
  const visible = useVisible()
  // Qualquer ajuste redesenha na hora.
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
        // Uma imagem perdida não interessa: a próxima chega em seguida.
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
    <Card title="Prévia" subtitle={dims ? `Em tamanho real, cerca de ${num(dims.w * real)} × ${num(dims.h * real)} pixels` : undefined}>
      <div className={cn('overlay-scene flex h-[300px] overflow-hidden rounded-lg p-4', at)}>
        <canvas ref={canvas} role="img" aria-label="Prévia do overlay" className={cn('max-w-none', !dims && 'invisible')} style={dims ? { width: dims.w / SHARP, height: dims.h / SHARP } : undefined} />
        {!dims && <span className="absolute self-center text-[13px] text-mute">Escolha ao menos uma leitura para mostrar.</span>}
      </div>
    </Card>
  )
}
