import { Camera, Lock, Mic } from 'lucide-react'
import { useMemo, useState } from 'react'
import { Badge, Button, Card, Empty, Loading, Meter, Note, Page, Resolve, SearchInput, Segmented, useGrowing } from '@/components/ui'
import { labeled, t, useI18n, type PlainKey } from '@/i18n'
import { ago, dateTime, facts, fold, mem, num, pct, rate } from '@/lib/format'
import { useApp } from '@/lib/app'
import { useApi } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { useNow, useReading } from '@/lib/telemetry'
import type { ActivityStatus, AppUsage } from '@/types/ipc'

/** Already in Full Mode and still without the speed of each program. */
export const NET_DENIED: PlainKey = 'usage.netDenied'

export type Resource = 'cpu' | 'memory' | 'gpu' | 'disk' | 'net'

const ENGINES: Record<string, PlainKey> = {
  '3D': 'usage.engine3d',
  VideoDecode: 'usage.engineDecode',
  VideoEncode: 'usage.engineEncode',
  VideoProcessing: 'usage.engineProcessing',
  Copy: 'usage.engineCopy',
  Compute: 'usage.engineCompute',
}
const engine = (e: string | null) => (e ? (ENGINES[e] ? t(ENGINES[e]) : e.startsWith('Compute') ? t('usage.engineCompute') : e) : '')

interface Metric {
  value: (a: AppUsage) => number
  text: (a: AppUsage) => string
  detail: (a: AppUsage) => string
}

const METRICS: Record<Resource, Metric> = {
  cpu: { value: (a) => a.cpu, text: (a) => pct(a.cpu, a.cpu < 10 ? 1 : 0), detail: () => '' },
  memory: { value: (a) => a.memory, text: (a) => mem(a.memory), detail: () => '' },
  gpu: { value: (a) => Math.max(a.gpu, a.vram / 1e12), text: (a) => pct(a.gpu, a.gpu < 10 ? 1 : 0), detail: (a) => facts([a.gpu > 0.05 ? engine(a.engine) : '', a.vram > 1e6 ? t('usage.ofVram', { size: mem(a.vram) }) : '']) },
  disk: { value: (a) => a.read + a.write, text: (a) => rate(a.read + a.write), detail: (a) => t('usage.diskDetail', { read: rate(a.read), write: rate(a.write) }) },
  net: {
    value: (a) => (a.down === null ? a.connections : a.down + (a.up ?? 0)),
    text: (a) => (a.down === null ? t('usage.connections', { n: a.connections }) : rate(a.down + (a.up ?? 0))),
    detail: (a) => (a.down === null ? '' : t('usage.netDetail', { down: rate(a.down), up: rate(a.up ?? 0), more: a.connections ? ` · ${t('usage.connections', { n: a.connections })}` : '' })),
  },
}

/** Lowest value for a program to make a resource's list. */
const FLOOR: Record<Resource, number> = { cpu: 0.05, memory: 20e6, gpu: 1e-5, disk: 1000, net: 1 }

/** How many programs a list has before someone asks for all of them. */
const SHORT = 12

/** `onWhole` = the list can show everyone, and has the button that asks for it when some are out. */
export function AppList({ d, by, query = '', whole = false, onWhole }: { d: ActivityStatus; by: Resource; query?: string; whole?: boolean; onWhole?: (whole: boolean) => void }) {
  const { t } = useI18n()
  const m = METRICS[by]
  const total = useReading((s) => s.ram.total) ?? 0
  const all = useMemo(() => {
    const f = fold(query)
    return d.apps
      .filter((a) => m.value(a) > FLOOR[by] && (!f || fold(`${a.name} ${a.title ?? ''}`).includes(f)))
      .sort((a, b) => m.value(b) - m.value(a))
  }, [d, m, by, query])
  const rows = whole ? all : all.slice(0, SHORT)
  const [most, end] = useGrowing(rows.length)
  const top = by === 'cpu' || by === 'gpu' ? 100 : by === 'memory' ? total : (rows[0] && m.value(rows[0])) || 1
  if (!d.ready && by !== 'memory') return <Loading text={t('usage.measuring')} />
  if (!rows.length) return <Empty title={t('usage.nobody')} />
  return (
    <>
      <ul className="flex flex-col">
        {rows.slice(0, most).map((a) => (
          <li key={a.name} className="grid grid-cols-[minmax(0,1fr)_clamp(80px,22%,220px)_110px] h-[60px] items-center gap-5 border-b border-line-soft last:border-0">
            <div className="min-w-0">
              <div className="flex items-center gap-2">
                <span className="truncate font-medium">{a.title ?? a.name}</span>
                {a.system && <Badge tip={t('usage.systemTip')}>Windows</Badge>}
              </div>
              <div className="num truncate text-[12.5px] text-mute">
                {facts([a.title ? a.name : null, a.pids.length > 1 ? t('usage.processes', { n: num(a.pids.length) }) : null, m.detail(a)])}
              </div>
            </div>
            <Meter value={m.value(a)} max={top} label={a.name} />
            <span className="num text-right font-medium">{m.text(a)}</span>
          </li>
        ))}
      </ul>
      {end}
      {onWhole && all.length > SHORT && (
        <Button size="sm" variant="ghost" className="flush-left mt-2 self-start" aria-expanded={whole} onClick={() => onWhole(!whole)}>
          {whole ? t('usage.showTop') : t('usage.showAll')}
        </Button>
      )}
    </>
  )
}

