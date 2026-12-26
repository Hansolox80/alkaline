import { useMemo, useState, type ReactNode } from 'react'
import { BigSensor, Card, cn, Legend, LineChart, Meter, Segmented, SensorText, Term, toneFor, type ChartSeries } from '@/components/ui'
import { t, useI18n, type PlainKey } from '@/i18n'
import { useConfig } from '@/lib/app'
import { clock, diskSize, gb, mem, money, num, pct, size, tempShort, watts } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { go } from '@/lib/nav'
import { programName, ramChannels, ramModel, ramSlots, ramStatus } from '@/lib/ram'
import { primaryGpu, useLive, usePoints, useReading, val } from '@/lib/telemetry'
import { usePace } from '@/lib/window'
import type { CpuLive, GpuLive, Limit, Point, SensorValue, SystemInfo } from '@/types/ipc'
import { AuditCard } from './AuditCard'

/**
 * The whole screen fits in the window that alkaline opens, with the bar of the limited mode too, and also on a laptop of 1080 lines at
 * 125%, where there are 816 points above the taskbar. The chart and the audit take the height that is left. In a smaller window the
 * cards keep their size and the screen scrolls.
 */
export default function Panel() {
  const { t } = useI18n()
  const info = useApi('system.info').data
  return (
    <div className="animate-enter mx-auto flex min-h-full w-full max-w-[1480px] shrink-0 flex-col gap-3 px-[22px] py-5 [@media(max-height:840px)]:py-4">
      <header>
        <h1 className="text-[26px] leading-8 font-semibold tracking-[-0.01em]">{t('panel.title')}</h1>
        <p className="mt-0.5 text-[14px] text-mute [@media(max-height:840px)]:hidden">{t('panel.subtitle')}</p>
      </header>
      <div className="grid flex-1 grid-cols-6 gap-4">
        <ThermalCard className="col-span-6 min-h-72 xl:col-span-4 xl:min-h-0" />
        <AuditCard className="col-span-6 h-72 xl:col-span-2 xl:h-auto" />
      </div>
      <div className="grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-4">
        <CpuCard info={info} />
        <GpuCard />
        <RamCard info={info} />
        <StorageCard />
      </div>
      <div className="grid gap-4 md:grid-cols-2 xl:grid-cols-3">
        <MemoryCard />
        <BlackboxCard />
        <EnergyCard />
      </div>
    </div>
  )
}

/** Two lines of a reason in the height of the big number. */
const LINES = 'h-9 leading-[18px]'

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
    const p = points.slice(points.findLastIndex((x) => x.ts < from) + 1)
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
        className="min-h-20"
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

/**
 * Every line has its own fixed height and is cut instead of wrapping, so the card keeps the same size whatever the values are.
 * The tooltip of a cut line has the rest. In the narrowest cards the share stands without its word and the number is smaller:
 * `part` is that share.
 */
function Stat({ title, model, tab, big, line, load, part, meter, foot }: { title: string; model: string; tab: string; big: ReactNode; line: ReactNode; load: ReactNode; part: number | null; meter: ReactNode; foot: ReactNode }) {
  return (
    <section className="card-surface @container min-w-0 px-5 py-4">
      <div className="flex items-baseline justify-between gap-2">
        <h2 className="text-[15px] leading-6 font-semibold whitespace-nowrap">
          <button type="button" onClick={() => go(tab)} className="hover:underline hover:decoration-faint hover:underline-offset-4">
            {title}
          </button>
        </h2>
        <span className={cn('num shrink-0 text-[13px] text-mute', part !== null && '@max-[206px]:hidden')}>{load}</span>
        {part !== null && <span className="num hidden shrink-0 text-[13px] text-mute @max-[206px]:block">{pct(part)}</span>}
      </div>
      <div className="h-5 truncate text-[13px] text-mute">{model}</div>
      <div className="num -mx-1 mt-2 flex h-9 items-baseline gap-1.5 overflow-clip px-1 text-[30px] leading-9 font-semibold tracking-[-0.02em] whitespace-nowrap @max-[206px]:text-[26px]">{big}</div>
      <Cut className="mt-1">{line}</Cut>
      <div className="mt-3">{meter}</div>
      <Cut className="mt-2">{foot}</Cut>
    </section>
  )
}

