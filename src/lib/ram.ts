import { t, type PlainKey } from '@/i18n'
import type { SystemInfo } from '@/types/ipc'
import { mem } from './format'

type Source = Pick<SystemInfo, 'smbios' | 'memory'>

/** "2×8 GB DDR4 · 3200 MT/s", from what the BIOS says about each module. */
export function ramModel({ smbios, memory }: Source): string {
  const sizes = new Map<number, number>()
  for (const { size } of smbios.memory) if (size) sizes.set(size, (sizes.get(size) ?? 0) + 1)
  // The chips soldered to the motherboard show up as many small modules that nobody can count or replace.
  const loose = sizes.size > 0 && !memory.kind?.startsWith('LP')
  const kit = loose
    ? [...sizes]
        .sort(([a], [b]) => b - a)
        .map(([size, n]) => (n > 1 ? `${n}×${mem(size, 0)}` : mem(size, 0)))
        .join(' + ')
    : mem(memory.installed || memory.total, 0)
  return [[kit, memory.kind].filter(Boolean).join(' '), memory.configured && `${memory.configured} MT/s`].filter(Boolean).join(' · ')
}

export function ramChannels({ memory }: Source): string | null {
  const NAMES: Record<number, PlainKey> = { 1: 'panel.ramSingle', 2: 'panel.ramDual', 4: 'panel.ramQuad' }
  const n = memory.channels
  if (!n) return null
  const name = NAMES[n]
  return name ? t(name) : t('system.channels', { n })
}

/** `null` without slots to count: the BIOS doesn't describe them, or the memory is soldered. */
export function ramSlots({ smbios, memory }: Source): string | null {
  const total = smbios.memory.length
  if (!total || memory.kind?.startsWith('LP')) return null
  return t('panel.ramSlots', { used: smbios.memory.filter((d) => d.size).length, total })
}

/**
 * "CL22" when the timings recorded in the modules are the ones in use, which is only true at the standard speed. Otherwise,
 * how the memory runs compared with what the kit advertises.
 */
export function ramStatus({ memory }: Source): { text: string; tip: string; warn: boolean } | null {
  const all = memory.timings.map((x) => /^(\d+)-\d+-\d+-\d+ @ (\d+) MT\/s/.exec(x.text))
  const cl = all[0]?.[1]
  if (cl && all.every((m) => m && Math.abs(Number(m[2]) - (memory.configured ?? 0)) <= Number(m[2]) * 0.02 && m[1] === cl)) {
    return { text: `CL${cl}`, tip: t('panel.ramTimings', { timings: memory.timings[0]!.text }), warn: false }
  }
  switch (memory.mode) {
    case 'base':
      return { text: t('panel.ramBase'), tip: t('panel.ramBaseTip'), warn: true }
    case 'rated':
      return { text: t('panel.ramRated'), tip: t('panel.ramRatedTip'), warn: false }
    case 'profile':
      return { text: t('panel.ramProfile'), tip: t('panel.ramProfileTip'), warn: false }
    default:
      return null
  }
}

/** The name that a program gives itself, or the one of its file. */
export const programName = (p: { name: string; title: string | null }): string => p.title ?? p.name.replace(/\.exe$/i, '')
