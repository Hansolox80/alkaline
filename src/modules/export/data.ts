import { HEALTH } from '@/modules/disks/Disks'
import { busLabel } from '@/modules/system/System'
import { dateTime, diskSize, driverDate, duration, hertz, isoDate, mem, num, watts } from '@/lib/format'
import type { Report, Section, SensorValue } from '@/types/ipc'

export const ok = <T extends object>(s: Section<T>): T | null => ('error' in s ? null : s)

/** Mesmo vocabulário da interface: nunca um número no lugar de uma leitura ausente. */
export function sv(v: SensorValue, f: (n: number) => string): string {
  switch (v.state) {
    case 'available':
      return f(v.value)
    case 'requires_admin':
      return 'Requer Admin'
    case 'unsupported':
      return 'Não suportado'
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

/** Conteúdo do relatório, independente do formato de saída. */
export function blocks(r: Report): Block[] {
  const out: Block[] = []
  const fail = (title: string, s: object) => {
    if ('error' in s) out.push({ title, error: String(s.error) })
  }
  fail('Sistema', r.system)
  const s = ok(r.system)
  if (s) {
    const t = s.cpu.topology
    out.push({
      title: 'Sistema',
      rows: [
        ['Windows', `${s.os.name} ${s.os.version ?? ''} (compilação ${s.os.build})`],
        ['Nome do PC', s.os.hostname],
        ['Ligado há', duration(s.os.uptimeMs)],
        ['Placa-mãe', [s.smbios.boardMaker, s.smbios.boardProduct].filter(Boolean).join(' ')],
        ['BIOS', [s.smbios.biosVersion, s.smbios.biosDate && isoDate(s.smbios.biosDate)].filter(Boolean).join(' de ')],
        ['Processador', s.cpu.name],
        ['Núcleos / threads', `${t.cores} / ${t.threads}`],
        ['Memória', [mem(s.memory.installed || s.memory.total, 0), s.memory.kind, s.memory.configured && `${num(s.memory.configured)} MT/s`].filter(Boolean).join(' ')],
      ],
    })
    if (s.smbios.memory.some((m) => m.size)) {
      out.push({
        title: 'Módulos de memória',
        table: {
          head: ['Slot', 'Capacidade', 'Tipo', 'Atual', 'Módulo', 'Fabricante', 'Part number'],
          body: s.smbios.memory
            .filter((m) => m.size)
            .map((m) => [m.slot, mem(m.size!, 0), m.kind, m.configured ? `${num(m.configured)} MT/s` : null, m.speed ? `${num(m.speed)} MT/s` : null, m.manufacturer, m.part]),
        },
      })
    }
    out.push({
      title: 'Monitores',
      table: {
        head: ['Monitor', 'Resolução', 'Frequência', 'Máxima', 'Ligado em'],
        body: s.monitors.map((m) => [m.name, `${m.current.width}×${m.current.height}`, hertz(m.current.hz), hertz(m.maxHz), m.adapter]),
      },
    })
  }
  fail('Placas de vídeo', r.gpus)
  for (const g of ok(r.gpus) ?? []) {
    out.push({
      title: g.name,
      rows: [
        ['Arquitetura', g.architecture],
        ['VRAM', g.vramBytes ? [mem(g.vramBytes), g.vramType, g.busWidth && `${g.busWidth} bits`].filter(Boolean).join(' ') : 'Compartilhada'],
        ['Driver', [g.driverPublic ?? g.driverVersion, g.driverDateMs && `de ${driverDate(g.driverDateMs)}`].filter(Boolean).join(' ')],
        ['VBIOS', g.vbios],
        ['Barramento', pcie(g.link)],
        ['Resizable BAR', g.rebar === null ? null : g.rebar ? 'Ativo' : 'Desativado'],
      ],
    })
  }
  fail('Discos', r.disks)
  const d = ok(r.disks)
  if (d?.disks.length) {
    out.push({
      title: 'Discos',
      table: {
        head: ['Modelo', 'Interface', 'Capacidade', 'Estado', 'Vida útil', 'Temperatura', 'Gravado', 'Série'],
        body: d.disks.map(({ disk, smart }) => [
          disk.model,
          busLabel(disk),
          diskSize(disk.size),
          HEALTH[smart.status].label,
          sv(smart.lifePct, (v) => `${num(v)}%`),
          sv(smart.temp, (v) => `${num(v)} °C`),
          sv(smart.written, (v) => `${num(v / 1e12, 1)} TB`),
          disk.serial,
        ]),
      },
    })
    out.push({
      title: 'Volumes',
      table: { head: ['Volume', 'Sistema de arquivos', 'Livre', 'Total'], body: d.volumes.filter((v) => v.total).map((v) => [v.letter, v.fs, mem(v.free, 0), mem(v.total, 0)]) },
    })
  }
  const e = ok(r.energy)
  if (e) {
    out.push({
      title: 'Energia',
      rows: [
        ['Consumo no momento', sv(e.power.wallW, watts)],
        ...e.batteries.flatMap((b): Rows => [
          [`Bateria ${b.name}`, `${sv(b.fullMwh, (v) => `${num(v / 1000, 1)} Wh`)} de ${sv(b.designMwh, (v) => `${num(v / 1000, 1)} Wh`)}`],
          ['Desgaste', sv(b.wearPct, (v) => `${num(v, 1)}%`)],
        ]),
      ],
    })
  }
  const b = ok(r.buses)
  if (b?.pcie.length) {
    out.push({
      title: 'Dispositivos PCIe',
      table: { head: ['Dispositivo', 'Atual', 'Máximo'], body: b.pcie.map((p) => [p.name, `${p.link.gen}.0 x${p.link.width}`, `${p.link.maxGen}.0 x${p.link.maxWidth}`]) },
    })
  }
  const sensors = ok(r.sensors)
  if (sensors?.length) {
    const f = (x: { kind: string; unit: string }, v: number | null) => (v === null ? '—' : `${num(v, x.kind === 'voltage' ? 3 : 1, 0)} ${x.unit}`)
    out.push({
      title: 'Sensores',
      table: { head: ['Componente', 'Sensor', 'Atual', 'Mín.', 'Máx.'], body: sensors.map((x) => [x.hw, x.name, sv(x.value, (v) => f(x, v)), f(x, x.min), f(x, x.max)]) },
    })
  }
  return out
}

export const madeAt = (r: Report) => dateTime(r.generatedMs)
