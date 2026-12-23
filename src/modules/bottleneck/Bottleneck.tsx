import { Crosshair, Play, Scale, Square, Trash2 } from 'lucide-react'
import { useEffect, useState, type ReactNode } from 'react'
import { Badge, Button, Card, cn, Empty, ErrorNote, IconButton, Loading, Meter, Note, Page, Segmented, SensorText, Stat, Table, Td, Term, Th, Tr, type BadgeTone } from '@/components/ui'
import { dateTime, duration, num, pct, temp, timer } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { useJob } from '@/lib/job'
import { elevate } from '@/lib/nav'
import { persisted, useStore } from '@/lib/store'
import { primaryGpu, useSnapshot, val } from '@/lib/telemetry'
import { toast } from '@/lib/toast'
import type { AvgMax, BottleneckNow, BottleneckReport, BottleneckSession, Verdict } from '@/types/ipc'

const VERDICTS: Record<Verdict, { label: string; tone: BadgeTone; color: string }> = {
  gpu: { label: 'GPU no limite', tone: 'neutral', color: 'var(--series-1)' },
  cpu: { label: 'CPU no limite', tone: 'warn', color: 'var(--series-2)' },
  vram: { label: 'VRAM no limite', tone: 'crit', color: 'var(--series-3)' },
  none: { label: 'Nada no limite', tone: 'neutral', color: 'var(--series-4)' },
  unknown: { label: 'Sem leitura da GPU', tone: 'neutral', color: 'var(--track)' },
}

const LENGTHS = [
  { value: 30, label: '30 s' },
  { value: 60, label: '1 min' },
  { value: 120, label: '2 min' },
  { value: 300, label: '5 min' },
]
const prefs = persisted('bottleneck', { seconds: 60 })

export default function BottleneckPage() {
  const now = useApi('bottleneck.now', undefined, { every: 1000 })
  const history = useApi('bottleneck.history')
  const job = useJob('bottleneck.status', 'bottleneck.start', 'bottleneck.stop', 500)
  const [chosen, setChosen] = useState<number | null>(null)
  const { refresh } = history
  const done = job.data?.done
  useEffect(() => {
    if (!done) return
    setChosen(done)
    void refresh()
  }, [done, refresh])
  const reports = history.data ?? []
  const report = reports.find((r) => r.id === chosen) ?? reports[0]
  const remove = async (r: BottleneckReport) => {
    await api('bottleneck.delete', { id: r.id }).catch((e: unknown) => toast.error(errorText(e)))
    await refresh()
  }
  return (
    <Page title="Detector de gargalo" subtitle="Mostra o que segura o FPS: a CPU, a GPU ou a memória de vídeo">
      {now.data ? <NowCard d={now.data} /> : <Card>{now.error ? <ErrorNote error={now.error} onRetry={() => void now.refresh()} /> : <Loading />}</Card>}
      <SessionCard job={job} />
      {report && <ReportCard r={report} />}
      {reports.length > 1 && <History list={reports} current={report} onPick={setChosen} onRemove={(r) => void remove(r)} />}
    </Page>
  )
}

