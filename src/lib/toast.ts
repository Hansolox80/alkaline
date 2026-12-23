import { createStore } from './store'

export interface Toast {
  id: number
  kind: 'info' | 'ok' | 'error'
  text: string
  action?: { label: string; run: () => void }
}

export const toasts = createStore<Toast[]>([])
let next = 1

function push(kind: Toast['kind'], text: string, action?: Toast['action']) {
  const id = next++
  // A repeated message replaces the previous one instead of piling up.
  toasts.set((l) => [...l.filter((t) => t.text !== text), { id, kind, text, ...(action && { action }) }].slice(-4))
  setTimeout(() => dismiss(id), kind === 'error' || action ? 8000 : 4000)
}

export function dismiss(id: number) {
  toasts.set((l) => l.filter((t) => t.id !== id))
}

export const toast = {
  info: (t: string, a?: Toast['action']) => push('info', t, a),
  ok: (t: string, a?: Toast['action']) => push('ok', t, a),
  error: (t: string, a?: Toast['action']) => push('error', t, a),
}
