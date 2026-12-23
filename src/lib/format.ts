const cache = new Map<string, Intl.NumberFormat>()

export function num(v: number, digits = 0, min = digits): string {
  const k = `${digits}/${min}`
  let f = cache.get(k)
  if (!f) {
    f = new Intl.NumberFormat('pt-BR', { maximumFractionDigits: digits, minimumFractionDigits: min })
    cache.set(k, f)
  }
  // Evita "-0".
  return f.format(Object.is(v, -0) || Math.abs(v) < 0.5 / 10 ** digits ? 0 : v)
}

const brl = new Intl.NumberFormat('pt-BR', { style: 'currency', currency: 'BRL' })
export const money = (v: number) => brl.format(v)

const GIB = 1024 ** 3

/** Memória: base 1024, como o Windows mostra. */
export function mem(bytes: number, digits = 1): string {
  if (bytes >= GIB) return `${num(bytes / GIB, digits, 0)} GB`
  if (bytes >= 1024 ** 2) return `${num(bytes / 1024 ** 2, 0)} MB`
  return `${num(bytes / 1024, 0)} KB`
}

/** Capacidade de disco como o fabricante anuncia (base 1000). */
export function diskSize(bytes: number): string {
  if (bytes >= 1e12) return `${num(bytes / 1e12, 2, 0)} TB`
  if (bytes >= 1e9) return `${num(bytes / 1e9, 0)} GB`
  return `${num(bytes / 1e6, 0)} MB`
}

/** Tamanho de arquivos e espaço livre: base 1024, igual ao Explorer. */
export function size(bytes: number, digits = 1): string {
  const u = ['B', 'KB', 'MB', 'GB', 'TB', 'PB']
  let i = 0
  let v = bytes
  // Troca de unidade em 1000 para nunca mostrar quatro dígitos ("1.002 MB").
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

/** 0 e 1 significam "padrão do driver" para o Windows. */
export const hertz = (hz: number) => (hz > 1 ? `${num(hz)} Hz` : 'frequência padrão')
export const temp = (c: number) => `${num(c)} °C`
export const pct = (v: number, d = 0) => `${num(v, d)}%`
export const watts = (w: number) => `${num(w, w < 10 ? 1 : 0)} W`
export const clock = (mhz: number) => (mhz >= 1000 ? `${num(mhz / 1000, 2)} GHz` : `${num(mhz)} MHz`)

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

/** mm:ss para cronômetros. */
export function timer(sec: number): string {
  const s = Math.max(0, Math.round(sec))
  return `${String(Math.floor(s / 60)).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}`
}

const dt = new Intl.DateTimeFormat('pt-BR', { dateStyle: 'short', timeStyle: 'short' })
const dOnly = new Intl.DateTimeFormat('pt-BR', { dateStyle: 'medium' })
const tOnly = new Intl.DateTimeFormat('pt-BR', { timeStyle: 'medium' })
const utcDay = new Intl.DateTimeFormat('pt-BR', { timeZone: 'UTC' })
export const dateTime = (ms: number) => dt.format(ms)
export const date = (ms: number) => dOnly.format(ms)
export const time = (ms: number) => tOnly.format(ms)
/** Data de um driver: o Windows guarda a meia-noite em UTC, que no fuso do Brasil cairia no dia anterior. */
export const driverDate = (ms: number) => utcDay.format(ms)
/** "2025-08-20" vira "20/08/2025", sem passar por fuso horário. */
export const isoDate = (d: string) => (/^\d{4}-\d\d-\d\d$/.test(d) ? d.split('-').reverse().join('/') : d)

export function ago(ms: number, now = Date.now()): string {
  const s = Math.max(0, (now - ms) / 1000)
  if (s < 60) return 'agora há pouco'
  if (s < 3600) return `há ${Math.floor(s / 60)} min`
  if (s < 86400) return `há ${Math.floor(s / 3600)} h`
  // Dias do calendário: às 8h, algo das 20h de anteontem não foi "ontem".
  const day = (t: number) => new Date(t).setHours(0, 0, 0, 0)
  const d = Math.max(1, Math.round((day(now) - day(ms)) / 86_400_000))
  return d === 1 ? 'ontem' : `há ${d} dias`
}

export const plural = (n: number, one: string, many: string) => `${num(n)} ${n === 1 ? one : many}`

/** Data ISO curta usada em nomes de arquivo. */
export function stamp(ms = Date.now()): string {
  const d = new Date(ms)
  const p = (n: number) => String(n).padStart(2, '0')
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}_${p(d.getHours())}h${p(d.getMinutes())}`
}

/** Minúsculas e sem acento, para buscas. */
export const fold = (s: string) =>
  s
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .toLowerCase()
