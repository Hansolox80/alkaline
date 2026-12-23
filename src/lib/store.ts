import { useSyncExternalStore } from 'react'

/** Estado global mínimo: um valor imutável com assinantes. */
export interface Store<T> {
  get: () => T
  set: (next: T | ((prev: T) => T)) => void
  subscribe: (f: () => void) => () => void
}

export function createStore<T>(initial: T): Store<T> {
  let value = initial
  const subs = new Set<() => void>()
  return {
    get: () => value,
    set(next) {
      const v = typeof next === 'function' ? (next as (p: T) => T)(value) : next
      if (Object.is(v, value)) return
      value = v
      subs.forEach((f) => f())
    },
    subscribe(f) {
      subs.add(f)
      return () => subs.delete(f)
    },
  }
}

export function useStore<T>(s: Store<T>): T {
  return useSyncExternalStore(s.subscribe, s.get)
}

/** Valor lembrado entre aberturas do app. Serve para preferências de tela, não para dados. */
export function persisted<T extends object>(key: string, initial: T): Store<T> {
  let saved: Partial<T> = {}
  try {
    saved = JSON.parse(localStorage.getItem(key) ?? '{}') as Partial<T>
  } catch {
    // Conteúdo inválido: volta ao padrão.
  }
  const s = createStore<T>({ ...initial, ...saved })
  s.subscribe(() => localStorage.setItem(key, JSON.stringify(s.get())))
  return s
}