/** One line of 20 px, whatever is in it. What cuts it leaves room around for the ring of the focus, and never scrolls with it. */
function Cut({ className, children }: { className: string; children: ReactNode }) {
  return (
    <div className={cn('num flow-root h-5 text-[13px] leading-5 text-mute', className)}>
      <div className="-m-1 h-7 truncate overflow-clip p-1">{children}</div>
    </div>
  )
}

/** The brand comes before every model and only takes room from what tells them apart. */
const short = (name: string) => name.replace(/^(NVIDIA|AMD|Intel\(R\)|Intel)\s+/, '')

const Dot = () => <span aria-hidden>·</span>

/**
 * Short facts in one line, the ones that matter most first. In a narrow card, the last ones stay out whole instead of being cut:
 * they go to a second line, too far below to show. The ones that explain themselves come first, where the keyboard can see them.
 */
function Facts({ all }: { all: ({ text: string; tip?: string; warn?: boolean } | null)[] }) {
  return (
    // Each line begins with a dot, which the edge hides.
    <span className="-ml-[0.85em] flex flex-wrap gap-y-2 whitespace-nowrap">
      {all.filter((x) => x !== null).map((x) => (
        <span key={x.text} className={cn('relative pl-[0.85em] before:absolute before:left-[0.28em] before:text-mute before:content-["·"]', x.warn && 'text-warn')}>
          <span data-tip={x.tip} tabIndex={x.tip ? 0 : undefined}>
            {x.text}
          </span>
        </span>
      ))}
    </span>
  )
}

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
  if (c.limitsKnown) return c.limits.length ? <span className="text-warn">{limitText(c.limits)}</span> : <span data-tip={t('limit.none')}>{t('panel.noLimit')}</span>
  // Without access to the registers, Windows still tells when it limits the maximum frequency.
  const p = val(c.perfLimit)
  if (p !== null) return p < 100 ? <span className="text-warn">{t('limit.windows', { p: num(p) })}</span> : <span data-tip={t('limit.noneWindows')}>{t('panel.noLimit')}</span>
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
      big={<BigSensor value={c?.temp} format={tempShort} lines={LINES} />}
      line={
        <>
          <SensorText value={c?.clockMhz} format={clock} /> <Dot /> <SensorText value={c?.powerW} format={watts} />
          {info && (
            <>
              {' '}
              <Dot /> <span>{t('panel.cores', { n: info.cpu.topology.cores })}</span>
            </>
          )}
        </>
      }
      load={<SensorText value={c?.load} format={(v) => t('panel.load', { v: num(v) })} />}
      part={val(c?.load)}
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
  if (g?.asleep) return <span className="text-[22px] text-mute">{t('panel.asleep')}</span>
  return <BigSensor value={g?.temp} format={tempShort} lines={LINES} />
}

function GpuCard() {
  const { t } = useI18n()
  const g = useReading(primaryGpu)
  const used = val(g?.vramUsed)
  const total = val(g?.vramTotal)
  return (
    <Stat
      title="GPU"
      model={g ? short(g.name) : t('common.reading')}
      tab="hw.gpu"
      big={gpuBig(g)}
      line={
        g?.asleep ? (
          t('panel.gpuOff')
        ) : (
          <>
            <SensorText value={g?.coreMhz} format={(v) => `${num(v)} MHz`} /> <Dot /> <Term k="Hotspot">Hotspot</Term> <SensorText value={g?.hotspot} format={tempShort} />
          </>
        )
      }
      load={g?.asleep ? t('panel.zeroLoad') : <SensorText value={g?.load} format={(v) => t('panel.load', { v: num(v) })} />}
      part={g?.asleep ? 0 : val(g?.load)}
      meter={<Meter value={g?.asleep ? 0 : val(g?.load)} label={t('panel.gpuLoad')} />}
      foot={
        <>
          <Term k="VRAM" />: {used !== null && total !== null ? `${gb(used)} / ${gb(total)} GB` : <SensorText value={g?.vramUsed} format={(v) => mem(v)} />}
          {!g?.asleep && (
            <>
              {' '}
              <Dot /> <SensorText value={g?.powerW} format={watts} />
            </>
          )}
        </>
      }
    />
  )
}

