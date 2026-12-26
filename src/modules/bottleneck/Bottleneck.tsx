import { Crosshair, Play, Scale, Square, Trash2 } from 'lucide-react'
import { useEffect, useState, type ReactNode } from 'react'
import { Badge, Button, Card, cn, Empty, ErrorNote, IconButton, Loading, Meter, Note, Page, Segmented, SensorText, Stat, Stats, Table, Td, Term, Th, Tr, type BadgeTone } from '@/components/ui'
import { useI18n, type PlainKey } from '@/i18n'
import { dateTime, duration, num, pct, temp, timer } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { useJob } from '@/lib/job'
import { elevate } from '@/lib/nav'
import { persisted, useStore } from '@/lib/store'
import { primaryGpu, useReading, val } from '@/lib/telemetry'
import { toast } from '@/lib/toast'
import type { AvgMax, BottleneckNow, BottleneckReport, BottleneckSession, Verdict } from '@/types/ipc'

const VERDICTS: Record<Verdict, { label: PlainKey; tone: BadgeTone; color: string }> = {
  gpu: { label: 'bottleneck.gpu', tone: 'neutral', color: 'var(--series-1)' },
  cpu: { label: 'bottleneck.cpu', tone: 'warn', color: 'var(--series-2)' },
  vram: { label: 'bottleneck.vram', tone: 'crit', color: 'var(--series-3)' },
  none: { label: 'bottleneck.free', tone: 'neutral', color: 'var(--series-4)' },
  loading: { label: 'bottleneck.loading', tone: 'neutral', color: 'var(--track)' },
  unknown: { label: 'bottleneck.unknown', tone: 'neutral', color: 'var(--track)' },
}

const LENGTHS = [
  { value: 30, label: '30 s' },
  { value: 60, label: '1 min' },
  { value: 120, label: '2 min' },
  { value: 300, label: '5 min' },
]
const prefs = persisted('bottleneck', { seconds: 60 })

export default function BottleneckPage() {
  const { t } = useI18n()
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
    <Page title={t('bottleneck.title')} subtitle={t('bottleneck.subtitle')}>
      {now.data ? <NowCard d={now.data} /> : <Card>{now.error ? <ErrorNote error={now.error} onRetry={() => void now.refresh()} /> : <Loading />}</Card>}
      <SessionCard job={job} />
      {report && <ReportCard r={report} />}
      {reports.length > 1 && <History list={reports} current={report} onPick={setChosen} onRemove={(r) => void remove(r)} />}
    </Page>
  )
}

