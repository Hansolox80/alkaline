import { useMemo } from 'react'
import { DeltaText, Legend, LineChart, Note, Stat, Table, Td, Th, Tr, type ChartSeries } from '@/components/ui'
import { useI18n, type I18n } from '@/i18n'
import { delta } from '@/lib/compare'
import { ago, mem, money, num, pct, temp, watts } from '@/lib/format'
import type { AiRun } from '@/types/ai'
import { MEASURES, type MeasureId, type MeasureUnit } from './runs'
import { AiTerm, cacheName, kilo, tokens } from './shared'

/** Milliseconds as a person reads them. */
export const wait = (t: I18n['t'], ms: number) => (ms < 1000 ? t('ai.ms', { n: num(ms, ms < 10 ? 1 : 0) }) : t('ai.seconds', { n: num(ms / 1000, ms < 10_000 ? 2 : 1) }))

/** An amount of money that may be smaller than a cent. */
export const cost = (v: number) => (v > 0 && v < 0.005 ? `< ${money(0.01)}` : money(v))

/** A measurement with its unit. `kwh` = price of one kWh, to show the energy as money. */
export function measureText(t: I18n['t'], id: MeasureId, v: number, kwh: number): string {
  const by: Record<MeasureUnit, () => string> = {
    speed: () => tokens(v),
    ms: () => wait(t, v),
    seconds: () => wait(t, v * 1000),
    perWatt: () => t('ai.eff.perWatt', { n: num(v, v < 10 ? 2 : 1) }),
    kwh: () => cost(v * kwh),
    bytes: () => mem(v),
    temp: () => temp(v),
    pct: () => pct(v),
    watts: () => watts(v),
  }
  return by[MEASURES[id].unit]()
}

/** Everything that decides the speed of a benchmark, in one line. */
export function runOptions(t: I18n['t'], r: AiRun): string {
  const on = Math.min(r.gpuLayers, r.layers)
  return [
    on ? t('ai.run.onCard', { n: on, total: r.layers }) : t('ai.run.onCpu'),
    r.flash ? null : t('ai.run.flashOff'),
    r.cache === 'f16' ? null : t('ai.run.cache', { format: cacheName(r.cache) }),
    r.onAc === false ? t('ai.run.battery') : null,
  ]
    .filter(Boolean)
    .join(' · ')
}

export function RunLine({ r }: { r: AiRun }) {
  const { t } = useI18n()
  return (
    <p className="text-[13px] text-mute">
      <span className="font-medium text-ink">{r.model}</span>
      {` · ${r.label} ${r.tag} · ${runOptions(t, r)}`}
      {r.ts > 0 && ` · ${ago(r.ts)}`}
    </p>
  )
}

const SPEEDS = ['tg128', 'tg512', 'pp512', 'pp2048', 'ttft', 'tpot', 'p95', 'p99'] as const

export function SpeedView({ r, running }: { r: AiRun; running: boolean }) {
  const { t } = useI18n()
  return (
    <div className="grid grid-cols-2 gap-x-6 gap-y-5 xl:grid-cols-4">
      {SPEEDS.map((id) => {
        const v = r.speed[id]
        const long = id === 'tg512' || id === 'pp2048'
        const name = t(`ai.m.${id}`)
        return (
          <Stat
            key={id}
            label={id === 'ttft' || id === 'tpot' ? <AiTerm k={id}>{name}</AiTerm> : name}
            value={v === null ? '—' : measureText(t, id, v, 0)}
            hint={v === null && long && !running ? t('ai.m.long') : t(`ai.m.${id}Hint`)}
          />
        )
      })}
    </div>
  )
}

const GB = 1024 ** 3
/** The driver always keeps a little of each program in the shared memory. */
const SPILL = 100e6

export function ContextView({ r, running }: { r: AiRun; running: boolean }) {
  const { t, lang } = useI18n()
  const curve = r.curve
  const [names, times, speed, memory] = useMemo(
    () => [
      curve.map((p) => kilo(p.context)),
      curve.map((_, i) => i),
      [{ id: 'writing', label: t('ai.m.writing'), values: curve.map((p) => p.writing), area: true }] satisfies ChartSeries[],
      [{ id: 'vram', label: t('ai.m.memory'), values: curve.map((p) => (p.vram === null ? null : p.vram / GB)), area: true }] satisfies ChartSeries[],
    ],
    [curve, lang],
  )
  const [first, last] = [curve[0], curve.at(-1)]
  const onCard = curve.some((p) => p.vram !== null)
  const spilled = curve.some((p) => (p.shared ?? 0) >= SPILL)
  return (
    <div className="flex flex-col gap-5">
      {curve.length > 1 && first && last ? (
        <>
          <div className={onCard ? 'grid gap-6 xl:grid-cols-2' : ''}>
            <div>
              <div className="mb-2 text-[13px] text-mute">{t('ai.m.writing')} (tok/s)</div>
              <LineChart times={times} names={names} series={speed} label={t('ai.m.writing')} height={190} min={0} digits={1} unit="tok/s" />
            </div>
            {onCard && (
              <div>
                <div className="mb-2 text-[13px] text-mute">{t('ai.m.memory')} (GB)</div>
                <LineChart times={times} names={names} series={memory} label={t('ai.m.memory')} height={190} min={0} digits={1} unit="GB" />
              </div>
            )}
          </div>
          <p className="text-[13px] text-mute">
            {t('ai.ctx.lost', { from: kilo(first.context), to: kilo(last.context), a: tokens(first.writing), b: tokens(last.writing), pct: signedPct(delta(last.writing, first.writing, false).pct) })}
          </p>
        </>
      ) : (
        !running && <p className="text-[13px] text-mute">{t('ai.ctx.one')}</p>
      )}
      <Table>
        <thead>
          <tr>
            <Th>{t('ai.ctx.conversation')}</Th>
            <Th right>{t('ai.m.writing')}</Th>
            <Th right>{t('ai.m.reading')}</Th>
            {onCard && <Th right>{t('ai.m.memory')}</Th>}
            {spilled && (
              <Th right>
                <AiTerm k="spill">{t('ai.ctx.shared')}</AiTerm>
              </Th>
            )}
            {onCard && <Th right>{t('ai.ctx.layers')}</Th>}
          </tr>
        </thead>
        <tbody>
          {curve.map((p) => (
            <Tr key={p.context}>
              <Td className="num font-medium">{kilo(p.context)}</Td>
              <Td right>{tokens(p.writing)}</Td>
              <Td right className="text-mute">
                {tokens(p.reading)}
              </Td>
              {onCard && <Td right>{p.vram === null ? '—' : mem(p.vram)}</Td>}
              {spilled && <Td right>{(p.shared ?? 0) < SPILL ? '—' : mem(p.shared!)}</Td>}
              {onCard && (
                <Td right className="text-mute">
                  {num(Math.min(p.layers, r.layers))}
                </Td>
              )}
            </Tr>
          ))}
        </tbody>
      </Table>
    </div>
  )
}

