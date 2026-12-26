// The texts of the backend, read from its dictionaries, so that an example answer says exactly what the app says.
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const read = (file) => {
  const text = readFileSync(fileURLToPath(new URL(`../../src-tauri/src/i18n/${file}.rs`, import.meta.url)), 'utf8')
  return new Map([...text.matchAll(/^\s+(\w+)(?:\([^)]*\))? = "((?:[^"\\]|\\.)*)";/gm)].map(([, key, value]) => [key, JSON.parse(`"${value}"`)]))
}
const dictionaries = { en: read('en'), 'pt-BR': read('pt_br') }

/** Writes a message of the backend: `say('audit_hz_low', { name: 'DELL', hz: 60 })`. */
export function words(lang) {
  const texts = dictionaries[lang] ?? dictionaries.en
  return (key, args = {}) => {
    const text = texts.get(key)
    if (text === undefined) throw new Error(`The backend has no message "${key}"`)
    return text.replace(/\{(\w+)(?:\|([^|}]*)\|([^}]*))?\}/g, (_, name, one, many) => {
      if (!(name in args)) throw new Error(`"${key}" needs {${name}}`)
      if (one === undefined) return String(args[name])
      return Number(args[name]) === 1 || (lang === 'pt-BR' && Number(args[name]) === 0) ? one : many
    })
  }
}

/** The texts of a page that the backend serves, still with their gaps. */
export const texts = (lang, prefix) => Object.fromEntries([...dictionaries[lang]].filter(([k]) => k.startsWith(prefix)))

/** A number as the backend writes it. */
export const number = (lang) => (value, digits = 0) => value.toLocaleString(lang, { minimumFractionDigits: digits, maximumFractionDigits: digits })
