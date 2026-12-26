import { ArrowDown, ArrowUp } from 'lucide-react'
import { useMemo, useRef, useState } from 'react'
import { Card, Legend, LineChart, Page, Resolve, SearchInput, sensorReason, type ChartSeries } from '@/components/ui'
import { useI18n } from '@/i18n'
import { bits, num, rate } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { useReading, val } from '@/lib/telemetry'
import { AdminNote, AppList, NET_DENIED } from '../activity/Usage'

const KEEP = 180

interface History {
  ts: number[]
  down: (number | null)[]
  up: (number | null)[]
}

/** Keeps the last minutes while the screen is open, from the light telemetry that already exists. */
function useNetHistory(): History {
  const s = useReading((s) => s)
  const h = useRef<History>({ ts: [], down: [], up: [] })
  return useMemo(() => {
    if (s && s.ts !== h.current.ts.at(-1)) {
      const push = <T,>(a: T[], v: T) => [...a, v].slice(-KEEP)
      const mb = (v: number | null) => (v === null ? null : (v * 8) / 1e6)
      h.current = { ts: push(h.current.ts, s.ts), down: push(h.current.down, mb(val(s.net.down))), up: push(h.current.up, mb(val(s.net.up))) }
    }
    return h.current
  }, [s])
}

export default function NetUsage() {
  const { t } = useI18n()
  const net = useReading((s) => s.net)
  const h = useNetHistory()
  const info = useApi('network.info')
  const q = useApi('activity.status', undefined, { every: 1500 })
  const [text, setText] = useState('')
  const series = useMemo<ChartSeries[]>(
    () => [
      { id: 'down', label: t('netUsage.receiving'), values: h.down, area: true },
      { id: 'up', label: t('netUsage.sending'), values: h.up },
    ],
    [h],
  )
  const a = info.data?.adapter
  return (
    <Page title={t('nav.net.usage.title')} subtitle={t('netUsage.subtitle')}>
      <Card
        title={a ? a.name : t('netUsage.traffic')}
        subtitle={a ? [a.description, a.linkBps > 0 ? t('netUsage.link', { speed: bits(a.linkBps) }) : ''].filter(Boolean).join(' · ') : undefined}
        action={<Legend series={series} />}
      >
        <div className="mb-4 flex gap-10">
          <Speed icon={ArrowDown} label={t('netUsage.receiving')} v={net?.down} />
          <Speed icon={ArrowUp} label={t('netUsage.sending')} v={net?.up} />
        </div>
        <LineChart times={h.ts} series={series} label={t('netUsage.chart')} height={190} unit="Mb/s" digits={1} min={0} atLeast={0.1} windowMs={KEEP * 1000} />
      </Card>
      <Card title={t('netUsage.programs')} action={<SearchInput value={text} onChange={setText} placeholder={t('netUsage.filter')} className="w-56" />}>
        <Resolve q={q} loading={t('netUsage.loading')}>
          {(d) => (
            <>
              {d.ready && d.apps.every((x) => x.down === null) && (
                <div className="mb-2">
                  <AdminNote denied={t(NET_DENIED)}>{t('netUsage.needsAdmin')}</AdminNote>
                </div>
              )}
              <AppList d={d} by="net" limit={40} query={text} />
            </>
          )}
        </Resolve>
      </Card>
    </Page>
  )
}

function Speed({ icon: Icon, label, v }: { icon: typeof ArrowDown; label: string; v: Parameters<typeof val>[0] }) {
  const { t } = useI18n()
  const n = val(v)
  return (
    <div className="flex items-center gap-3">
      <Icon size={18} strokeWidth={1.7} className="text-mute" aria-hidden />
      <div>
        <div className="text-[13px] text-mute">{label}</div>
        {n === null ? (
          <div className="text-mute">{v ? sensorReason(v) : t('bottleneck.waiting')}</div>
        ) : (
          <div className="num text-[22px] leading-7 font-semibold">
            {num((n * 8) / 1e6, 1)} Mb/s <span className="text-[13px] font-normal text-mute">{rate(n)}</span>
          </div>
        )}
      </div>
    </div>
  )
}