const signedPct = (v: number | null) => (v === null ? '0' : `${v < -0.5 ? '−' : v > 0.5 ? '+' : ''}${num(Math.abs(v))}`)

export function HeatView({ r, running }: { r: AiRun; running: boolean }) {
  const { t, lang } = useI18n()
  const h = r.heat
  const samples = h?.samples
  const { times, speed, temps, clocks } = useMemo(() => {
    const all = samples ?? []
    const line = (id: string, label: string, key: 'speed' | 'gpu' | 'hotspot' | 'memory' | 'cpu' | 'mhz'): ChartSeries => ({ id, label, values: all.map((s) => s[key]) })
    const known = (s: ChartSeries) => s.values.some((v) => v !== null)
    return {
      times: all.map((s) => s.t * 1000),
      speed: [{ ...line('speed', t('ai.heat.speed'), 'speed'), area: true }],
      temps: [line('gpu', t('ai.heat.gpu'), 'gpu'), line('hotspot', t('ai.heat.hotspot'), 'hotspot'), line('memory', t('ai.heat.memory'), 'memory'), line('cpu', t('ai.heat.cpu'), 'cpu')].filter(known),
      clocks: [line('mhz', t('ai.heat.clock'), 'mhz')].filter(known),
    }
  }, [samples, lang])
  if (!h) return null
  const lost = delta(h.last, h.first, false)
  const fell = num(Math.max(0, -(lost.pct ?? 0)))
  const hot = h.thermal !== null && h.thermal > 0
  const clock = r.gpuLayers > 0 ? t('ai.heat.clock') : t('ai.heat.clockCpu')
  // The lines may be many seconds apart in a long test.
  const chart = { times, xAxis: 'elapsed' as const, maxGap: 120_000 }
  return (
    <div className="flex flex-col gap-5">
      <div className="grid grid-cols-2 gap-x-6 gap-y-5 xl:grid-cols-4">
        <Stat label={t('ai.m.first')} value={tokens(h.first)} />
        <Stat
          label={t('ai.m.last')}
          value={
            <span className="flex items-baseline gap-2">
              {tokens(h.last)}
              {h.seconds > 30 && <DeltaText className="text-[13px] font-normal" value={lost} />}
            </span>
          }
        />
        <Stat label={t('ai.heat.thermal')} value={h.thermal === null ? '—' : pct(h.thermal)} hint={t('ai.heat.ofTime')} tone={hot && h.verdict === 'throttled' ? 'crit' : 'neutral'} />
        <Stat label={t('ai.heat.power')} value={h.power === null ? '—' : pct(h.power)} hint={t('ai.heat.ofTime')} />
      </div>
      {!running && (
        <Note tone={h.verdict === 'throttled' ? 'warn' : 'neutral'}>
          {h.verdict === 'good'
            ? t('ai.heat.good')
            : h.verdict === 'warm'
              ? hot
                ? t('ai.heat.warmHot', { n: num(h.thermal!, h.thermal! < 1 ? 1 : 0) })
                : t('ai.heat.warm', { pct: fell })
              : hot
                ? t('ai.heat.throttled', { n: num(h.thermal!) })
                : t('ai.heat.unknown', { pct: fell })}
        </Note>
      )}
      <div>
        <div className="mb-2 text-[13px] text-mute">{t('ai.heat.speed')} (tok/s)</div>
        <LineChart {...chart} series={speed} label={t('ai.heat.speed')} height={170} min={0} digits={1} unit="tok/s" />
      </div>
      {(temps.length > 0 || clocks.length > 0) && (
        <div className="grid gap-6 xl:grid-cols-2">
          {temps.length > 0 && (
            <div>
              <div className="mb-2 flex flex-wrap items-center justify-between gap-x-4 gap-y-1 text-[13px] text-mute">
                {t('ai.heat.temps')}
                <Legend series={temps} />
              </div>
              <LineChart {...chart} series={temps} label={t('ai.heat.temps')} height={170} unit="°C" />
            </div>
          )}
          {clocks.length > 0 && (
            <div>
              <div className="mb-2 text-[13px] text-mute">{clock} (MHz)</div>
              <LineChart {...chart} series={clocks} label={clock} height={170} unit="MHz" />
            </div>
          )}
        </div>
      )}
    </div>
  )
}