function RamCard({ info }: { info: SystemInfo | undefined }) {
  const { t } = useI18n()
  const r = useReading((s) => s.ram)
  const status = info && ramStatus(info)
  const facts = info ? [ramChannels(info), ramSlots(info)].map((text) => (text === null ? null : { text })) : []
  // With 100 GB or more, the decimals would take the room of the total.
  const size = (bytes: number) => `${num(bytes / 1024 ** 3, (r?.total ?? 0) >= 100 * 1024 ** 3 ? 0 : 1)} GB`
  return (
    <Stat
      title={t('panel.memory')}
      model={info ? ramModel(info) : t('common.reading')}
      tab="hw.memory"
      big={
        r?.total ? (
          <>
            {size(r.used)} <span className="text-[13px] font-normal tracking-normal text-mute">{t('panel.ramOf', { total: size(r.total) })}</span>
          </>
        ) : (
          '—'
        )
      }
      line={<Facts all={[status ?? null, ...facts]} />}
      load={r?.total ? t('panel.ramLoad', { p: num(r.load) }) : '—'}
      part={r?.total ? r.load : null}
      meter={<Meter value={r?.total ? r.load : null} tone={toneFor(r?.load ?? null, 90, 96)} label={t('panel.ramLabel')} />}
      foot={
        r?.total ? (
          <span data-tip={r.committed === null ? undefined : `${t('panel.ramCommitted', { size: mem(r.committed) })}. ${t('panel.ramCommittedTip', { limit: r.commitLimit === null ? '—' : mem(r.commitLimit) })}`} tabIndex={0}>
            {t('panel.ramAvailable', { size: `${gb(r.total - r.used)} GB` })}
          </span>
        ) : (
          '—'
        )
      }
    />
  )
}

const ROWS = 4

/** What is using the RAM: the question that a full bar leaves open. */
function MemoryCard() {
  const { t } = useI18n()
  const q = useApi('activity.memory', { top: ROWS }, { every: usePace(5000) })
  const rows = q.data?.programs ?? []
  return (
    <Small title={t('memory.who')} tab="hw.memory" action={t('memory.all')}>
      {q.error ? (
        <p className="text-[13px] text-mute">{q.error.message}</p>
      ) : (
        <ul className="flex flex-1 flex-col justify-between">
          {Array.from({ length: ROWS }, (_, i) => {
            const p = rows[i]
            return (
              <li key={i} className="flex h-5 items-center gap-3 text-[13px] leading-5">
                <span className="min-w-0 flex-1 truncate">{p ? programName(p) : ''}</span>
                <span className="w-20 shrink-0 @max-[280px]:w-12">{p && <Meter className="h-1.5" value={p.memory} max={rows[0]!.memory} label={programName(p)} />}</span>
                <span className="num w-16 shrink-0 text-right text-mute">{p && mem(p.memory)}</span>
              </li>
            )
          })}
        </ul>
      )}
    </Small>
  )
}

