import { Check, RotateCcw } from 'lucide-react'
import { useState, type ReactNode } from 'react'
import { Badge, Button, Card, Checkbox, Empty, Note, Page, Resolve, Segmented, SensorText, Slider } from '@/components/ui'
import { useI18n } from '@/i18n'
import { useApp } from '@/lib/app'
import { fail } from '@/lib/fail'
import { clock, num, temp, watts } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { elevate, go } from '@/lib/nav'
import { useReading } from '@/lib/telemetry'
import { toast } from '@/lib/toast'
import type { GpuTuning } from '@/types/ipc'
import { PRESETS } from './presets'

type Limit = NonNullable<GpuTuning['limit']>

const show = (l: Limit, v: number) => (l.unit === 'watts' ? `${num(v)} W` : l.unit === 'mhz' ? `${num(v)} MHz` : `${v > 0 ? '+' : ''}${num(v)}%`)

/** How much of the default. AMD's scale is already a change relative to it. */
const share = (l: Limit, v: number) => (l.unit === 'percent' ? 100 + v : (v / l.default) * 100)

export default function TuningPage() {
  const { t } = useI18n()
  const q = useApi('tuning.status')
  return (
    <Page title={t('tuning.title')} subtitle={t('tuning.subtitle')}>
      <Resolve q={q} loading={t('tuning.loading')}>
        {(rows) =>
          rows.length ? (
            rows.map((r) => <GpuCard key={r.key} r={r} refresh={q.refresh} />)
          ) : (
            <Card>
              <Empty title={t('tuning.none')}>{t('tuning.noneHint')}</Empty>
            </Card>
          )
        }
      </Resolve>
    </Page>
  )
}

function GpuCard({ r, refresh }: { r: GpuTuning; refresh: () => Promise<void> }) {
  const { t } = useI18n()
  const live = useReading((s) => s.gpus.find((g) => r.name.startsWith(g.name) || g.name.startsWith(r.name)))
  const l = r.limit
  return (
    <Card title={r.name} action={r.changed && <Badge>{t('tuning.changed')}</Badge>}>
      <dl className="num mb-5 grid grid-cols-2 gap-4 sm:grid-cols-4">
        <Reading label={t('tuning.powerNow')}>
          <SensorText value={live?.powerW} format={watts} />
        </Reading>
        <Reading label={t('sensors.temperature')}>
          <SensorText value={live?.temp} format={temp} />
        </Reading>
        <Reading label={t('sensors.clock')}>
          <SensorText value={live?.coreMhz} format={clock} />
        </Reading>
        <Reading label={t('blackbox.usage')}>
          <SensorText value={live?.load} format={(v) => `${num(v)}%`} />
        </Reading>
      </dl>
      {l ? <Limiter key={`${l.current}`} r={r} l={l} refresh={refresh} /> : <Note>{r.note ?? t('tuning.locked')}</Note>}
    </Card>
  )
}

const Reading = ({ label, children }: { label: string; children: ReactNode }) => (
  <div>
    <dt className="text-[12.5px] text-mute">{label}</dt>
    <dd className="text-[20px] leading-7 font-semibold">{children}</dd>
  </div>
)

/** The ends of the slider and where the default is. Beside an end, the default keeps far enough to be read. */
function Scale({ l }: { l: Limit }) {
  const { t } = useI18n()
  const factory = t('tuning.default', { v: show(l, l.default) })
  const near = (v: number) => Math.abs(l.default - v) < l.step / 2
  const [low, high] = [near(l.min) ? factory : show(l, l.min), near(l.max) ? factory : show(l, l.max)]
  // 8 px for each letter, and 12 of space.
  const room = (end: string) => 8 * end.length + 4 * factory.length + 12
  const at = ((l.default - l.min) / (l.max - l.min || 1)) * 100
  return (
    <div className="num relative mt-2 flex justify-between text-[12.5px] whitespace-nowrap text-mute">
      <span>{low}</span>
      {!near(l.min) && !near(l.max) && (
        <span className="absolute -translate-x-1/2" style={{ left: `clamp(${room(low)}px, ${at}%, calc(100% - ${room(high)}px))` }}>
          {factory}
        </span>
      )}
      <span>{high}</span>
    </div>
  )
}

