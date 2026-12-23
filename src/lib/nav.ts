import { api, errorCode, errorText } from './ipc'
import { createStore, useStore } from './store'
import { toast } from './toast'

/** Aba ativa, no formato "pilar.aba". */
export const tabStore = createStore<string>(window.__ALKALINE__?.tab ?? 'overview.panel')
/** Informação passada de uma tela a outra (ex.: qual sensor destacar). */
export const intentStore = createStore<string | null>(null)

let saveTimer: ReturnType<typeof setTimeout> | undefined

export function go(tab: string, intent: string | null = null): void {
  intentStore.set(intent)
  tabStore.set(tab)
  clearTimeout(saveTimer)
  saveTimer = setTimeout(() => void api('app.setConfig', { lastTab: tab }).catch(() => undefined), 800)
}

export const useTab = () => useStore(tabStore)

/** Reabre o alkaline como Administrador, na mesma aba. */
export async function elevate(): Promise<void> {
  try {
    await api('app.elevate', { tab: tabStore.get() })
  } catch (e) {
    if (errorCode(e) !== 'requires_admin') toast.info(errorText(e))
  }
}