/** Card of the last row. They all have the height of the list of programs. */
function Small({ title, tab, action, children }: { title: string; tab: string; action?: string; children: ReactNode }) {
  return (
    <section className="card-surface @container flex h-[156px] min-w-0 flex-col px-5 py-4">
      <div className="mb-2.5 flex items-baseline justify-between gap-3">
        <h2 className="-m-1 truncate p-1 text-[15px] leading-6 font-semibold">
          <button type="button" onClick={() => go(tab)} className="hover:underline hover:decoration-faint hover:underline-offset-4">
            {title}
          </button>
        </h2>
        {action && (
          <button type="button" onClick={() => go(tab)} className="shrink-0 text-[13px] text-mute hover:text-ink">
            {action}
          </button>
        )}
      </div>
      {children}
    </section>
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
      model={main ? `${diskSize(main.disk.size)} · ${main.disk.model}` : q.error ? t('panel.unreadable') : t('common.reading')}
      tab="hw.disks"
      big={
        life !== null ? (
          <span className={smart?.status === 'critical' ? 'num text-crit' : smart?.status === 'warning' ? 'num text-warn' : 'num'}>{num(life)}%</span>
        ) : main ? (
          <span className="text-[22px]">{status}</span>
        ) : (
          '—'
        )
      }
      line={
        <>
          <span>{t('panel.health')}</span> <Dot /> <SensorText value={smart?.temp} format={tempShort} /> <Dot />{' '}
          <SensorText value={smart?.written} format={(v) => `${num(v / 1e12, v < 1e13 ? 1 : 0)}`} /> <Term k="TBW">TBW</Term>
        </>
      }
      load={used !== null && vol ? t('panel.usedShort', { p: pct(used) }) : '—'}
      part={used}
      meter={<Meter value={used} tone={toneFor(used, 90, 97)} label={t('panel.usedLabel')} />}
      foot={
        <>
          {vol && t('panel.free', { drive: vol.letter, size: size(vol.free) })} {link ? `PCIe ${link.gen}.0 x${link.width}` : (main?.disk.bus ?? '—')}
        </>
      }
    />
  )
}

function BlackboxCard() {
  const { t } = useI18n()
  // In 15 minutes over the width of this card, 3 s are one pixel.
  const points = usePoints(3000)
  // Curve of the higher temperature between CPU and GPU, which is what matters in a crash.
  const { times, series } = useMemo(() => {
    const hot = points.map((x) => Math.max(x.cpuTemp ?? -1, x.gpuHotspot ?? x.gpuTemp ?? -1)).map((v) => (v < 0 ? null : v))
    return { times: points.map((x) => x.ts), series: [{ id: 'hot', label: t('panel.hottest'), values: hot, area: true, color: 'series-2' }] }
  }, [points, t])
  return (
    <Small title={t('panel.blackbox')} tab="overview.blackbox">
      <LineChart times={times} series={series} label={t('panel.hottestLabel')} height={58} windowMs={15 * 60_000} yAxis={false} xAxis={false} unit="°C" />
      <Recorder />
    </Small>
  )
}

function Recorder() {
  const { t } = useI18n()
  const st = useReading((s) => s.blackbox)
  return (
    <div className="num mt-auto truncate text-[13px] leading-5 text-mute">
      {!st
        ? '—'
        : st.recentIncident
          ? <span className="text-warn" data-tip={t('panel.incidentTip')}>{t('panel.incident')}</span>
          : st.error
            ? <span className="text-warn">{st.error}</span>
            : t('panel.status', { state: st.recording ? t('panel.recording') : t('blackbox.off'), n: st.anomalies })}
    </div>
  )
}

function EnergyCard() {
  const { t } = useI18n()
  const p = useReading((s) => s.power)
  const battery = p?.source === 'battery'
  const missing = val(p?.costHour) !== null && !!p?.missing.length
  return (
    <Small title={t('panel.energyTitle')} tab="hw.energy">
      <div className="num flex h-8 items-baseline gap-1.5 text-[22px] leading-8 font-semibold">
        <BigSensor value={p?.costHour} format={(v) => t('panel.perHour', { v: money(v) })} lines="h-8 leading-4" />
      </div>
      <div className="num h-5 truncate text-[13px] leading-5 text-mute">{val(p?.costMonth) !== null && t('panel.perMonth', { v: money(val(p?.costMonth) ?? 0) })}</div>
      <div className="num mt-auto truncate text-[13px] leading-5 text-mute">
        {t('panel.drawNow')} <SensorText value={p?.drawW} format={watts} />{' '}
        {battery ? t('panel.byBattery') : missing ? <span data-tip={t('panel.missingTip', { list: p.missing.join(', ') })}>· {t('panel.partial')}</span> : val(p?.drawW) !== null && t('panel.atWall')}
      </div>
    </Small>
  )
}
