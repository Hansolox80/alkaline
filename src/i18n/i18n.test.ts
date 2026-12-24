import { describe, expect, it } from 'vitest'
import { loadLang, t } from '.'
import { en } from './en'
import { fill, pieces, slots } from './fill'
import { ptBR } from './pt-BR'
import type { Dictionary, Key } from './types'

const english: Dictionary = en
const portuguese: Dictionary = ptBR
const keys = Object.keys(english) as Key[]
const plain = (n: number) => String(n)

describe('dictionaries', () => {
  it('have exactly the same keys', () => {
    expect(keys.length).toBeGreaterThan(2000)
    expect(Object.keys(portuguese).sort()).toEqual([...keys].sort())
  })

  it('use the same placeholders in both languages', () => {
    const wrong = keys.filter((k) => slots(english[k]).sort().join() !== slots(portuguese[k]).sort().join())
    expect(wrong).toEqual([])
  })

  it('write the unit next to a value in both languages or in neither', () => {
    // Values that already carry their unit would show "95 °C °C".
    const units = (s: string) => (s.match(/\} ?(°[CF]|%|[MG]Hz|[KMG]B|W\b|ms\b|FPS\b)/g) ?? []).map((u) => u.replace(/[} ]/g, '')).sort().join()
    expect(keys.filter((k) => units(english[k]) !== units(portuguese[k]))).toEqual([])
  })

  it('have no empty text, double space or broken placeholder', () => {
    for (const [name, dictionary] of Object.entries({ en: english, 'pt-BR': portuguese })) {
      const wrong = keys.filter((k) => {
        const text = dictionary[k]
        const left = fill(text, Object.fromEntries(slots(text).map((s) => [s, 1])), plain)
        return text.trim() === '' || / {2}/.test(text) || /[{}]/.test(left)
      })
      expect(wrong, name).toEqual([])
    }
  })

  it('join other texts the same way in both languages', () => {
    // A message that continues another one, such as " · {size} free", starts with a space.
    const ends = (s: string) => `${s.startsWith(' ')}/${s.endsWith(' ')}`
    expect(keys.filter((k) => ends(english[k]) !== ends(portuguese[k]))).toEqual([])
  })

  it('write the name of the app in lowercase', () => {
    for (const dictionary of [english, portuguese]) expect(keys.filter((k) => /Alkaline|ALKALINE/.test(dictionary[k]))).toEqual([])
  })

  it('keep Portuguese out of the English texts', () => {
    // The names of the languages stay in their own language, on purpose.
    expect(keys.filter((k) => /[ãõáàâéêíóôúç]/i.test(english[k]) && !/Português/.test(english[k]))).toEqual([])
  })
})

describe('messages', () => {
  it('fill the values and pick the word for the number', () => {
    expect(fill('{temp} °C', { temp: 72 }, plain)).toBe('72 °C')
    expect(fill('{n} {n|game|games}', { n: 1 }, plain)).toBe('1 game')
    expect(fill('{n} {n|game|games}', { n: 0 }, plain)).toBe('0 games')
    expect(fill('{n} {n|jogo|jogos}', { n: 2 }, plain)).toBe('2 jogos')
  })
  it('group the digits of counts only', () => {
    const commas = (n: number) => n.toLocaleString('en-US')
    expect(fill('{n} {n|file|files} on port {port}', { n: 1234, port: 8080 }, commas)).toBe('1,234 files on port 8080')
  })
  it('keep a value from being read as a placeholder', () => {
    expect(fill('Delete {name}?', { name: '{n|a|b}' }, plain)).toBe('Delete {n|a|b}?')
  })
  it('split into text and values, for messages with elements inside', () => {
    expect(pieces('Under the {license} license', { license: 'MIT' }, plain)).toEqual(['Under the ', { name: 'license', value: 'MIT' }, ' license'])
  })
  it('switch language at once', async () => {
    await loadLang('pt-BR')
    expect(t('time.yesterday')).toBe('ontem')
    expect(t('time.daysAgo', { n: 3 })).toBe('há 3 dias')
    await loadLang('en')
    expect(t('time.yesterday')).toBe('yesterday')
  })
})
