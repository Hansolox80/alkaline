import { Fragment, useMemo, useState, type ReactNode } from 'react'
import { BigSensor, Card, Legend, LineChart, Meter, Page, Segmented, SensorText, Term, toneFor, type ChartSeries } from '@/components/ui'
import { t, useI18n, type PlainKey } from '@/i18n'
import { useConfig } from '@/lib/app'
import { clock, diskSize, mem, money, num, pct, tempShort, watts } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { go } from '@/lib/nav'
import { ramChannels, ramModel, ramSlots, ramStatus } from '@/lib/ram'
import { primaryGpu, useLive, useReading, val } from '@/lib/telemetry'
import type { CpuLive, GpuLive, Limit, Point, SensorValue, SystemInfo } from '@/types/ipc'
import { AuditCard } from './AuditCard'

export default function Panel() {
  const { t } = useI18n()
  const info = useApi('system.info').data
  return (
    <Page title={t('panel.title')} subtitle={t('panel.subtitle')}>
      <div className="grid grid-cols-6 gap-5">
        <ThermalCard className="col-span-6 xl:col-span-4" />
        <AuditCard className="col-span-6 xl:col-span-2" />
      </div>
      {/* Each card hands its rows to the grid, so the numbers and the bars of neighbors stay level when a text wraps. */}
      <div className="-mb-5 grid grid-cols-1 gap-x-5 md:grid-cols-2 xl:grid-cols-4">
        <CpuCard info={info} />
        <GpuCard />
        <RamCard info={info} />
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
  const { t } = useI18n()
  const points = useLive((l) => l.points)
  const cpu = useReading((s) => s.cpu.temp)
  const gpu = useReading((s) => primaryGpu(s)?.temp)
  const asleep = useReading((s) => primaryGpu(s)?.asleep)
  const [minutes, setMinutes] = useState<1 | 5 | 15>(5)
  const interval = useConfig()?.intervalMs ?? 1000
  // Not every GPU reports a hotspot. When it doesn't, the curve is the core's, with the right name.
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
    { name: 'CPU Core', value: cpu },
    { name: 'GPU', value: gpu },
  ].filter((m) => cpu && m.value?.state !== 'available')

  return (
    <Card
      title={t('panel.thermal')}
      className={className ?? ''}
      action={
        <>
          <Legend series={[...series].reverse()} format={(v) => `(${tempShort(v)})`} />
          {missing.map((m) => (
            <span key={m.name} className="inline-flex items-center gap-1.5 text-[13px] text-mute">
              {m.name} {asleep && m.name === 'GPU' ? <span className="text-[12.5px]">{t('panel.asleepLower')}</span> : <SensorText value={m.value} format={(v) => v} />}
            </span>
          ))}
        </>
      }
    >
      <LineChart
        times={times}
        series={series}
        label={t('panel.thermalLabel')}
        height="fill"
        className="min-h-52"
        min={20}
        max={100}
        unit="°C"
        windowMs={minutes * 60_000}
        maxGap={interval * 4}
      />
      <Segmented className="mt-3 self-start" label={t('common.period')} options={WINDOWS} value={minutes} onChange={setMinutes} />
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
    <section className="card-surface row-span-5 mb-5 grid min-w-0 grid-rows-subgrid p-5">
      <button type="button" onClick={() => go(tab)} className="group -m-1 min-w-0 self-start rounded-md p-1 text-left">
        <h2 className="text-[15px] leading-6 font-semibold group-hover:underline group-hover:decoration-faint group-hover:underline-offset-4">{title}</h2>
        <div className="text-mute">{model}</div>
      </button>
      <div className="mt-3 text-[34px] leading-10 font-semibold tracking-[-0.02em]">{big}</div>
      <div className="num mt-1 flex flex-wrap content-start items-center gap-x-1.5 text-mute">{line}</div>
      <div className="pt-4">
        <div className="num mb-2 text-right text-[13px] text-mute">{load}</div>
        {meter}
      </div>
      <div className="num mt-2.5 text-[13px] text-mute">{foot}</div>
    </section>
  )
}

const Dot = () => <span aria-hidden>·</span>

const LIMITS: Record<Limit, PlainKey> = {
  thermal: 'limit.thermal',
  power: 'limit.power',
  current: 'limit.current',
  vrm: 'limit.vrm',
  reliability: 'limit.reliability',
  policy: 'limit.policy',
}

export const limitText = (l: Limit[]) => l.map((x) => t(LIMITS[x])).join(', ')

function throttling(c: CpuLive): ReactNode {
  if (c.limitsKnown) return c.limits.length ? <span className="text-warn">{limitText(c.limits)}</span> : t('limit.none')
  // Without access to the registers, Windows still tells when it limits the maximum frequency.
  const p = val(c.perfLimit)
  if (p !== null) return p < 100 ? <span className="text-warn">{t('limit.windows', { p: num(p) })}</span> : t('limit.noneWindows')
  return <SensorText value={c.perfLimit} format={(v) => v} />
}

