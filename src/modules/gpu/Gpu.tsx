import { useState, type ReactNode } from 'react'
import { Badge, Button, Card, Column, Empty, KV, Meter, Note, Page, Resolve, Segmented, SensorText, Term, toneFor, type Row } from '@/components/ui'
import { t, useI18n, type PlainKey } from '@/i18n'
import { setConfig } from '@/lib/app'
import { driverDate, mem, num, pct, watts } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { primaryGpu, useReading, val } from '@/lib/telemetry'
import type { GpuLive, GpuSheet, Limit, SensorValue } from '@/types/ipc'

const VENDOR = { nvidia: 'NVIDIA', amd: 'AMD', intel: 'Intel', other: null }

export const LIMIT_TEXT: Record<Limit, { name: PlainKey; about: PlainKey }> = {
  thermal: { name: 'sensors.temperature', about: 'gpu.thermalAbout' },
  power: { name: 'gpu.powerLimit', about: 'gpu.powerAbout' },
  current: { name: 'sensors.current', about: 'gpu.currentAbout' },
  vrm: { name: 'limit.vrm', about: 'gpu.vrmAbout' },
  reliability: { name: 'gpu.maxVoltage', about: 'gpu.voltageAbout' },
  policy: { name: 'gpu.systemPolicy', about: 'gpu.policyAbout' },
}

function powerLimit(l: NonNullable<GpuSheet['limits']>): string {
  const extra = [l.defaultW !== null && l.defaultW !== l.currentW && t('gpu.defaultW', { w: num(l.defaultW) }), l.rangeW && t('gpu.rangeW', { from: num(l.rangeW[0]), to: num(l.rangeW[1]) })].filter(Boolean)
  return `${num(l.currentW)} W${extra.length ? ` (${extra.join(', ')})` : ''}`
}

export default function Gpu() {
  const { t } = useI18n()
  const q = useApi('gpu.list')
  useApi('gpu.look', undefined, { every: 10_000 })
  const primary = useReading((s) => primaryGpu(s)?.id)
  const [id, setId] = useState<string | null>(null)
  const list = q.data ?? []
  const sheet = list.find((g) => g.id === (id ?? primary)) ?? list[0]
  const live = useReading((s) => s.gpus.find((g) => g.id === sheet?.id))
  return (
    <Page
      title={t('nav.hw.gpu.title')}
      subtitle={t('gpu.subtitle')}
      action={
        list.length > 1 &&
        sheet && (
          <Segmented label={t('gpu.card')} options={list.map((g) => ({ value: g.id, label: short(g.name) }))} value={sheet.id} onChange={setId} />
        )
      }
    >
      <Resolve q={q} loading={t('gpu.loading')}>
        {() => (sheet ? <Content s={sheet} g={live} /> : <Empty title={t('gpu.none')}>{t('gpu.noneHint')}</Empty>)}
      </Resolve>
    </Page>
  )
}

const short = (n: string) => n.replace(/NVIDIA |GeForce |AMD |Intel\(R\) |Radeon |\(TM\)|Graphics| Laptop GPU/g, '').trim() || n

function Content({ s, g }: { s: GpuSheet; g: GpuLive | undefined }) {
  const { t } = useI18n()
  const chip: Row[] = [
    [t('gpu.architecture'), s.architecture],
    [s.vendor === 'nvidia' ? t('gpu.cuda') : t('gpu.units'), s.cores && num(s.cores)],
    [t('gpu.boardMaker'), s.boardMaker],
    [t('gpu.deviceId'), s.deviceId],
    [t('gpu.revision'), s.revision],
    [t('gpu.vbios'), s.vbios],
  ]
  const memory: Row[] = [
    [t('common.capacity'), s.vramBytes ? mem(s.vramBytes) : t('gpu.usesRam')],
    [t('common.type'), s.vramType],
    [t('gpu.busWidth'), s.busWidth && t('gpu.bits', { n: s.busWidth })],
    [t('gpu.bandwidth'), s.bandwidthGbs && `${num(s.bandwidthGbs, 1)} GB/s`],
    [t('gpu.sharedMemory'), mem(s.sharedBytes)],
  ]
  const c = s.clocks
  const clocks: Row[] = [
    [t('gpu.base'), c.baseMhz && `${num(c.baseMhz)} MHz`],
    [t('gpu.boost'), c.boostMhz && `${num(c.boostMhz)} MHz`],
    [t('gpu.maxAllowed'), c.maxCoreMhz && `${num(c.maxCoreMhz)} MHz`],
    [t('gpu.memory'), c.memMhz && `${num(c.memMhz)} MHz`],
  ]
  const driver: Row[] = [
    [t('common.version'), s.driverPublic ?? s.driverVersion],
    [t('gpu.windowsVersion'), s.driverPublic ? s.driverVersion : undefined],
    [t('common.date'), s.driverDateMs && driverDate(s.driverDateMs)],
    [<Term key="w" k="DWM/WDDM">WDDM</Term>, s.wddm],
    ['DirectX', s.featureLevel === '12_2' ? '12 Ultimate (12_2)' : s.featureLevel],
  ]
  const board: Row[] = [
    [<Term key="p" k="PCIe" />, s.link && t('gpu.link', { gen: s.link.gen, width: s.link.width, maxGen: s.link.maxGen, maxWidth: s.link.maxWidth })],
    [<Term key="r" k="Resizable BAR" />, s.rebar === null ? null : s.rebar ? t('common.on') : t('common.offState')],
    [<Term key="h" k="HAGS" />, s.hags === null ? null : s.hags ? t('common.on') : t('common.offState')],
    [t('gpu.powerLimit'), s.limits && powerLimit(s.limits)],
    [t('gpu.slowdownTemp'), s.tempSlowdown && `${num(s.tempSlowdown)} °C`],
    [t('gpu.shutdownTemp'), s.tempShutdown && `${num(s.tempShutdown)} °C`],
  ]
  return (
    <div className="grid gap-5 lg:grid-cols-[1fr_340px]">
      <Column>
        <section className="card-surface flex items-center gap-4 p-5">
          <div className="min-w-0 flex-1">
            <h2 className="text-[19px] leading-6 font-semibold text-balance">{s.name}</h2>
            <div className="text-mute">{[VENDOR[s.vendor] ?? t('gpu.otherVendor'), s.architecture, s.vramBytes > 0 && `${mem(s.vramBytes)} ${s.vramType ?? ''}`].filter(Boolean).join(' · ')}</div>
          </div>
          <Badge>{s.integrated ? t('gpu.integrated') : t('gpu.dedicated')}</Badge>
        </section>
        <div className="grid gap-5 xl:grid-cols-2">
          <Card title={t('gpu.chip')}>
            <KV rows={chip} />
          </Card>
          <Card title={t('gpu.memory')}>
            <KV rows={memory} />
          </Card>
          <Card title={t('gpu.factoryClocks')}>
            <KV rows={clocks} />
          </Card>
          <Card title="Driver">
            <KV rows={driver.filter((r) => r[1] !== undefined)} />
          </Card>
        </div>
        <Card title={t('gpu.busAndLimits')}>
          <KV rows={board} />
        </Card>
      </Column>
      <Live g={g} s={s} />
    </div>
  )
}

