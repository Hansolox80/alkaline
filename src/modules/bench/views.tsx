import { useEffect, useRef, useState, type ReactNode } from 'react'
import { Badge, Canvas, cn, DeltaText, Meter, Table, Td, Term, Th, Tr, type BadgeTone } from '@/components/ui'
import { t, useI18n, type PlainKey } from '@/i18n'
import { delta } from '@/lib/compare'
import { num } from '@/lib/format'
import { liveFrame } from '@/lib/ipc'
import { metricText, parts } from '@/lib/measure'
import type { AiModel, BenchEntry, BenchStatus, Metric } from '@/types/ipc'
import { metric } from './meta'

/** Image published by the backend, refreshed when `version` changes. */
export function FrameView({ version, children }: { version: number; children: ReactNode }) {
  const { t } = useI18n()
  const canvas = useRef<HTMLCanvasElement>(null)
  const [shown, setShown] = useState(false)
  useEffect(() => {
    // Zero: the last test wasn't this one, so the stored image belongs to another.
    if (!version) {
      setShown(false)
      return
    }
    let alive = true
    liveFrame('bench')
      .then((img) => {
        const c = canvas.current
        if (!alive || !c) return
        setShown(Boolean(img))
        if (!img) return
        if (c.width !== img.width || c.height !== img.height) Object.assign(c, { width: img.width, height: img.height })
        c.getContext('2d')?.putImageData(img, 0, 0)
      })
      // A lost image doesn't matter: the next one arrives right after.
      .catch(() => undefined)
    return () => {
      alive = false
    }
  }, [version])
  return (
    <div className="relative aspect-video w-full overflow-hidden rounded-lg bg-track">
      <Canvas ref={canvas} role="img" aria-label={t('bench.frame')} className={cn('h-full w-full', !shown && 'invisible')} />
      {!shown && <div className="absolute inset-0 flex items-center justify-center px-8 text-center text-[13.5px] text-mute">{children}</div>}
    </div>
  )
}

export function Progress({ s }: { s: BenchStatus }) {
  const { t } = useI18n()
  return (
    <div role="status">
      <div className="num mb-2 flex justify-between gap-4 text-[13px] text-mute">
        <span className="truncate">{s.phase}</span>
        <span>{num(s.progress * 100)}%</span>
      </div>
      <Meter label={t('bench.progress')} value={s.progress} max={1} />
    </div>
  )
}

/** List of measurements, with the difference from the previous comparable result. */
export function MetricList({ metrics, before }: { metrics: Metric[]; before: BenchEntry | null }) {
  const { t } = useI18n()
  return (
    <dl className="flex flex-col">
      {metrics.map((m) => {
        const old = before && metric(before.metrics, m.id)
        const [value, unit] = parts(m)
        return (
          <div key={m.id} className="flex items-baseline justify-between gap-3 border-b border-line-soft py-2 last:border-0">
            <dt className="text-[13px] text-mute">{m.label}</dt>
            <dd className="num flex items-baseline gap-2.5">
              {old && <DeltaText className="text-[12.5px]" value={delta(m.value, old.value, m.lower)} tip={t('bench.before', { v: metricText(old) })} />}
              <span className="font-semibold">
                {value}
                {unit && <span className="ml-1 text-[12.5px] font-normal text-mute">{unit}</span>}
              </span>
            </dd>
          </div>
        )
      })}
    </dl>
  )
}

const kb = (v: number) => (v >= 1024 * 1024 ? `${num(v / 1024 / 1024)} GB` : v >= 1024 ? `${num(v / 1024, 1, 0)} MB` : `${num(v)} KB`)

