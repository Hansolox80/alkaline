import { PlugZap } from 'lucide-react'
import { useMemo } from 'react'
import { Badge, BigSensor, Button, Card, Donut, KV, LineChart, Meter, Note, NumberInput, Page, Resolve, SensorText, SettingRow, Term } from '@/components/ui'
import { useI18n } from '@/i18n'
import { setConfig, useConfig } from '@/lib/app'
import { list, money, num, pct, watts } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { useLive, val } from '@/lib/telemetry'
import { currencySign } from '@/lib/units'
import type { Battery, Energy as EnergyData } from '@/types/ipc'
import { breakdown, type Part } from './breakdown'

export default function Energy() {
  const { t } = useI18n()
  const cfg = useConfig()
  const q = useApi('energy.status', undefined, { every: cfg?.intervalMs ?? 1000 })
  return (
    <Page title={t('energy.title')} subtitle={t('energy.subtitle')}>
      <Resolve q={q}>
        {(e) => (
          <>
            <div className="grid gap-5 lg:grid-cols-[3fr_2fr]">
              <NowCard e={e} />
              <CostCard e={e} />
            </div>
            {e.batteries.map((b) => (
              <BatteryCard key={b.name} b={b} />
            ))}
            {e.rails.length > 0 && (
              <Card title={t('energy.rails')} subtitle={t('energy.railsHint')}>
                <KV cols={3} rows={e.rails.map((r) => [r.name, <SensorText key="v" value={r.volts} format={(v) => `${num(v, 2)} V`} />])} />
              </Card>
            )}
            <SettingsCard battery={e.hasBattery} base={e.baseWatts} auto={e.baseAuto} />
          </>
        )}
      </Resolve>
    </Page>
  )
}

function NowCard({ e }: { e: EnergyData }) {
  const { t } = useI18n()
  const points = useLive((l) => l.points)
  const { times, series } = useMemo(() => ({ times: points.map((p) => p.ts), series: [{ id: 'w', label: t('energy.consumption'), values: points.map((p) => p.drawW), area: true }] }), [points, t])
  const cfg = useConfig()
  const p = e.power
  const name = (x: Part) =>
    ({
      measured: x.name,
      assumed: t(e.baseAuto ? 'energy.assumed' : 'energy.assumedByYou', { rest: e.hasBattery ? t('energy.andScreen') : t('energy.andFans') }),
      lost: t('energy.lost', { p: num(cfg?.psuEfficiency ?? 0) }),
      rest: t('energy.restOfPc'),
    })[x.kind]
  return (
    <Card
      title={t('energy.now')}
      action={p.source === 'battery' ? <Badge tone="ok">{t('energy.byBattery')}</Badge> : <Badge tip={t('energy.estimateTip')}>{t('energy.estimate')}</Badge>}
    >
      <div className="flex items-baseline gap-3">
        <span className="text-[34px] leading-10 font-semibold tracking-[-0.02em]">
          <BigSensor value={p.drawW} format={watts} />
        </span>
        {p.source === 'components' && val(p.drawW) !== null && (
          <span className="num text-mute">
            <SensorText value={p.measuredW} format={(v) => t('energy.measured', { w: watts(v) })} />
          </span>
        )}
      </div>
      {val(p.drawW) !== null && p.missing.length > 0 && (
        <p className="mt-1 text-[13px] text-mute">{t('energy.missing', { list: list(p.missing) })}</p>
      )}
      <LineChart className="mt-4" times={times} series={series} label={t('energy.chart')} height={150} unit="W" min={0} windowMs={5 * 60_000} />
      <ul className="mt-4">
        {breakdown(e).map((x, i) => (
          <li key={x.kind + i} className="flex items-center justify-between gap-6 border-b border-line-soft py-2 last:border-0">
            <span className="min-w-0 truncate text-mute">{name(x)}</span>
            <SensorText value={x.watts} format={(v) => (x.kind === 'measured' || x.kind === 'rest' ? watts(v) : `~${watts(v)}`)} />
          </li>
        ))}
      </ul>
    </Card>
  )
}

function CostCard({ e }: { e: EnergyData }) {
  const { t } = useI18n()
  const cfg = useConfig()
  const p = e.power
  // On battery, the bill sees what charging it back takes: the cost already counts it.
  const hour = val(p.costHour)
  const day = hour !== null && cfg ? hour * cfg.hoursPerDay : null
  return (
    <Card title={t('energy.cost')} subtitle={cfg ? t('energy.costHint', { price: money(cfg.kwhPrice), h: num(cfg.hoursPerDay, 1, 0) }) : undefined}>
      <div className="text-[34px] leading-10 font-semibold tracking-[-0.02em]">
        <BigSensor value={p.costMonth} format={(v) => money(v)} />
      </div>
      {val(p.costMonth) !== null && <div className="text-mute">{t('energy.perMonthHint')}</div>}
      <KV
        className="mt-auto pt-6"
        rows={[
          [t('energy.perHour'), <SensorText key="h" value={p.costHour} format={(v) => money(v)} />],
          [t('energy.perDay'), day === null ? '—' : money(day)],
          [t('energy.perYear'), <SensorText key="a" value={p.costMonth} format={(v) => money((v * 365) / 30)} />],
          [t('energy.kwhMonth'), day !== null && cfg ? `${num((day / cfg.kwhPrice) * 30, 1)} kWh` : '—'],
        ]}
      />
    </Card>
  )
}

