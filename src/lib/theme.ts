import { createStore, useStore } from './store'

export type Theme = 'dark' | 'light'

const initial: Theme = document.documentElement.dataset.theme === 'light' ? 'light' : 'dark'
export const themeStore = createStore<Theme>(initial)
export const useTheme = () => useStore(themeStore)

export function applyTheme(t: Theme): void {
  document.documentElement.dataset.theme = t
  colors.clear()
  themeStore.set(t)
}

const colors = new Map<string, string>()

/** Cor de um token CSS, para desenhar em canvas. */
export function token(name: string): string {
  let c = colors.get(name)
  if (!c) {
    c = getComputedStyle(document.documentElement).getPropertyValue(`--${name}`).trim()
    colors.set(name, c)
  }
  return c
}