/** Latency by block size, with both axes on a logarithmic scale. */
function LatencyChart({ points }: { points: [kb: number, ns: number][] }) {
  const { t } = useI18n()
  const box = useRef<HTMLDivElement>(null)
  const [w, setW] = useState(0)
  const [hover, setHover] = useState<number | null>(null)
  useEffect(() => {
    const ro = new ResizeObserver(([e]) => e && setW(Math.floor(e.contentRect.width)))
    ro.observe(box.current!)
    return () => ro.disconnect()
  }, [])
  const h = 300
  // The widest label, "100 ns", starts where the rest of the card does.
  const [l, r, up, b] = [48, 12, 12, 28]
  const x1 = Math.max(18, Math.ceil(Math.log2(points.at(-1)?.[0] ?? 0)))
  const top = Math.max(120, ...points.map((p) => p[1] * 1.15))
  const px = (v: number) => l + ((Math.log2(v) - 4) / (x1 - 4)) * (w - l - r)
  const py = (v: number) => up + (1 - Math.log10(Math.max(0.5, v) / 0.5) / Math.log10(top / 0.5)) * (h - up - b)
  const at = hover === null ? null : points[hover]
  // Each label doubles the size as many times as it takes to have room: the first and the last ones grow inwards.
  const step = [2, 4, 6].find((s) => (s * (w - l - r)) / (x1 - 4) >= 84) ?? 8
  const xs = Array.from({ length: 12 }, (_, i) => 4 + i * step).filter((e) => e <= x1)
  return (
    <div ref={box} className="relative" style={{ height: h }}>
      {w > 0 && (
        <svg
          width={w}
          height={h}
          role="img"
          aria-label={t('bench.latencyChart')}
          onMouseLeave={() => setHover(null)}
          onMouseMove={(e) => {
            const x = e.nativeEvent.offsetX
            let best: number | null = null
            points.forEach((p, i) => {
              if (best === null || Math.abs(px(p[0]) - x) < Math.abs(px(points[best]![0]) - x)) best = i
            })
            setHover(best)
          }}
        >
          {[1, 10, 100].map((v) => (
            <g key={v}>
              <line x1={l} x2={w - r} y1={py(v)} y2={py(v)} className="stroke-line" />
              <text x={l - 8} y={py(v) + 4} textAnchor="end" className="num fill-mute text-[12px]">{`${v} ns`}</text>
            </g>
          ))}
          {xs.map((e) => (
            <text key={e} x={px(2 ** e)} y={h - 8} textAnchor={e === 4 ? 'start' : e === x1 ? 'end' : 'middle'} className="num fill-mute text-[12px]">
              {kb(2 ** e)}
            </text>
          ))}
          <polyline points={points.map((p) => `${px(p[0])},${py(p[1])}`).join(' ')} fill="none" strokeWidth={2} strokeLinejoin="round" className="stroke-(--series-1)" />
          {at && (
            <>
              <line x1={px(at[0])} x2={px(at[0])} y1={up} y2={h - b} className="stroke-line-strong" />
              <circle cx={px(at[0])} cy={py(at[1])} r={4.5} strokeWidth={2} className="fill-(--series-1) stroke-(--card-bottom)" />
            </>
          )}
        </svg>
      )}
      {at && (
        <div className="num pointer-events-none absolute z-10 rounded-lg border border-line bg-raised px-3 py-2 text-[12.5px] shadow-(--shadow-pop)" style={{ top: up, ...(px(at[0]) > w / 2 ? { right: w - px(at[0]) + 12 } : { left: px(at[0]) + 12 }) }}>
          <div className="text-mute">{t('bench.block', { size: kb(at[0]) })}</div>
          <div className="font-semibold">{num(at[1], 1)} ns</div>
        </div>
      )}
      {!points.length && <div className="absolute inset-0 flex items-center justify-center text-[13.5px] text-mute">{t('bench.latencyEmpty')}</div>}
    </div>
  )
}

const MEMORY_GROUPS: [title: PlainKey, ids: string[]][] = [
  ['bench.waitTime', ['l1', 'l2', 'l3', 'ram']],
  ['bench.ramSpeed', ['read', 'write', 'copy']],
  ['bench.gameLoad', ['load', 'pack', 'unpack', 'files']],
]

/** Latency curve and the measurements in three groups. */
export function MemoryView({ points, metrics, before }: { points: [kb: number, ns: number][]; metrics: Metric[]; before: BenchEntry | null }) {
  const { t } = useI18n()
  return (
    <div className="flex flex-col gap-6">
      <LatencyChart points={points} />
      {metrics.length > 0 && (
        <div className="grid gap-x-8 gap-y-6 xl:grid-cols-3">
          {MEMORY_GROUPS.map(([title, ids]) => {
            const list = ids.flatMap((id) => metric(metrics, id) ?? [])
            return (
              <div key={title}>
                <h3 className="mb-1 font-medium">{t(title)}</h3>
                {list.length ? <MetricList metrics={list} before={before} /> : <p className="py-2 text-[13px] text-mute">{t('bottleneck.waiting')}</p>}
              </div>
            )
          })}
        </div>
      )}
    </div>
  )
}

const DISK_ROWS: [id: string, title: PlainKey, hint: PlainKey][] = [
  ['seq8', 'bench.sequential', 'bench.seq8Hint'],
  ['seq1', 'bench.sequential', 'bench.seq1Hint'],
  ['rnd32', 'bench.random', 'bench.rnd32Hint'],
  ['rnd1', 'bench.random', 'bench.rnd1Hint'],
]

