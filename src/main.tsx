import { StrictMode, type ReactNode } from 'react'
import { createRoot } from 'react-dom/client'
import './index.css'
import { I18nProvider, isLang, loadLang, type Lang } from './i18n'
import { keepFocus } from './lib/focus'
import { applyUnits, type Units } from './lib/units'
import type { LabBoot } from '@/types/ipc'

declare global {
  interface WindowEventMap {
    /** Sent by the backend to the test windows (`words_changed` in `app.rs`). */
    'alkaline-words': CustomEvent<{ lang: Lang; units: Units }>
  }
}

if (import.meta.env.PROD) {
  // The app is not a page: blocks the context menu and the browser shortcuts that would lose its state.
  const editable = (t: EventTarget | null) => t instanceof Element && t.closest('input, textarea, .selectable')
  document.addEventListener('contextmenu', (e) => {
    if (!editable(e.target)) e.preventDefault()
  })
  document.addEventListener('keydown', (e) => {
    const k = e.key.toLowerCase()
    const browserOnly = ['f3', 'f5', 'f7'].includes(k) || (e.ctrlKey && ['r', 'p', 'f', 'g', 'j', 'u', 's', 'o'].includes(k))
    if (browserOnly) e.preventDefault()
  })
}

keepFocus()

/** In a browser (development) the test window opens through `?lab=`. */
function labBoot(): LabBoot | undefined {
  const boot = window.__ALKALINE__?.lab
  if (boot || !import.meta.env.DEV) return boot
  const q = new URLSearchParams(location.search).get('lab')
  return q ? (JSON.parse(q) as LabBoot) : undefined
}

const show = (screen: ReactNode) => {
  const node = <I18nProvider>{screen}</I18nProvider>
  createRoot(document.getElementById('root')!).render(import.meta.env.DEV ? <StrictMode>{node}</StrictMode> : node)
}

/** In a browser the language comes from `?lang=` until the backend answers. */
const asked = window.__ALKALINE__?.lang ?? new URLSearchParams(location.search).get('lang')

// Each window loads only its own code, plus the dictionary of one language.
const lab = labBoot()
const words = loadLang(isLang(asked) ? asked : 'en')
if (lab) {
  void Promise.all([import('./lab/Lab'), words]).then(([{ Lab }]) => show(<Lab boot={lab} />))
  // Changed in the main window while this one is open.
  addEventListener('alkaline-words', (e) => {
    void loadLang(e.detail.lang)
    applyUnits(e.detail.units)
  })
}
else void Promise.all([import('./App'), words]).then(([{ App }]) => show(<App />))
