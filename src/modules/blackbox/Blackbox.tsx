import { ArrowLeft, History, Power, Trash2 } from 'lucide-react'
import { useMemo, useState } from 'react'
import {
  Badge,
  Button,
  Card,
  Empty,
  Legend,
  LineChart,
  Loading,
  Note,
  Page,
  Resolve,
  Segmented,
  SettingRow,
  SeverityIcon,
  Toggle,
  ask,
  type ChartSeries,
} from '@/components/ui'
import { ago, dateTime, duration, num, plural, time } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { useLive, useNow } from '@/lib/telemetry'
import { toast } from '@/lib/toast'
import type { Anomaly, BlackboxSeries } from '@/types/ipc'

const GROUPS = {
  temp: {
    label: 'Temperaturas',
    unit: '°C',
    tracks: [
      ['cpuTemp', 'CPU'],
      ['gpuTemp', 'GPU'],
      ['gpuHotspot', 'Hotspot'],
    ],
  },
  load: {
    label: 'Uso',
    unit: '%',
    tracks: [
      ['cpuLoad', 'CPU'],
      ['gpuLoad', 'GPU'],
      ['ramLoad', 'RAM'],
      ['vramLoad', 'VRAM'],
    ],
  },
  clock: {
    label: 'Clocks',
    unit: 'MHz',
    tracks: [
      ['cpuClock', 'CPU'],
      ['gpuClock', 'GPU'],
    ],
  },
  power: {
    label: 'Energia',
    unit: 'W',
    tracks: [
      ['wallPower', 'Total'],
      ['cpuPower', 'CPU'],
      ['gpuPower', 'GPU'],
    ],
  },
  fps: { label: 'FPS', unit: 'FPS', tracks: [['fps', 'FPS']] },
} as const satisfies Record<string, { label: string; unit: string; tracks: readonly (readonly [keyof BlackboxSeries, string])[] }>

type GroupId = keyof typeof GROUPS
const IDS = Object.keys(GROUPS) as GroupId[]

const KINDS: Record<Anomaly['kind'], (peak: number) => string> = {
  cpu_hot: (p) => `CPU chegou a ${num(p)} °C`,
  gpu_hot: (p) => `GPU chegou a ${num(p)} °C`,
  hotspot_hot: (p) => `Hotspot da GPU chegou a ${num(p)} °C`,
  ram_full: (p) => `RAM com ${num(p)}% em uso`,
  vram_full: (p) => `VRAM com ${num(p)}% em uso`,
}

function Tracks({ data, height, marks, clock }: { data: BlackboxSeries; height: number; marks?: { t: number; label: string; tone?: 'warn' | 'crit' }[]; clock?: boolean }) {
  const [group, setGroup] = useState<GroupId>('temp')
  const g = GROUPS[group]
  const series = useMemo(
    () =>
      g.tracks
        .map(([k, label], i): ChartSeries => ({ id: k, label, values: data[k] as (number | null)[], area: i === 0 }))
        .filter((s) => s.values.some((v) => v !== null)),
    [data, g],
  )
  return (
    <>
      <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <Segmented label="Grupo de leituras" options={IDS.map((v) => ({ value: v, label: GROUPS[v].label }))} value={group} onChange={setGroup} />
        <Legend series={series} format={(v) => `${num(v)} ${g.unit}`} />
      </div>
      <LineChart
        times={data.ts}
        series={series}
        label={`${g.label} gravadas pela Caixa-Preta`}
        height={height}
        unit={g.unit}
        xAxis={clock ? 'clock' : 'ago'}
        {...(marks ? { marks } : {})}
        {...(g.unit === '%' ? { min: 0, max: 100 } : {})}
      />
      {group === 'fps' && !series.length && (
        <p className="mt-3 text-[13px] text-mute">O FPS só é gravado no modo completo, com a medição ligada em Gargalo ou no Overlay.</p>
      )}
    </>
  )
}

export default function Blackbox() {
  const [open, setOpen] = useState<number | null>(null)
  return open === null ? <Main onOpen={setOpen} /> : <IncidentView id={open} onBack={() => setOpen(null)} />
}