/** Disk result as a grid: read and write side by side. */
export function DiskGrid({ metrics, before, active }: { metrics: Metric[]; before: BenchEntry | null; active?: string | undefined }) {
  const { t } = useI18n()
  const cell = (id: string) => {
    const m = metric(metrics, id)
    const old = before && metric(before.metrics, id)
    const avg = metric(metrics, `${id}.avg`)
    const random = id.startsWith('rnd')
    return (
      <div className={cn('min-w-0 rounded-lg border px-4 py-3', active === id ? 'border-line-strong bg-pill-hover' : 'border-line')}>
        <div className="num flex items-baseline gap-2">
          <span className={cn('text-[24px] leading-8 font-semibold tracking-[-0.01em]', !m && 'text-faint')}>{m ? parts(m)[0] : '—'}</span>
          <span className="text-[12.5px] text-mute">MB/s</span>
          {m && old && <DeltaText className="ml-auto text-[12.5px]" value={delta(m.value, old.value, false)} tip={t('bench.before', { v: metricText(old) })} />}
        </div>
        {random && (
          <div className="num h-[18px] truncate text-[12.5px] text-mute">
            {m && t('bench.iops', { n: num((m.value * 1e6) / 4096) })}
            {avg && t('bench.each', { v: num(avg.value) })}
          </div>
        )}
      </div>
    )
  }
  return (
    <div className="grid grid-cols-[minmax(130px,auto)_1fr_1fr] items-center gap-x-5 gap-y-2.5">
      <span />
      <span className="text-[13px] text-mute">{t('bench.read')}</span>
      <span className="text-[13px] text-mute">{t('bench.write')}</span>
      {DISK_ROWS.map(([id, title, hint]) => (
        <div key={id} className="contents">
          <div>
            <div className="font-medium">{t(title)}</div>
            <div className="text-[12.5px] text-mute">{t(hint)}</div>
          </div>
          {cell(`${id}.read`)}
          {cell(`${id}.write`)}
        </div>
      ))}
    </div>
  )
}

const FIT: Record<AiModel['fit'], { label: PlainKey; tone: BadgeTone; tip: PlainKey }> = {
  gpu: { label: 'bench.fitGpu', tone: 'ok', tip: 'bench.fitGpuTip' },
  split: { label: 'bench.fitSplit', tone: 'warn', tip: 'bench.fitSplitTip' },
  ram: { label: 'bench.fitRam', tone: 'neutral', tip: 'bench.fitRamTip' },
  no: { label: 'bench.fitNo', tone: 'crit', tip: 'bench.fitNoTip' },
}

const gb = (v: number) => `${num(v / 1e9, 1)} GB`

export function AiTable({ models }: { models: AiModel[] }) {
  const { t } = useI18n()
  return (
    <>
      <Table>
        <thead>
          <tr>
            <Th>{t('common.model')}</Th>
            <Th>
              <Term k="Quantization">{t('bench.precision')}</Term>
            </Th>
            <Th right>{t('bench.file')}</Th>
            <Th right>{t('bench.needs')}</Th>
            <Th>{t('bench.runsOn')}</Th>
            <Th right>
              <Term k="Tokens per second">{t('bench.estSpeed')}</Term>
            </Th>
          </tr>
        </thead>
        <tbody>
          {models.map((m) => (
            <Tr key={m.size + m.quant}>
              <Td className="font-medium">{m.size}</Td>
              <Td className="text-mute">{m.quant}</Td>
              <Td right>{gb(m.bytes)}</Td>
              <Td right>{gb(m.need)}</Td>
              <Td>
                <Badge tone={FIT[m.fit].tone} tip={t(FIT[m.fit].tip)}>
                  {m.fit === 'split' ? t('bench.onCard', { n: num(m.onGpu * 100) }) : t(FIT[m.fit].label)}
                </Badge>
              </Td>
              <Td right className={cn(!m.tokens && 'text-mute')}>
                {m.tokens ? `${range(m.tokens)} tokens/s` : '—'}
              </Td>
            </Tr>
          ))}
        </tbody>
      </Table>
      <p className="mt-3 text-[12.5px] text-mute">
        {t('bench.aiNote')}
      </p>
    </>
  )
}

function range([a, b]: [number, number]): string {
  const d = b < 10 ? 1 : 0
  return t('bench.range', { a: num(a, d), b: num(b, d) })
}