function CpuCard({ info }: { info: SystemInfo | undefined }) {
  const { t } = useI18n()
  const c = useReading((s) => s.cpu)
  return (
    <Stat
      title="CPU"
      model={c?.name ?? t('common.reading')}
      tab="hw.system"
      big={<BigSensor value={c?.temp} format={tempShort} />}
      line={
        <>
          <SensorText value={c?.clockMhz} format={clock} /> <Dot /> <SensorText value={c?.powerW} format={watts} />
          {info && (
            <>
              <Dot /> <span>{t('panel.cores', { n: info.cpu.topology.cores })}</span>
            </>
          )}
        </>
      }
      load={<SensorText value={c?.load} format={(v) => t('panel.load', { v: num(v) })} />}
      meter={<Meter value={val(c?.load)} label={t('panel.cpuLoad')} />}
      foot={
        <>
          <Term k="Throttling" />: {c ? throttling(c) : '—'}
        </>
      }
    />
  )
}

function gpuBig(g: GpuLive | undefined): ReactNode {
  if (g?.asleep) return <span className="text-[24px] text-mute">{t('panel.asleep')}</span>
  return <BigSensor value={g?.temp} format={tempShort} />
}

function GpuCard() {
  const { t } = useI18n()
  const g = useReading(primaryGpu)
  const used = val(g?.vramUsed)
  const total = val(g?.vramTotal)
  return (
    <Stat
      title="GPU"
      model={g?.name ?? t('common.reading')}
      tab="hw.gpu"
      big={gpuBig(g)}
      line={
        g?.asleep ? (
          t('panel.gpuOff')
        ) : (
          <>
            <SensorText value={g?.coreMhz} format={(v) => `${num(v)} MHz`} /> <Dot /> <SensorText value={g?.powerW} format={watts} /> <Dot />{' '}
            <Term k="Hotspot">Hotspot</Term> <SensorText value={g?.hotspot} format={tempShort} />
          </>
        )
      }
      load={g?.asleep ? t('panel.zeroLoad') : <SensorText value={g?.load} format={(v) => t('panel.load', { v: num(v) })} />}
      meter={<Meter value={g?.asleep ? 0 : val(g?.load)} label={t('panel.gpuLoad')} />}
      foot={
        <>
          <Term k="VRAM" />: {used !== null && total !== null ? `${num(used / 1024 ** 3, 1)} / ${num(total / 1024 ** 3, 1)} GB` : <SensorText value={g?.vramUsed} format={(v) => mem(v)} />}
        </>
      }
    />
  )
}

function RamCard({ info }: { info: SystemInfo | undefined }) {
  const { t } = useI18n()
  const r = useReading((s) => s.ram)
  const status = info && ramStatus(info)
  const specs = info && [ramChannels(info), ramSlots(info)].filter((s) => s !== null)
  return (
    <Stat
      title={t('panel.memory')}
      model={info ? ramModel(info) : t('common.reading')}
      tab="hw.system"
      big={
        r?.total ? (
          <span className="num flex flex-wrap items-baseline gap-x-1.5 whitespace-nowrap">
            {mem(r.used)} <span className="text-[13px] leading-5 font-normal tracking-normal text-mute">{t('panel.ramOf', { total: mem(r.total) })}</span>
          </span>
        ) : (
          '—'
        )
      }
      line={
        <>
          {specs?.map((s, i) => (
            <Fragment key={s}>
              {i > 0 && <Dot />} <span>{s}</span>
            </Fragment>
          ))}
          {status && (
            <>
              {!!specs?.length && <Dot />}
              <span data-tip={status.tip} tabIndex={0} className={status.warn ? 'text-warn' : ''}>
                {status.text}
              </span>
            </>
          )}
        </>
      }
      load={r?.total ? t('panel.ramLoad', { p: num(r.load) }) : '—'}
      meter={<Meter value={r?.total ? r.load : null} tone={toneFor(r?.load ?? null, 90, 96)} label={t('panel.ramLabel')} />}
      foot={
        r?.total ? (
          <button type="button" onClick={() => go('hw.system')} className="flex flex-wrap gap-x-1.5 text-left hover:text-ink">
            <span>{t('panel.ramAvailable', { size: mem(r.total - r.used) })}</span>
            {r.committed !== null && (
              <>
                <Dot />
                <span data-tip={t('panel.ramCommittedTip', { limit: r.commitLimit === null ? '—' : mem(r.commitLimit) })}>{t('panel.ramCommitted', { size: mem(r.committed) })}</span>
              </>
            )}
          </button>
        ) : (
          '—'
        )
      }
    />
  )
}