function NowCard({ d }: { d: BottleneckNow }) {
  const s = useSnapshot()
  const gpu = primaryGpu(s)
  const top = s?.cpu.cores[s.cpu.topCore]
  const core = top ?? null
  // A thread do jogo pode saltar entre núcleos: vale a leitura mais alta das duas.
  const cpu = core === null ? d.thread : Math.max(core, d.thread ?? 0)
  const load = val(gpu?.load)
  const [used, total] = [val(gpu?.vramUsed), val(gpu?.vramTotal)]
  const v = VERDICTS[d.verdict]
  return (
    <Card
      eyebrow="Agora"
      title={d.process ? d.process.replace(/\.exe$/i, '') : 'Nenhum jogo ou programa em primeiro plano'}
      action={
        <Badge tone={d.process ? v.tone : 'neutral'} icon={Scale}>
          {d.process ? v.label : 'Aguardando'}
        </Badge>
      }
    >
      <Balance cpu={cpu} gpu={load} verdict={d.process ? d.verdict : 'none'} thread={d.thread !== null && d.thread >= (core ?? 0)} />
      <p className="mt-4 text-[14px]">{d.process ? d.text : 'Abra o jogo e volte aqui, ou deixe o alkaline em um segundo monitor. A leitura acompanha o último programa usado.'}</p>
      <div className="mt-5 grid grid-cols-2 gap-x-6 gap-y-4 border-t border-line-soft pt-5 md:grid-cols-3 xl:grid-cols-5">
        <Stat label="FPS" value={d.fps ? num(d.fps.fps) : '—'} hint={d.fps ? `${num(d.fps.frametimeMs, 1)} ms por quadro` : 'Sem jogo desenhando na tela'} />
        <Stat label={<Term k="1% low">1% low</Term>} value={d.fps?.low1 ? num(d.fps.low1) : '—'} hint={d.fps?.low01 ? `0,1% low ${num(d.fps.low01)}` : undefined} />
        <Stat label="CPU total" value={s ? <SensorText value={s.cpu.load} format={pct} /> : '—'} hint={s && s.cpu.temp.state === 'available' ? temp(s.cpu.temp.value) : undefined} />
        <Stat label="Núcleo mais ocupado" value={core === null ? '—' : pct(core)} hint={core === null || !s ? undefined : `Thread ${s.cpu.topCore + 1} de ${s.cpu.cores.length}`} />
        {d.process && <Stat label="Tarefa principal do jogo" value={d.thread === null ? '—' : pct(d.thread)} hint="Em % de um núcleo" />}
        <Stat label="GPU" value={gpu ? <SensorText value={gpu.load} format={pct} /> : '—'} hint={gpu && gpu.temp.state === 'available' ? temp(gpu.temp.value) : undefined} />
        <Stat label="VRAM" value={used !== null && total ? pct((used / total) * 100) : '—'} hint={used !== null && total ? `${num(used / 1024 ** 3, 1)} de ${num(total / 1024 ** 3, 1)} GB` : undefined} />
        <Stat label="RAM" value={s ? pct(s.ram.load) : '—'} hint={s ? `${num(s.ram.used / 1024 ** 3, 1)} de ${num(s.ram.total / 1024 ** 3, 1)} GB` : undefined} />
        <Stat label="Monitor" value={d.monitorHz ? `${num(d.monitorHz)} Hz` : '—'} hint="Principal" />
      </div>
      {d.fpsError && (
        <div className="mt-5">
          <Note
            action={
              d.fpsError.code === 'requires_admin' && (
                <Button size="sm" onClick={() => void elevate()}>
                  Reiniciar como Admin
                </Button>
              )
            }
          >
            {d.fpsError.message}
          </Note>
        </div>
      )}
      {d.process && d.tips.length > 0 && <Tips list={d.tips} />}
    </Card>
  )
}

/** Os dois lados crescem a partir do centro. Quem encosta na borda está no limite. */
function Balance({ cpu, gpu, verdict, thread }: { cpu: number | null; gpu: number | null; verdict: Verdict; thread: boolean }) {
  const side = (label: string, hint: string, v: number | null, on: boolean, left: boolean) => (
    <div className={cn('min-w-0 flex-1', !left && 'text-right')}>
      <div className={cn('mb-2 flex items-baseline gap-2.5', !left && 'flex-row-reverse')}>
        <span className="text-[13px] text-mute">{label}</span>
        <span className={cn('num text-[26px] leading-8 font-semibold', v === null && 'text-faint')}>{v === null ? '—' : pct(v)}</span>
        <span className="truncate text-[12.5px] text-mute">{hint}</span>
      </div>
      <div className={cn('flex h-3.5 overflow-hidden border border-line-soft bg-track', left ? 'justify-end rounded-l-full' : 'rounded-r-full')} role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={v ?? undefined}>
        <div className={cn('h-full', on ? 'bg-ink' : 'bg-fill', left ? 'rounded-l-full' : 'rounded-r-full')} style={{ width: `${Math.min(100, v ?? 0)}%` }} />
      </div>
    </div>
  )
  return (
    <div className="flex items-end gap-[2px]">
      {side('CPU', thread ? 'tarefa principal do jogo' : 'núcleo mais ocupado', cpu, verdict === 'cpu', true)}
      {side('GPU', 'uso da placa de vídeo', gpu, verdict === 'gpu' || verdict === 'vram', false)}
    </div>
  )
}

