import { Gauge } from 'lucide-react'
import { useMemo, useState } from 'react'
import { Badge, Button, Card, Legend, LineChart, Note, Page, Resolve, Segmented, SensorText, Term, cn, sensorReason, type ChartSeries } from '@/components/ui'
import { clock, num, temp, watts } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { elevate, go } from '@/lib/nav'
import type { Limit, ThrottlePart, Throttling as Data } from '@/types/ipc'

const WINDOW = 15 * 60_000

const TEXT: Record<Limit, { label: string; cpu: string; gpu: string }> = {
  thermal: {
    label: 'Temperatura',
    cpu: 'A CPU chegou à temperatura máxima e baixou o clock para não superaquecer.',
    gpu: 'A GPU chegou à temperatura limite e baixou o clock.',
  },
  power: {
    label: 'Limite de energia',
    cpu: 'A CPU atingiu o consumo máximo permitido pela placa-mãe (PL1/PL2 na Intel, PPT na AMD).',
    gpu: 'A placa atingiu o consumo máximo permitido. É comum em carga total e não indica defeito.',
  },
  current: {
    label: 'Corrente (EDP)',
    cpu: 'A corrente elétrica chegou ao máximo permitido (EDP na Intel, EDC na AMD).',
    gpu: 'Proteção de corrente. Se for frequente em um PC de mesa, confira os cabos de energia da placa.',
  },
  vrm: {
    label: 'VRM',
    cpu: 'Os reguladores de tensão da placa-mãe esquentaram demais.',
    gpu: 'Os reguladores de tensão da placa esquentaram demais.',
  },
  reliability: {
    label: 'Tensão',
    cpu: 'A tensão máxima segura foi atingida.',
    gpu: 'A tensão máxima segura foi atingida. É o limite normal quando sobra energia e temperatura.',
  },
  policy: {
    label: 'Plano ou BIOS',
    cpu: 'O plano de energia ou a BIOS limitou a frequência.',
    gpu: 'O clock foi fixado ou reduzido por um programa.',
  },
}

const span = (s: number) => (s >= 60 ? `${num(s / 60, 1, 0)} min` : `${num(s)} s`)

export default function ThrottlingPage() {
  const q = useApi('throttling.status', undefined, { every: 1000 })
  return (
    <Page
      title="Raio-X de throttling"
      subtitle={
        <>
          Quando e por que a CPU e a GPU <Term k="Throttling">reduzem o clock</Term>
        </>
      }
    >
      <Resolve q={q}>
        {(d) => (
          <>
            {d.planCap !== null && (
              <Note
                icon={Gauge}
                tone="warn"
                action={
                  <Button size="sm" onClick={() => go('tools.optimizer')}>
                    Ajustar energia
                  </Button>
                }
              >
                O plano de energia do Windows limita o processador a {d.planCap}%. Abaixo de 100% o turbo fica desligado.
              </Note>
            )}
            <div className="grid gap-5 xl:grid-cols-2">
              <Part p={d.cpu} kind="cpu" />
              {d.gpu && <Part p={d.gpu} kind="gpu" />}
            </div>
            <History d={d} />
          </>
        )}
      </Resolve>
    </Page>
  )
}