function Row2({ name, v, format, meter }: { name: ReactNode; v: SensorValue | undefined; format: (v: number) => string; meter?: ReactNode }) {
  return (
    <div className="border-b border-line-soft py-2.5 last:border-0">
      <div className="flex items-baseline justify-between gap-4">
        <span className="text-mute">{name}</span>
        <SensorText value={v} format={format} className="font-medium" />
      </div>
      {meter && <div className="mt-2">{meter}</div>}
    </div>
  )
}

function Live({ g, s }: { g: GpuLive | undefined; s: GpuSheet }) {
  const { t } = useI18n()
  if (g?.asleep) {
    return (
      <Card title={t('gpu.live')}>
        <Empty title={t('panel.asleep')} action={<Button size="sm" onClick={() => void setConfig({ wakeDgpu: true })}>{t('gpu.wake')}</Button>}>
          {t('gpu.asleepHint')}
        </Empty>
      </Card>
    )
  }
  const used = val(g?.vramUsed)
  const total = val(g?.vramTotal) ?? s.vramBytes
  const deg = (v: number) => `${num(v)} °C`
  const mhz = (v: number) => `${num(v)} MHz`
  const thin = 'h-1.5'
  return (
    // The card is as tall as the sheet beside it, and the readings follow the scrolling.
    <Card title={t('gpu.live')}>
      <div className="lg:sticky lg:top-5">
        <Row2 name={t('sensors.temperature')} v={g?.temp} format={deg} />
        <Row2 name={<Term k="Hotspot" />} v={g?.hotspot} format={deg} />
        <Row2 name={t('gpu.memory')} v={g?.memTemp} format={deg} />
        <Row2 name={t('gpu.coreLoad')} v={g?.load} format={(v) => pct(v)} meter={<Meter className={thin} value={val(g?.load)} label={t('gpu.coreLoad')} />} />
        <Row2
          name={<Term k="VRAM">{t('gpu.vramUsed')}</Term>}
          v={g?.vramUsed}
          format={(v) => (total ? `${num(v / 1024 ** 3, 1)} / ${num(total / 1024 ** 3, 1)} GB` : mem(v))}
          meter={total > 0 && <Meter className={thin} value={used === null ? null : (used / total) * 100} tone={toneFor(used === null ? null : (used / total) * 100, 95, 99)} label={t('gpu.vramUsed')} />}
        />
        <Row2 name={t('gpu.coreClock')} v={g?.coreMhz} format={mhz} />
        <Row2 name={t('gpu.memClock')} v={g?.memMhz} format={mhz} />
        <Row2
          name={t('sensors.power')}
          v={g?.powerW}
          format={(v) => {
            const l = val(g?.powerLimitW)
            return l ? t('gpu.wattsOf', { w: watts(v), max: num(l) }) : watts(v)
          }}
        />
        <Row2 name={t('common.voltage')} v={g?.voltage} format={(v) => `${num(v, 3)} V`} />
        <Row2 name={t('sensors.fan')} v={g?.fanPct.state === 'available' ? g.fanPct : g?.fanRpm} format={(v) => (g?.fanPct.state === 'available' ? pct(v) : `${num(v)} RPM`)} />
        <Row2 name={t('gpu.video')} v={g?.videoLoad} format={(v) => pct(v)} />
        <div className="pt-3">
          <div className="mb-1.5 text-mute">{t('gpu.limitReason')}</div>
          {!g?.limitsKnown ? (
            <span className="text-[13px] text-mute">{t('gpu.noReason')}</span>
          ) : g.limits.length === 0 ? (
            <span>{g.idle ? t('gpu.idleNone') : t('limit.none')}</span>
          ) : (
            <div className="flex flex-wrap gap-x-1.5 gap-y-2.5">
              {g.limits.map((l) => (
                <Badge key={l} tone={l === 'thermal' || l === 'vrm' || l === 'current' ? 'warn' : 'neutral'} tip={t(LIMIT_TEXT[l].about)}>
                  {t(LIMIT_TEXT[l].name)}
                </Badge>
              ))}
            </div>
          )}
        </div>
        {s.integrated && <Note>{t('gpu.integratedNote')}</Note>}
      </div>
    </Card>
  )
}
