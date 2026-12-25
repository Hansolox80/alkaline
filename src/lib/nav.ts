import { api, errorCode, errorText } from './ipc'
import { createStore, useStore } from './store'
import { toast } from './toast'

/** Screens that changed places. The last one that was open is saved, and may come from an older version. */
const MOVED: Record<string, string> = { 'tools.settings': 'settings.general' }
const current = (tab: string) => MOVED[tab] ?? tab

/** Active tab, as "pillar.tab". */
export const tabStore = createStore<string>(current(window.__ALKALINE__?.tab ?? 'overview.panel'))
/** Information handed from one screen to another (for example, which sensor to highlight). */
export const intentStore = createStore<string | null>(null)

let saveTimer: ReturnType<typeof setTimeout> | undefined

export function go(to: string, intent: string | null = null): void {
  const tab = current(to)
  intentStore.set(intent)
  tabStore.set(tab)
  clearTimeout(saveTimer)
  saveTimer = setTimeout(() => void api('app.setConfig', { lastTab: tab }).catch(() => undefined), 800)
}

export const useTab = () => useStore(tabStore)

/** Reopens alkaline as Administrator, on the same tab or, during the setup, on the step given. */
export async function elevate(setup?: number): Promise<void> {
  try {
    await api('app.elevate', { tab: tabStore.get(), ...(setup && { setup }) })
  } catch (e) {
    if (errorCode(e) !== 'requires_admin') toast.info(errorText(e))
  }
}
