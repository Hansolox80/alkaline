import type { aiEn } from './ai/en'
import type { en } from './en'

export type Lang = 'en' | 'pt-BR'

type Texts = typeof en & typeof aiEn
/** Every message of the app. English defines the list; the other languages must fill the same keys. */
export type Key = keyof Texts
export type Dictionary = Readonly<Record<keyof typeof en, string>>
/** Messages of the Local AI pillar, in a file of their own. */
export type AiDictionary = Readonly<Record<keyof typeof aiEn, string>>

/** Placeholder names of a message: `{temp}` and `{count|game|games}` give `temp` and `count`. */
type Slots<S extends string> = S extends `${string}{${infer Slot}}${infer Rest}` ? (Slot extends `${infer Name}|${string}` ? Name : Slot) | Slots<Rest> : never

export type Names<K extends Key> = Slots<Texts[K]>
/** The values a message needs. A message without placeholders takes no second argument. */
export type Args<K extends Key, V> = [Names<K>] extends [never] ? [] : [vars: Record<Names<K>, V>]

/** Messages without placeholders: the ones that lists and tables can keep to show later. */
export type PlainKey = { [K in Key]: [Names<K>] extends [never] ? K : never }[Key]
