import { createRoot } from 'react-dom/client'
import { App } from './App'
import './index.css'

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

createRoot(document.getElementById('root')!).render(<App />)