function Main({ onOpen }: { onOpen: (id: number) => void }) {
  const st = useApi('blackbox.status', undefined, { every: 2000 })
  const incidents = useApi('blackbox.incidents')
  const history = useApi('blackbox.history', undefined, { every: 5000 })
  // Entre uma consulta e outra, o relógio mantém os textos relativos corretos.
  const now = useNow(10_000)
  const live = useLive()
  const s = st.data

  const toggle = async (on: boolean) => {
    try {
      await api('blackbox.enable', { on })
      await st.refresh()
    } catch (e) {
      toast.error(errorText(e))
    }
  }

  return (
    <Page
      title="Caixa-Preta"
      subtitle="Grava os últimos 15 minutos no disco. Se o PC cair, você vê o que acontecia antes."
      action={
        s && (
          <Badge tone={s.recording ? 'ok' : 'neutral'} icon={s.recording ? History : Power}>
            {s.recording ? `Gravando · ${duration(s.coveredMs)}` : 'Gravação desligada'}
          </Badge>
        )
      }
    >
      {s?.error && <Note tone="warn">{s.error}</Note>}
      <Card title="Últimos 15 minutos" subtitle={live.stale ? 'Sem resposta do serviço de telemetria' : undefined}>
        <Resolve q={history}>
          {(h) => (
            <Tracks
              data={h}
              height={260}
              marks={(s?.anomalies ?? []).map((a) => ({ t: a.ts, label: KINDS[a.kind](a.peak), tone: 'warn' as const }))}
            />
          )}
        </Resolve>
      </Card>

      <div className="grid gap-5 lg:grid-cols-2">
        <Card title="Anomalias" subtitle="Picos de temperatura e memória no limite">
          {!s ? (
            <Loading />
          ) : s.anomalies.length === 0 ? (
            <Empty title="Nenhuma anomalia">Temperaturas e memória dentro do esperado nos últimos 15 minutos.</Empty>
          ) : (
            <ul className="flex max-h-72 flex-col overflow-y-auto">
              {[...s.anomalies].reverse().map((a) => (
                <li key={`${a.kind}${a.ts}`} className="flex items-center gap-3 border-b border-line-soft py-2 last:border-0">
                  <SeverityIcon severity="warn" />
                  <span className="num flex-1">{KINDS[a.kind](a.peak)}</span>
                  <span className="num text-mute">{time(a.ts)}</span>
                </li>
              ))}
            </ul>
          )}
        </Card>

        <Card title="Quedas registradas" subtitle="Reinícios sem encerramento correto do Windows">
          <Resolve q={incidents}>
            {(list) =>
              list.length === 0 ? (
                <Empty title="Nenhuma queda registrada">Se o PC desligar ou travar de repente, a gravação aparece aqui.</Empty>
              ) : (
                <ul className="flex max-h-72 flex-col overflow-y-auto">
                  {list.map((i) => (
                    <li key={i.id}>
                      <button
                        type="button"
                        onClick={() => onOpen(i.id)}
                        className="flex w-full items-center gap-3 border-b border-line-soft py-2 text-left hover:text-ink"
                      >
                        <SeverityIcon severity="critical" />
                        <span className="num flex-1">{dateTime(i.ts)}</span>
                        <span className="text-mute">{ago(i.ts, now)}</span>
                      </button>
                    </li>
                  ))}
                </ul>
              )
            }
          </Resolve>
        </Card>
      </div>

      <Card title="Gravação">
        <SettingRow title="Gravar continuamente" hint="Usa um arquivo de tamanho fixo (116 KB) e grava a cada 5 segundos.">
          <Toggle label="Gravar continuamente" checked={s?.recording ?? false} disabled={!s} onChange={(v) => void toggle(v)} />
        </SettingRow>
      </Card>
    </Page>
  )
}

function IncidentView({ id, onBack }: { id: number; onBack: () => void }) {
  const q = useApi('blackbox.incident', { id })
  const [minutes, setMinutes] = useState(5)
  const remove = async () => {
    const ok = await ask({ title: 'Apagar este registro?', body: 'Os dados desta queda são removidos do disco.', confirm: 'Apagar', danger: true })
    if (!ok) return
    try {
      await api('blackbox.deleteIncident', { id })
      onBack()
    } catch (e) {
      toast.error(errorText(e))
    }
  }
  return (
    <Page
      title="Antes da queda"
      subtitle={q.data ? `Última gravação em ${dateTime(q.data.ts)}` : undefined}
      action={
        <>
          <Button icon={ArrowLeft} onClick={onBack}>
            Voltar
          </Button>
          <Button icon={Trash2} variant="danger" onClick={() => void remove()}>
            Apagar
          </Button>
        </>
      }
    >
      <Resolve q={q}>
        {(d) => {
          const from = d.ts - minutes * 60_000
          const first = d.series.ts.findIndex((t) => t >= from)
          const cut = Object.fromEntries(Object.entries(d.series).map(([k, v]) => [k, v.slice(Math.max(0, first))])) as unknown as BlackboxSeries
          return (
            <>
              <Card
                title="O que as leituras mostram"
                subtitle={
                  d.bugcheck
                    ? `O Windows registrou uma tela azul (${d.bugcheck}).`
                    : d.confirmed
                      ? 'O Windows confirma um desligamento sem tela azul: energia, travamento total ou botão.'
                      : 'O Windows ainda não registrou o motivo desta queda.'
                }
              >
                {d.clues.length === 0 ? (
                  <p className="text-mute">Nenhuma leitura fora do normal nos minutos finais.</p>
                ) : (
                  <ul className="flex flex-col gap-2">
                    {d.clues.map((c) => (
                      <li key={c.text} className="flex items-start gap-3">
                        <span className="mt-0.5">
                          <SeverityIcon severity={c.level === 'crit' ? 'critical' : c.level} />
                        </span>
                        <span className="selectable">{c.text}</span>
                      </li>
                    ))}
                  </ul>
                )}
              </Card>
              <Card
                title={`Últimos ${plural(minutes, 'minuto', 'minutos')}`}
                action={
                  <Segmented
                    label="Período"
                    options={[2, 5, 15].map((v) => ({ value: v, label: `${v} min` }))}
                    value={minutes}
                    onChange={setMinutes}
                  />
                }
              >
                <Tracks data={cut} height={280} clock marks={[{ t: d.ts, label: 'Queda', tone: 'crit' }]} />
              </Card>
            </>
          )
        }}
      </Resolve>
    </Page>
  )
}
