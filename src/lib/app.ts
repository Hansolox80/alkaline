import { api, errorText } from './ipc'
import { createStore, useStore } from './store'
import { applyTheme, themeStore } from './theme'
import { toast } from './toast'
import type { AppInfo, Config, ConfigPatch } from '@/types/ipc'

/** Informações do app e configurações. `null` até a primeira resposta do backend. */
export const appStore = createStore<AppInfo | null>(null)

export const useApp = () => useStore(appStore)

export async function loadApp(): Promise<void> {
  appStore.set(await api('app.info'))
}

export function useConfig(): Config | null {
  return useApp()?.config ?? null
}

/** Aplica na tela imediatamente e confirma com o que o backend aceitou. */
export async function setConfig(patch: ConfigPatch): Promise<void> {
  try {
    const config = await api('app.setConfig', patch)
    appStore.set((a) => a && { ...a, config })
  } catch (e) {
    toast.error(errorText(e))
  }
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
