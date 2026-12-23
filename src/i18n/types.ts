import type { en } from './en'

export type Lang = 'en' | 'pt-BR'

/** Every message of the app. English defines the list; the other languages must fill the same keys. */
export type Key = keyof typeof en
export type Dictionary = Readonly<Record<Key, string>>

/** Placeholder names of a message: `{temp}` and `{count|game|games}` give `temp` and `count`. */
type Slots<S extends string> = S extends `${string}{${infer Slot}}${infer Rest}` ? (Slot extends `${infer Name}|${string}` ? Name : Slot) | Slots<Rest> : never

export type Names<K extends Key> = Slots<(typeof en)[K]>
/** The values a message needs. A message without placeholders takes no second argument. */
export type Args<K extends Key, V> = [Names<K>] extends [never] ? [] : [vars: Record<Names<K>, V>]

/** Messages without placeholders: the ones that lists and tables can keep to show later. */
export type PlainKey = { [K in Key]: [Names<K>] extends [never] ? K : never }[Key]