function StorageCard() {
  const { t } = useI18n()
  const q = useApi('disks.list', undefined, { every: 60_000 })
  const main = q.data?.disks.find((d) => d.disk.system) ?? q.data?.disks[0]
  const vol = q.data?.volumes.find((v) => v.system) ?? q.data?.volumes[0]
  const used = vol && vol.total > 0 ? ((vol.total - vol.free) / vol.total) * 100 : null
  const smart = main?.smart
  const link = main?.disk.link
  const status = { healthy: t('panel.healthy'), warning: t('state.warn'), critical: t('state.critical'), unknown: t('panel.noSmart') }[smart?.status ?? 'unknown']
  // Hard drives and some SSDs don't report their remaining life: the verdict is shown instead of the percentage.
  const life = val(smart?.lifePct)
  return (
    <Stat
      title={t('panel.storage')}
      model={main ? `${main.disk.model} · ${diskSize(main.disk.size)}` : q.error ? t('panel.unreadable') : t('common.reading')}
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
          <span>{t('panel.health')}</span> <Dot /> <SensorText value={smart?.temp} format={tempShort} /> <Dot />{' '}
          <SensorText value={smart?.written} format={(v) => `${num(v / 1e12, v < 1e13 ? 1 : 0)}`} /> <Term k="TBW">TBW</Term> {t('panel.written')}
        </>
      }
      load={used !== null && vol ? t('panel.used', { drive: vol.letter, p: pct(used) }) : '—'}
      meter={<Meter value={used} tone={toneFor(used, 90, 97)} label={t('panel.usedLabel')} />}
      foot={
        <>
          {t('panel.interface', { link: link ? `PCIe ${link.gen}.0 x${link.width}` : main ? main.disk.bus : '—', free: vol ? t('panel.free', { size: mem(vol.free, 0) }) : '' })}
        </>
      }
    />
  )
}

function BlackboxCard() {
  const { t } = useI18n()
  const points = useLive((l) => l.points)
  // Curve of the higher temperature between CPU and GPU, which is what matters in a crash.
  const { times, series } = useMemo(() => {
    const hot = points.map((x) => Math.max(x.cpuTemp ?? -1, x.gpuHotspot ?? x.gpuTemp ?? -1)).map((v) => (v < 0 ? null : v))
    return { times: points.map((x) => x.ts), series: [{ id: 'hot', label: t('panel.hottest'), values: hot, area: true, color: 'series-2' }] }
  }, [points, t])
  return (
    <section className="card-surface flex min-w-0 flex-col p-5">
      <div className="text-[13px] text-mute">{t('panel.recorder')}</div>
      <h2 className="text-[15px] leading-6 font-semibold">
        <button type="button" onClick={() => go('overview.blackbox')} className="hover:underline hover:decoration-faint hover:underline-offset-4">
          {t('panel.blackbox')}
        </button>
      </h2>
      <LineChart
        className="mt-3"
        times={times}
        series={series}
        label={t('panel.hottestLabel')}
        height={64}
        windowMs={15 * 60_000}
        yAxis={false}
        xAxis={false}
        unit="°C"
      />
      <Recorder />
    </section>
  )
}

function Recorder() {
  const { t } = useI18n()
  const st = useReading((s) => s.blackbox)
  return (
    <div className="num mt-3 text-[13px] text-mute">
      {!st
        ? '—'
        : st.recentIncident
          ? <span className="text-warn">{t('panel.incident')}</span>
          : st.error
            ? <span className="text-warn">{st.error}</span>
            : t('panel.status', { state: st.recording ? t('panel.recording') : t('blackbox.off'), n: st.anomalies })}
    </div>
  )
}

function EnergyCard() {
  const { t } = useI18n()
  const p = useReading((s) => s.power)
  const cfg = useConfig()
  const battery = p?.source === 'battery'
  return (
    <section className="card-surface flex min-w-0 flex-col p-5">
      <div className="text-[13px] text-mute">{t('panel.energy')}</div>
      <h2 className="text-[15px] leading-6 font-semibold">
        <button type="button" onClick={() => go('hw.energy')} className="hover:underline hover:decoration-faint hover:underline-offset-4">
          {t('panel.energyTitle')}
        </button>
      </h2>
      <div className="num mt-1 text-[13px] text-mute">
        {t('panel.drawNow')} <SensorText value={p?.wallW} format={watts} />
        {!battery && cfg && t('panel.efficiency', { p: num(cfg.psuEfficiency) })}
        {battery && t('panel.byBattery')}
      </div>
      <div className="mt-auto pt-4">
        <span className="text-[22px] leading-7 font-semibold">
          <BigSensor value={p?.costHour} format={(v) => t('panel.perHour', { v: money(v) })} />
        </span>{' '}
        {val(p?.costMonth) !== null && <span className="num text-mute">{t('panel.perMonth', { v: money(val(p?.costMonth) ?? 0) })}</span>}
        {val(p?.costHour) !== null && !!p?.missing.length && (
          <div className="mt-1 truncate text-[12.5px] text-faint" data-tip={t('panel.missingTip', { list: p.missing.join(', ') })}>
            {t('panel.missing', { list: p.missing.join(', ') })}
          </div>
        )}
      </div>
    </section>
  )
}
