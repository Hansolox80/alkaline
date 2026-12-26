import { CircleCheck, CircleX, OctagonMinus, ShieldCheck } from 'lucide-react'
import type { ReactNode } from 'react'
import { ask, Card, cn, Legend, LineChart, Meter, sensorReason, SensorText, SettingRow, TempInput, toneFor, type ChartRef, type ChartSeries, type Tone } from '@/components/ui'
import { t, useI18n, type PlainKey } from '@/i18n'
import { clock, facts, num, temp, timer, watts } from '@/lib/format'
import { api, errorCode, errorText } from '@/lib/ipc'
import { useJob } from '@/lib/job'
import { persisted, useStore } from '@/lib/store'
import { primaryGpu, useReading, val } from '@/lib/telemetry'
import { toast } from '@/lib/toast'
import { degreesApart, tempUnit } from '@/lib/units'
import type { Limit, LoadKind, SensorValue, StressArgs, StressEnd, StressOutcome, StressStatus } from '@/types/ipc'
import { untold } from './events'

export const prefs = persisted('stress', { cpu: true, gpu: true, kind: 'mixed' as LoadKind, threads: 0, seconds: 300, cpuLimit: 95, gpuLimit: 88 })

export const KINDS: Record<LoadKind, { label: PlainKey; tip: PlainKey }> = {
  mixed: { label: 'stress.mixed', tip: 'stress.mixedTip' },
  avx: { label: 'stress.avx', tip: 'stress.avxTip' },
  float: { label: 'stress.float', tip: 'stress.floatTip' },
  integer: { label: 'stress.integer', tip: 'stress.integerTip' },
}

const REASONS: Record<Limit, PlainKey> = {
  thermal: 'limit.thermal',
  power: 'limit.power',
  current: 'stress.currentLimit',
  vrm: 'stress.vrmHeat',
  reliability: 'stress.maxVoltage',
  policy: 'stress.policy',
}

/** State of the test, plus the start, which handles PCs without a temperature reading. */
export function useStress() {
  const { t } = useI18n()
  const job = useJob('stress.status', 'stress.start', 'stress.stop', 500)
  const begin = async (args: StressArgs): Promise<void> => {
    try {
      await api('stress.start', args)
      if (import.meta.env.DEV && args.gpu && !window.__TAURI_INTERNALS__) window.open(`/?lab=${encodeURIComponent('{"view":"stress","device":null}')}`)
      await job.refresh()
    } catch (e) {
      if (errorCode(e) !== 'no_sensor') {
        toast.error(errorText(e))
        return
      }
      const ok = await ask({
        title: t('stress.noTemp'),
        body: t('stress.noTempBody', { why: errorText(e) }),
        confirm: t('stress.shortTest'),
      })
      if (ok) await begin({ ...args, allowBlind: true })
    }
  }
  return { ...job, begin }
}

export function LimitFields({ disabled }: { disabled: boolean }) {
  const { t } = useI18n()
  const p = useStore(prefs)
  // Without a sensor, promising a cutoff would be misleading.
  const cpu = useReading((s) => s.cpu.temp)
  const blind = cpu && cpu.state !== 'available' ? t('stress.cutoffBlind', { why: sensorReason(cpu).replace(/\.?$/, '.') }) : ''
  const field = (key: 'cpuLimit' | 'gpuLimit', what: string, max: number) => (
    <TempInput label={t('stress.cutoffOf', { what })} value={p[key]} min={60} max={max} width="w-24" disabled={disabled} onCommit={(v) => prefs.set((s) => ({ ...s, [key]: v }))} />
  )
  return (
    <SettingRow
      title={
        <span className="inline-flex items-center gap-2">
          <ShieldCheck size={16} strokeWidth={1.75} className="text-ok-2" aria-hidden /> {t('stress.cutoff')}
        </span>
      }
      hint={t('stress.cutoffHint', { gap: `${num(degreesApart(17))} ${tempUnit()}`, blind })}
    >
      <span className="text-[13px] text-mute">CPU</span>
      {field('cpuLimit', 'CPU', 105)}
      <span className="ml-1 text-[13px] text-mute">GPU</span>
      {field('gpuLimit', 'GPU', 95)}
    </SettingRow>
  )
}