function Tips({ list }: { list: string[] }) {
  return (
    <div className="mt-5 border-t border-line-soft pt-4">
      <h3 className="mb-2 text-[13px] font-medium">O que fazer</h3>
      <ul className="flex flex-col gap-1.5 text-[13.5px] text-mute">
        {list.map((t) => (
          <li key={t} className="flex gap-2.5">
            <span className="mt-[9px] size-1 shrink-0 rounded-full bg-fill" aria-hidden />
            {t}
          </li>
        ))}
      </ul>
    </div>
  )
}

function SessionCard({ job }: { job: ReturnType<typeof useJob<'bottleneck.status'>> }) {
  const p = useStore(prefs)
  const s: BottleneckSession | undefined = job.data
  return (
    <Card
      title="Sessão de análise"
      subtitle="Jogue normalmente enquanto o alkaline mede em segundo plano. No fim, sai um diagnóstico da partida."
      action={
        job.running ? (
          <Button variant="danger" icon={Square} onClick={() => void job.stop()}>
            Encerrar agora
          </Button>
        ) : (
          <>
            <Segmented label="Duração" options={LENGTHS} value={p.seconds} onChange={(seconds) => prefs.set({ seconds })} />
            <Button variant="primary" icon={Play} busy={job.busy} onClick={() => void job.start({ seconds: p.seconds })}>
              Iniciar sessão
            </Button>
          </>
        )
      }
    >
      {job.running && s ? (
        <div role="status">
          <div className="num mb-2 flex justify-between gap-4 text-[13px] text-mute">
            <span>{s.phase === 'measuring' ? `Medindo ${s.process ?? ''}` : 'Volte ao jogo. A medição começa quando ele estiver em primeiro plano.'}</span>
            <span>{s.phase === 'measuring' && `${timer(s.elapsed)} de ${timer(s.seconds)}`}</span>
          </div>
          <Meter label="Andamento da sessão" value={s.phase === 'measuring' ? s.elapsed : null} max={s.seconds || 1} />
          {s.fpsError && <p className="mt-2 text-[13px] text-mute">Sem FPS nesta sessão: {s.fpsError.message}</p>}
        </div>
      ) : s?.error ? (
        <Note tone="warn">{s.error}</Note>
      ) : (
        <p className="text-[13px] text-mute">Sair do jogo com Alt + Tab não atrapalha: só contam os momentos com ele em primeiro plano.</p>
      )}
    </Card>
  )
}

