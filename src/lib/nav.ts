import { api, errorCode, errorText } from './ipc'
import { createStore, useStore } from './store'
import { toast } from './toast'

/** Active tab, as "pillar.tab". */
export const tabStore = createStore<string>(window.__ALKALINE__?.tab ?? 'overview.panel')
/** Information handed from one screen to another (for example, which sensor to highlight). */
export const intentStore = createStore<string | null>(null)

export const SETTINGS = 'tools.settings'
/** The screen to go back to when the settings are left through the gear. */
let beforeSettings = 'overview.panel'

let saveTimer: ReturnType<typeof setTimeout> | undefined

export function go(tab: string, intent: string | null = null): void {
  const from = tabStore.get()
  if (tab === SETTINGS && from !== SETTINGS) beforeSettings = from
  intentStore.set(intent)
  tabStore.set(tab)
  clearTimeout(saveTimer)
  saveTimer = setTimeout(() => void api('app.setConfig', { lastTab: tab }).catch(() => undefined), 800)
}

export const useTab = () => useStore(tabStore)

/** The gear of the title bar: opens the settings and, from there, returns to where the person was. */
export const toggleSettings = () => go(tabStore.get() === SETTINGS ? beforeSettings : SETTINGS)

/** Reopens alkaline as Administrator, on the same tab or, during the setup, on the step given. */
export async function elevate(setup?: number): Promise<void> {
  try {
    await api('app.elevate', { tab: tabStore.get(), ...(setup && { setup }) })
  } catch (e) {
    if (errorCode(e) !== 'requires_admin') toast.info(errorText(e))
  }
}
