import { t } from '@/i18n'
import { mem, num } from '@/lib/format'
import { refreshRate } from '@/lib/monitor'
import { TONES, type PosterContent } from '@/lib/poster'
import { scoreLabel } from '@/modules/overview/audit'
import { busLabel, fullName } from '@/modules/system/System'
import type { Report } from '@/types/ipc'
import { brandOf } from './brand'
import { madeAt, ok } from './data'

/** Summary of the PC, to share on forums and social media. */
export function cardOf(r: Report): PosterContent {
  const audit = ok(r.audit)
  const s = ok(r.system)
  const gpus = ok(r.gpus) ?? []
  const gpu = gpus.find((g) => !g.integrated) ?? gpus[0]
  const disks = ok(r.disks)?.disks ?? []
  const main = disks.find((d) => d.disk.system) ?? disks[0]
  const screen = s?.monitors.find((m) => m.primary) ?? s?.monitors[0]
  const chip = s?.cpu.topology
  const none = t('common.notReported')
  const cells: PosterContent['cells'] = [
    [t('system.cpu'), s?.cpu.name ?? none, chip ? t('export.cpuLine', { cores: chip.cores, threads: chip.threads, l3: mem(chip.l3) }) : ''],
    [t('nav.hw.gpu.title'), gpu?.name ?? none, gpu ? [gpu.vramBytes ? `${mem(gpu.vramBytes)} ${gpu.vramType ?? ''}` : t('export.sharedMemory'), gpu.driverPublic && `driver ${gpu.driverPublic}`].filter(Boolean).join(' · ') : ''],
    [
      t('gpu.memory'),
      s ? `${mem(s.memory.installed || s.memory.total, 0)} ${s.memory.kind ?? ''}`.trim() : none,
      s ? [s.memory.configured && `${num(s.memory.configured)} MT/s`, s.memory.channels === 1 ? t('system.single') : s.memory.channels === 2 ? t('system.dual') : null].filter(Boolean).join(' · ') : '',
    ],
    [t('export.board'), s ? (fullName(brandOf(s.smbios.boardMaker), s.smbios.boardProduct) ?? none) : none, s?.smbios.biosVersion ? `BIOS ${s.smbios.biosVersion}` : ''],
    [
      t('panel.storage'),
      main?.disk.model ?? none,
      main ? [busLabel(main.disk), main.smart.lifePct.state === 'available' && t('disks.lifeLabel', { p: num(main.smart.lifePct.value) }), disks.length > 1 && `+${disks.length - 1}`].filter(Boolean).join(' · ') : '',
    ],
    ['Monitor', screen ? t('export.screenLine', { w: screen.current.width, h: screen.current.height, hz: refreshRate(screen) }) : none, screen?.name ?? ''],
  ]

  return {
    brand: r.brand.display,
    ...(audit && !audit.partial && { score: { value: `${audit.score}`, label: t('export.health', { word: scoreLabel(audit.score) }), color: audit.score >= 75 ? TONES.ok : audit.score >= 50 ? TONES.warn : TONES.crit } }),
    cells,
    foot: `${s?.os.name ?? 'Windows'} · ${madeAt(r)}`,
    ...(r.anonymized && { footRight: t('export.masked') }),
  }
}
