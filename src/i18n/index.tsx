import { createContext, Fragment, useContext, useMemo, type ReactNode } from 'react'
import { createStore, useStore } from '@/lib/store'
import { unitsStore } from '@/lib/units'
import { fill, pieces } from './fill'
import type { Args, Dictionary, Key, Lang, PlainKey } from './types'

export type { Key, Lang, PlainKey } from './types'

/** The names stay in their own language, so that anyone can find theirs. */
export const LANGUAGES: { id: Lang; name: string }[] = [
  { id: 'en', name: 'English' },
  { id: 'pt-BR', name: 'Português (Brasil)' },
]

/** Each language is a separate file: only the one in use takes up memory. */
const FILES: Record<Lang, () => Promise<Dictionary>> = {
  en: () => import('./en').then((m) => m.en),
  'pt-BR': () => import('./pt-BR').then((m) => m.ptBR),
}

let dictionary = {} as Dictionary

export const langStore = createStore<Lang>('en')

/** Changes when the backend starts answering in another language. Whatever came from it has to be asked again. */
export const answersStore = createStore(0)

export const isLang = (v: unknown): v is Lang => v === 'en' || v === 'pt-BR'

/** Loads a language and shows it. Only the interface changes here; `setLang` in `lib/app` also tells the backend. */
export async function loadLang(lang: Lang): Promise<void> {
  dictionary = await FILES[lang]()
  if (typeof document !== 'undefined') document.documentElement.lang = lang
  langStore.set(lang)
}

const count = (n: number) => n.toLocaleString(langStore.get())

/** Text of a message in the current language. Outside components; inside them use `useI18n`, which follows the language. */
export function t<K extends Key>(key: K, ...[vars]: Args<K, string | number>): string {
  const text = dictionary[key]
  return vars ? fill(text, vars, count) : text
}

/** The same, for messages whose values are elements: `rich('about.license', { license: <a>MIT</a> })`. */
export function rich<K extends Key>(key: K, ...[vars]: Args<K, ReactNode>): ReactNode {
  return pieces<ReactNode>(dictionary[key], vars ?? {}, count).map((p, i) => <Fragment key={i}>{typeof p === 'string' ? p : p.value}</Fragment>)
}

/** The options of a fixed list with their labels in the current language. */
export const labeled = <T extends { label: PlainKey }>(options: readonly T[]) => options.map((o) => ({ ...o, label: t(o.label) }))

export interface I18n {
  lang: Lang
  t: typeof t
  rich: typeof rich
}

const Context = createContext<I18n | null>(null)

export function I18nProvider({ children }: { children: ReactNode }) {
  const lang = useStore(langStore)
  const units = useStore(unitsStore)
  // New functions for each language and unit: whoever depends on them computes the texts again.
  const value = useMemo<I18n>(
    () => ({ lang, t: ((...a: Parameters<typeof t>) => t(...a)) as typeof t, rich: ((...a: Parameters<typeof rich>) => rich(...a)) as typeof rich }),
    [lang, units],
  )
  return <Context value={value}>{children}</Context>
}

/** Messages in the current language. The component renders again when the person changes the language or a unit. */
export function useI18n(): I18n {
  const value = useContext(Context)
  if (!value) throw new Error('useI18n needs I18nProvider')
  return value
}