function Part({ p, kind }: { p: ThrottlePart; kind: 'cpu' | 'gpu' }) {
  const active = p.reasons.filter((r) => r.active)
  // Tensão no limite é o comportamento normal da GPU em carga: não é tratado como problema.
  const real = active.filter((r) => r.limit !== 'reliability')
  const shown = p.reasons.filter((r) => kind === 'gpu' || r.limit !== 'reliability')
  return (
    <Card
      eyebrow={kind === 'cpu' ? 'CPU' : 'GPU'}
      title={p.name}
      action={
        p.known || active.length ? (
          <Badge tone={real.length ? 'warn' : 'ok'}>{real.length ? `Limitada: ${TEXT[real[0]!.limit].label.toLowerCase()}` : 'Sem limitação agora'}</Badge>
        ) : (
          <Badge>Motivo não informado</Badge>
        )
      }
    >
      <dl className="num mb-4 grid grid-cols-4 gap-3">
        {(
          [
            ['Temperatura', <SensorText value={p.temp} format={temp} />],
            ['Clock', <SensorText value={p.clock} format={clock} />],
            [p.powerLimit.state === 'available' ? `Consumo (limite ${watts(p.powerLimit.value)})` : 'Consumo', <SensorText value={p.power} format={watts} />],
            ['Uso', <SensorText value={p.load} format={(v) => `${num(v)}%`} />],
          ] as const
        ).map(([label, value]) => (
          <div key={label} className="min-w-0">
            <dt className="truncate text-[12.5px] text-mute">{label}</dt>
            <dd className="font-medium">{value}</dd>
          </div>
        ))}
      </dl>
      {!p.known && (
        <div className="mb-3">
          {p.why?.state === 'requires_admin' ? (
            <Note
              action={
                <Button size="sm" onClick={() => void elevate()}>
                  Reiniciar como Admin
                </Button>
              }
            >
              O motivo exato da limitação só pode ser lido no modo completo.
            </Note>
          ) : (
            <Note>{p.why ? `${sensorReason(p.why)}.` : 'O motivo exato não é informado por este hardware.'}</Note>
          )}
        </div>
      )}
      {(p.known || shown.some((r) => r.seconds > 0)) && (
        <ul className="grid gap-x-6 sm:grid-cols-2">
          {shown.map((r) => (
            <li key={r.limit} className="flex items-center gap-3 border-b border-line-soft py-2.5">
              <span className={cn('size-2 shrink-0 rounded-full', r.active ? 'bg-warn' : r.seconds > 0 ? 'bg-fill' : 'bg-track ring-1 ring-line-strong')} />
              <span className="min-w-0 flex-1 truncate" data-tip={TEXT[r.limit][kind]} tabIndex={0}>
                {TEXT[r.limit].label}
              </span>
              <span className="num text-[13px] text-mute">{r.active ? 'agora' : r.seconds > 0 ? span(r.seconds) : 'não ocorreu'}</span>
            </li>
          ))}
        </ul>
      )}
      {kind === 'cpu' && !p.known && p.baseMhz !== null && p.clock.state === 'available' && (
        <p className="mt-3 text-[13px] text-mute">
          {p.belowBaseSeconds > 0
            ? `Indício de limitação: por ${span(p.belowBaseSeconds)} a CPU ficou abaixo do clock base (${clock(p.baseMhz)}) com uso acima de 70%.`
            : `Nenhum indício: sob carga alta, o clock não ficou abaixo do base (${clock(p.baseMhz)}).`}
        </p>
      )}
    </Card>
  )
}

const VIEWS = {
  clock: { label: 'Clock', unit: 'MHz', keys: ['cpuClock', 'gpuClock'] },
  temp: { label: 'Temperatura', unit: '°C', keys: ['cpuTemp', 'gpuTemp'] },
  power: { label: 'Consumo', unit: 'W', keys: ['cpuPower', 'gpuPower'] },
} as const
type ViewId = keyof typeof VIEWS

function History({ d }: { d: Data }) {
  const [view, setView] = useState<ViewId>('clock')
  const v = VIEWS[view]
  const series = useMemo<ChartSeries[]>(
    () =>
      (['CPU', 'GPU'] as const)
        .map((label, i): ChartSeries => ({ id: label, label, values: d.series[v.keys[i]!], area: i === 0 }))
        .filter((s) => s.values.some((x) => x !== null)),
    [d, v],
  )
  const end = d.series.ts.at(-1) ?? 0
  const lanes = [
    ...d.cpu.spans.map((s) => ({ ...s, who: 'CPU' as const })),
    ...(d.gpu?.spans ?? []).map((s) => ({ ...s, who: 'GPU' as const })),
  ]
  const names = [...new Set(lanes.map((l) => `${l.who}:${l.limit}`))]
  return (
    <Card
      title="Últimos 15 minutos"
      action={
        <>
          <Legend series={series} format={(x) => `${num(x)} ${v.unit}`} />
          <Segmented label="Leitura" options={(Object.keys(VIEWS) as ViewId[]).map((k) => ({ value: k, label: VIEWS[k].label }))} value={view} onChange={setView} />
        </>
      }
    >
      <LineChart times={d.series.ts} series={series} label={`${v.label} da CPU e da GPU`} height={220} unit={v.unit} windowMs={WINDOW} />
      <h3 className="mt-5 mb-2 text-[13px] font-medium">Momentos com limitação</h3>
      {names.length === 0 ? (
        <p className="text-[13px] text-mute">Nenhuma limitação registrada neste período.</p>
      ) : (
        <div className="flex flex-col gap-1.5">
          {names.map((n) => {
            const [who, limit] = n.split(':') as ['CPU' | 'GPU', Limit]
            return (
              <div key={n} className="grid grid-cols-[180px_1fr] items-center gap-3 text-[13px]">
                <span className="truncate text-mute">
                  {who} · {TEXT[limit].label}
                </span>
                <div className="relative h-3.5 overflow-hidden rounded bg-track">
                  {lanes
                    .filter((l) => l.who === who && l.limit === limit)
                    .map((l) => {
                      const left = Math.max(0, 1 - (end - l.from) / WINDOW) * 100
                      const width = Math.max(0.3, ((l.to - l.from + 1000) / WINDOW) * 100)
                      return <span key={l.from} className={cn('absolute inset-y-0', limit === 'reliability' ? 'bg-fill/60' : 'bg-warn/80')} style={{ left: `${left}%`, width: `${width}%` }} />
                    })}
                </div>
              </div>
            )
          })}
        </div>
      )}
    </Card>
  )
}
