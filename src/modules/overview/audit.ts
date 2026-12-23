import { api, errorText } from '@/lib/ipc'
import { openExternal } from '@/lib/app'
import { elevate, go } from '@/lib/nav'
import { createStore } from '@/lib/store'
import { toast } from '@/lib/toast'
import { ask } from '@/components/ui'
import type { Audit, Finding, Severity } from '@/types/ipc'

/** Resultado compartilhado entre o painel, o assistente e o relatório. */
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

/** Executa a ação sugerida: corrige com reversão, abre a tela certa ou as configurações do Windows. */
export async function runAction(f: Pick<Finding, 'action'>, elevated: boolean): Promise<void> {
  const a = f.action
  if (!a) return
  if (a.kind === 'tab') return go(a.target)
  if (a.kind === 'uri') return openExternal(a.target)
  if (a.needsAdmin && !elevated) return elevate()
  try {
    const r = await api('overview.fix', { target: a.target })
    toast.ok(r.needsReboot ? 'Alteração feita. Reinicie o PC para concluir.' : 'Alteração feita. Você pode desfazer em Restaurar.')
    await runAudit(true)
  } catch (e) {
    toast.error(errorText(e))
  }
}

const isDisplay = (f: Pick<Finding, 'action'>) => f.action?.target.startsWith('display:')

/** Mudar a frequência da tela pode deixá-la preta: confirma, aplica e volta sozinho se ninguém responder. */
export async function applyWithGuard(f: Pick<Finding, 'action'>, elevated: boolean): Promise<void> {
  if (!isDisplay(f)) return runAction(f, elevated)
  const ok = await ask({
    title: `${f.action!.label}?`,
    body: 'A tela pode piscar por alguns segundos. Se a imagem não voltar, aguarde: sem a sua confirmação, a frequência anterior é restaurada em 15 segundos.',
    confirm: 'Aplicar',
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
      title: 'Manter esta frequência?',
      body: 'Se você não responder em 15 segundos, a frequência anterior volta.',
      confirm: 'Manter',
      cancel: 'Voltar',
    }),
    new Promise<boolean>((r) => setTimeout(() => r(false), 15_000)),
  ])
  if (keep) {
    toast.ok('Frequência alterada. Você pode desfazer em Restaurar.')
  } else {
    ask.dismiss()
    const made = (await api('app.changes')).find((c) => c.id > before && c.status === 'applied')
    if (made) await api('app.revert', { id: made.id }).catch((e) => toast.error(errorText(e)))
    toast.info('Frequência anterior restaurada.')
  }
  await runAudit(true)
}

const order: Record<Severity, number> = { critical: 0, warn: 1, info: 2, unknown: 3, ok: 4 }
export const bySeverity = (l: Finding[]) => [...l].sort((a, b) => order[a.severity] - order[b.severity])
export const isIssue = (f: Finding) => f.severity === 'critical' || f.severity === 'warn' || f.severity === 'info'

export const scoreLabel = (n: number) => (n >= 90 ? 'Ótimo' : n >= 75 ? 'Bom' : n >= 50 ? 'Pede atenção' : 'Crítico')
