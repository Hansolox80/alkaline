import { answersStore, langStore, loadLang, type Lang } from '@/i18n'
import { api, errorText } from './ipc'
import { setupStore } from './setup'
import { createStore, useStore } from './store'
import { applyTheme, themeStore } from './theme'
import { toast } from './toast'
import { applyUnits } from './units'
import type { AppInfo, Config, ConfigPatch } from '@/types/ipc'

/** App information and settings. `null` until the backend answers for the first time. */
export const appStore = createStore<AppInfo | null>(null)

export const useApp = () => useStore(appStore)

export async function loadApp(): Promise<void> {
  const app = await api('app.info')
  appStore.set(app)
  await follow(app.config)
  // In a browser (development) no window told whether the setup is due.
  if (!window.__ALKALINE__ && !app.config.onboarding_completed && !setupStore.get()) setupStore.set(1)
}

/** The screen follows what the settings say about language and units. */
async function follow(c: Config): Promise<void> {
  applyUnits({ temp: c.temperatureUnit, currency: c.currency })
  if (c.language !== langStore.get()) await loadLang(c.language)
}

export function useConfig(): Config | null {
  return useApp()?.config ?? null
}

/** Shows the change right away and confirms it with what the backend accepted. */
export async function setConfig(patch: ConfigPatch): Promise<void> {
  try {
    const config = await api('app.setConfig', patch)
    const before = appStore.get()?.config
    appStore.set((a) => a && { ...a, config })
    await follow(config)
    // The backend also writes temperatures in its texts.
    if (before && (before.language !== config.language || before.temperatureUnit !== config.temperatureUnit)) answersStore.set((n) => n + 1)
  } catch (e) {
    toast.error(errorText(e))
  }
}

/** Switches the whole app to another language: the interface first, then the backend and what it had already answered. */
export async function setLang(lang: Lang): Promise<void> {
  if (lang === langStore.get()) return
  await loadLang(lang)
  await setConfig({ language: lang })
}

export async function toggleTheme(): Promise<void> {
  const next = themeStore.get() === 'light' ? 'dark' : 'light'
  applyTheme(next)
  await setConfig({ theme: next })
}

export async function openExternal(target: string): Promise<void> {
  try {
    await api('app.open', { target })
  } catch (e) {
    toast.error(errorText(e))
  }
}