function NowCard({ d }: { d: BottleneckNow }) {
  const { t } = useI18n()
  const c = useReading((s) => s.cpu)
  const ram = useReading((s) => s.ram)
  const gpu = useReading((s) => s.gpus.find((g) => g.id === d.gpu) ?? primaryGpu(s))
  const top = c?.cores[c.topCore]
  const core = top ?? null
  // The game's thread can hop between cores: the higher reading of the two counts.
  const cpu = core === null ? d.thread : Math.max(core, d.thread ?? 0)
  const load = val(gpu?.load)
  const [used, total] = [val(gpu?.vramUsed), val(gpu?.vramTotal)]
  const v = VERDICTS[d.verdict]
  return (
    <Card
      eyebrow={t('bottleneck.now')}
      title={d.process ? d.process.replace(/\.exe$/i, '') : t('bottleneck.noProcess')}
      action={
        <Badge tone={d.process ? v.tone : 'neutral'} icon={Scale}>
          {t(d.process ? v.label : 'bottleneck.waiting')}
        </Badge>
      }
    >
      <Balance cpu={cpu} gpu={load} verdict={d.process ? d.verdict : 'none'} thread={d.thread !== null && d.thread >= (core ?? 0)} />
      <p className="mt-4 text-[14px]">{d.process ? d.text : t('bottleneck.openGame')}</p>
      <div className="mt-5 border-t border-line-soft pt-5">
        <Stats className="grid-cols-2 md:grid-cols-3 xl:grid-cols-5">
          <Stat label="FPS" value={d.fps ? num(d.fps.fps) : '—'} hint={d.fps ? t('bottleneck.perFrame', { ms: num(d.fps.frametimeMs, 1) }) : t('bottleneck.noFps')} />
          <Stat label={<Term k="1% low">1% low</Term>} value={d.fps?.low1 ? num(d.fps.low1) : '—'} hint={d.fps?.low01 ? t('bottleneck.low01', { fps: num(d.fps.low01) }) : undefined} />
          <Stat label={t('bottleneck.cpuTotal')} value={c ? <SensorText value={c.load} format={pct} /> : '—'} hint={c?.temp.state === 'available' ? temp(c.temp.value) : undefined} />
          <Stat label={t('bottleneck.topCore')} value={core === null ? '—' : pct(core)} hint={core === null || !c ? undefined : t('bottleneck.threadOf', { n: c.topCore + 1, total: c.cores.length })} />
          {d.process && <Stat label={t('bottleneck.mainThread')} value={d.thread === null ? '—' : pct(d.thread)} hint={t('bottleneck.ofCore')} />}
          <Stat label="GPU" value={gpu ? <SensorText value={gpu.load} format={pct} /> : '—'} hint={gpu && gpu.temp.state === 'available' ? temp(gpu.temp.value) : undefined} />
          <Stat label="VRAM" value={used !== null && total ? pct((used / total) * 100) : '—'} hint={used !== null && total ? t('common.gbOf', { used: num(used / 1024 ** 3, 1), total: num(total / 1024 ** 3, 1) }) : undefined} />
          <Stat label="RAM" value={ram ? pct(ram.load) : '—'} hint={ram ? t('common.gbOf', { used: num(ram.used / 1024 ** 3, 1), total: num(ram.total / 1024 ** 3, 1) }) : undefined} />
          <Stat label="Monitor" value={d.monitorHz ? `${num(d.monitorHz)} Hz` : '—'} hint={t('bottleneck.mainMonitor')} />
        </Stats>
      </div>
      {d.fpsError && (
        <div className="mt-5">
          <Note
            action={
              d.fpsError.code === 'requires_admin' && (
                <Button size="sm" onClick={() => void elevate()}>
                  {t('common.restartAsAdmin')}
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

/** Both sides grow from the center. Whoever touches the edge is at the limit. */
function Balance({ cpu, gpu, verdict, thread }: { cpu: number | null; gpu: number | null; verdict: Verdict; thread: boolean }) {
  const { t } = useI18n()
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
      {side('CPU', thread ? t('bottleneck.mainThreadLower') : t('bottleneck.topCoreLower'), cpu, verdict === 'cpu', true)}
      {side('GPU', t('bottleneck.gpuUsage'), gpu, verdict === 'gpu' || verdict === 'vram', false)}
    </div>
  )
}

function Tips({ list }: { list: string[] }) {
  const { t } = useI18n()
  return (
    <div className="mt-5 border-t border-line-soft pt-4">
      <h3 className="mb-2 text-[13px] font-medium">{t('crashes.steps')}</h3>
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
  const { t } = useI18n()
  const p = useStore(prefs)
  const s: BottleneckSession | undefined = job.data
  return (
    <Card
      title={t('bottleneck.session')}
      subtitle={t('bottleneck.sessionHint')}
      action={
        job.running ? (
          <Button variant="danger" icon={Square} onClick={() => void job.stop()}>
            {t('bottleneck.finish')}
          </Button>
        ) : (
          <>
            <Segmented label={t('common.duration')} options={LENGTHS} value={p.seconds} onChange={(seconds) => prefs.set({ seconds })} />
            <Button variant="primary" icon={Play} busy={job.busy} onClick={() => void job.start({ seconds: p.seconds })}>
              {t('bottleneck.start')}
            </Button>
          </>
        )
      }
    >
      {job.running && s ? (
        <div role="status">
          <div className="num mb-2 flex justify-between gap-4 text-[13px] text-mute">
            <span>{s.phase === 'measuring' ? t('bottleneck.measuring', { name: s.process ?? '' }) : t('bottleneck.goBack')}</span>
            <span>{s.phase === 'measuring' && t('common.timeOf', { now: timer(s.elapsed), total: timer(s.seconds) })}</span>
          </div>
          <Meter label={t('bottleneck.progress')} value={s.phase === 'measuring' ? s.elapsed : null} max={s.seconds || 1} />
          {s.fpsError && <p className="mt-2 text-[13px] text-mute">{t('bottleneck.fpsError', { why: s.fpsError.message })}</p>}
        </div>
      ) : s?.error ? (
        <Note tone="warn">{s.error}</Note>
      ) : (
        <p className="text-[13px] text-mute">{t('bottleneck.altTab')}</p>
      )}
    </Card>
  )
}

function ReportCard({ r }: { r: BottleneckReport }) {
  const { t } = useI18n()
  const rows: [ReactNode, AvgMax | null, (v: number) => string][] = [
    [t('bottleneck.cpuTotal'), r.cpu, pct],
    [t('bottleneck.topCore'), r.core, pct],
    [t('bottleneck.mainThread'), r.thread, pct],
    ['GPU', r.gpu, pct],
    ['VRAM', r.vram, pct],
    ['RAM', r.ram, pct],
    [t('bottleneck.cpuTemp'), r.cpuTemp, temp],
    [t('bottleneck.gpuTemp'), r.gpuTemp, temp],
  ]
  return (
    <Card eyebrow={`${r.process.replace(/\.exe$/i, '')}, ${dateTime(r.id)}`} title={r.title} action={<Badge>{duration(r.seconds * 1000)}</Badge>}>
      <p className="text-[14px]">{r.text}</p>
      <div className="mt-4 flex h-3.5 gap-[2px] overflow-hidden rounded-full" role="img" aria-label={r.shares.map(([v, p]) => `${t(VERDICTS[v].label)}: ${pct(p)}`).join(', ')}>
        {r.shares.map(([v, p]) => (
          <span key={v} style={{ width: `${p}%`, background: VERDICTS[v].color }} data-tip={t('bottleneck.shareTip', { what: t(VERDICTS[v].label), p: pct(p) })} />
        ))}
      </div>
      <ul className="num mt-2.5 flex flex-wrap gap-x-5 gap-y-1 text-[13px] text-mute">
        {r.shares.map(([v, p]) => (
          <li key={v} className="flex items-center gap-2">
            <span className="size-2.5 rounded-[3px] ring-1 ring-line-strong" style={{ background: VERDICTS[v].color }} aria-hidden />
            {t('bottleneck.share', { what: t(VERDICTS[v].label), p: pct(p) })}
          </li>
        ))}
      </ul>
      {r.skipped >= 1 && <p className="mt-2.5 text-[13px] text-mute">{t('bottleneck.skipped', { time: duration(r.skipped * 1000) })}</p>}
      <div className="mt-5 grid gap-x-10 gap-y-6 border-t border-line-soft pt-5 lg:grid-cols-[auto_minmax(0,1fr)]">
        <div className="flex gap-8 lg:flex-col lg:gap-4">
          <Stat label={t('estimate.average')} value={r.fps ? num(r.fps.avg) : '—'} hint={r.fps ? undefined : t('bottleneck.fpsAdmin')} />
          {r.fps && <Stat label={<Term k="1% low">1% low</Term>} value={num(r.fps.low1)} />}
          {r.fps && <Stat label={t('bottleneck.low01Label')} value={num(r.fps.low01)} />}
        </div>
        <Table>
          <thead>
            <tr>
              <Th>{t('throttling.reading')}</Th>
              <Th right>{t('common.average')}</Th>
              <Th right>{t('common.maximum')}</Th>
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
  const { t } = useI18n()
  if (!list.length) return <Empty icon={Crosshair} title={t('bottleneck.none')} />
  return (
    <Card title={t('bottleneck.previous')}>
      <Table className="max-h-[300px]">
        <thead>
          <tr>
            <Th>{t('common.game')}</Th>
            <Th>{t('common.date')}</Th>
            <Th>{t('common.result')}</Th>
            <Th right>{t('estimate.average')}</Th>
            <Th right>1% low</Th>
            <Th aria-label={t('common.actions')} />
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
                <IconButton icon={Trash2} label={t('bottleneck.delete', { when: dateTime(r.id) })} onClick={() => onRemove(r)} />
              </Td>
            </Tr>
          ))}
        </tbody>
      </Table>
    </Card>
  )
}
