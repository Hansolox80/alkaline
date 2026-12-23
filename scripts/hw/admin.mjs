// Roteiro do modo completo: confere no PC de validação o que só funciona como Administrador.
//   node scripts/hw/admin.mjs <alkaline.exe> <quadros.exe> [pasta de saída]     em um terminal de Administrador
// `quadros.exe` vem de `cargo build --release --example quadros`.
// Quatro alterações, todas desfeitas e conferidas aqui: o limite de cada GPU, uma ventoinha por vez a 100% por 6 s,
// o HAGS no Registro (que só valeria depois de reiniciar) e o Modo Eco.
// A conversa com o app é por entrada e saída padrão: nenhuma porta fica aberta enquanto ele roda como Admin.
import { spawn, spawnSync } from 'node:child_process'
import { appendFileSync, closeSync, mkdirSync, openSync, readdirSync, rmSync, writeFileSync, writeSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { createInterface } from 'node:readline'

const [exe, frames, out = 'alkaline-admin'] = process.argv.slice(2)
const dir = resolve(out)
const DATA = join(dir, 'dados')
const REPORT = join(dir, 'relatorio.txt')
mkdirSync(DATA, { recursive: true })
writeFileSync(REPORT, '')

const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const log = (...a) => {
  const t = a.map((x) => (typeof x === 'string' ? x : JSON.stringify(x))).join(' ')
  appendFileSync(REPORT, `${t}\n`)
  console.log(t)
}
let failures = 0
const fail = (...a) => {
  failures++
  log('FALHOU', ...a)
}
const save = (name, value) => writeFileSync(join(dir, name), JSON.stringify(value, null, 1))
const run = (cmd, args) => (spawnSync(cmd, args, { encoding: 'latin1', maxBuffer: 1 << 26 }).stdout ?? '').trim()
const ps = (c) => spawnSync('powershell', ['-NoProfile', '-Command', `[Console]::OutputEncoding=[Text.Encoding]::UTF8; ${c}`], { encoding: 'utf8', maxBuffer: 1 << 26 }).stdout.trim()
const num = (s) => (s?.state === 'available' ? s.value : null)
const shown = (s) => (s?.state === 'available' ? Math.round(s.value * 100) / 100 : s?.state === 'unavailable' ? s.value : s?.state)
const near = (a, b, tolerance) => Math.abs(a - b) <= tolerance
const mb = (b) => `${(b / 1024 ** 2).toFixed(1)} MB`

const app = spawn(resolve(exe), ['--cli', '-'], { env: { ...process.env, ALKALINE_DATA_DIR: DATA }, stdio: ['pipe', 'pipe', 'ignore'] })
const waiting = []
const closed = new Promise((r) => app.on('exit', r))
closed.then(() => waiting.splice(0).forEach((r) => r({ error: { message: 'o app fechou' } })))
createInterface({ input: app.stdout }).on('line', (l) => waiting.shift()?.(JSON.parse(l)))
const api = (cmd, args = null) =>
  new Promise((r) => {
    if (app.exitCode !== null) return r({ error: { message: 'o app fechou' } })
    waiting.push(r)
    app.stdin.write(`${JSON.stringify({ cmd, args })}\n`)
  })
/** Resposta do backend; erro vira falha no relatório e `null`. */
const read = async (cmd, args) => {
  const r = await api(cmd, args)
  if (r?.error) return fail(`${cmd}: ${r.error.message}`) ?? null
  return r
}

async function sensors() {
  log('\n== Sensores profundos')
  await sleep(15000)
  for (const p of (await read('sensors.providers')) ?? []) {
    log(p.id, p.state, '|', p.detail)
    // Sem o driver PawnIO, o componente de sensores profundos avisa e o resto continua.
    if (p.state === 'requires_admin' || p.state === 'failed') fail(`a fonte ${p.id} não está ativa`)
  }
  const rows = (await read('sensors.list')) ?? []
  save('sensores.json', rows)
  for (const [source, list] of Map.groupBy(rows, (r) => r.source)) log(source, `${list.filter((r) => num(r.value) !== null).length} de ${list.length} com valor`)
  for (const r of rows) {
    if (['load', 'data', 'throughput'].includes(r.kind)) continue
    log(' ', r.kind, '|', r.hw, '|', r.name, '|', shown(r.value), r.unit)
    const v = num(r.value)
    if (r.kind === 'temperature' && v !== null && !(v > 0 && v < 115)) fail(`temperatura impossível em ${r.hw} ${r.name}: ${v}`)
  }
  const live = await read('app.live', { since: 0 })
  save('agora.json', live?.snapshot)
  log('CPU:', shown(live?.snapshot.cpu.temp), '°C,', shown(live?.snapshot.cpu.powerW), 'W')
  const memory = (await read('system.info'))?.memory
  log('tempos da RAM:', memory?.timings.map((t) => `${t.slot} ${t.text}`).join('; ') || 'nenhum')
}

async function disks() {
  log('\n== Saúde dos discos')
  const windows = JSON.parse(ps('ConvertTo-Json -Compress @(Get-PhysicalDisk | ForEach-Object { $c = $_ | Get-StorageReliabilityCounter; [pscustomobject]@{ id = [int]$_.DeviceId; temp = $c.Temperature; wear = $c.Wear; hours = $c.PowerOnHours } })') || '[]')
  for (const { disk, smart } of (await read('disks.list', { force: true }))?.disks ?? []) {
    log(disk.model, '|', smart.status, '| vida', shown(smart.lifePct), '% | temp', shown(smart.temp), '°C | horas', shown(smart.hours), '| gravados', num(smart.written) === null ? shown(smart.written) : `${(num(smart.written) / 1e12).toFixed(1)} TB`, '| erros', shown(smart.errors), '|', smart.source)
    const w = windows.find((w) => w.id === disk.index)
    log('  no Windows:', w)
    if (num(smart.lifePct) === null) fail(`${disk.model}: sem vida útil mesmo como Administrador`)
    // Em alguns SSDs o Windows responde desgaste zero sem ter lido nada, e então também não informa as horas.
    if (w?.hours && w.wear != null && num(smart.lifePct) !== null && !near(100 - w.wear, num(smart.lifePct), 1)) fail(`${disk.model}: a vida útil difere do Windows`)
    if (w?.temp && num(smart.temp) !== null && !near(w.temp, num(smart.temp), 5)) fail(`${disk.model}: a temperatura difere do Windows`)
    if (w?.hours && num(smart.hours) !== null && !near(w.hours, num(smart.hours), 2)) fail(`${disk.model}: as horas diferem do Windows`)
  }
}

async function history() {
  log('\n== Falhas, inicialização, limpeza e pontos de restauração')
  const c = await read('crashes.list')
  log('falhas:', c?.items.length, '| despejos', c?.dumps, '| arquivos em Minidump:', ps('@(Get-ChildItem C:\\Windows\\Minidump -ErrorAction SilentlyContinue).Count'))
  if (c?.dumps === 'requires_admin') fail('os despejos continuam bloqueados')
  for (const i of c?.items.slice(0, 8) ?? []) log(' ', new Date(i.ts).toISOString().slice(0, 16), i.kind, i.severity, i.title, '|', i.code ?? '', i.driver ?? '')
  const s = await read('startup.list')
  log('inicialização:', s?.items.length, '| boot', s?.boot, '| com impacto medido', s?.items.filter((i) => i.impact).length)
  if (s?.impactNeedsAdmin) fail('o impacto da inicialização continua bloqueado')
  await read('cleaner.start')
  let k
  for (let i = 0; i < 240 && (!k || k.running); i++) {
    await sleep(500)
    k = await read('cleaner.status')
  }
  for (const i of k?.items ?? []) log('  limpeza:', i.title, mb(i.bytes), i.needsAdmin ? '| PEDE ADMIN' : '')
  const r = await read('app.restorePoints')
  log('pontos de restauração:', r?.points.length, 'no app,', ps('@(Get-ComputerRestorePoint -ErrorAction SilentlyContinue).Count'), 'no Windows | proteção ligada:', r?.enabled)
}

async function events() {
  log('\n== Latência, disco por programa e limites')
  let l
  for (let i = 0; i < 14; i++) {
    l = await read('latency.status')
    await sleep(1000)
  }
  save('latencia.json', l)
  log('latência:', l?.level, '| DPC máx.', l?.maxDpcUs, 'µs | ISR máx.', l?.maxIsrUs, 'µs | despertar', l?.maxWakeUs, 'µs |', l?.drivers.length, 'drivers')
  for (const d of l?.drivers.slice(0, 6) ?? []) log(' ', d.name, '|', d.description, '|', d.count, 'vezes, máx.', d.maxUs, 'µs')
  if (!l?.detailed || !l.drivers.length) fail('a latência por driver não apareceu')
  // O Windows entrega os eventos em lotes: se cada um não entrar na hora em que aconteceu, o gráfico alterna com zeros.
  const dpc = l?.series.dpc.slice(1) ?? []
  const empty = dpc.filter((v) => !v).length
  log('gráfico de latência:', dpc.length, 'intervalos,', empty, 'sem nenhum DPC')
  if (empty > dpc.length / 4) fail('o gráfico de latência tem buracos')

  // Uma gravação conhecida: 128 MB em cerca de 4 s, na pasta deste teste.
  await read('activity.status')
  const file = join(dir, 'gravacao.bin')
  const fd = openSync(file, 'w')
  const block = Buffer.alloc(8 << 20, 7)
  let best = 0
  for (let i = 0; i < 16; i++) {
    writeSync(fd, block)
    await sleep(230)
    if (i % 4 === 3) best = Math.max(best, (await read('activity.status'))?.apps.find((a) => a.pids.includes(process.pid))?.write ?? 0)
  }
  closeSync(fd)
  rmSync(file)
  const a = await read('activity.status')
  log('disco por programa: exato', a?.diskExact, '| gravação deste teste vista a', mb(best), 'por segundo (feita a cerca de 32 MB por segundo)')
  if (!a?.diskExact) fail('a leitura de disco por programa não é a exata')
  if (!best) fail('a gravação deste teste não apareceu')

  const t = await read('throttling.status')
  save('limites.json', t)
  for (const p of [t?.cpu, t?.gpu].filter(Boolean)) log(p.name, '| motivos conhecidos', p.known, p.why ?? '', '|', p.reasons.map((r) => `${r.limit}${r.active ? ' agora' : ''} ${r.seconds.toFixed(0)} s`).join(', '), '|', shown(p.temp), '°C', shown(p.clock), 'MHz', shown(p.power), 'W, limite', shown(p.powerLimit), 'W')
}

async function fps() {
  log('\n== Medidor de FPS')
  const p = spawn(resolve(frames), ['144', '16'], { stdio: ['ignore', 'pipe', 'inherit'] })
  let text = ''
  p.stdout.on('data', (d) => (text += d))
  const over = new Promise((r) => p.on('exit', r))
  log('overlay:', await read('overlay.set', { on: true }))
  let last = null
  let verdict = null
  while (p.exitCode === null && p.signalCode === null) {
    const b = await read('bottleneck.now')
    if (b?.fpsError) {
      fail(b.fpsError.message)
      break
    }
    if (b?.fps && b.process === 'quadros.exe') [last, verdict] = [b.fps, b]
    await Promise.race([sleep(500), over])
  }
  await over
  const real = text ? JSON.parse(text) : null
  log('entregue pelo programa:', real, '| medido:', last && { fps: +last.fps.toFixed(2), low1: last.low1 && +last.low1.toFixed(2) })
  log('diagnóstico:', verdict?.verdict, verdict?.text)
  if (!real || !last) fail('o medidor não viu o programa de teste')
  else if (!near(last.fps, real.fps, real.fps * 0.05) || !near(last.low1 ?? 0, real.low1, real.low1 * 0.15)) fail('o FPS medido difere do entregue')
  await read('overlay.set', { on: false })
}

// Sem o limite em vigor (`enforced.power.limit`): nos notebooks ele varia sozinho com o Dynamic Boost.
const smi = () => run('nvidia-smi', ['--query-gpu=name,power.limit,power.default_limit,clocks.max.graphics', '--format=csv,noheader'])

/** Clock e consumo típicos da placa NVIDIA com a GPU ocupada por inteiro. Só a segunda metade conta: a placa demora a mudar de ritmo. */
async function fullLoad() {
  const p = spawn(resolve(frames), ['carga', '6'], { stdio: 'ignore' })
  const over = new Promise((r) => p.on('exit', r))
  const seen = []
  while (p.exitCode === null && p.signalCode === null) {
    const [mhz, w] = run('nvidia-smi', ['--query-gpu=clocks.gr,power.draw', '--format=csv,noheader,nounits']).split(',').map(Number)
    seen.push({ mhz, w })
    await Promise.race([sleep(200), over])
  }
  const typical = (k) => {
    const half = seen.slice(seen.length >> 1).map((x) => x[k]).sort((a, b) => a - b)
    return half[half.length >> 1]
  }
  return { mhz: typical('mhz'), w: typical('w'), seen }
}

async function gpu() {
  log('\n== Limite da GPU')
  for (const g of (await read('tuning.status')) ?? []) {
    log(g.name, '|', g.limit ?? g.note, '|', g.levels.map((l) => `${l.id} ${l.value}`).join(', '))
    const level = g.levels.find((l) => l.id === 'silent' && l.value !== g.limit?.default)
    if (!g.limit || !level) continue
    // O driver não informa o limite de clock em vigor. A prova é o clock que a placa alcança com carga total.
    const clock = g.limit.unit === 'mhz'
    const before = smi()
    const free = clock && (await fullLoad())
    const set = (value) => read('tuning.set', { gpu: g.key, value, unit: g.limit.unit, keep: false }).then((r) => r?.find((x) => x.key === g.key))
    const now = await set(level.value)
    log('  com', level.value, g.limit.unit, '| no app', now?.limit.current, '|', smi())
    if (now && !near(now.limit.current, level.value, g.limit.step)) fail(`${g.name}: o limite não foi aplicado`)
    const held = clock && (await fullLoad())
    if (!clock) await sleep(1500)
    const back = await set(null)
    log('  devolvido:', back?.limit.current, '|', smi())
    if (smi() !== before || (back && !near(back.limit.current, g.limit.current, g.limit.step))) fail(`${g.name}: o limite não voltou ao original`)
    if (!clock) continue
    const after = await fullLoad()
    save('gpu.json', { antes: free.seen, limite: held.seen, depois: after.seen })
    const text = (x) => `${x.mhz} MHz e ${x.w} W`
    log('  com carga total:', text(free), 'antes,', text(held), 'com o limite,', text(after), 'depois')
    if (![free, held, after].every((x) => x.mhz > 0)) fail(`${g.name}: o nvidia-smi não informou o clock`)
    if (now && held.mhz > level.value + g.limit.step) fail(`${g.name}: a placa passou do limite de clock`)
    if (free.mhz <= level.value) log('  a placa não passa do limite nem sem ele: a conferência não prova nada')
    else if (after.mhz <= held.mhz + g.limit.step) fail(`${g.name}: o clock não voltou a subir`)
  }
}

async function fans() {
  log('\n== Ventoinhas')
  const first = await read('fans.status')
  log(first?.fans.length, 'controláveis |', first?.reason ?? '', '| fontes', first?.sources.map((s) => `${s.name} ${shown(s.temp)}`).join(', '))
  for (const f of first?.fans ?? []) {
    let top = 0
    await read('fans.identify', { id: f.id })
    for (let i = 0; i < 16; i++) {
      await sleep(500)
      const n = (await read('fans.status'))?.fans.find((x) => x.id === f.id)
      top = Math.max(top, n?.rpm ?? 0)
      if (n?.error) fail(`${f.name}: ${n.error}`)
    }
    log(' ', f.name, `[${f.hw}, ${f.control}]`, f.rpm, 'rpm antes,', top, 'rpm no teste')
    if (!(top > (f.rpm ?? 0) + 200)) fail(`${f.name}: a rotação não subiu`)
  }
  if (!first?.fans.length) return
  await sleep(8000)
  const end = await read('fans.status')
  log('  depois:', end?.fans.map((f) => `${f.name} ${f.rpm} rpm`).join(', '), '| motor ligado:', end?.running, '| pendências:', readdirSync(DATA).filter((n) => n.startsWith('fans_held')))
  if (end?.running) fail('o controle das ventoinhas não desligou sozinho')
}

/** Muda, confere e desfaz: o estado do Windows precisa voltar idêntico. */
async function trip(name, state, on, off) {
  const before = state()
  log(name, 'ligar:', await read(...on))
  await sleep(1000)
  const during = state()
  if (during === before) fail(`${name}: nada mudou no Windows`)
  await read(...off)
  await sleep(1000)
  if (state() !== before) fail(`${name}: o estado não voltou ao original`)
  else log(name, 'desfeito, estado idêntico ao original')
}

async function changes() {
  log('\n== Ajustes do Windows')
  const hags = (await read('optimizer.status'))?.find((r) => r.id === 'hags')
  log('HAGS:', hags)
  const key = () => run('reg', ['query', 'HKLM\\SYSTEM\\CurrentControlSet\\Control\\GraphicsDrivers', '/v', 'HwSchMode'])
  if (hags && !hags.reason) await trip('HAGS', key, ['optimizer.set', { tweaks: ['hags'], on: !hags.on }], ['optimizer.undo', { tweak: 'hags' }])
  const power = () => `${run('powercfg', ['/qh', 'SCHEME_CURRENT', 'SUB_PROCESSOR'])}\n${smi()}`
  await trip('Modo Eco', power, ['eco.set', { on: true, level: 'light' }], ['eco.set', { on: false }])
}

console.log('Teste do modo completo do alkaline. Leva cerca de 3 minutos e devolve tudo ao original. Não feche esta janela.\n')
try {
  const info = await read('app.info')
  if (!info?.elevated) throw new Error('abra o terminal como Administrador')
  log('versão', info.version, '|', new Date().toLocaleString('pt-BR'))
  for (const part of [sensors, disks, history, events, fps, gpu, fans, changes]) {
    const t = performance.now()
    await part().catch((e) => fail(e.stack ?? String(e)))
    log(`(${((performance.now() - t) / 1000).toFixed(0)} s)`)
  }
  // Se um passo parou no meio, o que ele mudou é devolvido aqui.
  const active = ((await read('app.changes')) ?? []).filter((e) => e.status === 'applied').map((e) => e.title)
  if (active.length) fail('alterações ainda ativas, devolvidas agora:', active, await api('app.revertAll'))
} catch (e) {
  fail(e.message)
} finally {
  app.stdin.end()
  const code = await Promise.race([closed, sleep(20000).then(() => 'não fechou em 20 s')])
  await sleep(1500)
  const left = `${run('logman', ['query', '-ets'])}\n${run('tasklist', ['/fo', 'csv', '/nh'])}`.split(/\r?\n/).filter((l) => /alkaline/i.test(l))
  log('\nfim: código', code, '| sobras:', left)
  if (code !== 0) app.kill()
  log(failures ? `${failures} falhas` : 'Tudo certo.')
  console.log('\nPronto. Esta janela fecha sozinha.')
}
await sleep(4000)
process.exit(failures ? 1 : 0)
