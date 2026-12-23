import type { ReactNode } from 'react'
import { useMemo, useState } from 'react'
import { BigSensor, Card, Legend, LineChart, Meter, Page, Segmented, SensorText, Term, toneFor, type ChartSeries } from '@/components/ui'
import { useConfig } from '@/lib/app'
import { clock, diskSize, mem, money, num, pct, plural, watts } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { go } from '@/lib/nav'
import { primaryGpu, useLive, val } from '@/lib/telemetry'
import type { CpuLive, GpuLive, Limit, Point, SensorValue } from '@/types/ipc'
import { AuditCard } from './AuditCard'

export default function Panel() {
  return (
    <Page title="Visão Geral" subtitle="Auditoria e diagnóstico de saúde do sistema em tempo real">
      <div className="grid grid-cols-6 gap-5">
        <ThermalCard className="col-span-6 xl:col-span-4" />
        <AuditCard className="col-span-6 xl:col-span-2" />
        <CpuCard />
        <GpuCard />
        <StorageCard />
      </div>
      <div className="grid gap-5 lg:grid-cols-[3fr_2fr]">
        <BlackboxCard />
        <EnergyCard />
      </div>
    </Page>
  )
}

const WINDOWS = [
  { value: 1, label: '1 min' },
  { value: 5, label: '5 min' },
  { value: 15, label: '15 min' },
] as const

const track = (p: Point[], k: 'cpuTemp' | 'gpuTemp' | 'gpuHotspot') => p.map((x) => x[k])

function ThermalCard({ className }: { className?: string }) {
  const { points, snapshot: s } = useLive()
  const [minutes, setMinutes] = useState<1 | 5 | 15>(5)
  const g = primaryGpu(s)
  const interval = useConfig()?.intervalMs ?? 1000
  // Nem toda GPU informa hotspot. Nesse caso a curva é a do núcleo, com o nome certo.
  const hotspot = points.some((p) => p.gpuHotspot !== null)
  const { times, series } = useMemo(() => {
    const from = (points.at(-1)?.ts ?? 0) - minutes * 60_000
    const p = points.filter((x) => x.ts >= from)
    const all: ChartSeries[] = [
      { id: 'gpu', label: hotspot ? 'GPU Hotspot' : 'GPU', values: track(p, hotspot ? 'gpuHotspot' : 'gpuTemp'), area: true, color: 'series-1' },
      { id: 'cpu', label: 'CPU Core', values: track(p, 'cpuTemp'), area: true, color: 'series-2' },
    ]
    return { times: p.map((x) => x.ts), series: all.filter((x) => x.values.some((v) => v !== null)) }
  }, [points, minutes, hotspot])

  const missing: { name: string; value: SensorValue | undefined }[] = [
    { name: 'CPU Core', value: s?.cpu.temp },
    { name: 'GPU', value: g?.temp },
  ].filter((m) => s && m.value?.state !== 'available')

  return (
    <Card
      title="Fluxo Térmico & Temperaturas"
      className={className ?? ''}
      action={
        <>
          <Legend series={[...series].reverse()} format={(v) => `(${num(v)}°C)`} />
          {missing.map((m) => (
            <span key={m.name} className="inline-flex items-center gap-1.5 text-[13px] text-mute">
              {m.name} {g?.asleep && m.name === 'GPU' ? <span className="text-[12.5px]">em repouso</span> : <SensorText value={m.value} format={(v) => v} />}
            </span>
          ))}
        </>
      }
    >
      <LineChart
        times={times}
        series={series}
        label="Temperaturas da CPU e da GPU ao longo do tempo"
        height="fill"
        className="min-h-52"
        min={20}
        max={100}
        unit="°C"
        windowMs={minutes * 60_000}
        maxGap={interval * 4}
      />
      <Segmented className="mt-3 self-start" label="Período" options={WINDOWS} value={minutes} onChange={setMinutes} />
    </Card>
  )
}

function Stat({
  title,
  model,
  tab,
  big,
  line,
  load,
  meter,
  foot,
}: {
  title: string
  model: ReactNode
  tab: string
  big: ReactNode
  line: ReactNode
  load: ReactNode
  meter: ReactNode
  foot: ReactNode
}) {
  return (
    <section className="card-surface col-span-6 flex min-w-0 flex-col p-5 md:col-span-3 lg:col-span-2">
      <button type="button" onClick={() => go(tab)} className="group -m-1 rounded-md p-1 text-left">
        <h2 className="text-[15px] leading-6 font-semibold group-hover:underline group-hover:decoration-faint group-hover:underline-offset-4">{title}</h2>
        <div className="truncate text-mute">{model}</div>
      </button>
      <div className="mt-3 text-[34px] leading-10 font-semibold tracking-[-0.02em]">{big}</div>
      <div className="num mt-1 flex flex-wrap items-center gap-x-1.5 text-mute">{line}</div>
      <div className="mt-auto pt-4">
        <div className="num mb-2 text-right text-[13px] text-mute">{load}</div>
        {meter}
        <div className="num mt-2.5 truncate text-[13px] text-mute">{foot}</div>
      </div>
    </section>
  )
}