const OPTIONS = [
  { value: 'cpu', label: 'system.cpu' },
  { value: 'memory', label: 'gpu.memory' },
  { value: 'gpu', label: 'gpu.name' },
  { value: 'disk', label: 'usage.disk' },
  { value: 'net', label: 'usage.net' },
] as const satisfies { value: Resource; label: PlainKey }[]

/** Notice of what is missing without Full Mode. `denied` is the text for those who are already Admin and still didn't get the measurement. */
export function AdminNote({ children, denied }: { children: string; denied: string }) {
  const { t } = useI18n()
  if (useApp()?.elevated) return <Note tone="warn">{denied}</Note>
  return (
    <Note
      icon={Lock}
      action={
        <Button size="sm" onClick={() => void elevate()}>
          {t('common.restartAsAdmin')}
        </Button>
      }
    >
      {children}
    </Note>
  )
}

export default function Usage() {
  const { t } = useI18n()
  const q = useApi('activity.status', undefined, { every: 1500 })
  const [by, setBy] = useState<Resource>('cpu')
  const [text, setText] = useState('')
  const [whole, setWhole] = useState(false)
  return (
    <Page title={t('usage.title')} subtitle={t('usage.subtitle')}>
      <Card
        action={<SearchInput value={text} onChange={setText} placeholder={t('usage.filter')} className="w-56" />}
        title={<Segmented label={t('usage.resource')} options={labeled(OPTIONS)} value={by} onChange={setBy} />}
      >
        <Resolve q={q} loading={t('usage.loading')}>
          {(d) => (
            <>
              {d.ready && by === 'disk' && !d.diskExact && (
                <div className="mb-2">
                  <AdminNote denied={t('usage.diskDenied')}>{t('usage.diskAdmin')}</AdminNote>
                </div>
              )}
              {d.ready && by === 'net' && d.apps.every((a) => a.down === null) && (
                <div className="mb-2">
                  <AdminNote denied={t(NET_DENIED)}>{t('usage.netAdmin')}</AdminNote>
                </div>
              )}
              <AppList d={d} by={by} query={text} whole={whole} onWhole={setWhole} />
            </>
          )}
        </Resolve>
      </Card>
      <Privacy d={q.data} />
    </Page>
  )
}

function Privacy({ d }: { d: ActivityStatus | undefined }) {
  const { t } = useI18n()
  const now = useNow(10_000)
  return (
    <Card title={t('usage.privacy')} subtitle={t('usage.privacyHint')}>
      {!d ? (
        <Loading />
      ) : (
        <div className="grid gap-x-10 gap-y-5 lg:grid-cols-2">
          {(['microphone', 'webcam'] as const).map((dev) => {
            const list = d.privacy.filter((p) => p.device === dev).slice(0, 6)
            const Icon = dev === 'microphone' ? Mic : Camera
            return (
              <div key={dev}>
                <h3 className="mb-1 flex items-center gap-2 text-[13px] font-medium">
                  <Icon size={15} strokeWidth={1.8} aria-hidden /> {dev === 'microphone' ? t('usage.microphone') : t('usage.camera')}
                </h3>
                {list.length === 0 ? (
                  <p className="py-2 text-[13px] text-mute">{t('usage.neverUsed')}</p>
                ) : (
                  <ul>
                    {list.map((p) => (
                      <li key={`${p.app}${p.started}`} className="flex h-10 items-center justify-between gap-4 border-b border-line-soft last:border-0">
                        <span className="min-w-0 truncate">{p.app}</span>
                        {p.inUse ? (
                          <Badge tone="warn">{t('usage.inUse')}</Badge>
                        ) : (
                          <span className="num shrink-0 text-[13px] text-mute" data-tip={dateTime(p.stopped ?? p.started)}>
                            {ago(p.stopped ?? p.started, now)}
                          </span>
                        )}
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            )
          })}
        </div>
      )}
    </Card>
  )
}
