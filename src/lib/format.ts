import { langStore, t, type Lang } from '@/i18n'
import { together } from '@/i18n/fill'
import { degrees, degreesApart, tempUnit, unitsStore } from './units'

const NUMBERS: Record<Lang, string> = { en: 'en-US', 'pt-BR': 'pt-BR' }

/** English dates follow the English of the person's Windows: "Dec 23, 2026" in the US, "23 Dec 2026" in the UK. */
const datesTag = (lang: Lang) => (lang === 'en' && navigator.language.startsWith('en-') ? navigator.language : NUMBERS[lang])

/** Formatters are slow to create: they are kept, and remade when the language changes. */
function perLang<T>(make: (lang: Lang) => T): () => T {
  let made: Lang | undefined
  let value: T
  return () => {
    const lang = langStore.get()
    if (lang !== made) {
      made = lang
      value = make(lang)
    }
    return value
  }
}

const numbers = perLang(() => new Map<string, Intl.NumberFormat>())

export function num(v: number, digits = 0, min = digits): string {
  const cache = numbers()
  const k = `${digits}/${min}`
  let f = cache.get(k)
  if (!f) {
    f = new Intl.NumberFormat(NUMBERS[langStore.get()], { maximumFractionDigits: digits, minimumFractionDigits: min })
    cache.set(k, f)
  }
  // Avoids "-0".
  return f.format(Object.is(v, -0) || Math.abs(v) < 0.5 / 10 ** digits ? 0 : v)
}

const currencies = perLang(() => new Map<string, Intl.NumberFormat>())

/** An amount in the currency chosen in the settings. */
export function money(v: number): string {
  const cache = currencies()
  const { currency } = unitsStore.get()
  let f = cache.get(currency)
  if (!f) {
    f = new Intl.NumberFormat(NUMBERS[langStore.get()], { style: 'currency', currency })
    cache.set(currency, f)
  }
  return f.format(v)
}

const GIB = 1024 ** 3

/** Memory: base 1024, as Windows shows it. */
export function mem(bytes: number, digits = 1): string {
  if (bytes >= GIB) return `${num(bytes / GIB, digits, 0)} GB`
  if (bytes >= 1024 ** 2) return `${num(bytes / 1024 ** 2, 0)} MB`
  return `${num(bytes / 1024, 0)} KB`
}

/** Gigabytes, always with one decimal place: a big number that changes live keeps the same width. */
export const gb = (bytes: number) => num(bytes / 1024 ** 3, 1)

/** A part of a memory, as a number in the unit that `mem` gives to the whole: "4.7 of 6.5 GB", "257 of 419 MB". */
export const memPart = (part: number, whole: number) => (whole >= GIB ? gb(part) : num(part / 1024 ** 2, 0))

/** Drive capacity as the manufacturer advertises it (base 1000). */
export function diskSize(bytes: number): string {
  if (bytes >= 1e12) return `${num(bytes / 1e12, 2, 0)} TB`
  if (bytes >= 1e9) return `${num(bytes / 1e9, 0)} GB`
  return `${num(bytes / 1e6, 0)} MB`
}

/** File sizes and free space: base 1024, the same as File Explorer. */
export function size(bytes: number, digits = 1): string {
  const u = ['B', 'KB', 'MB', 'GB', 'TB', 'PB']
  let i = 0
  let v = bytes
  // The unit changes at 1000 so that four digits never show ("1,002 MB").
  while (v >= 1000 && i < u.length - 1) {
    v /= 1024
    i++
  }
  return `${num(v, i === 0 ? 0 : v >= 100 ? 0 : digits, 0)} ${u[i]}`
}

export function rate(bytesPerSec: number): string {
  if (bytesPerSec >= 1e9) return `${num(bytesPerSec / 1e9, 2)} GB/s`
  if (bytesPerSec >= 1e6) return `${num(bytesPerSec / 1e6, 1)} MB/s`
  return `${num(bytesPerSec / 1e3, 0)} KB/s`
}

export function bits(bps: number): string {
  if (bps >= 1e9) return `${num(bps / 1e9, 1, 0)} Gb/s`
  if (bps >= 1e6) return `${num(bps / 1e6, 0)} Mb/s`
  return `${num(bps / 1e3, 0)} Kb/s`
}

