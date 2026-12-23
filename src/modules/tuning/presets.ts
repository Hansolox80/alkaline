import type { GpuPreset } from '@/types/ipc'

/** Níveis rápidos do limite da placa de vídeo. Os valores vêm do backend, em frações do consumo de fábrica. */
export const PRESETS: Record<GpuPreset, { label: string; tip: string }> = {
  silent: { label: 'Silencioso', tip: 'Cerca de 70% do consumo padrão. Menos calor e ruído, com alguma perda de FPS.' },
  balanced: { label: 'Equilibrado', tip: 'Cerca de 85% do consumo padrão. A perda de FPS costuma ser pequena.' },
  standard: { label: 'Padrão', tip: 'O limite de fábrica da placa.' },
  max: { label: 'Máximo', tip: 'O maior limite que o fabricante permite. Aumenta o calor e o consumo.' },
}
