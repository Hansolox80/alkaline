import { Lock, RotateCcw } from 'lucide-react'
import { useMemo } from 'react'
import { Advice, Badge, Button, Card, Empty, Legend, LineChart, Note, Page, Resolve, Stat, Stats, Table, Td, Term, Th, Tr, type BadgeTone, type ChartSeries } from '@/components/ui'
import { useI18n, type PlainKey } from '@/i18n'
import { useApp } from '@/lib/app'
import { duration, facts, num, pct } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { toast } from '@/lib/toast'
import type { LatencyStatus } from '@/types/ipc'

const LEVEL: Record<LatencyStatus['level'], { label: PlainKey; tone: BadgeTone; audio: PlainKey; games: PlainKey }> = {
  measuring: { label: 'latency.measuring', tone: 'neutral', audio: 'latency.wait', games: 'latency.wait' },
  great: { label: 'latency.great', tone: 'ok', audio: 'latency.greatAudio', games: 'latency.greatGames' },
  good: { label: 'latency.good', tone: 'ok', audio: 'latency.goodAudio', games: 'latency.goodGames' },
  warn: { label: 'latency.warn', tone: 'warn', audio: 'latency.warnAudio', games: 'latency.warnGames' },
  bad: { label: 'latency.bad', tone: 'crit', audio: 'latency.badAudio', games: 'latency.badGames' },
}

/** Microseconds up to 10 ms, like the axis of the chart; after that, milliseconds. */
const us = (v: number) => (v >= 10_000 ? `${num(v / 1000, 1)} ms` : `${num(v)} µs`)

export default function Latency() {
  const { t, rich } = useI18n()
  const q = useApi('latency.status', undefined, { every: 1000 })
  const reset = async () => {
    try {
      await api('latency.reset')
      await q.refresh()
    } catch (e) {
      toast.error(errorText(e))
    }
  }
  return (
    <Page
      title={t('latency.title')}
      subtitle={rich('latency.subtitle', { dpc: <Term k="DPC" /> })}
      action={
        <Button icon={RotateCcw} disabled={!q.data} onClick={() => void reset()}>
          {t('latency.reset')}
        </Button>
      }
    >
      <Resolve q={q} loading={t('latency.starting')}>
        {(d) => <View d={d} />}
      </Resolve>
    </Page>
  )
}

function View({ d }: { d: LatencyStatus }) {
  const { t } = useI18n()
  const l = LEVEL[d.level]
  /** Before the first instant there is nothing to tell, and "0 µs" would look like a result. */
  const seen = (text: string) => (d.elapsedMs > 0 ? text : '—')
  const elevated = useApp()?.elevated
  const series = useMemo<ChartSeries[]>(
    () =>
      d.detailed
        ? [
            { id: 'dpc', label: 'DPC', values: d.series.dpc, area: true },
            { id: 'isr', label: t('latency.isr'), values: d.series.isr },
          ]
        : [{ id: 'wake', label: t('latency.wake'), values: d.series.wake, area: true }],
    [d],
  )
  const refs = d.level === 'warn' || d.level === 'bad' ? [{ value: d.detailed ? 1000 : 2000, label: t('latency.comfort') }] : []
  return (
    <>
      <Card
        title={t('latency.worst')}
        subtitle={t('latency.worstHint', { time: duration(d.elapsedMs) })}
        action={<Badge tone={l.tone}>{t(l.label)}</Badge>}
      >
        <Stats className="grid-cols-2 lg:grid-cols-4">
          {d.detailed ? (
            <>
              <Stat label={t('latency.maxDpc')} value={seen(us(d.maxDpcUs ?? 0))} />
              <Stat label={t('latency.maxIsr')} value={seen(us(d.maxIsrUs ?? 0))} />
              <Stat label={t('latency.over1ms')} value={seen(num(d.over1ms ?? 0))} hint={t('latency.over1msHint')} />
              <Stat label={t('latency.cpuTime')} value={seen(pct(d.dpcPct + d.isrPct, 1))} hint={t('latency.cpuTimeHint')} />
            </>
          ) : (
            <>
              <Stat label={t('latency.maxWake')} value={seen(us(d.maxWakeUs))} hint={t('latency.maxWakeHint')} />
              <Stat label={t('latency.cpuTime')} value={seen(pct(d.dpcPct + d.isrPct, 1))} hint={t('latency.cpuTimeHint')} />
            </>
          )}
        </Stats>
        <div className="mt-5 grid gap-x-10 gap-y-1 border-t border-line-soft pt-4 text-[13.5px] md:grid-cols-2">
          <div>
            <span className="text-mute">{t('latency.audio')} </span>
            {t(l.audio)}
          </div>
          <div>
            <span className="text-mute">{t('latency.games')} </span>
            {t(l.games)}
          </div>
        </div>
      </Card>

      <Card title={t('gpu.live')} subtitle={t('latency.liveHint', { us: num(1000) })} action={<Legend series={series.length > 1 ? series : []} refs={refs} format={us} />}>
        <LineChart
          times={d.series.ts}
          series={series}
          label={t('latency.chart')}
          height={230}
          unit="µs"
          min={0}
          windowMs={120_000}
          refs={refs}
        />
      </Card>

      {d.detailed ? (
        <Card title="Drivers" subtitle={t('latency.driversHint')}>
          {d.drivers.length === 0 ? (
            <Empty title={t('latency.waiting')} />
          ) : (
            <>
              <Table>
                <thead>
                  <tr>
                    <Th>Driver</Th>
                    <Th>{t('common.description')}</Th>
                    <Th right>{t('latency.longest')}</Th>
                    <Th right>{t('common.average')}</Th>
                    <Th right>{t('latency.calls')}</Th>
                    <Th right>{t('latency.total')}</Th>
                  </tr>
                </thead>
                <tbody>
                  {d.drivers.map((x) => (
                    <Tr key={x.name}>
                      <Td className="selectable font-medium">{x.name}</Td>
                      <Td grow>{facts([x.description, x.company]) || <span className="text-mute">{t('common.noDescription')}</span>}</Td>
                      <Td right className={x.maxUs >= 2000 ? 'text-crit' : x.maxUs >= 1000 ? 'text-warn' : undefined}>
                        {us(x.maxUs)}
                      </Td>
                      <Td right>{us(x.avgUs)}</Td>
                      <Td right>{num(x.count)}</Td>
                      <Td right>{num(x.totalMs, 1)} ms</Td>
                    </Tr>
                  ))}
                </tbody>
              </Table>
              <Advice items={d.drivers.flatMap((x) => (x.hint && x.maxUs >= 500 ? [{ name: x.name, text: x.hint }] : []))} />
            </>
          )}
        </Card>
      ) : elevated ? (
        <Note>{t('latency.denied')}</Note>
      ) : (
        <Note
          icon={Lock}
          action={
            <Button size="sm" onClick={() => void elevate()}>
              {t('common.restartAsAdmin')}
            </Button>
          }
        >
          {t('latency.adminOnly')}
        </Note>
      )}
    </>
  )
}
