import { flushSync } from 'react-dom'
import { createStore } from './store'

export const STEPS = 6
/** Where the setup goes on after a restart as Administrator: the components, which install without another prompt. */
export const AFTER_MODE = 5

/** Step of the Setup Wizard on the screen; 0 = closed. The backend opens it on the first run and after a restart. */
export const setupStore = createStore(window.__ALKALINE__?.setup ?? 0)

/** Changes the whole window with a short cross-fade, drawn by WebView2 itself. */
export function fadeTo(change: () => void): void {
  if (!document.startViewTransition || matchMedia('(prefers-reduced-motion: reduce)').matches) change()
  else document.startViewTransition(() => flushSync(change))
}
