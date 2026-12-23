// node novos.mjs C:\   — só lê: o que foi criado no disco nas últimas 24 h e nos últimos 7 dias, por pasta e por hora
import { readdir, lstat } from 'node:fs/promises'
import { join, sep } from 'node:path'
const root = process.argv[2] ?? 'C:\\', now = Date.now(), DAY = 86400e3
const day = new Map(), week = new Map(), all = new Map(), hour = new Map(), big = [], queue = [root]
let files = 0, denied = [], total = 0, active = 0
const key = (p, n) => p.split(sep).slice(0, n).join(sep)
const add = (m, k, n) => m.set(k, (m.get(k) ?? 0) + n)
const local = (ms) => new Date(ms).toLocaleString('sv-SE')
async function work(dir) {
  let list
  try { list = await readdir(dir, { withFileTypes: true }) } catch { denied.push(dir); return }
  for (const e of list) {
    const p = join(dir, e.name)
    if (e.isSymbolicLink()) continue
    if (e.isDirectory()) { queue.push(p); continue }
    let s
    try { s = await lstat(p) } catch { continue }
    files++; total += s.size
    add(all, key(p, 6), s.size)
    const age = now - s.birthtimeMs
    if (age < DAY) { add(day, key(p, 7), s.size); add(hour, local(s.birthtimeMs).slice(0, 13), s.size) }
    if (age < 7 * DAY) add(week, key(p, 6), s.size)
    if (s.size > 200 * 1048576 && now - Math.max(s.birthtimeMs, s.mtimeMs) < 7 * DAY) big.push([s.size, p, s.birthtimeMs, s.mtimeMs])
  }
}
await new Promise((done) => {
  const next = () => {
    if (!queue.length && !active) return done()
    while (queue.length && active < 48) { active++; work(queue.pop()).finally(() => { active--; next() }) }
  }
  next()
})
const gb = (n) => (n / 1073741824).toFixed(2).padStart(7) + ' GB'
const sum = (m) => gb([...m.values()].reduce((a, b) => a + b, 0))
const top = (m, n) => [...m].sort((a, b) => b[1] - a[1]).slice(0, n).map(([k, v]) => `${gb(v)}  ${k}`).join('\n')
console.log(`${files} arquivos, ${gb(total)}, ${denied.length} pastas negadas: ${denied.slice(0, 12).join(' | ')}`)
console.log(`\n== CRIADO nas últimas 24 h: ${sum(day)}\n${top(day, 35)}`)
console.log(`\n== CRIADO por hora (hora local)\n${[...hour].sort().map(([k, v]) => `${gb(v)}  ${k}h`).join('\n')}`)
console.log(`\n== CRIADO nos últimos 7 dias: ${sum(week)}\n${top(week, 25)}`)
console.log(`\n== ARQUIVOS acima de 200 MB criados ou alterados em 7 dias\n${big.sort((a, b) => b[0] - a[0]).slice(0, 40).map((x) => `${gb(x[0])}  ${x[1]}  criado ${local(x[2])}  alterado ${local(x[3])}`).join('\n')}`)
console.log(`\n== MAIORES PASTAS\n${top(all, 40)}`)
