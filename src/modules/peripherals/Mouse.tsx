import { RotateCcw } from 'lucide-react'
import { useMemo } from 'react'
import { Badge, Button, Card, Legend, LineChart, Meter, Page, Resolve, Stat, Stats, Term, cn, type ChartSeries } from '@/components/ui'
import { useI18n, type PlainKey } from '@/i18n'
import { num } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { toast } from '@/lib/toast'
import type { MouseStatus } from '@/types/ipc'

const NAMES: Record<MouseStatus['buttons'][number]['id'], PlainKey> = {
  left: 'mouse.left',
  right: 'mouse.right',
  middle: 'mouse.middle',
  side1: 'mouse.side1',
  side2: 'mouse.side2',
}

export default function Mouse() {
  const { t, rich } = useI18n()
  const q = useApi('peripherals.mouse', undefined, { every: 150 })
  const reset = async () => {
    try {
      await api('peripherals.mouseReset')
      await q.refresh()
    } catch (e) {
      toast.error(errorText(e))
    }
  }
  return (
    <Page
      title="Mouse"
      subtitle={rich('mouse.subtitle', { term: <Term k="Polling rate">{t('mouse.pollingTerm')}</Term> })}
      action={
        <Button icon={RotateCcw} onClick={() => void reset()}>
          {t('gamepad.reset')}
        </Button>
      }
    >
      <Resolve q={q}>{(d) => <View d={d} />}</Resolve>
    </Page>
  )
}

function View({ d }: { d: MouseStatus }) {
  const { t } = useI18n()
  const target = d.nominal ?? 1000
  const { times, series } = useMemo(() => {
    let at = 0
    const times = d.intervals.map((v) => (at += v))
    const series: ChartSeries[] = [{ id: 'ms', label: t('mouse.interval'), values: d.intervals, area: true }]
    return { times, series }
  }, [d.intervals, t])
  const refs = d.nominal ? [{ value: 1000 / d.nominal, label: t('mouse.ideal', { n: num(d.nominal) }) }] : []
  // Variation relative to the ideal interval: up to a quarter is normal in Windows.
  const steady = d.avgMs !== null && d.p95Ms !== null && d.p5Ms !== null ? (d.p95Ms - d.p5Ms) / d.avgMs : null
  return (
    <>
      <Card title={t('mouse.polling')} subtitle={t('mouse.pollingHint')}>
        <Stats className="grid-cols-2 lg:grid-cols-4">
          <Stat size="lg" label={t('mouse.now')} value={d.hz === null ? '—' : `${num(d.hz)} Hz`} hint={d.hz === null ? t('mouse.still') : t('mouse.perSecond')} />
          <Stat label={t('mouse.highest')} value={d.peak === null ? '—' : `${num(d.peak)} Hz`} hint={d.nominal === null ? undefined : t('mouse.matches', { n: num(d.nominal) })} />
          <Stat label={t('mouse.avgInterval')} value={d.avgMs === null ? '—' : `${num(d.avgMs, 2)} ms`} hint={d.p95Ms === null ? undefined : t('mouse.p95', { n: num(d.p95Ms, 2) })} />
          <Stat
            label={t('mouse.steadiness')}
            value={steady === null ? '—' : steady < 0.5 ? t('mouse.steady') : steady < 1.5 ? t('mouse.fair') : t('mouse.irregular')}
            tone={steady === null || steady < 1.5 ? 'neutral' : 'warn'}
            hint={steady !== null && steady >= 1.5 ? t('mouse.tryPort') : undefined}
          />
        </Stats>
        <div className="mt-5">
          <Meter value={d.hz ?? 0} max={target} label={t('monitor.rate')} />
        </div>
      </Card>
      <Card title={t('mouse.between')} subtitle={t('mouse.betweenHint')} action={<Legend series={[]} refs={refs} />}>
        <LineChart
          times={times}
          series={series}
          label={t('mouse.chart')}
          height={190}
          unit="ms"
          digits={2}
          min={0}
          xAxis={false}
          maxGap={1e9}
          empty={t('mouse.moveIt')}
          refs={refs}
        />
      </Card>
      <Card title={t('mouse.buttons')} subtitle={t('mouse.buttonsHint')}>
        <div className="grid grid-cols-2 gap-3 md:grid-cols-3 xl:grid-cols-5">
          {d.buttons.map((b) => (
            <div key={b.id} className={cn('rounded-xl border px-4 py-3.5 transition-colors duration-75', b.down ? 'border-line-strong bg-pill' : 'border-line bg-track/50')}>
              <div className="text-[13px] text-mute">{t(NAMES[b.id])}</div>
              <div className="num mt-0.5 text-[22px] leading-8 font-semibold">{num(b.clicks)}</div>
              <div className="mt-1.5 h-6">
                {b.chatter > 0 ? (
                  <Badge tone="crit">{t('mouse.duplicates', { n: b.chatter })}</Badge>
                ) : (
                  <span className="num text-[12.5px] text-mute">{b.minGap === null ? t('mouse.noClicks') : t('mouse.minGap', { n: num(b.minGap) })}</span>
                )}
              </div>
            </div>
          ))}
        </div>
      </Card>
    </>
  )
}
