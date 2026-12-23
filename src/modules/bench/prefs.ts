import { persisted } from '@/lib/store'
import type { BenchId, BenchJob, BenchQuality, BenchSetup } from '@/types/ipc'

/** Options chosen on the benchmark screen. Snapshots use the same ones, so that the results can be compared. */
export const prefs = persisted('bench', {
  tab: 'render' as BenchId,
  mode: 'both' as 'multi' | 'single' | 'both',
  seconds: 15,
  height: 1080,
  quality: 'high' as BenchQuality,
  sceneSeconds: 30,
  grains: 500_000,
  drive: '',
  sizeMb: 1024,
})
export type Prefs = ReturnType<typeof prefs.get>
export const setPrefs = (p: Partial<Prefs>) => prefs.set((s) => ({ ...s, ...p }))

const WIDTHS: Record<number, number> = { 720: 1280, 1080: 1920, 1440: 2560, 2160: 3840 }

export function jobOf(id: BenchId, p: Prefs, drive: string): BenchJob {
  switch (id) {
    case 'render':
      return { id: 'render', mode: p.mode, seconds: p.seconds }
    case 'scene':
      return { id: 'scene', width: WIDTHS[p.height]!, height: p.height, quality: p.quality, seconds: p.sceneSeconds }
    case 'physics':
      return { id: 'physics', grains: p.grains }
    case 'memory':
      return { id: 'memory', drive }
    case 'disk':
      return { id: 'disk', drive, sizeMb: p.sizeMb }
    case 'ai':
      return { id: 'ai' }
  }
}

/** The chosen drive, if it still exists; otherwise the Windows one. */
export function systemDrive(setup: BenchSetup | undefined, chosen: string): string {
  const list = setup?.drives ?? []
  return (list.find((d) => d.letter === chosen) ?? list.find((d) => d.system) ?? list[0])?.letter ?? ''
}

/** Approximate duration in seconds, including the preparation. */
export function estimate(job: BenchJob): number {
  switch (job.id) {
    case 'render':
      return job.seconds * (job.mode === 'both' ? 2 : 1) + 2
    case 'scene':
      return job.seconds + 10
    case 'physics':
      return 30
    case 'memory':
      return 30
    case 'disk':
      return job.sizeMb / 25 + 10
    case 'ai':
      return 8
  }
}
