import { Gauge } from 'lucide-react'
import { useMemo, useState } from 'react'
import { Badge, Button, Card, Legend, LineChart, Note, Page, Resolve, Segmented, SensorText, Term, cn, sensorReason, type ChartSeries } from '@/components/ui'
import { useI18n, type PlainKey } from '@/i18n'
import { clock, num, temp, watts } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { elevate, go } from '@/lib/nav'
import type { Limit, ThrottlePart, Throttling as Data } from '@/types/ipc'

const WINDOW = 15 * 60_000

const TEXT: Record<Limit, { label: PlainKey; cpu: PlainKey; gpu: PlainKey }> = {
  thermal: {
    label: 'sensors.temperature',
    cpu: 'throttling.thermalCpu',
    gpu: 'throttling.thermalGpu',
  },
  power: {
    label: 'gpu.powerLimit',
    cpu: 'throttling.powerCpu',
    gpu: 'throttling.powerGpu',
  },
  current: {
    label: 'throttling.current',
    cpu: 'throttling.currentCpu',
    gpu: 'throttling.currentGpu',
  },
  vrm: {
    label: 'limit.vrm',
    cpu: 'throttling.vrmCpu',
    gpu: 'throttling.vrmGpu',
  },
  reliability: {
    label: 'common.voltage',
    cpu: 'throttling.voltageCpu',
    gpu: 'throttling.voltageGpu',
  },
  policy: {
    label: 'throttling.policy',
    cpu: 'throttling.policyCpu',
    gpu: 'throttling.policyGpu',
  },
}

const span = (s: number) => (s >= 60 ? `${num(s / 60, 1, 0)} min` : `${num(s)} s`)

export default function ThrottlingPage() {
  const { t, rich } = useI18n()
  const q = useApi('throttling.status', undefined, { every: 1000 })
  return (
    <Page
      title={t('throttling.title')}
      subtitle={rich('throttling.subtitle', { slow: <Term k="Throttling">{t('throttling.slowWord')}</Term> })}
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
                    {t('throttling.adjustPower')}
                  </Button>
                }
              >
                {t('throttling.planCap', { p: d.planCap })}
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
  const { t } = useI18n()
  const active = p.reasons.filter((r) => r.active)
  // Voltage at its limit is the GPU's normal behavior under load: it isn't treated as a problem.
  const real = active.filter((r) => r.limit !== 'reliability')
  const shown = p.reasons.filter((r) => kind === 'gpu' || r.limit !== 'reliability')
  return (
    <Card
      eyebrow={kind === 'cpu' ? 'CPU' : 'GPU'}
      title={p.name}
      action={
        p.known || active.length ? (
          <Badge tone={real.length ? 'warn' : 'ok'}>{real.length ? t('throttling.limited', { reason: t(TEXT[real[0]!.limit].label).toLowerCase() }) : t('throttling.free')}</Badge>
        ) : (
          <Badge>{t('throttling.unknown')}</Badge>
        )
      }
    >
      <dl className="num mb-4 grid grid-cols-[5fr_5fr_7fr_4fr] gap-3">
        {(
          [
            [t('sensors.temperature'), <SensorText value={p.temp} format={temp} />],
            [t('sensors.clock'), <SensorText value={p.clock} format={clock} />],
            [t('sensors.power'), <SensorText value={p.power} format={(w) => (p.powerLimit.state === 'available' ? t('gpu.wattsOf', { w: watts(w), max: num(p.powerLimit.value) }) : watts(w))} />],
            [t('blackbox.usage'), <SensorText value={p.load} format={(v) => `${num(v)}%`} />],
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
                  {t('common.restartAsAdmin')}
                </Button>
              }
            >
              {t('throttling.adminOnly')}
            </Note>
          ) : (
            <Note>{p.why ? `${sensorReason(p.why)}.` : t('throttling.noReason')}</Note>
          )}
        </div>
      )}
      {(p.known || shown.some((r) => r.seconds > 0)) && (
        <ul className="grid gap-x-6 sm:grid-cols-2">
          {shown.map((r) => (
            <li key={r.limit} className="flex items-center gap-3 border-b border-line-soft py-2.5">
              <span className={cn('size-2 shrink-0 rounded-full', r.active ? 'bg-warn' : r.seconds > 0 ? 'bg-fill' : 'bg-track ring-1 ring-line-strong')} />
              <span className="min-w-0 flex-1 truncate" data-tip={t(TEXT[r.limit][kind])} tabIndex={0}>
                {t(TEXT[r.limit].label)}
              </span>
              <span className="num text-[13px] text-mute">{r.active ? t('chart.now') : r.seconds > 0 ? span(r.seconds) : t('throttling.never')}</span>
            </li>
          ))}
        </ul>
      )}
      {kind === 'cpu' && !p.known && p.baseMhz !== null && p.clock.state === 'available' && (
        <p className="mt-3 text-[13px] text-mute">
          {p.belowBaseSeconds > 0
            ? t('throttling.hint', { time: span(p.belowBaseSeconds), base: clock(p.baseMhz) })
            : t('throttling.noHint', { base: clock(p.baseMhz) })}
        </p>
      )}
    </Card>
  )
}

const VIEWS = {
  clock: { label: 'sensors.clock', unit: 'MHz', keys: ['cpuClock', 'gpuClock'] },
  temp: { label: 'sensors.temperature', unit: '°C', keys: ['cpuTemp', 'gpuTemp'] },
  power: { label: 'sensors.power', unit: 'W', keys: ['cpuPower', 'gpuPower'] },
} as const
type ViewId = keyof typeof VIEWS

function History({ d }: { d: Data }) {
  const { t } = useI18n()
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
  const legend = <Legend series={series} format={(x) => `${num(x)} ${v.unit}`} />
  return (
    <Card
      className="@container"
      title={t('blackbox.last15')}
      action={
        <>
          <span className="@max-2xl:hidden">{legend}</span>
          <Segmented label={t('throttling.reading')} options={(Object.keys(VIEWS) as ViewId[]).map((k) => ({ value: k, label: t(VIEWS[k].label) }))} value={view} onChange={setView} />
        </>
      }
    >
      {/* In a narrow window, the title needs its place. */}
      <div className="mb-3 @2xl:hidden">{legend}</div>
      <LineChart times={d.series.ts} series={series} label={t('throttling.chart', { what: t(v.label) })} height={220} unit={v.unit} windowMs={WINDOW} />
      <h3 className="mt-5 mb-2 text-[13px] font-medium">{t('throttling.moments')}</h3>
      {names.length === 0 ? (
        <p className="text-[13px] text-mute">{t('throttling.noMoments')}</p>
      ) : (
        <div className="flex flex-col gap-1.5">
          {names.map((n) => {
            const [who, limit] = n.split(':') as ['CPU' | 'GPU', Limit]
            return (
              <div key={n} className="grid grid-cols-[180px_1fr] items-center gap-3 text-[13px]">
                <span className="truncate text-mute">
                  {who} · {t(TEXT[limit].label)}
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
