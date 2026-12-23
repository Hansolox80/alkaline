import { useEffect, useRef, useState, type ReactNode } from 'react'
import { Badge, cn, DeltaText, Meter, Table, Td, Term, Th, Tr, type BadgeTone } from '@/components/ui'
import { delta } from '@/lib/compare'
import { num } from '@/lib/format'
import { liveFrame } from '@/lib/ipc'
import { metricText, parts } from '@/lib/measure'
import type { AiModel, BenchEntry, BenchStatus, Metric } from '@/types/ipc'
import { metric } from './meta'

/** Imagem publicada pelo backend, atualizada quando `version` muda. */
export function FrameView({ version, children }: { version: number; children: ReactNode }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const [shown, setShown] = useState(false)
  useEffect(() => {
    // Zero: o último teste não foi este, então a imagem guardada é de outro.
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
      // Uma imagem perdida não interessa: a próxima chega em seguida.
      .catch(() => undefined)
    return () => {
      alive = false
    }
  }, [version])
  return (
    <div className="relative aspect-video w-full overflow-hidden rounded-lg bg-track">
      <canvas ref={canvas} role="img" aria-label="Imagem calculada pelo teste" className={cn('h-full w-full', !shown && 'invisible')} />
      {!shown && <div className="absolute inset-0 flex items-center justify-center px-8 text-center text-[13.5px] text-mute">{children}</div>}
    </div>
  )
}

export function Progress({ s }: { s: BenchStatus }) {
  return (
    <div role="status">
      <div className="num mb-2 flex justify-between gap-4 text-[13px] text-mute">
        <span className="truncate">{s.phase}</span>
        <span>{num(s.progress * 100)}%</span>
      </div>
      <Meter label="Andamento do teste" value={s.progress} max={1} />
    </div>
  )
}

