import { readFileSync } from 'node:fs'
import { parseAst } from 'vite'
import { describe, expect, it } from 'vitest'
import { loadLang, loadPart, t } from '.'
import { aiEn } from './ai/en'
import { aiPtBR } from './ai/pt-BR'
import { en } from './en'
import { fill, pieces, slots, together, UNITS } from './fill'
import { ptBR } from './pt-BR'

type Texts = Readonly<Record<string, string>>
const plain = (n: number) => String(n)

/** The texts of the app, and the ones that only load with the pillar that uses them. */
const DICTIONARIES: { name: string; english: Texts; portuguese: Texts; least: number }[] = [
  { name: 'the app', english: en, portuguese: ptBR, least: 2000 },
  { name: 'Local AI', english: aiEn, portuguese: aiPtBR, least: 800 },
]

/** Counts that are never one: sizes of a conversation, pixels, and the ones that have another text for one. */
const NEVER_ONE = new Set(['ai.calc.longest', 'ai.chat.cut', 'ai.chat.cutThinking', 'ai.diag.tokens', 'ai.here.context', 'ai.look.tokens', 'ai.pick.context', 'crashes.lastDays', 'lab.framesPerSecond', 'stress.times', 'system.channels', 'time.daysAgo', 'usage.processes'])

/** Texts with a list that read the same with one name and with many, in both languages. */
const SAME_FOR_ANY = new Set(['ai.del.bigBody', 'ai.drv.old', 'ai.hist.changed', 'ai.hogs.closeBody', 'ai.hogs.kept', 'ai.rt.open', 'ai.spill.who', 'comp.restart', 'energy.missing', 'optimizer.already', 'optimizer.dns.inUse', 'optimizer.writes', 'panel.missingTip', 'profiles.sumClose'])

describe.each(DICTIONARIES)('dictionaries of $name', ({ english, portuguese, least }) => {
  const keys = Object.keys(english)
  const [inEnglish, inPortuguese] = [(k: string) => english[k] ?? '', (k: string) => portuguese[k] ?? '']

  it('have exactly the same keys', () => {
    expect(keys.length).toBeGreaterThan(least)
    expect(Object.keys(portuguese).sort()).toEqual([...keys].sort())
  })

  it('use the same placeholders in both languages', () => {
    const wrong = keys.filter((k) => slots(inEnglish(k)).sort().join() !== slots(inPortuguese(k)).sort().join())
    expect(wrong).toEqual([])
  })

  it('write the unit next to a value in both languages or in neither', () => {
    // Values that already carry their unit would show "95 °C °C".
    const units = (s: string) => (s.match(/\} ?(°[CF]|%|[MG]Hz|[KMG]B|W\b|ms\b|FPS\b)/g) ?? []).map((u) => u.replace(/[} ]/g, '')).sort().join()
    expect(keys.filter((k) => units(inEnglish(k)) !== units(inPortuguese(k)))).toEqual([])
  })

  it('have no empty text, double space or broken placeholder', () => {
    for (const [name, text] of Object.entries({ en: inEnglish, 'pt-BR': inPortuguese })) {
      const wrong = keys.filter((k) => {
        const left = fill(text(k), Object.fromEntries(slots(text(k)).map((s) => [s, 1])), plain)
        return text(k).trim() === '' || / {2}/.test(text(k)) || /[{}]/.test(left)
      })
      expect(wrong, name).toEqual([])
    }
  })

  it('join other texts the same way in both languages', () => {
    // A message that continues another one, such as " · {size} free", starts with a space.
    const ends = (s: string) => `${s.startsWith(' ')}/${s.endsWith(' ')}`
    expect(keys.filter((k) => ends(inEnglish(k)) !== ends(inPortuguese(k)))).toEqual([])
  })

  it('are whole sentences, with the right word for one and for many', () => {
    for (const text of [inEnglish, inPortuguese]) {
      // Glued to the end of another one, a sentence that starts with a period leaves a space before it in one language.
      expect(keys.filter((k) => /^\./.test(text(k)))).toEqual([])
      expect(keys.filter((k) => /\p{L}\((s|es|is|m)\)/u.test(text(k)))).toEqual([])
    }
  })

  it('tell one from many, in the words that follow a count', () => {
    // "{n} files" says "1 files": it takes "{n} {n|file|files}".
    const counted = /\{(?:n|d|dropped|cores|threads)\} (?:\p{Ll}+ )?(?!(?:ms|bits|pts|das|dos)\b)\p{Ll}+s(?![\p{L}/])/u
    expect(keys.filter((k) => !NEVER_ONE.has(k) && [inEnglish(k), inPortuguese(k)].some((text) => counted.test(text)))).toEqual([])
  })

  it('tell one from many, in the words around a list of names', () => {
    const texts = keys.filter((k) => /\{(?:names|list)\}/.test(inEnglish(k)) && !/\{\w+\|/.test(inEnglish(k)))
    expect(texts.filter((k) => !SAME_FOR_ANY.has(k))).toEqual([])
  })

  it('write the name of the app in lowercase', () => {
    for (const text of [inEnglish, inPortuguese]) expect(keys.filter((k) => /Alkaline|ALKALINE/.test(text(k)))).toEqual([])
  })

  it('keep Portuguese out of the English texts', () => {
    // The names of the languages stay in their own language, on purpose.
    expect(keys.filter((k) => /[ãõáàâéêíóôúç]/i.test(inEnglish(k)) && !/Português/.test(inEnglish(k)))).toEqual([])
  })
})

