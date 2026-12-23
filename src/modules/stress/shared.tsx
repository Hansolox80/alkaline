import { CircleCheck, CircleX, OctagonMinus, ShieldCheck } from 'lucide-react'
import type { ReactNode } from 'react'
import { ask, Card, cn, Legend, LineChart, Meter, NumberInput, SensorText, SettingRow, toneFor, type ChartSeries, type Tone } from '@/components/ui'
import { clock, num, temp, timer, watts } from '@/lib/format'
import { api, errorCode, errorText } from '@/lib/ipc'
import { useJob } from '@/lib/job'
import { persisted, useStore } from '@/lib/store'
import { primaryGpu, useSnapshot, val } from '@/lib/telemetry'
import { toast } from '@/lib/toast'
import type { Limit, LoadKind, SensorValue, StressArgs, StressEnd, StressOutcome, StressStatus } from '@/types/ipc'

export const prefs = persisted('stress', { cpu: true, gpu: true, kind: 'mixed' as LoadKind, threads: 0, seconds: 300, cpuLimit: 95, gpuLimit: 88 })

export const KINDS: Record<LoadKind, { label: string; tip: string }> = {
  mixed: { label: 'Mista', tip: 'Alterna AVX2, inteiros e memória, como o uso pesado real. É a mais indicada.' },
  avx: { label: 'AVX2', tip: 'Cálculo vetorial contínuo. É a que mais consome energia e esquenta.' },
  float: { label: 'Decimais', tip: 'Ponto flutuante SSE2. Esquenta menos e roda em qualquer CPU.' },
  integer: { label: 'Inteiros', tip: 'Multiplicações e deslocamentos de números inteiros.' },
}

const REASONS: Record<Limit, string> = {
  thermal: 'temperatura',
  power: 'limite de energia',
  current: 'limite de corrente',
  vrm: 'aquecimento do VRM',
  reliability: 'tensão máxima',
  policy: 'plano de energia ou BIOS',
}

/** Estado do teste e o início com tratamento de PCs sem leitura de temperatura. */
export function useStress() {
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
        title: 'Sem leitura de temperatura',
        body: `${errorText(e)} Você pode fazer um teste curto, de até 2 minutos, e parar se o PC esquentar demais.`,
        confirm: 'Testar por até 2 minutos',
      })
      if (ok) await begin({ ...args, allowBlind: true })
    }
  }
  return { ...job, begin }
}