const wh = (mwh: number) => `${num(mwh / 1000, 1)} Wh`

function BatteryCard({ b }: { b: Battery }) {
  const { t } = useI18n()
  const wear = val(b.wearPct)
  const keep = wear === null ? null : 100 - wear
  const full = val(b.fullMwh)
  const now = val(b.currentMwh)
  const rate = val(b.rateW)
  const charge = full && now !== null ? (now / full) * 100 : null
  // A time only makes sense with a stable rate other than zero.
  const eta =
    rate !== null && Math.abs(rate) > 0.5 && full && now !== null ? (rate > 0 ? (full - now) / 1000 / rate : now / 1000 / -rate) : null
  const hm = (h: number) => (h >= 1 ? `${Math.floor(h)} h ${Math.round((h % 1) * 60)} min` : `${Math.round(h * 60)} min`)
  return (
    <Card
      title={t('energy.battery')}
      subtitle={[b.manufacturer, b.name, b.chemistry].filter(Boolean).join(' · ')}
      action={
        <Badge tone={keep === null ? 'neutral' : keep >= 80 ? 'ok' : keep >= 60 ? 'warn' : 'crit'}>
          {keep === null ? t('energy.noHealth') : keep >= 80 ? t('panel.healthy') : keep >= 60 ? t('energy.worn') : t('energy.replace')}
        </Badge>
      }
    >
      <div className="grid gap-x-10 gap-y-5 lg:grid-cols-[auto_1fr_1fr]">
        <Donut value={keep} size={124} tone={keep === null ? 'neutral' : keep >= 80 ? 'ok' : keep >= 60 ? 'warn' : 'crit'} label={t('energy.keepLabel')}>
          {keep === null ? (
            <span className="px-4 text-[12px] text-mute">{t('energy.noReading')}</span>
          ) : (
            <>
              <span className="num text-[26px] font-semibold">{num(keep)}%</span>
              <span className="text-[12px] text-mute">{t('energy.ofOriginal')}</span>
            </>
          )}
        </Donut>
        <KV
          rows={[
            [t('energy.designed'), <SensorText key="d" value={b.designMwh} format={wh} />],
            [t('energy.full'), <SensorText key="f" value={b.fullMwh} format={wh} />],
            [t('energy.wear'), <SensorText key="w" value={b.wearPct} format={(v) => pct(v, 1)} />],
            [t('energy.cycles'), <SensorText key="c" value={b.cycles} format={(v) => num(v)} />],
          ]}
        />
        <KV
          rows={[
            [t('energy.charge'), charge === null ? '—' : `${pct(charge)} (${wh(now ?? 0)})`],
            [t('common.voltage'), <SensorText key="t" value={b.voltageV} format={(v) => `${num(v, 2)} V`} />],
            [
              rate !== null && rate < 0 ? t('energy.discharging') : t('energy.charging'),
              <SensorText key="r" value={b.rateW} format={(v) => (Math.abs(v) < 0.05 ? t('energy.resting') : watts(Math.abs(v)))} />,
            ],
            [rate !== null && rate > 0 ? t('energy.fullIn') : t('energy.remaining'), eta === null ? (b.onAc ? t('energy.pluggedIn') : '—') : hm(eta)],
          ]}
        />
      </div>
      {charge !== null && <Meter className="mt-5" value={charge} label={t('energy.chargeLabel')} />}
    </Card>
  )
}

function SettingsCard({ battery, base, auto }: { battery: boolean; base: number; auto: boolean }) {
  const { t, rich } = useI18n()
  const c = useConfig()
  if (!c) return null
  return (
    <Card title={t('energy.settings')}>
      <SettingRow title={t('energy.rate')} hint={t('energy.rateHint')}>
        <NumberInput label={t('energy.rateLabel')} value={c.kwhPrice} min={0.01} max={10} digits={3} pad={2} unit={`${currencySign()}/kWh`} width="w-36" onCommit={(v) => void setConfig({ kwhPrice: v })} />
      </SettingRow>
      <SettingRow title={t('energy.hours')} hint={t('energy.hoursHint')}>
        <NumberInput label={t('energy.hoursLabel')} value={c.hoursPerDay} min={0.5} max={24} digits={1} unit="h" onCommit={(v) => void setConfig({ hoursPerDay: v })} />
      </SettingRow>
      <SettingRow
        title={rich('energy.psu', { psu: <Term k="PSU">{t('energy.psuWord')}</Term> })}
        hint={t('energy.psuHint')}
      >
        <NumberInput label={t('energy.psuLabel')} value={c.psuEfficiency} min={50} max={100} unit="%" onCommit={(v) => void setConfig({ psuEfficiency: v })} />
      </SettingRow>
      <SettingRow title={t('energy.base')} hint={[t('energy.baseHint', { rest: battery ? t('energy.andScreen') : t('energy.andFans'), origin: auto ? t('energy.baseTypical') : t('energy.baseCustom') }), !battery && t('energy.monitorOut')].filter(Boolean).join(' ')}>
        {!auto && (
          <Button size="sm" variant="ghost" onClick={() => void setConfig({ otherWatts: null })}>
            {t('energy.useTypical')}
          </Button>
        )}
        <NumberInput label={t('energy.base')} value={base} min={0} max={200} unit="W" onCommit={(v) => void setConfig({ otherWatts: v })} />
      </SettingRow>
      {battery && <Note icon={PlugZap}>{t('energy.onBattery')}</Note>}
    </Card>
  )
}
