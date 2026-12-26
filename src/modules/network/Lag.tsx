import { Globe, Play, Router, Server, Square, type LucideIcon } from 'lucide-react'
import { useMemo, type ReactNode } from 'react'
import { Badge, Button, Card, Empty, Legend, LineChart, Meter, Page, Resolve, SeverityIcon, type ChartSeries } from '@/components/ui'
import { useI18n, type PlainKey } from '@/i18n'
import { useJob } from '@/lib/job'
import type { LagStatus, Severity } from '@/types/ipc'
import { jitterTone, loss, lossTone, ms, pingTone, toneText } from './shared'

type Part = LagStatus['legs'][number]['part']

const PARTS: Record<Part, { title: PlainKey; what: PlainKey; missing: PlainKey; icon: LucideIcon }> = {
  router: { title: 'lag.router', what: 'lag.routerWhat', missing: 'lag.routerMissing', icon: Router },
  provider: { title: 'lag.provider', what: 'lag.providerWhat', missing: 'lag.providerMissing', icon: Server },
  internet: { title: 'lag.internet', what: 'lag.internetWhat', missing: 'lag.internetMissing', icon: Globe },
}

const SEVERITY: Record<NonNullable<LagStatus['verdict']>['origin'], Severity> = {
  none: 'ok',
  local: 'warn',
  provider: 'warn',
  internet: 'info',
  offline: 'critical',
}

export default function Lag() {
  const { t } = useI18n()
  const job = useJob('network.lagStatus', 'network.lagStart', 'network.lagStop', 300)
  return (
    <Page
      title={t('nav.net.lag.title')}
      subtitle={t('lag.subtitle')}
      action={
        job.running ? (
          <Button icon={Square} onClick={() => void job.stop()}>
            {t('common.stop')}
          </Button>
        ) : (
          <Button variant="primary" icon={Play} busy={job.busy} onClick={() => void job.start()}>
            {job.data?.verdict ? t('bloat.again') : t('bloat.start')}
          </Button>
        )
      }
    >
      <Resolve q={job}>{(d) => <View d={d} />}</Resolve>
    </Page>
  )
}

function View({ d }: { d: LagStatus }) {
  const { t } = useI18n()
  const series = useMemo<ChartSeries[]>(
    () => d.legs.filter((l) => l.samples.some((x) => x !== null)).map((l) => ({ id: l.part, label: t(PARTS[l.part].title), values: l.samples })),
    [d.legs],
  )
  const n = Math.max(0, ...d.legs.map((l) => l.samples.length))
  const times = useMemo(() => Array.from({ length: n }, (_, i) => i * 200), [n])

  if (!d.running && !d.legs.length) {
    return (
      <Card>
        <Empty icon={Globe} title={d.error ?? t('bloat.none')}>
          {t('lag.noneHint')}
        </Empty>
      </Card>
    )
  }
  return (
    <>
      {d.verdict && (
        <Card>
          <div className="flex items-start gap-4">
            <span className="mt-1">
              <SeverityIcon severity={SEVERITY[d.verdict.origin]} size={22} />
            </span>
            <div className="min-w-0">
              <h2 className="text-[18px] leading-7 font-semibold">{d.verdict.title}</h2>
              <p className="mt-0.5 max-w-3xl text-mute">{d.verdict.text}</p>
              {d.verdict.tips.length > 0 && (
                <ul className="mt-3 flex list-disc flex-col gap-1 pl-5 marker:text-faint">
                  {d.verdict.tips.map((t) => (
                    <li key={t}>{t}</li>
                  ))}
                </ul>
              )}
            </div>
          </div>
        </Card>
      )}
      {d.running && (
        <Card title={d.legs.length ? t('lag.measuring') : t('lag.finding')} action={d.wifi && <Badge>{t('lag.onWifi')}</Badge>}>
          <Meter value={d.progress * 100} label={t('bench.progress')} />
        </Card>
      )}
      <div className="grid gap-5 lg:grid-cols-3">
        {d.legs.map((l) => {
          const p = PARTS[l.part]
          return (
            // The numbers stay side by side, also when only one of the explanations needs two lines.
            <Card
              key={l.part}
              title={t(p.title)}
              subtitle={t(p.what)}
              action={<p.icon size={18} strokeWidth={1.6} className="text-mute" aria-hidden />}
              bodyClass={l.host === null ? '' : 'justify-end'}
            >
              {l.host === null ? (
                <p className="text-[13px] text-mute">{t(p.missing)}</p>
              ) : (
                <>
                  <div className={`num text-[34px] leading-10 font-semibold tracking-[-0.01em] ${toneText[pingTone(l.stats.avg)] ?? ''}`}>{ms(l.stats.avg)}</div>
                  <dl className="num mt-3 flex flex-col gap-1.5 text-[13px]">
                    <Fact label={t('lag.loss')} className={toneText[lossTone(l.stats)]}>
                      {loss(l.stats)}
                    </Fact>
                    <Fact label={t('lag.jitter')} className={toneText[jitterTone(l.stats.jitter)]}>
                      {ms(l.stats.jitter)}
                    </Fact>
                    <Fact label={t('lag.worst')}>{ms(l.stats.max)}</Fact>
                    <Fact label={t('lag.address')} className="selectable">
                      {l.host}
                    </Fact>
                  </dl>
                </>
              )}
            </Card>
          )
        })}
      </div>
      {series.length > 0 && (
        <Card title={t('lag.time')} subtitle={t('bloat.gaps')} action={<Legend series={series} format={(v) => ms(v)} />}>
          <LineChart times={times} series={series} label={t('lag.chart')} height={230} unit="ms" min={0} xAxis="elapsed" maxGap={300} />
        </Card>
      )}
      {d.error && <p className="text-[13px] text-warn">{d.error}</p>}
    </>
  )
}

function Fact({ label, className, children }: { label: string; className?: string | undefined; children: ReactNode }) {
  return (
    <div className="flex justify-between gap-3">
      <dt className="text-mute">{label}</dt>
      <dd className={className}>{children}</dd>
    </div>
  )
}