/** To Windows, 0 and 1 mean "the driver's default". */
export const hertz = (hz: number) => (hz > 1 ? `${num(hz)} Hz` : t('units.defaultRate'))
/** Takes °C and shows the unit chosen in the settings. */
export const temp = (c: number) => `${num(degrees(c))} ${tempUnit()}`
/** The same without the space, for tight places. */
export const tempShort = (c: number) => `${num(degrees(c))}${tempUnit()}`
/** How far apart two temperatures are: "10 to 20 °C". */
export const apart = (from: number, to: number) => t('units.range', { from: num(degreesApart(from)), to: num(degreesApart(to)), unit: tempUnit() })
export const pct = (v: number, d = 0) => `${num(v, d)}%`
export const watts = (w: number) => `${num(w, w < 10 ? 1 : 0)} W`
export const clock = (mhz: number) => (mhz >= 1000 ? `${num(mhz / 1000, 2)} GHz` : `${num(mhz)} MHz`)
/** The speed of the memory is also its name ("DDR4-3200"): Task Manager and the modules write it without a separator. */
export const mts = (v: number) => `${Math.round(v)} MT/s`

export function duration(ms: number): string {
  const s = Math.floor(ms / 1000)
  const d = Math.floor(s / 86400)
  const h = Math.floor((s % 86400) / 3600)
  const m = Math.floor((s % 3600) / 60)
  if (d > 0) return `${d} d ${h} h`
  if (h > 0) return `${h} h ${m} min`
  if (m > 0) return s % 60 ? `${m} min ${s % 60} s` : `${m} min`
  return `${s} s`
}

/** mm:ss for stopwatches. */
export function timer(sec: number): string {
  const s = Math.max(0, Math.round(sec))
  return `${String(Math.floor(s / 60)).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}`
}

const dates = perLang((lang) => {
  const tag = datesTag(lang)
  const f = (o: Intl.DateTimeFormatOptions) => new Intl.DateTimeFormat(tag, o)
  // In English "12/11/2026" is a different day in each country, so the month is written out.
  const day = lang === 'en' ? 'medium' : 'short'
  return {
    dateTime: f({ dateStyle: day, timeStyle: 'short' }),
    date: f({ dateStyle: 'medium' }),
    time: f({ timeStyle: 'medium' }),
    hourMinute: f({ timeStyle: 'short' }),
    utcDay: f({ ...(lang === 'en' ? { dateStyle: 'medium' } : {}), timeZone: 'UTC' }),
  }
})
export const dateTime = (ms: number) => dates().dateTime.format(ms)
export const date = (ms: number) => dates().date.format(ms)
export const time = (ms: number) => dates().time.format(ms)
/** Hours and minutes only. */
export const hourMinute = (ms: number) => dates().hourMinute.format(ms)
/** A driver's date: Windows stores midnight in UTC, which in the Americas would fall on the previous day. */
export const driverDate = (ms: number) => dates().utcDay.format(ms)
/** A date such as "2025-08-20" in the format of the language, without going through a time zone. */
export const isoDate = (d: string) => (/^\d{4}-\d\d-\d\d$/.test(d) ? driverDate(Date.parse(d)) : d)

export function ago(ms: number, now = Date.now()): string {
  const s = Math.max(0, (now - ms) / 1000)
  if (s < 60) return t('time.justNow')
  if (s < 3600) return t('time.minutesAgo', { n: Math.floor(s / 60) })
  if (s < 86400) return t('time.hoursAgo', { n: Math.floor(s / 3600) })
  // Calendar days: at 8 am, something from 8 pm two days ago was not "yesterday".
  const day = (at: number) => new Date(at).setHours(0, 0, 0, 0)
  const d = Math.max(1, Math.round((day(now) - day(ms)) / 86_400_000))
  return d === 1 ? t('time.yesterday') : t('time.daysAgo', { n: d })
}

/** Short ISO date for file names. */
export function stamp(ms = Date.now()): string {
  const d = new Date(ms)
  const p = (n: number) => String(n).padStart(2, '0')
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}_${p(d.getHours())}-${p(d.getMinutes())}`
}

const names = perLang((lang) => new Intl.Collator(NUMBERS[lang], { numeric: true }))
/** Alphabetical order of the language, with "Core 2" before "Core 10". */
export const byName = (a: string, b: string) => names().compare(a, b)

const lists = perLang((lang) => new Intl.ListFormat(NUMBERS[lang], { type: 'conjunction' }))
/** "A, B, and C" */
export const list = (items: string[]) => lists().format(items)

/** What is known about something, in one line: "NVIDIA · Ampere · 6 GB". */
export const facts = (all: (string | false | 0 | null | undefined)[]) => together(all.filter(Boolean).join(' · '))

/** A text that leaves the app, for a file or for another program: the spaces that hold a line together become common ones. */
export const plain = (s: string) => s.replace(/[\u00a0\u202f]/g, ' ')

/** Lowercase and without accents, for searches. */
export const fold = (s: string) =>
  plain(s)
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .toLowerCase()
