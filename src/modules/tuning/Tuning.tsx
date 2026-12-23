import { Check, RotateCcw } from 'lucide-react'
import { useState, type ReactNode } from 'react'
import { Badge, Button, Card, Checkbox, Empty, Note, Page, Resolve, Segmented, SensorText, Slider } from '@/components/ui'
import { useApp } from '@/lib/app'
import { fail } from '@/lib/fail'
import { clock, num, temp, watts } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { elevate, go } from '@/lib/nav'
import { useSnapshot } from '@/lib/telemetry'
import { toast } from '@/lib/toast'
import type { GpuTuning } from '@/types/ipc'
import { PRESETS } from './presets'

type Limit = NonNullable<GpuTuning['limit']>

const show = (l: Limit, v: number) => (l.unit === 'watts' ? `${num(v)} W` : l.unit === 'mhz' ? `${v} MHz` : `${v > 0 ? '+' : ''}${num(v)}%`)

/** Quanto do padrão. A escala da AMD já é uma variação sobre ele. */
const share = (l: Limit, v: number) => (l.unit === 'percent' ? 100 + v : (v / l.default) * 100)

export default function TuningPage() {
  const q = useApi('tuning.status')
  return (
    <Page title="Limite da placa de vídeo" subtitle="Menos energia deixa o PC mais frio e silencioso. O FPS cai menos que o consumo.">
      <Resolve q={q} loading="Consultando a placa de vídeo">
        {(rows) =>
          rows.length ? (
            rows.map((r) => <GpuCard key={r.key} r={r} refresh={q.refresh} />)
          ) : (
            <Card>
              <Empty title="Nenhuma placa de vídeo dedicada ajustável">Placas NVIDIA e AMD Radeon aparecem aqui. Vídeo integrado divide o limite de energia com a CPU, e o Modo Eco cuida dele.</Empty>
            </Card>
          )
        }
      </Resolve>
    </Page>
  )
}

function GpuCard({ r, refresh }: { r: GpuTuning; refresh: () => Promise<void> }) {
  const live = useSnapshot()?.gpus.find((g) => r.name.startsWith(g.name) || g.name.startsWith(r.name))
  const l = r.limit
  return (
    <Card title={r.name} action={r.changed && <Badge>Alterado aqui</Badge>}>
      <dl className="num mb-5 grid grid-cols-2 gap-4 sm:grid-cols-4">
        <Reading label="Consumo agora">
          <SensorText value={live?.powerW} format={watts} />
        </Reading>
        <Reading label="Temperatura">
          <SensorText value={live?.temp} format={temp} />
        </Reading>
        <Reading label="Clock">
          <SensorText value={live?.coreMhz} format={clock} />
        </Reading>
        <Reading label="Uso">
          <SensorText value={live?.load} format={(v) => `${num(v)}%`} />
        </Reading>
      </dl>
      {l ? <Limiter key={`${l.current}`} r={r} l={l} refresh={refresh} /> : <Note>{r.note ?? 'O driver desta placa não permite mudar o limite.'}</Note>}
    </Card>
  )
}

const Reading = ({ label, children }: { label: string; children: ReactNode }) => (
  <div>
    <dt className="text-[12.5px] text-mute">{label}</dt>
    <dd className="text-[20px] leading-7 font-semibold">{children}</dd>
  </div>
)

function Limiter({ r, l, refresh }: { r: GpuTuning; l: Limit; refresh: () => Promise<void> }) {
  const elevated = useApp()?.elevated ?? false
  const [v, setV] = useState(l.current)
  const [keep, setKeep] = useState(r.keep)
  const [busy, setBusy] = useState(false)
  const preset = r.levels.find((x) => Math.abs(x.value - v) < l.step / 2)?.id
  const touched = Math.abs(v - l.current) >= l.step / 2 || (keep !== r.keep && r.changed)
  const locked = r.heldBy !== null || !elevated
  const at = ((l.default - l.min) / (l.max - l.min || 1)) * 100

  const send = async (value: number | null) => {
    setBusy(true)
    try {
      await api('tuning.set', { gpu: r.key, value, unit: l.unit, keep: value !== null && keep })
      toast.ok(value === null ? 'A placa voltou ao limite de fábrica.' : `Limite aplicado: ${show(l, value)}.`)
    } catch (e) {
      fail(e)
    }
    await refresh()
    setBusy(false)
  }
  return (
    <>
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div>
          <div className="text-[13px] text-mute">{l.unit === 'mhz' ? 'Clock máximo' : 'Limite de energia'}</div>
          <div className="num text-[30px] leading-10 font-semibold tracking-[-0.02em]">
            {show(l, v)}
            <span className="ml-2.5 text-[14px] font-normal tracking-normal text-mute">{Math.abs(share(l, v) - 100) < 0.5 ? 'padrão de fábrica' : `${num(share(l, v))}% do padrão`}</span>
          </div>
        </div>
        <Segmented
          label="Nível rápido"
          value={preset ?? ''}
          onChange={(id) => setV(r.levels.find((x) => x.id === id)?.value ?? v)}
          options={r.levels.map((x) => ({ value: x.id as string, label: PRESETS[x.id].label, tip: PRESETS[x.id].tip, disabled: locked }))}
        />
      </div>
      <Slider className="mt-5" label={l.unit === 'mhz' ? 'Clock máximo' : 'Limite de energia'} min={l.min} max={l.max} step={l.step} value={v} disabled={locked} onChange={setV} />
      <div className="num relative mt-2 h-5 text-[12.5px] text-mute">
        <span className="absolute left-0">{show(l, l.min)}</span>
        {at > 12 && at < 88 && (
          <span className="absolute -translate-x-1/2" style={{ left: `${at}%` }}>
            Padrão {show(l, l.default)}
          </span>
        )}
        <span className="absolute right-0">{show(l, l.max)}</span>
      </div>
      {l.unit === 'mhz' && <p className="mt-3 text-[13px] text-mute">Esta placa não aceita um limite em watts, comum em notebooks. Limitar o clock tem o mesmo efeito: menos energia e calor.</p>}
      {r.heldBy && (
        <div className="mt-4">
          <Note
            action={
              <Button size="sm" onClick={() => go(r.heldBy!.includes('Eco') ? 'bench.eco' : 'games.profiles')}>
                Abrir
              </Button>
            }
          >
            {r.heldBy}
          </Note>
        </div>
      )}
      {!elevated && (
        <div className="mt-4">
          <Note
            action={
              <Button size="sm" onClick={() => void elevate()}>
                Reiniciar como Admin
              </Button>
            }
          >
            Mudar o limite exige o modo completo.
          </Note>
        </div>
      )}
      <div className="mt-5 flex flex-wrap items-center gap-3 border-t border-line-soft pt-4">
        <label className="mr-auto flex items-center gap-2.5 text-[13px] text-mute">
          <Checkbox label="Manter depois de reiniciar" checked={keep} disabled={locked} onChange={setKeep} />
          Manter depois de reiniciar o PC (com o alkaline abrindo junto em modo completo)
        </label>
        <Button icon={RotateCcw} disabled={locked || busy || (!r.changed && Math.abs(l.current - l.default) < l.step / 2)} onClick={() => void send(null)}>
          Restaurar padrão
        </Button>
        <Button variant="primary" icon={Check} busy={busy} disabled={locked || !touched} onClick={() => void send(v)}>
          Aplicar
        </Button>
      </div>
    </>
  )
}