const Dot = () => <span aria-hidden>·</span>

const LIMITS: Record<Limit, string> = {
  thermal: 'temperatura',
  power: 'limite de energia',
  current: 'corrente',
  vrm: 'VRM',
  reliability: 'tensão',
  policy: 'política de energia',
}

export const limitText = (l: Limit[]) => l.map((x) => LIMITS[x]).join(', ')

function throttling(c: CpuLive): ReactNode {
  if (c.limitsKnown) return c.limits.length ? <span className="text-warn">{limitText(c.limits)}</span> : 'Nenhum'
  // Sem leitura dos registradores, o Windows ainda informa quando limita a frequência máxima.
  const p = val(c.perfLimit)
  if (p !== null) return p < 100 ? <span className="text-warn">limite de {num(p)}% pelo Windows</span> : 'Nenhum pelo Windows'
  return <SensorText value={c.perfLimit} format={(v) => v} />
}

function CpuCard() {
  const c = useLive().snapshot?.cpu
  const info = useApi('system.info').data
  return (
    <Stat
      title="CPU"
      model={c?.name ?? 'Lendo'}
      tab="hw.system"
      big={<BigSensor value={c?.temp} format={(v) => `${num(v)}°C`} />}
      line={
        <>
          <SensorText value={c?.clockMhz} format={clock} /> <Dot /> <SensorText value={c?.powerW} format={watts} />
          {info && (
            <>
              <Dot /> <span>{plural(info.cpu.topology.cores, 'Núcleo', 'Núcleos')}</span>
            </>
          )}
        </>
      }
      load={<SensorText value={c?.load} format={(v) => `${num(v)}% carga`} />}
      meter={<Meter value={val(c?.load)} label="Carga da CPU" />}
      foot={
        <>
          <Term k="Throttling" />: {c ? throttling(c) : '—'}
        </>
      }
    />
  )
}

function gpuBig(g: GpuLive | undefined): ReactNode {
  if (g?.asleep) return <span className="text-[24px] text-mute">Em repouso</span>
  return <BigSensor value={g?.temp} format={(v) => `${num(v)}°C`} />
}

function GpuCard() {
  const g = primaryGpu(useLive().snapshot)
  const used = val(g?.vramUsed)
  const total = val(g?.vramTotal)
  return (
    <Stat
      title="GPU"
      model={g?.name ?? 'Lendo'}
      tab="hw.gpu"
      big={gpuBig(g)}
      line={
        g?.asleep ? (
          'Desligada para poupar energia'
        ) : (
          <>
            <SensorText value={g?.coreMhz} format={(v) => `${num(v)} MHz`} /> <Dot /> <SensorText value={g?.powerW} format={watts} /> <Dot />{' '}
            <Term k="Hotspot">Hotspot</Term> <SensorText value={g?.hotspot} format={(v) => `${num(v)}°C`} />
          </>
        )
      }
      load={g?.asleep ? '0% carga' : <SensorText value={g?.load} format={(v) => `${num(v)}% carga`} />}
      meter={<Meter value={g?.asleep ? 0 : val(g?.load)} label="Carga da GPU" />}
      foot={
        <>
          <Term k="VRAM" />: {used !== null && total !== null ? `${num(used / 1024 ** 3, 1)} / ${num(total / 1024 ** 3, 1)} GB` : <SensorText value={g?.vramUsed} format={(v) => mem(v)} />}
        </>
      }
    />
  )
}