function Reading({ label, value, format }: { label: string; value: SensorValue | undefined; format: (v: number) => ReactNode }) {
  return (
    <div className="min-w-0">
      <dt className="truncate text-[12.5px] text-mute">{label}</dt>
      <dd className="num font-medium">
        <SensorText value={value} format={format} />
      </dd>
    </div>
  )
}

function Part({ title, name, value, limit, tested, children, footer }: { title: string; name: string; value: SensorValue | undefined; limit: number; tested: boolean; children: ReactNode; footer: ReactNode }) {
  const { t } = useI18n()
  const heat = val(value)
  const tone: Tone = toneFor(heat, limit - 8, limit - 2)
  return (
    <Card eyebrow={title} title={name}>
      <div className="flex items-end justify-between gap-4">
        <span className={cn('num text-[34px] leading-9 font-semibold tracking-[-0.02em]', tone === 'crit' && 'text-crit', tone === 'warn' && 'text-warn')}>
          <SensorText value={value} format={temp} verbose className={heat === null ? 'text-[14px] leading-5 font-normal tracking-normal' : ''} />
        </span>
        <span className="num text-[12.5px] text-mute">{t('stress.cutoffAt', { t: temp(limit) })}</span>
      </div>
      <Meter className="mt-3" label={t('stress.cutoffMeter', { what: title })} value={heat === null ? null : Math.max(0, heat - 30)} max={limit - 30} tone={tone} />
      <dl className="mt-4 grid grid-cols-3 gap-3">{children}</dl>
      <div className="num mt-3 border-t border-line-soft pt-3 text-[12.5px] text-mute">{tested ? footer : t('stress.notTested')}</div>
    </Card>
  )
}

/** Live CPU and GPU cards. They also work with the test stopped. */
export function LiveParts({ s, running }: { s: StressStatus | undefined; running: boolean }) {
  const { t } = useI18n()
  const c = useReading((s) => s.cpu)
  const g = useReading(primaryGpu)
  const p = useStore(prefs)
  const pct = (v: number) => `${num(v)}%`
  return (
    <div className="grid gap-5 xl:grid-cols-2">
      <Part
        title="CPU"
        name={c?.name ?? t('system.cpu')}
        value={c?.temp}
        limit={running && s ? s.cpuLimit : p.cpuLimit}
        tested={!running || Boolean(s?.cpu)}
        footer={running && s?.cpu ? t('stress.cpuFooter', { n: num(s.cpu.checks), threads: num(s.cpu.threads), errors: s.cpu.errors ? t('stress.withErrors', { n: num(s.cpu.errors) }) : t('stress.noErrors') }) : t('stress.cpuIdle')}
      >
        <Reading label={t('stress.avgClock')} value={c?.clockAvgMhz} format={clock} />
        <Reading label={t('sensors.power')} value={c?.powerW} format={watts} />
        <Reading label={t('blackbox.usage')} value={c?.load} format={pct} />
      </Part>
      {g ? (
        <Part
          title="GPU"
          name={g.name}
          value={g.temp}
          limit={running && s ? s.gpuLimit : p.gpuLimit}
          tested={!running || Boolean(s?.gpu)}
          footer={running && s?.gpu?.renderer ? t('stress.gpuFooter', { fps: num(s.gpu.fps), n: num(s.gpu.checks), errors: s.gpu.artifacts ? t('stress.withErrors', { n: num(s.gpu.artifacts) }) : t('stress.noErrors') }) : t('stress.gpuIdle')}
        >
          <Reading label={t('sensors.clock')} value={g.coreMhz} format={clock} />
          <Reading label={t('sensors.power')} value={g.powerW} format={watts} />
          <Reading label={t('blackbox.usage')} value={g.load} format={pct} />
        </Part>
      ) : (
        <Card eyebrow="GPU" title={t('gpu.none')} />
      )}
    </div>
  )
}

/** One-line summary of what limited the clock during the test. */
export function limitText(s: StressStatus): string | null {
  const part = (name: string, l: Limit[]) => (l.length ? `${name}: ${l.map((x) => t(REASONS[x])).join(', ')}` : null)
  return [part('CPU', s.cpuLimits), part('GPU', s.gpuLimits)].filter(Boolean).join('. ') || null
}

