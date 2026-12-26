import { t } from '@/i18n'
import { dateTime, diskSize, driverDate, duration, hertz, isoDate, mem, num, temp, watts } from '@/lib/format'
import { refreshRate } from '@/lib/monitor'
import { degrees, tempUnit } from '@/lib/units'
import { HEALTH } from '@/modules/disks/Disks'
import { busLabel, fullName, join } from '@/modules/system/System'
import type { Report, Section, SensorValue } from '@/types/ipc'
import { aiBlocks } from './ai'

export const ok = <T extends object>(s: Section<T>): T | null => ('error' in s ? null : s)

/** The same vocabulary as the interface: never a number in place of a missing reading. */
export function sv(v: SensorValue, f: (n: number) => string): string {
  switch (v.state) {
    case 'available':
      return f(v.value)
    case 'requires_admin':
      return t('sensor.requiresAdminShort')
    case 'unsupported':
      return t('system.hdrNone')
    case 'unavailable':
      return v.value
  }
}

export type Rows = [string, string | null | undefined][]
export interface Block {
  title: string
  rows?: Rows
  table?: { head: string[]; body: (string | null)[][] }
  error?: string
}

const pcie = (l: { gen: number; width: number } | null) => (l ? `PCIe ${l.gen}.0 x${l.width}` : null)

/** Contents of the report, whatever the output format. */
export function blocks(r: Report): Block[] {
  const out: Block[] = []
  const fail = (title: string, s: object) => {
    if ('error' in s) out.push({ title, error: String(s.error) })
  }
  fail(t('nav.hw.system.title'), r.system)
  const s = ok(r.system)
  if (s) {
    const chip = s.cpu.topology
    out.push({
      title: t('nav.hw.system.title'),
      rows: [
        ['Windows', t('export.osLine', { name: join(s.os.name, s.os.version) ?? '', build: s.os.build })],
        [t('system.pcName'), s.os.hostname],
        [t('system.uptime'), duration(s.os.uptimeMs)],
        [t('export.board'), fullName(s.smbios.boardMaker, s.smbios.boardProduct)],
        ['BIOS', [s.smbios.biosVersion, s.smbios.biosDate && t('export.driverFrom', { date: isoDate(s.smbios.biosDate) })].filter(Boolean).join(' ')],
        [t('system.cpu'), s.cpu.name],
        [t('system.cores'), `${chip.cores} / ${chip.threads}`],
        [t('gpu.memory'), [mem(s.memory.installed || s.memory.total, 0), s.memory.kind, s.memory.configured && `${num(s.memory.configured)} MT/s`].filter(Boolean).join(' ')],
      ],
    })
    if (s.smbios.memory.some((m) => m.size)) {
      out.push({
        title: t('export.modules'),
        table: {
          head: ['Slot', t('common.capacity'), t('common.type'), t('common.current'), t('export.module'), t('common.maker'), 'Part number'],
          body: s.smbios.memory
            .filter((m) => m.size)
            .map((m) => [m.slot, mem(m.size!, 0), m.kind, m.configured ? `${num(m.configured)} MT/s` : null, m.speed ? `${num(m.speed)} MT/s` : null, m.manufacturer, m.part]),
        },
      })
    }
    out.push({
      title: t('system.monitors'),
      table: {
        head: ['Monitor', t('system.resolution'), t('system.refresh'), t('export.maxRate'), t('system.connectedTo')],
        body: s.monitors.map((m) => [m.name, `${m.current.width}×${m.current.height}`, refreshRate(m), hertz(m.maxHz), m.adapter]),
      },
    })
  }
  fail(t('system.gpus'), r.gpus)
  for (const g of ok(r.gpus) ?? []) {
    out.push({
      title: g.name,
      rows: [
        [t('gpu.architecture'), g.architecture],
        ['VRAM', g.vramBytes ? [mem(g.vramBytes), g.vramType, g.busWidth && t('gpu.bits', { n: g.busWidth })].filter(Boolean).join(' ') : t('export.shared')],
        ['Driver', [g.driverPublic ?? g.driverVersion, g.driverDateMs && t('export.driverFrom', { date: driverDate(g.driverDateMs) })].filter(Boolean).join(' ')],
        ['VBIOS', g.vbios],
        [t('gpu.bus'), pcie(g.link)],
        ['Resizable BAR', g.rebar === null ? null : g.rebar ? t('common.on') : t('common.offState')],
      ],
    })
  }
  fail(t('nav.hw.disks.title'), r.disks)
  const d = ok(r.disks)
  if (d?.disks.length) {
    out.push({
      title: t('nav.hw.disks.title'),
      table: {
        head: [t('common.model'), 'Interface', t('common.capacity'), t('common.state'), t('export.life'), t('sensors.temperature'), t('export.written'), t('export.serial')],
        body: d.disks.map(({ disk, smart }) => [
          disk.model,
          busLabel(disk),
          diskSize(disk.size),
          t(HEALTH[smart.status].label),
          sv(smart.lifePct, (v) => `${num(v)}%`),
          sv(smart.temp, temp),
          sv(smart.written, (v) => `${num(v / 1e12, 1)} TB`),
          disk.serial,
        ]),
      },
    })
    out.push({
      title: 'Volumes',
      table: { head: ['Volume', t('export.fs'), t('export.free'), 'Total'], body: d.volumes.filter((v) => v.total).map((v) => [v.letter, v.fs, mem(v.free, 0), mem(v.total, 0)]) },
    })
  }
  const e = ok(r.energy)
  if (e) {
    out.push({
      title: t('nav.hw.energy.title'),
      rows: [
        [t(e.power.source === 'battery' ? 'export.drawNow' : 'export.drawWall'), sv(e.power.drawW, watts)],
        ...e.batteries.flatMap((b): Rows => [
          [t('export.batteryName', { name: b.name }), t('export.batteryOf', { now: sv(b.fullMwh, (v) => `${num(v / 1000, 1)} Wh`), full: sv(b.designMwh, (v) => `${num(v / 1000, 1)} Wh`) })],
          [t('energy.wear'), sv(b.wearPct, (v) => `${num(v, 1)}%`)],
        ]),
      ],
    })
  }
  const b = ok(r.buses)
  if (b?.pcie.length) {
    out.push({
      title: t('export.pcie'),
      table: { head: [t('common.device'), t('common.current'), t('common.maximum')], body: b.pcie.map((p) => [p.name, `${p.link.gen}.0 x${p.link.width}`, `${p.link.maxGen}.0 x${p.link.maxWidth}`]) },
    })
  }
  out.push(...aiBlocks(t, r.ai))
  const sensors = ok(r.sensors)
  if (sensors?.length) {
    const f = (x: { kind: string; unit: string }, v: number | null) =>
      v === null ? '—' : x.kind === 'temperature' ? `${num(degrees(v), 1, 0)} ${tempUnit()}` : `${num(v, x.kind === 'voltage' ? 3 : 1, 0)} ${x.unit}`
    out.push({
      title: t('nav.hw.sensors.title'),
      table: { head: [t('export.component'), 'Sensor', t('common.current'), t('sensors.min'), t('sensors.max')], body: sensors.map((x) => [x.hw, x.name, sv(x.value, (v) => f(x, v)), f(x, x.min), f(x, x.max)]) },
    })
  }
  return out
}

export const madeAt = (r: Report) => dateTime(r.generatedMs)
