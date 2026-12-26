import { ArrowLeft, History, Power, Trash2 } from 'lucide-react'
import { useMemo, useState } from 'react'
import {
  Badge,
  Button,
  Card,
  Empty,
  Legend,
  LineChart,
  Loading,
  Note,
  Page,
  Resolve,
  Segmented,
  SettingRow,
  SeverityIcon,
  Toggle,
  ask,
  type ChartSeries,
} from '@/components/ui'
import { t, useI18n, type PlainKey } from '@/i18n'
import { ago, dateTime, duration, num, temp, time } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { useLive, useNow } from '@/lib/telemetry'
import { toast } from '@/lib/toast'
import type { Anomaly, BlackboxSeries } from '@/types/ipc'

const GROUPS = {
  temp: {
    label: 'blackbox.temps',
    unit: '°C',
    tracks: [
      ['cpuTemp', 'CPU'],
      ['gpuTemp', 'GPU'],
      ['gpuHotspot', 'Hotspot'],
    ],
  },
  load: {
    label: 'blackbox.usage',
    unit: '%',
    tracks: [
      ['cpuLoad', 'CPU'],
      ['gpuLoad', 'GPU'],
      ['ramLoad', 'RAM'],
      ['vramLoad', 'VRAM'],
    ],
  },
  clock: {
    label: 'blackbox.clocks',
    unit: 'MHz',
    tracks: [
      ['cpuClock', 'CPU'],
      ['gpuClock', 'GPU'],
    ],
  },
  power: {
    label: 'blackbox.power',
    unit: 'W',
    tracks: [
      ['wallPower', 'Total'],
      ['cpuPower', 'CPU'],
      ['gpuPower', 'GPU'],
    ],
  },
  fps: { label: 'blackbox.fps', unit: 'FPS', tracks: [['fps', 'FPS']] },
} as const satisfies Record<string, { label: PlainKey; unit: string; tracks: readonly (readonly [keyof BlackboxSeries, string])[] }>

type GroupId = keyof typeof GROUPS
const IDS = Object.keys(GROUPS) as GroupId[]

const KINDS: Record<Anomaly['kind'], (peak: number) => string> = {
  cpu_hot: (p) => t('blackbox.cpuHot', { v: temp(p) }),
  gpu_hot: (p) => t('blackbox.gpuHot', { v: temp(p) }),
  hotspot_hot: (p) => t('blackbox.hotspotHot', { v: temp(p) }),
  ram_full: (p) => t('blackbox.ramFull', { p: num(p) }),
  vram_full: (p) => t('blackbox.vramFull', { p: num(p) }),
}

function Tracks({ data, height, marks, clock }: { data: BlackboxSeries; height: number; marks?: { t: number; label: string; tone?: 'warn' | 'crit' }[]; clock?: boolean }) {
  const { t } = useI18n()
  const [group, setGroup] = useState<GroupId>('temp')
  const g = GROUPS[group]
  const series = useMemo(
    () =>
      g.tracks
        .map(([k, label], i): ChartSeries => ({ id: k, label, values: data[k] as (number | null)[], area: i === 0 }))
        .filter((s) => s.values.some((v) => v !== null)),
    [data, g],
  )
  return (
    <>
      <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <Segmented label={t('blackbox.group')} options={IDS.map((v) => ({ value: v, label: t(GROUPS[v].label) }))} value={group} onChange={setGroup} />
        <Legend series={series} format={(v) => (g.unit === '°C' ? temp(v) : `${num(v)} ${g.unit}`)} />
      </div>
      <LineChart
        times={data.ts}
        series={series}
        label={t('blackbox.chartLabel', { group: t(g.label) })}
        height={height}
        unit={g.unit}
        xAxis={clock ? 'clock' : 'ago'}
        {...(marks ? { marks } : {})}
        {...(g.unit === '%' ? { min: 0, max: 100 } : {})}
      />
      {group === 'fps' && !series.length && (
        <p className="mt-3 text-[13px] text-mute">{t('blackbox.fpsHint')}</p>
      )}
    </>
  )
}

export default function Blackbox() {
  const [open, setOpen] = useState<number | null>(null)
  return open === null ? <Main onOpen={setOpen} /> : <IncidentView id={open} onBack={() => setOpen(null)} />
}