function ReportCard({ r }: { r: BottleneckReport }) {
  const rows: [ReactNode, AvgMax | null, (v: number) => string][] = [
    ['CPU total', r.cpu, pct],
    ['Núcleo mais ocupado', r.core, pct],
    ['Tarefa principal do jogo', r.thread, pct],
    ['GPU', r.gpu, pct],
    ['VRAM', r.vram, pct],
    ['RAM', r.ram, pct],
    ['Temperatura da CPU', r.cpuTemp, temp],
    ['Temperatura da GPU', r.gpuTemp, temp],
  ]
  return (
    <Card eyebrow={`${r.process.replace(/\.exe$/i, '')}, ${dateTime(r.id)}`} title={r.title} action={<Badge>{duration(r.seconds * 1000)}</Badge>}>
      <p className="text-[14px]">{r.text}</p>
      <div className="mt-4 flex h-3.5 gap-[2px] overflow-hidden rounded-full" role="img" aria-label={r.shares.map(([v, p]) => `${VERDICTS[v].label}: ${pct(p)}`).join(', ')}>
        {r.shares.map(([v, p]) => (
          <span key={v} style={{ width: `${p}%`, background: VERDICTS[v].color }} data-tip={`${VERDICTS[v].label}: ${pct(p)} do tempo`} />
        ))}
      </div>
      <ul className="num mt-2.5 flex flex-wrap gap-x-5 gap-y-1 text-[13px] text-mute">
        {r.shares.map(([v, p]) => (
          <li key={v} className="flex items-center gap-2">
            <span className="size-2.5 rounded-[3px] ring-1 ring-line-strong" style={{ background: VERDICTS[v].color }} aria-hidden />
            {VERDICTS[v].label} em {pct(p)} do tempo
          </li>
        ))}
      </ul>
      <div className="mt-5 grid gap-x-10 gap-y-6 border-t border-line-soft pt-5 lg:grid-cols-[auto_minmax(0,1fr)]">
        <div className="flex gap-8 lg:flex-col lg:gap-4">
          <Stat label="FPS médio" value={r.fps ? num(r.fps.avg) : '—'} hint={r.fps ? undefined : 'Medido só no modo completo'} />
          {r.fps && <Stat label={<Term k="1% low">1% low</Term>} value={num(r.fps.low1)} />}
          {r.fps && <Stat label="0,1% low" value={num(r.fps.low01)} />}
        </div>
        <Table>
          <thead>
            <tr>
              <Th>Leitura</Th>
              <Th right>Média</Th>
              <Th right>Máximo</Th>
            </tr>
          </thead>
          <tbody>
            {rows.map(
              ([label, v, f]) =>
                v && (
                  <Tr key={String(label)}>
                    <Td>{label}</Td>
                    <Td right>{f(v.avg)}</Td>
                    <Td right>{f(v.max)}</Td>
                  </Tr>
                ),
            )}
          </tbody>
        </Table>
      </div>
      {r.tips.length > 0 && <Tips list={r.tips} />}
    </Card>
  )
}

function History({ list, current, onPick, onRemove }: { list: BottleneckReport[]; current: BottleneckReport | undefined; onPick: (id: number) => void; onRemove: (r: BottleneckReport) => void }) {
  if (!list.length) return <Empty icon={Crosshair} title="Nenhuma sessão ainda" />
  return (
    <Card title="Sessões anteriores">
      <Table className="max-h-[300px]">
        <thead>
          <tr>
            <Th>Jogo</Th>
            <Th>Data</Th>
            <Th>Resultado</Th>
            <Th right>FPS médio</Th>
            <Th right>1% low</Th>
            <Th aria-label="Ações" />
          </tr>
        </thead>
        <tbody>
          {list.map((r) => (
            <Tr key={r.id} selected={r === current} onClick={() => onPick(r.id)}>
              <Td className="font-medium">
                <button type="button" onClick={() => onPick(r.id)} className="hover:underline">
                  {r.process.replace(/\.exe$/i, '')}
                </button>
              </Td>
              <Td className="num text-mute">{dateTime(r.id)}</Td>
              <Td>{r.title}</Td>
              <Td right>{r.fps ? num(r.fps.avg) : '—'}</Td>
              <Td right>{r.fps ? num(r.fps.low1) : '—'}</Td>
              <Td right onClick={(e) => e.stopPropagation()}>
                <IconButton icon={Trash2} label={`Apagar a sessão de ${dateTime(r.id)}`} onClick={() => onRemove(r)} />
              </Td>
            </Tr>
          ))}
        </tbody>
      </Table>
    </Card>
  )
}