/** Medidas em lista, com a diferença para o resultado comparável anterior. */
export function MetricList({ metrics, before }: { metrics: Metric[]; before: BenchEntry | null }) {
  return (
    <dl className="flex flex-col">
      {metrics.map((m) => {
        const old = before && metric(before.metrics, m.id)
        const [value, unit] = parts(m)
        return (
          <div key={m.id} className="flex items-baseline justify-between gap-3 border-b border-line-soft py-2 last:border-0">
            <dt className="text-[13px] text-mute">{m.label}</dt>
            <dd className="num flex items-baseline gap-2.5">
              {old && <DeltaText className="text-[12.5px]" value={delta(m.value, old.value, m.lower)} tip={`Antes: ${metricText(old)}`} />}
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

/** Latência conforme o tamanho do bloco, com os dois eixos em escala logarítmica. */
function LatencyChart({ points }: { points: [kb: number, ns: number][] }) {
  const box = useRef<HTMLDivElement>(null)
  const [w, setW] = useState(0)
  const [hover, setHover] = useState<number | null>(null)
  useEffect(() => {
    const ro = new ResizeObserver(([e]) => e && setW(Math.floor(e.contentRect.width)))
    ro.observe(box.current!)
    return () => ro.disconnect()
  }, [])
  const h = 300
  const [l, r, t, b] = [52, 12, 12, 28]
  const x1 = Math.max(18, Math.ceil(Math.log2(points.at(-1)?.[0] ?? 0)))
  const top = Math.max(120, ...points.map((p) => p[1] * 1.15))
  const px = (v: number) => l + ((Math.log2(v) - 4) / (x1 - 4)) * (w - l - r)
  const py = (v: number) => t + (1 - Math.log10(Math.max(0.5, v) / 0.5) / Math.log10(top / 0.5)) * (h - t - b)
  const at = hover === null ? null : points[hover]
  const xs = Array.from({ length: 12 }, (_, i) => 4 + i * 2).filter((e) => e <= x1)
  return (
    <div ref={box} className="relative" style={{ height: h }}>
      {w > 0 && (
        <svg
          width={w}
          height={h}
          role="img"
          aria-label="Latência da memória conforme o tamanho do bloco"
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
              <line x1={px(at[0])} x2={px(at[0])} y1={t} y2={h - b} className="stroke-line-strong" />
              <circle cx={px(at[0])} cy={py(at[1])} r={4.5} strokeWidth={2} className="fill-(--series-1) stroke-(--card-bottom)" />
            </>
          )}
        </svg>
      )}
      {at && (
        <div className="num pointer-events-none absolute z-10 rounded-lg border border-line bg-raised px-3 py-2 text-[12.5px] shadow-(--shadow-pop)" style={{ top: t, ...(px(at[0]) > w / 2 ? { right: w - px(at[0]) + 12 } : { left: px(at[0]) + 12 }) }}>
          <div className="text-mute">Bloco de {kb(at[0])}</div>
          <div className="font-semibold">{num(at[1], 1)} ns</div>
        </div>
      )}
      {!points.length && <div className="absolute inset-0 flex items-center justify-center text-[13.5px] text-mute">A curva de latência aparece aqui durante o teste</div>}
    </div>
  )
}

const MEMORY_GROUPS: [title: string, ids: string[]][] = [
  ['Tempo de espera', ['l1', 'l2', 'l3', 'ram']],
  ['Velocidade da RAM', ['read', 'write', 'copy']],
  ['Carregamento de jogo', ['load', 'pack', 'unpack', 'files']],
]

/** Curva de latência e as medidas em três grupos. */
export function MemoryView({ points, metrics, before }: { points: [kb: number, ns: number][]; metrics: Metric[]; before: BenchEntry | null }) {
  return (
    <div className="flex flex-col gap-6">
      <LatencyChart points={points} />
      {metrics.length > 0 && (
        <div className="grid gap-x-8 gap-y-6 xl:grid-cols-3">
          {MEMORY_GROUPS.map(([title, ids]) => {
            const list = ids.flatMap((id) => metric(metrics, id) ?? [])
            return (
              <div key={title}>
                <h3 className="mb-1 font-medium">{title}</h3>
                {list.length ? <MetricList metrics={list} before={before} /> : <p className="py-2 text-[13px] text-faint">Aguardando</p>}
              </div>
            )
          })}
        </div>
      )}
    </div>
  )
}

const DISK_ROWS: [id: string, title: string, hint: string][] = [
  ['seq8', 'Sequencial', 'blocos de 1 MB, fila 8'],
  ['seq1', 'Sequencial', 'blocos de 1 MB, fila 1'],
  ['rnd32', 'Aleatório', 'blocos de 4 KB, fila 32'],
  ['rnd1', 'Aleatório', 'blocos de 4 KB, fila 1'],
]

/** Resultado do disco em grade: leitura e gravação lado a lado. */
export function DiskGrid({ metrics, before, active }: { metrics: Metric[]; before: BenchEntry | null; active?: string | undefined }) {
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
          {m && old && <DeltaText className="ml-auto text-[12.5px]" value={delta(m.value, old.value, false)} tip={`Antes: ${metricText(old)}`} />}
        </div>
        {random && (
          <div className="num h-[18px] truncate text-[12.5px] text-mute">
            {m && `${num((m.value * 1e6) / 4096)} operações/s`}
            {avg && `, ${num(avg.value)} µs cada`}
          </div>
        )}
      </div>
    )
  }
  return (
    <div className="grid grid-cols-[minmax(130px,auto)_1fr_1fr] items-center gap-x-5 gap-y-2.5">
      <span />
      <span className="text-[13px] text-mute">Leitura</span>
      <span className="text-[13px] text-mute">Gravação</span>
      {DISK_ROWS.map(([id, title, hint]) => (
        <div key={id} className="contents">
          <div>
            <div className="font-medium">{title}</div>
            <div className="text-[12.5px] text-mute">{hint}</div>
          </div>
          {cell(`${id}.read`)}
          {cell(`${id}.write`)}
        </div>
      ))}
    </div>
  )
}

const FIT: Record<AiModel['fit'], { label: string; tone: BadgeTone; tip: string }> = {
  gpu: { label: 'Cabe na placa', tone: 'ok', tip: 'O modelo inteiro e a conversa ficam na memória de vídeo. É o caso mais rápido.' },
  split: { label: 'Divide com a RAM', tone: 'warn', tip: 'O restante do modelo vai para a RAM, que é bem mais lenta.' },
  ram: { label: 'Só na RAM', tone: 'neutral', tip: 'Roda pela CPU, na velocidade da RAM.' },
  no: { label: 'Não cabe', tone: 'crit', tip: 'Passa da memória deste PC, contando 4 GB para o Windows.' },
}

const gb = (v: number) => `${num(v / 1e9, 1)} GB`

export function AiTable({ models }: { models: AiModel[] }) {
  return (
    <>
      <Table>
        <thead>
          <tr>
            <Th>Modelo</Th>
            <Th>
              <Term k="Quantização">Precisão</Term>
            </Th>
            <Th right>Arquivo</Th>
            <Th right>Memória necessária</Th>
            <Th>Onde roda</Th>
            <Th right>
              <Term k="Tokens por segundo">Velocidade estimada</Term>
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
                <Badge tone={FIT[m.fit].tone} tip={FIT[m.fit].tip}>
                  {m.fit === 'split' ? `${num(m.onGpu * 100)}% na placa` : FIT[m.fit].label}
                </Badge>
              </Td>
              <Td right className={cn(!m.tokens && 'text-faint')}>
                {m.tokens ? `${range(m.tokens)} tokens/s` : '—'}
              </Td>
            </Tr>
          ))}
        </tbody>
      </Table>
      <p className="mt-3 text-[12.5px] text-mute">
        Estimativa: a velocidade da memória foi medida, e cada token exige ler o modelo inteiro uma vez. Programas reais alcançam de 55% a 85% desse limite. Considera uma conversa de 8 mil tokens e os tamanhos dos arquivos do Qwen3, que existe nas quatro medidas.
      </p>
    </>
  )
}

function range([a, b]: [number, number]): string {
  const d = b < 10 ? 1 : 0
  return `${num(a, d)} a ${num(b, d)}`
}
