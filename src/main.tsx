import { StrictMode, type ReactNode } from 'react'
import { createRoot } from 'react-dom/client'
import './index.css'
import type { LabBoot } from '@/types/ipc'

if (import.meta.env.PROD) {
  // O app não é uma página: bloqueia menu de contexto e atalhos de navegador que fariam perder o estado.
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

/** No navegador (desenvolvimento) a janela de testes é aberta por `?lab=`. */
function labBoot(): LabBoot | undefined {
  const boot = window.__ALKALINE__?.lab
  if (boot || !import.meta.env.DEV) return boot
  const q = new URLSearchParams(location.search).get('lab')
  return q ? (JSON.parse(q) as LabBoot) : undefined
}

const show = (node: ReactNode) => createRoot(document.getElementById('root')!).render(import.meta.env.DEV ? <StrictMode>{node}</StrictMode> : node)

// Cada janela carrega só o próprio código.
const lab = labBoot()
if (lab) void import('./lab/Lab').then(({ Lab }) => show(<Lab boot={lab} />))
else void import('./App').then(({ App }) => show(<App />))