function StorageCard() {
  const q = useApi('disks.list', undefined, { every: 60_000 })
  const main = q.data?.disks.find((d) => d.disk.system) ?? q.data?.disks[0]
  const vol = q.data?.volumes.find((v) => v.system) ?? q.data?.volumes[0]
  const used = vol && vol.total > 0 ? ((vol.total - vol.free) / vol.total) * 100 : null
  const smart = main?.smart
  const link = main?.disk.link
  const status = { healthy: 'Saudável', warning: 'Atenção', critical: 'Crítico', unknown: 'Sem S.M.A.R.T.' }[smart?.status ?? 'unknown']
  // HDs e alguns SSDs não informam vida restante: mostra o veredito no lugar da porcentagem.
  const life = val(smart?.lifePct)
  return (
    <Stat
      title="Armazenamento"
      model={main ? `${main.disk.model} · ${diskSize(main.disk.size)}` : q.error ? 'Não foi possível ler' : 'Lendo'}
      tab="hw.disks"
      big={
        life !== null ? (
          <span className={smart?.status === 'critical' ? 'num text-crit' : smart?.status === 'warning' ? 'num text-warn' : 'num'}>{num(life)}%</span>
        ) : main ? (
          <span className="text-[24px]">{status}</span>
        ) : (
          '—'
        )
      }
      line={
        <>
          <span>Saúde</span> <Dot /> <SensorText value={smart?.temp} format={(v) => `${num(v)}°C`} /> <Dot />{' '}
          <SensorText value={smart?.written} format={(v) => `${num(v / 1e12, v < 1e13 ? 1 : 0)}`} /> <Term k="TBW">TBW</Term> gravados
        </>
      }
      load={used !== null && vol ? `${vol.letter} ${pct(used)} ocupado` : '—'}
      meter={<Meter value={used} tone={toneFor(used, 90, 97)} label="Espaço ocupado" />}
      foot={
        <>
          Interface: {link ? `PCIe ${link.gen}.0 x${link.width}` : main ? main.disk.bus : '—'}
          {vol && ` · ${mem(vol.free, 0)} livres`}
        </>
      }
    />
  )
}

function BlackboxCard() {
  const { points } = useLive()
  const st = useApi('blackbox.status', undefined, { every: 5000 }).data
  // Curva da maior temperatura entre CPU e GPU, que é o que interessa em uma queda.
  const p = points
  const hot = useMemo(() => p.map((x) => Math.max(x.cpuTemp ?? -1, x.gpuHotspot ?? x.gpuTemp ?? -1)).map((v) => (v < 0 ? null : v)), [p])
  const n = st?.anomalies.length ?? 0
  return (
    <section className="card-surface flex min-w-0 flex-col p-5">
      <div className="text-[13px] text-mute">Gravador Caixa-Preta</div>
      <h2 className="text-[15px] leading-6 font-semibold">
        <button type="button" onClick={() => go('overview.blackbox')} className="hover:underline hover:decoration-faint hover:underline-offset-4">
          Caixa-Preta (Últimos 15 min)
        </button>
      </h2>
      <LineChart
        className="mt-3"
        times={p.map((x) => x.ts)}
        series={[{ id: 'hot', label: 'Maior temperatura', values: hot, area: true, color: 'series-2' }]}
        label="Maior temperatura entre CPU e GPU nos últimos 15 minutos"
        height={64}
        windowMs={15 * 60_000}
        yAxis={false}
        xAxis={false}
        unit="°C"
      />
      <div className="num mt-3 text-[13px] text-mute">
        {!st
          ? '—'
          : st.recentIncident
            ? <span className="text-warn">O PC reiniciou sem encerrar direito. Abra a Caixa-Preta para ver os minutos anteriores.</span>
            : st.error
              ? <span className="text-warn">{st.error}</span>
              : `Status: ${st.recording ? 'Monitoramento contínuo ativo' : 'Gravação desligada'} · ${plural(n, 'anomalia', 'anomalias')} ou falhas registradas`}
      </div>
    </section>
  )
}

function EnergyCard() {
  const p = useLive().snapshot?.power
  const cfg = useConfig()
  const battery = p?.source === 'battery'
  return (
    <section className="card-surface flex min-w-0 flex-col p-5">
      <div className="text-[13px] text-mute">Energia & Custo</div>
      <h2 className="text-[15px] leading-6 font-semibold">
        <button type="button" onClick={() => go('hw.energy')} className="hover:underline hover:decoration-faint hover:underline-offset-4">
          Consumo & Custo Estimado
        </button>
      </h2>
      <div className="num mt-1 text-[13px] text-mute">
        Consumo atual: <SensorText value={p?.wallW} format={watts} />
        {!battery && cfg && ` · Eficiência da fonte: ~${num(cfg.psuEfficiency)}%`}
        {battery && ' · Medido pela bateria'}
      </div>
      <div className="mt-auto pt-4">
        <span className="text-[22px] leading-7 font-semibold">
          <BigSensor value={p?.costHour} format={(v) => `${money(v)} / hora`} />
        </span>{' '}
        {val(p?.costMonth) !== null && <span className="num text-mute">(~{money(val(p?.costMonth) ?? 0)} / mês estimado)</span>}
        {val(p?.costHour) !== null && !!p?.missing.length && (
          <div className="mt-1 truncate text-[12.5px] text-faint" data-tip={`Sem leitura de: ${p.missing.join(', ')}. O valor real é maior.`}>
            Parcial: sem leitura de {p.missing.join(', ')}
          </div>
        )}
      </div>
    </section>
  )
}
