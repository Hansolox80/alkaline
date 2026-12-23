import { Leaf, TriangleAlert } from 'lucide-react'
import { useState } from 'react'
import { Button, Card, cn, KV, Note, Page, Resolve, SensorText } from '@/components/ui'
import { useI18n, type PlainKey } from '@/i18n'
import { fail } from '@/lib/fail'
import { clock, dateTime, temp, watts } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { primaryGpu, useSnapshot } from '@/lib/telemetry'
import type { EcoLevel, EcoStatus } from '@/types/ipc'

const LEVELS: Record<EcoLevel, { label: PlainKey; about: PlainKey }> = {
  light: { label: 'eco.light', about: 'eco.lightHint' },
  quiet: { label: 'eco.quiet', about: 'eco.quietHint' },
  minimum: { label: 'eco.minimum', about: 'eco.minimumHint' },
}

export default function EcoPage() {
  const { t } = useI18n()
  const q = useApi('eco.status', undefined, { every: 3000 })
  return (
    <Page title={t('nav.bench.eco.title')} subtitle={t('eco.subtitle')}>
      <Resolve q={q}>{(d) => <Body d={d} refresh={q.refresh} />}</Resolve>
    </Page>
  )
}

function Body({ d, refresh }: { d: EcoStatus; refresh: () => Promise<void> }) {
  const { t } = useI18n()
  const [busy, setBusy] = useState(false)
  const snap = useSnapshot()
  const gpu = primaryGpu(snap)
  const set = async (on: boolean, level: EcoLevel) => {
    setBusy(true)
    try {
      await api('eco.set', { on, level })
    } catch (e) {
      fail(e)
    }
    await refresh()
    setBusy(false)
  }
  const cpu = d.cpu && (d.cpu[0] === d.cpu[1] ? `${d.cpu[0]}%` : t('eco.byPower', { ac: d.cpu[0], dc: d.cpu[1] }))
  return (
    <>
      <Card>
        <div className="flex flex-wrap items-center gap-6">
          <span className={cn('grid size-14 shrink-0 place-items-center rounded-2xl border border-line', d.on ? 'bg-pill text-ok' : 'bg-track text-mute')}>
            <Leaf size={26} strokeWidth={1.6} aria-hidden />
          </span>
          <div className="min-w-0 flex-1">
            <div className="text-[20px] leading-7 font-semibold">{d.on ? t('eco.isOn') : t('eco.isOff')}</div>
            <p className="num text-[13px] text-mute">{d.on && d.since ? t('eco.since', { when: dateTime(d.since) }) : t('eco.pick')}</p>
          </div>
          <Button variant={d.on ? 'secondary' : 'primary'} busy={busy} onClick={() => void set(!d.on, d.level)}>
            {d.on ? t('eco.turnOff') : t('eco.turnOn')}
          </Button>
        </div>
      </Card>

      <div role="radiogroup" aria-label={t('eco.level')} className="grid gap-4 md:grid-cols-3">
        {d.levels.map((l) => {
          const on = l.level === d.level
          return (
            <button
              key={l.level}
              type="button"
              role="radio"
              aria-checked={on}
              disabled={busy}
              onClick={() => !on && void set(d.on, l.level)}
              className={cn('card-surface p-5 text-left disabled:opacity-60', on ? 'border-line-strong ring-1 ring-fill' : 'hover:border-line-strong')}
            >
              <div className="text-[15px] font-semibold">{t(LEVELS[l.level].label)}</div>
              <p className="mt-1 min-h-10 text-[13px] text-mute">{t(LEVELS[l.level].about)}</p>
              <dl className="num mt-3 flex gap-6 text-[13px]">
                <div>
                  <dt className="text-mute">{t('eco.cpuUpTo')}</dt>
                  <dd className="text-[17px] font-semibold">{l.cpuPercent}%</dd>
                </div>
                <div>
                  <dt className="text-mute">{t('eco.gpuUpTo')}</dt>
                  <dd className="text-[17px] font-semibold">{l.gpuPercent}%</dd>
                </div>
              </dl>
              {!d.on && d.cpu && d.cpu[0] <= l.cpuPercent && <p className="num mt-2 text-[12.5px] text-mute">{t('eco.already', { n: d.cpu[0] })}</p>}
            </button>
          )
        })}
      </div>

      {d.otherPlan && (
        <Note
          tone="warn"
          icon={TriangleAlert}
          action={
            <Button size="sm" onClick={() => void set(true, d.level)}>
              {t('eco.applyHere')}
            </Button>
          }
        >
          {t('eco.planChanged')}
        </Note>
      )}
      {d.gpuError && (
        <Note tone="warn" icon={TriangleAlert}>
          {t('eco.gpuFailed', { why: d.gpuError })}
        </Note>
      )}
      {d.gpuNeedsAdmin && (
        <Note
          action={
            <Button size="sm" onClick={() => void elevate()}>
              {t('common.restartAsAdmin')}
            </Button>
          }
        >
          {t('eco.cpuOnly')}
        </Note>
      )}

      <Card title={t('eco.inEffect')}>
        <KV
          rows={[
            [t('eco.maxState'), cpu ?? t('eco.notReported')],
            ...(d.gpus.length ? d.gpus.map((g): [string, string] => [g.name, t('eco.upTo', { v: g.value })]) : [[t('nav.hw.gpu.title'), t('eco.noLimit')] as [string, string]]),
            [t('eco.cpuClock'), <SensorText key="c" value={snap?.cpu.clockMhz} format={clock} />],
            [t('eco.cpuTemp'), <SensorText key="t" value={snap?.cpu.temp} format={temp} />],
            [t('eco.gpuPower'), <SensorText key="g" value={gpu?.powerW} format={watts} />],
          ]}
        />
        <p className="mt-4 text-[13px] text-mute">{t('eco.note')}</p>
      </Card>
    </>
  )
}