function Limiter({ r, l, refresh }: { r: GpuTuning; l: Limit; refresh: () => Promise<void> }) {
  const { t } = useI18n()
  const elevated = useApp()?.elevated ?? false
  const [v, setV] = useState(l.current)
  const [keep, setKeep] = useState(r.keep)
  const [busy, setBusy] = useState(false)
  const preset = r.levels.find((x) => Math.abs(x.value - v) < l.step / 2)?.id
  const touched = Math.abs(v - l.current) >= l.step / 2 || (keep !== r.keep && r.changed)
  const locked = r.heldBy !== null || !elevated

  const send = async (value: number | null) => {
    setBusy(true)
    try {
      await api('tuning.set', { gpu: r.key, value, unit: l.unit, keep: value !== null && keep })
      toast.ok(value === null ? t('tuning.restored') : t('tuning.applied', { v: show(l, value) }))
    } catch (e) {
      fail(e)
    }
    await refresh()
    setBusy(false)
  }
  return (
    <>
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div>
          <div className="text-[13px] text-mute">{l.unit === 'mhz' ? t('tuning.maxClock') : t('tuning.powerLimit')}</div>
          <div className="num text-[30px] leading-10 font-semibold tracking-[-0.02em]">
            {show(l, v)}
            <span className="ml-2.5 text-[14px] font-normal tracking-normal text-mute">{Math.abs(share(l, v) - 100) < 0.5 ? t('tuning.factory') : t('tuning.ofDefault', { n: num(share(l, v)) })}</span>
          </div>
        </div>
        <Segmented
          label={t('tuning.quick')}
          value={preset ?? ''}
          onChange={(id) => setV(r.levels.find((x) => x.id === id)?.value ?? v)}
          options={r.levels.map((x) => ({ value: x.id as string, label: t(PRESETS[x.id].label), tip: t(PRESETS[x.id].tip), disabled: locked }))}
        />
      </div>
      <Slider className="mt-5" label={l.unit === 'mhz' ? t('tuning.maxClock') : t('tuning.powerLimit')} min={l.min} max={l.max} step={l.step} value={v} disabled={locked} onChange={setV} />
      <Scale l={l} />
      {l.unit === 'mhz' && <p className="mt-3 text-[13px] text-mute">{t('tuning.clockOnly')}</p>}
      {r.heldBy && (
        <div className="mt-4">
          <Note
            action={
              <Button size="sm" onClick={() => go(r.heldBy === 'eco' ? 'bench.eco' : 'games.profiles')}>
                {t('common.open')}
              </Button>
            }
          >
            {t(r.heldBy === 'eco' ? 'tuning.heldByEco' : 'tuning.heldByProfile')}
          </Note>
        </div>
      )}
      {!elevated && (
        <div className="mt-4">
          <Note
            action={
              <Button size="sm" onClick={() => void elevate()}>
                {t('common.restartAsAdmin')}
              </Button>
            }
          >
            {t('tuning.needsAdmin')}
          </Note>
        </div>
      )}
      <div className="mt-5 flex flex-wrap items-center gap-3 border-t border-line-soft pt-4">
        <label className="mr-auto flex items-center gap-2.5 text-[13px] text-mute">
          <Checkbox label={t('tuning.keep')} checked={keep} disabled={locked} onChange={setKeep} />
          {t('tuning.keepHint')}
        </label>
        <Button icon={RotateCcw} disabled={locked || busy || (!r.changed && Math.abs(l.current - l.default) < l.step / 2)} onClick={() => void send(null)}>
          {t('tuning.restore')}
        </Button>
        <Button variant="primary" icon={Check} busy={busy} disabled={locked || !touched} onClick={() => void send(v)}>
          {t('common.apply')}
        </Button>
      </div>
    </>
  )
}
