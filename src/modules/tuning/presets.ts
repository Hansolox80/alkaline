import { type PlainKey } from '@/i18n'
import type { GpuPreset } from '@/types/ipc'

/** Quick levels of the graphics card limit. The values come from the backend, as fractions of the factory power draw. */
export const PRESETS: Record<GpuPreset, { label: PlainKey; tip: PlainKey }> = {
  silent: { label: 'tuning.silent', tip: 'tuning.silentTip' },
  balanced: { label: 'tuning.balanced', tip: 'tuning.balancedTip' },
  standard: { label: 'tuning.standard', tip: 'tuning.standardTip' },
  max: { label: 'tuning.max', tip: 'tuning.maxTip' },
}