export function LimitFields({ disabled }: { disabled: boolean }) {
  const p = useStore(prefs)
  // Sem sensor, prometer um corte seria enganoso.
  const blind = useSnapshot()?.cpu.temp.state === 'requires_admin'
  const field = (key: 'cpuLimit' | 'gpuLimit', what: string, max: number) => (
    <NumberInput label={`Temperatura de corte da ${what}`} value={p[key]} min={60} max={max} unit="°C" width="w-24" disabled={disabled} onCommit={(v) => prefs.set((s) => ({ ...s, [key]: v }))} />
  )
  return (
    <SettingRow
      title={
        <span className="inline-flex items-center gap-2">
          <ShieldCheck size={16} strokeWidth={1.75} className="text-ok-2" aria-hidden /> Corte térmico
        </span>
      }
      hint={`O teste para na hora se a temperatura chegar aqui. O ponto mais quente da GPU (hotspot) pode ficar até 17 °C acima do corte.${blind ? ' A temperatura da CPU só aparece no modo completo: sem ela, o corte da CPU não age e o teste fica limitado a 2 minutos.' : ''}`}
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
  const t = val(value)
  const tone: Tone = toneFor(t, limit - 8, limit - 2)
  return (
    <Card eyebrow={title} title={name}>
      <div className="flex items-end justify-between gap-4">
        <span className={cn('num text-[34px] leading-9 font-semibold tracking-[-0.02em]', tone === 'crit' && 'text-crit', tone === 'warn' && 'text-warn')}>
          <SensorText value={value} format={temp} verbose className={t === null ? 'text-[14px] leading-5 font-normal tracking-normal' : ''} />
        </span>
        <span className="num text-[12.5px] text-mute">corte em {num(limit)} °C</span>
      </div>
      <Meter className="mt-3" label={`Temperatura da ${title} em relação ao corte`} value={t === null ? null : Math.max(0, t - 30)} max={limit - 30} tone={tone} />
      <dl className="mt-4 grid grid-cols-3 gap-3">{children}</dl>
      <div className="num mt-3 border-t border-line-soft pt-3 text-[12.5px] text-mute">{tested ? footer : 'Fora do teste atual'}</div>
    </Card>
  )
}

/** Cartões ao vivo de CPU e GPU. Funcionam também com o teste parado. */
export function LiveParts({ s, running }: { s: StressStatus | undefined; running: boolean }) {
  const snap = useSnapshot()
  const p = useStore(prefs)
  const g = primaryGpu(snap)
  const pct = (v: number) => `${num(v)}%`
  return (
    <div className="grid gap-5 xl:grid-cols-2">
      <Part
        title="CPU"
        name={snap?.cpu.name ?? 'Processador'}
        value={snap?.cpu.temp}
        limit={running && s ? s.cpuLimit : p.cpuLimit}
        tested={!running || Boolean(s?.cpu)}
        footer={running && s?.cpu ? `${num(s.cpu.checks)} blocos de cálculo conferidos em ${num(s.cpu.threads)} threads, ${s.cpu.errors ? `${num(s.cpu.errors)} com erro` : 'nenhum erro'}` : 'Cada conta é conferida: um resultado errado reprova o teste.'}
      >
        <Reading label="Clock médio" value={snap?.cpu.clockAvgMhz} format={clock} />
        <Reading label="Consumo" value={snap?.cpu.powerW} format={watts} />
        <Reading label="Uso" value={snap?.cpu.load} format={pct} />
      </Part>
      {g ? (
        <Part
          title="GPU"
          name={g.name}
          value={g.temp}
          limit={running && s ? s.gpuLimit : p.gpuLimit}
          tested={!running || Boolean(s?.gpu)}
          footer={running && s?.gpu?.renderer ? `${num(s.gpu.fps)} FPS na cena 3D, ${num(s.gpu.checks)} conferências, ${s.gpu.artifacts ? `${num(s.gpu.artifacts)} com erro` : 'nenhum erro'}` : 'A cena 3D abre em outra janela e se ajusta à força da placa.'}
        >
          <Reading label="Clock" value={g.coreMhz} format={clock} />
          <Reading label="Consumo" value={g.powerW} format={watts} />
          <Reading label="Uso" value={g.load} format={pct} />
        </Part>
      ) : (
        <Card eyebrow="GPU" title="Nenhuma placa de vídeo encontrada" />
      )}
    </div>
  )
}

/** Resumo de uma linha com o que limitou o clock durante o teste. */
export function limitText(s: StressStatus): string | null {
  const part = (name: string, l: Limit[]) => (l.length ? `${name}: ${l.map((x) => REASONS[x]).join(', ')}` : null)
  return [part('CPU', s.cpuLimits), part('GPU', s.gpuLimits)].filter(Boolean).join('. ') || null
}

function Chart({ title, s, unit, a, b, refs }: { title: string; s: StressStatus; unit: string; a: keyof StressStatus['series']; b: keyof StressStatus['series']; refs?: { value: number; label: string }[] }) {
  const series: ChartSeries[] = [
    { id: 'cpu', label: 'CPU', values: s.series[a] },
    { id: 'gpu', label: 'GPU', values: s.series[b] },
  ]
  return (
    <div className="min-w-0">
      <div className="mb-2 flex items-center justify-between">
        <span className="text-[13px] text-mute">{title}</span>
        <Legend series={series} />
      </div>
      <LineChart times={s.series.ts} series={series} label={title} height={refs ? 220 : 150} unit={unit} xAxis="elapsed" maxGap={60_000} {...(refs ? { refs } : { min: 0 })} empty={s.series.ts.length > 4 ? 'Este PC não informa este dado' : 'O gráfico começa junto com o teste'} />
    </div>
  )
}

export function StressCharts({ s }: { s: StressStatus }) {
  const refs = [...(s.cpu || !s.gpu ? [{ value: s.cpuLimit, label: `Corte da CPU ${num(s.cpuLimit)} °C` }] : []), ...(s.gpu && s.gpuLimit !== s.cpuLimit ? [{ value: s.gpuLimit, label: `Corte da GPU ${num(s.gpuLimit)} °C` }] : [])].filter((r) => r.value > 0)
  return (
    <Card title="Durante o teste" bodyClass="gap-6">
      <Chart title="Temperatura" s={s} unit="°C" a="cpuTemp" b="gpuTemp" refs={refs} />
      <div className="grid gap-6 xl:grid-cols-2">
        <Chart title="Clock (MHz)" s={s} unit="MHz" a="cpuMhz" b="gpuMhz" />
        <Chart title="Consumo (W)" s={s} unit="W" a="cpuW" b="gpuW" />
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
  const why = limitText(s)
  const p = s.peak
  const peaks = [
    p.cpuTemp !== null && s.cpu && `CPU até ${temp(p.cpuTemp)}`,
    p.cpuMhzMin !== null && s.cpu && `clock mínimo ${clock(p.cpuMhzMin)}`,
    p.gpuTemp !== null && s.gpu && `GPU até ${temp(p.gpuTemp)}`,
    p.gpuMhzMin !== null && s.gpu && `clock mínimo ${clock(p.gpuMhzMin)}`,
  ].filter(Boolean)
  return (
    <Card>
      <div className="flex items-start gap-3.5" role="status">
        <OutcomeIcon outcome={end.outcome} size={24} />
        <div className="min-w-0">
          <div className="text-[16px] font-semibold">{end.title}</div>
          <p className="mt-0.5 text-[13.5px] text-mute">{end.text}</p>
          {peaks.length > 0 && <p className="num mt-2 text-[13px]">{peaks.join(' · ')}</p>}
          {why && <p className="mt-1 text-[13px] text-mute">O clock foi limitado durante o teste. {why}.</p>}
          {s.events.length > 0 && <p className="mt-1 text-[13px] text-mute">{s.events.map((e) => e.text).join('. ')}.</p>}
        </div>
        <span className="num ml-auto shrink-0 text-[13px] text-mute">{timer(s.elapsed)}</span>
      </div>
    </Card>
  )
}
