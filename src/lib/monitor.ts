import { t } from '@/i18n'
import type { Monitor } from '@/types/ipc'
import { hertz } from './format'

type Rate = Pick<Monitor, 'current' | 'maxHz' | 'dynamicHz'>

/** Highest rate in use. With the dynamic rate of Windows 11, `current` holds the lower of the two. */
export const topHz = (m: Rate) => Math.max(m.current.hz, m.dynamicHz ?? 0)

/** A difference of 1 Hz is only 59.94 written as 59. */
export const canGoFaster = (m: Rate) => topHz(m) + 1 < m.maxHz

export const refreshRate = (m: Rate) =>
  topHz(m) > m.current.hz ? t('monitor.dynamic', { low: m.current.hz, high: topHz(m) }) : hertz(m.current.hz)
