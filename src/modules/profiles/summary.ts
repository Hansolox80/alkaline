import { t } from '@/i18n'
import type { GameProfile, ProfilesStatus } from '@/types/ipc'
import { PRESETS } from '../tuning/presets'

const program = (path: string) => path.split('\\').pop()!.replace(/\.exe$/i, '')

/** What a profile changes while its game is open, in one line. */
export function summary(p: GameProfile, d: Pick<ProfilesStatus, 'plans' | 'curves' | 'lights'>): string {
  const plan = d.plans.find((x) => x.guid === p.power)
  const curve = d.curves.find((x) => x.id === p.fanCurve)
  const lights = d.lights.find((x) => x.id === p.rgb)
  const parts = [
    p.power && (plan ? t('profiles.sumPlan', { name: plan.name }) : t('profiles.sumPlanGone')),
    p.gpu && t('profiles.sumGpu', { level: t(PRESETS[p.gpu].label).toLowerCase() }),
    p.fanCurve !== null && (curve ? t('profiles.sumFans', { name: curve.name }) : t('profiles.sumFansGone')),
    p.rgb !== null && (lights ? t('profiles.sumLights', { name: lights.name }) : t('profiles.sumLightsGone')),
    p.overlay && t('profiles.sumOverlay'),
    p.close.length > 0 && t('profiles.sumClose', { list: p.close.map(program).join(', ') }),
  ]
  const text = parts.filter(Boolean).join(', ')
  return text ? text.charAt(0).toUpperCase() + text.slice(1) : t('profiles.sumNone')
}
