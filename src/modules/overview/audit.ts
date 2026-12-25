import { api, errorText } from '@/lib/ipc'
import { openExternal } from '@/lib/app'
import { elevate, go } from '@/lib/nav'
import { createStore } from '@/lib/store'
import { toast } from '@/lib/toast'
import { ask } from '@/components/ui'
import { t } from '@/i18n'
import type { Audit, Finding, Severity } from '@/types/ipc'

/** Result shared by the dashboard, the assistant and the report. */
export const auditStore = createStore<{ data: Audit | null; busy: boolean; error: unknown }>({ data: null, busy: false, error: null })

export async function runAudit(force = false): Promise<void> {
  if (auditStore.get().busy) return
  auditStore.set((s) => ({ ...s, busy: true }))
  try {
    const data = await api('overview.audit', { force })
    auditStore.set({ data, busy: false, error: null })
  } catch (error) {
    auditStore.set((s) => ({ ...s, busy: false, error }))
  }
}

/** Runs the suggested action: fixes it reversibly, or opens the right screen or the Windows settings. */
export async function runAction(f: Pick<Finding, 'action'>, elevated: boolean): Promise<void> {
  const a = f.action
  if (!a) return
  if (a.kind === 'tab') return go(a.target)
  if (a.kind === 'uri') return openExternal(a.target)
  if (a.needsAdmin && !elevated) return elevate()
  try {
    const r = await api('overview.fix', { target: a.target })
    toast.ok(r.needsReboot ? t('audit.doneReboot') : t('audit.done'))
    await runAudit(true)
  } catch (e) {
    toast.error(errorText(e))
  }
}

const isDisplay = (f: Pick<Finding, 'action'>) => f.action?.target.startsWith('display:')

/** Changing the refresh rate can leave the screen black: asks, applies and goes back by itself if nobody answers. */
export async function applyWithGuard(f: Pick<Finding, 'action'>, elevated: boolean): Promise<void> {
  if (!isDisplay(f)) return runAction(f, elevated)
  const ok = await ask({
    title: `${f.action!.label}?`,
    body: t('audit.hzBody'),
    confirm: t('common.apply'),
  })
  if (!ok) return
  let before = 0
  try {
    before = Math.max(0, ...(await api('app.changes')).map((c) => c.id))
    await api('overview.fix', { target: f.action!.target })
  } catch (e) {
    toast.error(errorText(e))
    return
  }
  const keep = await Promise.race([
    ask({
      title: t('audit.hzKeep'),
      body: t('audit.hzKeepBody'),
      confirm: t('audit.keep'),
      cancel: t('common.goBack'),
    }),
    new Promise<boolean>((r) => setTimeout(() => r(false), 15_000)),
  ])
  if (keep) {
    toast.ok(t('audit.hzDone'))
  } else {
    ask.dismiss()
    const made = (await api('app.changes')).find((c) => c.id > before && c.status === 'applied')
    if (made) await api('app.revert', { id: made.id }).catch((e) => toast.error(errorText(e)))
    toast.info(t('audit.hzRestored'))
  }
  await runAudit(true)
}

const order: Record<Severity, number> = { critical: 0, warn: 1, info: 2, unknown: 3, ok: 4 }
export const bySeverity = (l: Finding[]) => [...l].sort((a, b) => order[a.severity] - order[b.severity])
export const isIssue = (f: Finding) => f.severity === 'critical' || f.severity === 'warn' || f.severity === 'info'
/** Without enough data to judge. It doesn't count in the score. */
export const isUnknown = (f: Finding) => f.severity === 'unknown'

export const scoreLabel = (n: number) => (n >= 90 ? t('audit.great') : n >= 75 ? t('audit.good') : n >= 50 ? t('audit.attention') : t('state.critical'))