function Main({ onOpen }: { onOpen: (id: number) => void }) {
  const { t } = useI18n()
  const st = useApi('blackbox.status', undefined, { every: 2000 })
  const incidents = useApi('blackbox.incidents')
  const history = useApi('blackbox.history', undefined, { every: 5000 })
  // Between one query and the next, the clock keeps the relative texts right.
  const now = useNow(10_000)
  const stale = useLive((l) => l.stale)
  const s = st.data

  const toggle = async (on: boolean) => {
    try {
      await api('blackbox.enable', { on })
      await st.refresh()
    } catch (e) {
      toast.error(errorText(e))
    }
  }

  return (
    <Page
      title={t('sidebar.blackbox')}
      subtitle={t('blackbox.subtitle')}
      action={
        s && (
          <Badge tone={s.recording ? 'ok' : 'neutral'} icon={s.recording ? History : Power}>
            {s.recording ? t('blackbox.recording', { time: duration(s.coveredMs) }) : t('blackbox.off')}
          </Badge>
        )
      }
    >
      {s?.error && <Note tone="warn">{s.error}</Note>}
      <Card title={t('blackbox.last15')} subtitle={stale ? t('blackbox.stale') : undefined}>
        <Resolve q={history}>
          {(h) => (
            <Tracks
              data={h}
              height={260}
              marks={(s?.anomalies ?? []).map((a) => ({ t: a.ts, label: KINDS[a.kind](a.peak), tone: 'warn' as const }))}
            />
          )}
        </Resolve>
      </Card>

      <div className="grid gap-5 lg:grid-cols-2">
        <Card title={t('blackbox.anomalies')} subtitle={t('blackbox.anomaliesHint')}>
          {!s ? (
            <Loading />
          ) : s.anomalies.length === 0 ? (
            <Empty title={t('blackbox.noAnomaly')}>{t('blackbox.noAnomalyHint')}</Empty>
          ) : (
            <ul className="scroll-aside flex max-h-72 flex-col">
              {[...s.anomalies].reverse().map((a) => (
                <li key={`${a.kind}${a.ts}`} className="flex items-center gap-3 border-b border-line-soft py-2 last:border-0">
                  <SeverityIcon severity="warn" />
                  <span className="num flex-1">{KINDS[a.kind](a.peak)}</span>
                  <span className="num text-mute">{time(a.ts)}</span>
                </li>
              ))}
            </ul>
          )}
        </Card>

        <Card title={t('blackbox.incidents')} subtitle={t('blackbox.incidentsHint')}>
          <Resolve q={incidents}>
            {(list) =>
              list.length === 0 ? (
                <Empty title={t('blackbox.noIncident')}>{t('blackbox.noIncidentHint')}</Empty>
              ) : (
                <ul className="scroll-aside flex max-h-72 flex-col">
                  {list.map((i) => (
                    <li key={i.id}>
                      <button
                        type="button"
                        onClick={() => onOpen(i.id)}
                        className="flex w-full items-center gap-3 border-b border-line-soft py-2 text-left -outline-offset-2 hover:text-ink"
                      >
                        <SeverityIcon severity="critical" />
                        <span className="num flex-1">{dateTime(i.ts)}</span>
                        <span className="text-mute">{ago(i.ts, now)}</span>
                      </button>
                    </li>
                  ))}
                </ul>
              )
            }
          </Resolve>
        </Card>
      </div>

      <Card title={t('blackbox.settings')}>
        <SettingRow title={t('blackbox.continuous')} hint={t('blackbox.continuousHint')}>
          <Toggle label={t('blackbox.continuous')} checked={s?.recording ?? false} disabled={!s} onChange={(v) => void toggle(v)} />
        </SettingRow>
      </Card>
    </Page>
  )
}

function IncidentView({ id, onBack }: { id: number; onBack: () => void }) {
  const { t } = useI18n()
  const q = useApi('blackbox.incident', { id })
  const [minutes, setMinutes] = useState(5)
  const remove = async () => {
    const ok = await ask({ title: t('blackbox.deleteTitle'), body: t('blackbox.deleteBody'), confirm: t('common.delete'), danger: true })
    if (!ok) return
    try {
      await api('blackbox.deleteIncident', { id })
      onBack()
    } catch (e) {
      toast.error(errorText(e))
    }
  }
  return (
    <Page
      title={t('blackbox.before')}
      subtitle={q.data ? t('blackbox.lastAt', { when: dateTime(q.data.ts) }) : undefined}
      action={
        <>
          <Button icon={ArrowLeft} onClick={onBack}>
            {t('common.back')}
          </Button>
          <Button icon={Trash2} variant="danger" onClick={() => void remove()}>
            {t('common.delete')}
          </Button>
        </>
      }
    >
      <Resolve q={q}>
        {(d) => {
          const from = d.ts - minutes * 60_000
          const first = d.series.ts.findIndex((t) => t >= from)
          const cut = Object.fromEntries(Object.entries(d.series).map(([k, v]) => [k, v.slice(Math.max(0, first))])) as unknown as BlackboxSeries
          return (
            <>
              <Card
                title={t('blackbox.findings')}
                subtitle={
                  d.bugcheck
                    ? t('blackbox.bugcheck', { code: d.bugcheck })
                    : d.confirmed
                      ? t('blackbox.powerLoss')
                      : t('blackbox.unknownCause')
                }
              >
                {d.clues.length === 0 ? (
                  <p className="text-mute">{t('blackbox.nothingOdd')}</p>
                ) : (
                  <ul className="flex flex-col gap-2">
                    {d.clues.map((c) => (
                      <li key={c.text} className="flex items-start gap-3">
                        <span className="mt-0.5">
                          <SeverityIcon severity={c.level === 'crit' ? 'critical' : c.level} />
                        </span>
                        <span className="selectable">{c.text}</span>
                      </li>
                    ))}
                  </ul>
                )}
              </Card>
              <Card
                title={t('blackbox.lastMinutes', { n: minutes })}
                action={
                  <Segmented
                    label={t('common.period')}
                    options={[2, 5, 15].map((v) => ({ value: v, label: `${v} min` }))}
                    value={minutes}
                    onChange={setMinutes}
                  />
                }
              >
                <Tracks data={cut} height={280} clock marks={[{ t: d.ts, label: t('blackbox.crash'), tone: 'crit' }]} />
              </Card>
            </>
          )
        }}
      </Resolve>
    </Page>
  )
}