const sources = import.meta.glob<string>('../**/*.{ts,tsx}', { query: '?raw', import: 'default', eager: true })

/** Does the code ask for a text outside of any function? */
function asksEarly(node: unknown): boolean {
  if (Array.isArray(node)) return node.some(asksEarly)
  if (!node || typeof node !== 'object') return false
  const { type = '', callee } = node as { type?: string; callee?: { name?: string } }
  return !type.includes('Function') && ((type === 'CallExpression' && callee?.name === 't') || Object.values(node).some(asksEarly))
}

const SHOWN = new Set(['label', 'title', 'text', 'hint', 'subtitle', 'placeholder', 'tip'])

/** Keys given to the screen as if they were texts, without going through `t`. The fixed lists of a file are translated later. */
function loose(node: unknown, inFunction = false): string[] {
  if (Array.isArray(node)) return node.flatMap((n) => loose(n, inFunction))
  if (!node || typeof node !== 'object') return []
  const { type = '', key, value } = node as { type?: string; key?: { name?: string }; value?: { value?: unknown } }
  const text = value?.value
  if (inFunction && type === 'Property' && SHOWN.has(key?.name ?? '') && typeof text === 'string' && ALL_KEYS.has(text)) return [text]
  return Object.values(node).flatMap((n) => loose(n, inFunction || type.includes('Function')))
}

const ALL_KEYS = new Set(DICTIONARIES.flatMap((d) => Object.keys(d.english)))

describe('texts of the screens', () => {
  it('always go through the dictionary', () => {
    const wrong = Object.entries(sources).flatMap(([path, code]) => (path.endsWith('.test.ts') ? [] : loose(parseAst(code, { lang: path.endsWith('x') ? 'tsx' : 'ts' })).map((key) => `${path}: ${key}`)))
    expect(wrong).toEqual([])
  })

  it('are chosen when the screen is drawn, never when its file loads', () => {
    // Chosen too early, a text stays in the language of that moment.
    const early = Object.entries(sources).filter(([path, code]) => asksEarly(parseAst(code, { lang: path.endsWith('x') ? 'tsx' : 'ts' })))
    expect(early.map(([path]) => path).filter((path) => !path.endsWith('.test.ts'))).toEqual([])
  })
})

describe('texts that load later', () => {
  it('are only used by the screens that load them', () => {
    const keys = new Set(Object.keys(aiEn))
    const outside = Object.entries(sources).filter(([path]) => !path.startsWith('../modules/ai/') && !path.startsWith('./'))
    expect(outside.length).toBeGreaterThan(100)
    const wrong = outside.flatMap(([path, code]) => [...code.matchAll(/['`"](ai\.[A-Za-z0-9.]+)['`"]/g)].filter((m) => keys.has(m[1]!)).map((m) => `${path}: ${m[1]}`))
    expect(wrong).toEqual([])
  })

  it('never repeat a key of the app', () => {
    expect(Object.keys(aiEn).filter((k) => k in en)).toEqual([])
  })

  it('arrive in the current language and follow it', async () => {
    await loadLang('pt-BR')
    await loadPart('ai')
    expect(t('ai.common.copy')).toBe('Copiar')
    await loadLang('en')
    expect(t('ai.common.copy')).toBe('Copy')
    expect(t('time.yesterday')).toBe('yesterday')
  })
})

describe('messages', () => {
  it('fill the values and pick the word for the number', () => {
    expect(fill('{temp} °C', { temp: 72 }, plain)).toBe('72 °C')
    expect(fill('{n} {n|game|games}', { n: 1 }, plain)).toBe('1 game')
    expect(fill('{n} {n|game|games}', { n: 0 }, plain)).toBe('0 games')
    expect(fill('{n} {n|jogo|jogos}', { n: 2 }, plain)).toBe('2 jogos')
    // A number that is already a text: a thousand in Portuguese isn't one, and neither is a part of it.
    expect(['1', '1.000', '1,0', '0,1', '12'].map((n) => fill('{n} {n|jogo|jogos}', { n }, plain))).toEqual(['1 jogo', '1.000 jogos', '1,0 jogos', '0,1 jogos', '12 jogos'])
  })
  it('group the digits of counts only', () => {
    const commas = (n: number) => n.toLocaleString('en-US')
    expect(fill('{n} {n|file|files} on port {port}', { n: 1234, port: 8080 }, commas)).toBe('1,234 files on port 8080')
  })
  it('keep a number and its unit in the same line', async () => {
    expect(together('2.30 GHz of 4.60 GHz, at 72 °C')).toBe('2.30\u00a0GHz of 4.60\u00a0GHz, at 72\u00a0°C')
    expect(together('≈ 25 tok/s, 8 tokens in 3 minutes')).toBe('≈\u00a025\u00a0tok/s, 8 tokens in 3 minutes')
    // After an element, such as a number in bold.
    expect([together(' GHz and more', true), together(' GHz')]).toEqual(['\u00a0GHz and more', ' GHz'])
    await loadLang('pt-BR')
    expect(t('gpu.wattsOf', { w: '12 W', max: '115' })).toBe('12\u00a0W de 115\u00a0W')
    await loadLang('en')
  })
  it('keep the same units together in the texts of the backend', () => {
    const list = readFileSync('src-tauri/src/core/fmt.rs', 'utf8').match(/const UNITS: &\[&str\] = &\[([^\]]*)\]/)![1]!
    expect([...list.matchAll(/"([^"]+)"/g)].map((m) => m[1])).toEqual(UNITS)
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
