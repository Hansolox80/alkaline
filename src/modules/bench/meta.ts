import { Atom, Boxes, Bot, HardDrive, Image, MemoryStick, type LucideIcon } from 'lucide-react'
import { num } from '@/lib/format'
import type { BenchEntry, BenchId, Metric } from '@/types/ipc'

interface Meta {
  title: string
  about: string
  icon: LucideIcon
  /** Métricas mostradas no histórico. A primeira que existir é a principal. */
  columns: string[]
}

export const BENCHES: Record<BenchId, Meta> = {
  render: {
    title: 'Render CPU',
    about: 'Desenha uma cena com reflexos e vidro calculando cada raio de luz. Mede a força bruta do processador.',
    icon: Image,
    columns: ['multi', 'single'],
  },
  scene: {
    title: 'Cena 3D',
    about: 'Desenha uma máquina em movimento, com luz, sombra e reflexo, sem limite de FPS. Mede a placa de vídeo.',
    icon: Boxes,
    columns: ['fps', 'low1', 'score'],
  },
  physics: {
    title: 'Física CPU',
    about: 'Simula partículas que colidem entre si, como areia. Exige processador e memória ao mesmo tempo.',
    icon: Atom,
    columns: ['score', 'steps'],
  },
  memory: {
    title: 'Memória',
    about: 'Mede quanto a CPU espera pela memória e carrega 1 GB de dados de jogo do disco escolhido.',
    icon: MemoryStick,
    columns: ['ram', 'read', 'load'],
  },
  disk: {
    title: 'Disco',
    about: 'Lê e grava sem passar pelo cache do Windows. O arquivo de teste é apagado no fim.',
    icon: HardDrive,
    columns: ['seq8.read', 'seq8.write', 'rnd1.read', 'rnd1.write'],
  },
  ai: {
    title: 'IA local',
    about: 'Mede a velocidade da RAM e da memória de vídeo e estima quais modelos de linguagem rodam bem aqui.',
    icon: Bot,
    columns: ['vram', 'ram'],
  },
}

export const BENCH_IDS = Object.keys(BENCHES) as BenchId[]

/** Nomes curtos para cabeçalhos de tabela. */
export const SHORT: Record<string, string> = {
  multi: 'Multi-core',
  single: 'Single-core',
  score: 'Pontuação',
  fps: 'FPS médio',
  low1: '1% low',
  steps: 'Passos',
  ram: 'RAM',
  read: 'Leitura',
  load: 'Carregamento',
  vram: 'VRAM',
  'seq8.read': 'Leitura seq.',
  'seq8.write': 'Gravação seq.',
  'rnd1.read': 'Leitura 4 KB',
  'rnd1.write': 'Gravação 4 KB',
}

const DIGITS: Record<string, number> = { pts: 0, FPS: 1, ns: 1, 'GB/s': 1, 'MB/s': 0, s: 2, 'µs': 0, GB: 1 }

/** Número e unidade separados, para dar pesos diferentes na tela. */
export function parts(m: Pick<Metric, 'value' | 'unit'>): [value: string, unit: string] {
  if (m.unit === '×') return [`${num(m.value, 1)}×`, '']
  if (m.unit === '/s') return [num(m.value, m.value < 100 ? 1 : 0), '/s']
  const small = m.unit === 'MB/s' && m.value < 100
  return [num(m.value, small ? 1 : (DIGITS[m.unit] ?? 1)), m.unit]
}

export const metricText = (m: Pick<Metric, 'value' | 'unit'>) => parts(m).filter(Boolean).join(' ')

export const metric = (list: readonly Metric[], id: string): Metric | undefined => list.find((m) => m.id === id)

/** Medida que resume o resultado. */
export function headline(e: BenchEntry): Metric | undefined {
  for (const id of BENCHES[e.id].columns) {
    const m = metric(e.metrics, id)
    if (m) return m
  }
  return undefined
}