function Chart({ title, s, unit, a, b, refs }: { title: string; s: StressStatus; unit: string; a: keyof StressStatus['series']; b: keyof StressStatus['series']; refs?: ChartRef[] }) {
  const { t } = useI18n()
  const series: ChartSeries[] = [
    { id: 'cpu', label: 'CPU', values: s.series[a] },
    { id: 'gpu', label: 'GPU', values: s.series[b] },
  ]
  return (
    <div className="min-w-0">
      <div className="mb-2 flex items-center justify-between gap-4">
        <span className="text-[13px] text-mute">{title}</span>
        <Legend series={series} {...(refs && { refs })} />
      </div>
      <LineChart times={s.series.ts} series={series} label={title} height={refs ? 220 : 150} unit={unit} xAxis="elapsed" maxGap={60_000} {...(refs ? { refs } : { min: 0 })} empty={s.series.ts.length > 4 ? t('stress.noData') : t('stress.chartStarts')} />
    </div>
  )
}

export function StressCharts({ s }: { s: StressStatus }) {
  const { t } = useI18n()
  const refs = [
    ...(s.cpu || !s.gpu ? [{ value: s.cpuLimit, label: t('stress.cpuCutoffAt', { t: temp(s.cpuLimit) }), color: 'series-1' }] : []),
    ...(s.gpu ? [{ value: s.gpuLimit, label: t('stress.gpuCutoffAt', { t: temp(s.gpuLimit) }), color: 'series-2' }] : []),
  ].filter((r) => r.value > 0)
  return (
    <Card title={t('stress.during')} bodyClass="gap-6">
      <Chart title={t('sensors.temperature')} s={s} unit="°C" a="cpuTemp" b="gpuTemp" refs={refs} />
      <div className="grid gap-6 xl:grid-cols-2">
        <Chart title="Clock (MHz)" s={s} unit="MHz" a="cpuMhz" b="gpuMhz" />
        <Chart title={t('stress.powerChart')} s={s} unit="W" a="cpuW" b="gpuW" />
      </div>
    </Card>
  )
}

const OUTCOMES: Record<StressOutcome, { icon: typeof CircleCheck; cls: string }> = {
  passed: { icon: CircleCheck, cls: 'text-ok' },
  failed: { icon: CircleX, cls: 'text-crit' },
  stopped: { icon: OctagonMinus, cls: 'text-mute' },
}

export function OutcomeIcon({ outcome, size = 18 }: { outcome: StressOutcome; size?: number }) {
  const { icon: Icon, cls } = OUTCOMES[outcome]
  return <Icon size={size} strokeWidth={1.9} className={cn('shrink-0', cls)} aria-hidden />
}

export function EndCard({ end, s }: { end: StressEnd; s: StressStatus }) {
  const { t } = useI18n()
  const why = limitText(s)
  const more = untold(s.events, end.text)
  const p = s.peak
  const peaks = [
    p.cpuTemp !== null && s.cpu && t('stress.cpuUpTo', { t: temp(p.cpuTemp) }),
    p.cpuMhzMin !== null && s.cpu && t('stress.minClock', { v: clock(p.cpuMhzMin) }),
    p.gpuTemp !== null && s.gpu && t('stress.gpuUpTo', { t: temp(p.gpuTemp) }),
    p.gpuMhzMin !== null && s.gpu && t('stress.minClock', { v: clock(p.gpuMhzMin) }),
  ].filter(Boolean)
  return (
    <Card>
      <div className="flex items-start gap-3.5" role="status">
        <OutcomeIcon outcome={end.outcome} size={24} />
        <div className="min-w-0">
          <div className="text-[16px] font-semibold">{end.title}</div>
          <p className="mt-0.5 text-[13.5px] text-mute">{end.text}</p>
          {peaks.length > 0 && <p className="num mt-2 text-[13px]">{facts(peaks)}</p>}
          {why && <p className="mt-1 text-[13px] text-mute">{t('stress.clockLimited', { why })}</p>}
          {more.length > 0 && <p className="mt-1 text-[13px] text-mute">{more.map(({ text, n }) => (n > 1 ? t('stress.times', { what: text, n: num(n) }) : text)).join('. ')}.</p>}
        </div>
        <span className="num ml-auto shrink-0 text-[13px] text-mute">{timer(s.elapsed)}</span>
      </div>
    </Card>
  )
}
