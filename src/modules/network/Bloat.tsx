import { Gauge, Play, Square } from 'lucide-react'
import { useMemo } from 'react'
import { Button, Card, Empty, Legend, LineChart, Meter, Note, Page, Resolve, Stat, Term, ask, type ChartSeries, type Tone } from '@/components/ui'
import { t, useI18n, type PlainKey } from '@/i18n'
import { bits, diskSize } from '@/lib/format'
import { useJob } from '@/lib/job'
import { go } from '@/lib/nav'
import type { BloatStatus, PingStats } from '@/types/ipc'
import { loss, lossTone, ms } from './shared'

type Letter = NonNullable<BloatStatus['grade']>['grade']

const GRADE: Record<Letter, { tone: Tone; text: PlainKey }> = {
  'A+': { tone: 'ok', text: 'bloat.gradeAPlus' },
  A: { tone: 'ok', text: 'bloat.gradeA' },
  B: { tone: 'ok', text: 'bloat.gradeB' },
  C: { tone: 'warn', text: 'bloat.gradeC' },
  D: { tone: 'warn', text: 'bloat.gradeD' },
  F: { tone: 'crit', text: 'bloat.gradeF' },
}

const PHASE: Record<BloatStatus['phase'], PlainKey> = {
  idle: 'bloat.phaseIdle',
  download: 'bloat.phaseDown',
  upload: 'bloat.phaseUp',
  done: 'common.done',
}

/** How much the response got worse in the phase and how many packets vanished. */
const change = (up: number | null | undefined, s: PingStats) =>
  [up == null ? null : `+${ms(up)}`, s.lost > 0 ? t('bloat.lost', { n: loss(s) }) : null].filter(Boolean).join(', ') || t('bloat.typical')

const tones: Record<Tone, string> = { neutral: '', ok: 'text-ok', warn: 'text-warn', crit: 'text-crit' }

export default function Bloat() {
  const { t, rich } = useI18n()
  const job = useJob('network.bloatStatus', 'network.bloatStart', 'network.bloatStop', 300)
  const start = async () => {
    const ok = await ask({
      title: t('bloat.askTitle'),
      body: t('bloat.askBody'),
      confirm: t('common.start'),
    })
    if (ok) await job.start()
  }
  return (
    <Page
      title="Bufferbloat"
      subtitle={rich('bloat.subtitle', { term: <Term k="Bufferbloat" /> })}
      action={
        job.running ? (
          <Button icon={Square} onClick={() => void job.stop()}>
            {t('common.stop')}
          </Button>
        ) : (
          <Button variant="primary" icon={Play} busy={job.busy} onClick={() => void start()}>
            {job.data?.grade ? t('bloat.again') : t('bloat.start')}
          </Button>
        )
      }
    >
      <Resolve q={job}>{(d) => <View d={d} />}</Resolve>
    </Page>
  )
}

function View({ d }: { d: BloatStatus }) {
  const { t } = useI18n()
  const times = useMemo(() => d.samples.map((s) => s.t), [d.samples])
  const series = useMemo<ChartSeries[]>(() => {
    const of = (p: BloatStatus['phase'][]) => d.samples.map((s) => (p.includes(s.phase) ? s.ms : null))
    return [
      { id: 'idle', label: t('bloat.idle'), values: of(['idle']), color: 'series-2' },
      { id: 'load', label: t('bloat.inUse'), values: of(['download', 'upload']), color: 'series-1', area: true },
    ]
  }, [d.samples, t])
  const marks = useMemo(() => {
    const first = (p: BloatStatus['phase']) => d.samples.find((s) => s.phase === p)?.t
    return ([['download', 'bloat.downloading'], ['upload', 'bloat.uploading']] as const).flatMap(([p, label]) => {
      const at = first(p)
      return at === undefined ? [] : [{ t: at, label: t(label) }]
    })
  }, [d.samples, t])

  if (!d.running && !d.samples.length) {
    return (
      <Card>
        <Empty icon={Gauge} title={d.error ?? t('bloat.none')}>
          {t('bloat.noneHint')}
        </Empty>
      </Card>
    )
  }
  const g = d.grade && GRADE[d.grade.grade]
  return (
    <>
      {d.running && (
        <Card title={t(PHASE[d.phase])}>
          <Meter value={d.progress * 100} label={t('bench.progress')} />
        </Card>
      )}
      {d.error && <Note tone="warn">{d.error}</Note>}
      {d.grade && lossTone(d.idle) === 'crit' && (
        <Note tone="warn" action={<Button size="sm" onClick={() => go('net.lag')}>{t('bloat.openLag')}</Button>}>
          {t('bloat.lossy')}
        </Note>
      )}
      {d.grade && g && (
        <Card>
          <div className="flex items-center gap-8">
            <div className={`num w-28 shrink-0 text-center text-[64px] leading-none font-semibold tracking-[-0.03em] ${tones[g.tone]}`}>{d.grade.grade}</div>
            <div className="min-w-0">
              <h2 className="text-[18px] leading-7 font-semibold">{t('bloat.grade')}</h2>
              <p className="mt-0.5 max-w-3xl text-mute">{t(g.text)}</p>
              {g.tone !== 'ok' && (
                <p className="mt-2 max-w-3xl text-[13px] text-mute">
                  {t('bloat.improve', { wifi: d.wifi ? t('bloat.tryCable') : '.' })}
                </p>
              )}
            </div>
          </div>
        </Card>
      )}
      <Card title={t('bloat.byPhase')}>
        <div className="grid grid-cols-2 gap-6 lg:grid-cols-5">
          <Stat label={t('bloat.idle')} value={ms(d.idle.median)} hint={change(null, d.idle)} />
          <Stat label={t('bloat.downloading')} value={ms(d.down.median)} hint={change(d.grade?.down, d.down)} />
          <Stat label={t('bloat.uploading')} value={ms(d.up.median)} hint={change(d.grade?.up, d.up)} />
          <Stat label="Download" value={d.downBps === null ? '—' : bits(d.downBps)} hint={t('bloat.measured')} />
          <Stat label="Upload" value={d.upBps === null ? '—' : bits(d.upBps)} hint={d.dataUsed > 0 ? t('bloat.dataUsed', { size: diskSize(d.dataUsed) }) : t('bloat.measured')} />
        </div>
      </Card>
      <Card title={t('bloat.during')} subtitle={t('bloat.gaps')} action={<Legend series={series} />}>
        <LineChart times={times} series={series} marks={marks} label={t('bloat.chart')} height={240} unit="ms" min={0} xAxis="elapsed" maxGap={700} />
      </Card>
    </>
  )
}
