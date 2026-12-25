import { Atom, Boxes, Bot, HardDrive, Image, MemoryStick, type LucideIcon } from 'lucide-react'
import { t, type PlainKey } from '@/i18n'
import type { BenchEntry, BenchId, Metric } from '@/types/ipc'

interface Meta {
  title: PlainKey
  about: PlainKey
  icon: LucideIcon
  /** Metrics shown in the history. The first one that exists is the main one. */
  columns: string[]
}

export const BENCHES: Record<BenchId, Meta> = {
  render: {
    title: 'bench.render.title',
    about: 'bench.render.about',
    icon: Image,
    columns: ['multi', 'single'],
  },
  scene: {
    title: 'bench.scene.title',
    about: 'bench.scene.about',
    icon: Boxes,
    columns: ['fps', 'low1', 'score'],
  },
  physics: {
    title: 'bench.physics.title',
    about: 'bench.physics.about',
    icon: Atom,
    columns: ['score', 'steps'],
  },
  memory: {
    title: 'bench.memory.title',
    about: 'bench.memory.about',
    icon: MemoryStick,
    columns: ['ram', 'read', 'load'],
  },
  disk: {
    title: 'bench.disk.title',
    about: 'bench.disk.about',
    icon: HardDrive,
    columns: ['seq8.read', 'seq8.write', 'rnd1.read', 'rnd1.write'],
  },
  ai: {
    title: 'bench.ai.title',
    about: 'bench.ai.about',
    icon: Bot,
    columns: ['vram', 'ram', 'up', 'down'],
  },
}

export const BENCH_IDS = Object.keys(BENCHES) as BenchId[]

/** Short names for table headers. Names that are the same in every language need no message. */
const SAME: Record<string, string> = { multi: 'Multi-core', single: 'Single-core', low1: '1% low', ram: 'RAM', vram: 'VRAM' }
const SHORT: Record<string, PlainKey> = {
  score: 'bench.short.score',
  fps: 'estimate.average',
  steps: 'bench.short.steps',
  read: 'bench.short.read',
  load: 'bench.short.load',
  'seq8.read': 'bench.short.seqRead',
  'seq8.write': 'bench.short.seqWrite',
  'rnd1.read': 'bench.short.rndRead',
  'rnd1.write': 'bench.short.rndWrite',
  up: 'bench.short.toCard',
  down: 'bench.short.fromCard',
}
export const shortName = (id: string) => SAME[id] ?? (SHORT[id] ? t(SHORT[id]) : id)

export const metric = (list: readonly Metric[], id: string): Metric | undefined => list.find((m) => m.id === id)

/** The measurement that sums up the result. */
export function headline(e: BenchEntry): Metric | undefined {
  for (const id of BENCHES[e.id].columns) {
    const m = metric(e.metrics, id)
    if (m) return m
  }
  return undefined
}
