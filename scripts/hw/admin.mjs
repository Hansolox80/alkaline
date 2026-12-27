// Full Mode: checks on the validation PC what only works as Administrator.
//   node scripts/hw/admin.mjs <alkaline.exe> <frames.exe> [output folder] [--allow-changes] [--only=fps] [--skip=fps]     in an Administrator terminal
// `frames.exe` comes from `cargo build --release --example frames`.
// With --allow-changes and the go-ahead of the owner of the PC, it also changes Windows, undoes each change and checks that nothing was
// left: the limit of each GPU, one fan at a time at 100% for 6 s, each setting of the Optimization tab, Eco Mode, and the tools: DNS, a
// service, the savings of the network card, the standby memory and TRIM on the drive of Windows. Hibernation only goes in with
// --hibernation, because it deletes a file of several GB and writes it again.
// --only=<part> runs a single part: sensors, disks, history, events, fps, gpu, fans, changes, tools or hibernation. --skip=<parts>, with
// commas, leaves some out: fps needs its window in front of the person.
// It talks to the app through standard input and output: no port is open while the app runs as Admin.
import { spawn, spawnSync } from 'node:child_process'
import { appendFileSync, closeSync, mkdirSync, openSync, readdirSync, rmSync, writeFileSync, writeSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { createInterface } from 'node:readline'

const words = process.argv.slice(2)
const [exe, frames, out = 'alkaline-admin'] = words.filter((w) => !w.startsWith('--'))
const allowed = words.includes('--allow-changes')
const only = words.find((w) => w.startsWith('--only='))?.slice(7)
const skip = words.find((w) => w.startsWith('--skip='))?.slice(7).split(',') ?? []
const dir = resolve(out)
const DATA = join(dir, 'data')
const REPORT = join(dir, 'report.txt')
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
  log('FAILED', ...a)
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
closed.then(() => waiting.splice(0).forEach((r) => r({ error: { message: 'the app closed' } })))
createInterface({ input: app.stdout }).on('line', (l) => waiting.shift()?.(JSON.parse(l)))
const api = (cmd, args = null) =>
  new Promise((r) => {
    if (app.exitCode !== null) return r({ error: { message: 'the app closed' } })
    waiting.push(r)
    app.stdin.write(`${JSON.stringify({ cmd, args })}\n`)
  })
/** Answer of the backend; an error becomes a failure in the report and `null`. */
const read = async (cmd, args) => {
  const r = await api(cmd, args)
  if (r?.error) return fail(`${cmd}: ${r.error.message}`) ?? null
  return r
}

async function sensors() {
  log('\n== Deep sensors')
  await sleep(15000)
  for (const p of (await read('sensors.providers')) ?? []) {
    log(p.id, p.state, '|', p.detail)
    // Without the PawnIO driver, the deep sensors component says so and the rest goes on.
    if (p.state === 'requires_admin' || p.state === 'failed') fail(`the source ${p.id} is not active`)
  }
  const rows = (await read('sensors.list')) ?? []
  save('sensors.json', rows)
  for (const [source, list] of Map.groupBy(rows, (r) => r.source)) log(source, `${list.filter((r) => num(r.value) !== null).length} of ${list.length} with a value`)
  for (const r of rows) {
    if (['load', 'data', 'throughput'].includes(r.kind)) continue
    log(' ', r.kind, '|', r.hw, '|', r.name, '|', shown(r.value), r.unit)
    const v = num(r.value)
    if (r.kind === 'temperature' && v !== null && !(v > 0 && v < 115)) fail(`impossible temperature in ${r.hw} ${r.name}: ${v}`)
  }
  const live = await read('app.live', { since: 0 })
  save('now.json', live?.snapshot)
  log('CPU:', shown(live?.snapshot.cpu.temp), '°C,', shown(live?.snapshot.cpu.powerW), 'W')
  const memory = (await read('system.info'))?.memory
  log('RAM timings:', memory?.timings.map((t) => `${t.slot} ${t.text}`).join('; ') || 'none')
}

async function disks() {
  log('\n== Drive health')
  const windows = JSON.parse(ps('ConvertTo-Json -Compress @(Get-PhysicalDisk | ForEach-Object { $c = $_ | Get-StorageReliabilityCounter; [pscustomobject]@{ id = [int]$_.DeviceId; temp = $c.Temperature; wear = $c.Wear; hours = $c.PowerOnHours } })') || '[]')
  for (const { disk, smart } of (await read('disks.list', { force: true }))?.disks ?? []) {
    log(disk.model, '|', smart.status, '| life', shown(smart.lifePct), '% | temp', shown(smart.temp), '°C | hours', shown(smart.hours), '| written', num(smart.written) === null ? shown(smart.written) : `${(num(smart.written) / 1e12).toFixed(1)} TB`, '| errors', shown(smart.errors), '|', smart.source)
    const w = windows.find((w) => w.id === disk.index)
    log('  in Windows:', w)
    if (num(smart.lifePct) === null) fail(`${disk.model}: no remaining life even as Administrator`)
    // On some SSDs Windows answers zero wear without having read anything, and then it doesn't report the hours either.
    if (w?.hours && w.wear != null && num(smart.lifePct) !== null && !near(100 - w.wear, num(smart.lifePct), 1)) fail(`${disk.model}: the remaining life differs from Windows`)
    if (w?.temp && num(smart.temp) !== null && !near(w.temp, num(smart.temp), 5)) fail(`${disk.model}: the temperature differs from Windows`)
    if (w?.hours && num(smart.hours) !== null && !near(w.hours, num(smart.hours), 2)) fail(`${disk.model}: the hours differ from Windows`)
  }
}

async function history() {
  log('\n== Crashes, startup, cleaning and restore points')
  const c = await read('crashes.list')
  log('crashes:', c?.items.length, '| dumps', c?.dumps, '| files in Minidump:', ps('@(Get-ChildItem C:\\Windows\\Minidump -ErrorAction SilentlyContinue).Count'))
  if (c?.dumps === 'requires_admin') fail('the dumps are still blocked')
  for (const i of c?.items.slice(0, 8) ?? []) log(' ', new Date(i.ts).toISOString().slice(0, 16), i.kind, i.severity, i.title, '|', i.code ?? '', i.driver ?? '')
  const s = await read('startup.list')
  log('startup:', s?.items.length, '| boot', s?.boot, '| with measured impact', s?.items.filter((i) => i.impact).length)
  if (s?.impactNeedsAdmin) fail('the startup impact is still blocked')
  await read('cleaner.start')
  let k
  for (let i = 0; i < 240 && (!k || k.running); i++) {
    await sleep(500)
    k = await read('cleaner.status')
  }
  for (const i of k?.items ?? []) log('  cleaning:', i.title, mb(i.bytes), i.needsAdmin ? '| NEEDS ADMIN' : '')
  const r = await read('app.restorePoints')
  log('restore points:', r?.points.length, 'in the app,', ps('@(Get-ComputerRestorePoint -ErrorAction SilentlyContinue).Count'), 'in Windows | protection on:', r?.enabled)
}

async function events() {
  log('\n== Latency, drive usage by program and limits')
  let l
  for (let i = 0; i < 14; i++) {
    l = await read('latency.status')
    await sleep(1000)
  }
  save('latency.json', l)
  log('latency:', l?.level, '| max DPC', l?.maxDpcUs, 'µs | max ISR', l?.maxIsrUs, 'µs | wake-up', l?.maxWakeUs, 'µs |', l?.drivers.length, 'drivers')
  for (const d of l?.drivers.slice(0, 6) ?? []) log(' ', d.name, '|', d.description, '|', d.count, 'times, max', d.maxUs, 'µs')
  if (!l?.detailed || !l.drivers.length) fail('the latency by driver did not show up')
  // Windows delivers the events in batches: if each one isn't placed at the time it happened, the chart alternates with zeros.
  const dpc = l?.series.dpc.slice(1) ?? []
  const empty = dpc.filter((v) => !v).length
  log('latency chart:', dpc.length, 'intervals,', empty, 'without any DPC')
  if (empty > dpc.length / 4) fail('the latency chart has holes')

  // A known write: 128 MB in about 4 s, in the folder of this test.
  await read('activity.status')
  const file = join(dir, 'write.bin')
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
  log('drive usage by program: exact', a?.diskExact, '| the write of this test was seen at', mb(best), 'per second (done at about 32 MB per second)')
  if (!a?.diskExact) fail('the drive usage by program is not the exact one')
  if (!best) fail('the write of this test did not show up')

  const t = await read('throttling.status')
  save('limits.json', t)
  for (const p of [t?.cpu, t?.gpu].filter(Boolean)) log(p.name, '| known reasons', p.known, p.why ?? '', '|', p.reasons.map((r) => `${r.limit}${r.active ? ' now' : ''} ${r.seconds.toFixed(0)} s`).join(', '), '|', shown(p.temp), '°C', shown(p.clock), 'MHz', shown(p.power), 'W, limit', shown(p.powerLimit), 'W')
}

async function fps() {
  log('\n== FPS meter')
  console.log('Click on the small window that opens and leave it in front for about 20 seconds.')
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
    if (b?.fps && b.process === 'frames.exe') [last, verdict] = [b.fps, b]
    await Promise.race([sleep(500), over])
  }
  await over
  const real = text ? JSON.parse(text) : null
  log('delivered by the program:', real, '| measured:', last && { fps: +last.fps.toFixed(2), low1: last.low1 && +last.low1.toFixed(2) })
  log('verdict:', verdict?.verdict, verdict?.text)
  if (real && real.front < 0.9) fail(`the test window was in front only ${Math.round(real.front * 100)}% of the time: click on it when it opens. This says nothing about the meter`)
  else if (!real || !last) fail('the meter did not see the test program')
  else if (!near(last.fps, real.fps, real.fps * 0.05) || !near(last.low1 ?? 0, real.low1, real.low1 * 0.15)) fail('the measured FPS differs from the delivered one')
  await read('overlay.set', { on: false })
}

// Without the limit in effect (`enforced.power.limit`): on laptops it changes by itself with Dynamic Boost.
const smi = () => run('nvidia-smi', ['--query-gpu=name,power.limit,power.default_limit,clocks.max.graphics', '--format=csv,noheader'])

/** Typical clock and power of the NVIDIA card with the GPU fully busy. Only the second half counts: the card takes a while to change pace. */
async function fullLoad() {
  const p = spawn(resolve(frames), ['load', '6'], { stdio: 'ignore' })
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
  log('\n== GPU limit')
  for (const g of (await read('tuning.status')) ?? []) {
    log(g.name, '|', g.limit ?? g.note, '|', g.levels.map((l) => `${l.id} ${l.value}`).join(', '))
    const level = g.levels.find((l) => l.id === 'silent' && l.value !== g.limit?.default)
    if (!g.limit || !level) continue
    // The driver doesn't report the clock limit in effect. The proof is the clock that the card reaches at full load.
    const clock = g.limit.unit === 'mhz'
    const before = smi()
    const free = clock && (await fullLoad())
    const set = (value) => read('tuning.set', { gpu: g.key, value, unit: g.limit.unit, keep: false }).then((r) => r?.find((x) => x.key === g.key))
    const now = await set(level.value)
    log('  with', level.value, g.limit.unit, '| in the app', now?.limit.current, '|', smi())
    if (now && !near(now.limit.current, level.value, g.limit.step)) fail(`${g.name}: the limit was not applied`)
    const held = clock && (await fullLoad())
    if (!clock) await sleep(1500)
    const back = await set(null)
    log('  given back:', back?.limit.current, '|', smi())
    if (smi() !== before || (back && !near(back.limit.current, g.limit.current, g.limit.step))) fail(`${g.name}: the limit did not go back to the original`)
    if (!clock) continue
    const after = await fullLoad()
    save('gpu.json', { before: free.seen, limited: held.seen, after: after.seen })
    const text = (x) => `${x.mhz} MHz and ${x.w} W`
    log('  at full load:', text(free), 'before,', text(held), 'with the limit,', text(after), 'afterwards')
    if (![free, held, after].every((x) => x.mhz > 0)) fail(`${g.name}: nvidia-smi did not report the clock`)
    if (now && held.mhz > level.value + g.limit.step) fail(`${g.name}: the card went over the clock limit`)
    if (free.mhz <= level.value) log('  the card stays below the limit even without it: this check proves nothing')
    else if (after.mhz <= held.mhz + g.limit.step) fail(`${g.name}: the clock did not go up again`)
  }
}

async function fans() {
  log('\n== Fans')
  const first = await read('fans.status')
  log(first?.fans.length, 'controllable |', first?.reason ?? '', '| sources', first?.sources.map((s) => `${s.name} ${shown(s.temp)}`).join(', '))
  for (const f of first?.fans ?? []) {
    let top = 0
    await read('fans.identify', { id: f.id })
    for (let i = 0; i < 16; i++) {
      await sleep(500)
      const n = (await read('fans.status'))?.fans.find((x) => x.id === f.id)
      top = Math.max(top, n?.rpm ?? 0)
      if (n?.error) fail(`${f.name}: ${n.error}`)
    }
    log(' ', f.name, `[${f.hw}, ${f.control}]`, f.rpm, 'rpm before,', top, 'rpm in the test')
    if (!(top > (f.rpm ?? 0) + 200)) fail(`${f.name}: the speed did not go up`)
  }
  if (!first?.fans.length) return
  await sleep(8000)
  const end = await read('fans.status')
  log('  afterwards:', end?.fans.map((f) => `${f.name} ${f.rpm} rpm`).join(', '), '| engine running:', end?.running, '| left pending:', readdirSync(DATA).filter((n) => n.startsWith('fans_held')))
  if (end?.running) fail('the fan control did not turn itself off')
}

/** Changes, checks and undoes: the state of Windows has to come back identical. */
async function trip(name, state, on, off) {
  const before = state()
  log(name, 'turn on:', await read(...on))
  await sleep(1000)
  const during = state()
  if (during === before) fail(`${name}: nothing changed in Windows`)
  await read(...(typeof off === 'function' ? await off() : off))
  await sleep(1000)
  const after = state()
  if (after === before) return log(name, 'undone, state identical to the original')
  fail(`${name}: the state did not go back to the original`)
  const [a, b] = [before, after].map((t) => t.split(/\r?\n/))
  for (let i = 0; i < Math.max(a.length, b.length); i++) if (a[i] !== b[i]) log(`  line ${i + 1}: ${a[i] ?? '(none)'} -> ${b[i] ?? '(none)'}`)
  save(`${name}.json`, { before, during, after })
}

async function changes() {
  log('\n== Windows tweaks')
  const power = () => `${run('powercfg', ['/getactivescheme'])}\n${run('powercfg', ['/qh', 'SCHEME_CURRENT'])}\n${smi()}`
  for (const r of (await read('optimizer.status'))?.tweaks ?? []) {
    const other = r.choices.find((c) => c.id !== r.value)
    // Turning hibernation off deletes a file of several GB and writes it again.
    if (r.fixed || r.changed || r.id === 'hibernation' || !other) continue
    const items = [{ id: r.id, value: other.id }]
    const [plan] = (await read('optimizer.preview', { items })) ?? []
    if (!plan?.lines.length) continue
    log(r.id, plan.lines.map((l) => `${l.what}: ${l.before} -> ${l.after}`))
    // Asked to Windows itself, not to the app.
    const keys = plan.lines.filter((l) => l.place).map((l) => ['query', l.place, '/v', l.what])
    // Some settings are a part of the text of a value with another name: there, the whole key.
    const state = () => (keys.length ? keys.map((k) => run('reg', k) || run('reg', k.slice(0, 2))).join('\n') : [power(), ...['Mouse', 'Accessibility'].map((k) => run('reg', ['query', `HKCU\\Control Panel\\${k}`, '/s']))].join('\n'))
    // Memory compression only changes when Windows restarts, and only this command knows what was chosen.
    if (r.id === 'memory_compression') await trip(r.id, () => ps('(Get-MMAgent).MemoryCompression'), ['optimizer.set', { items }], ['optimizer.undo', { tweak: r.id }])
    else await trip(r.id, state, ['optimizer.set', { items }], ['optimizer.undo', { tweak: r.id }])
  }
  await trip('Eco Mode', power, ['eco.set', { on: true, level: 'light' }], ['eco.set', { on: false }])
}

async function tools() {
  log('\n== Optimization tools')
  const memory = await read('optimizer.emptyStandby')
  log('standby memory:', mb(memory?.before?.standby ?? 0), 'before,', mb(memory?.after?.standby ?? 0), 'after')
  if (!(memory?.after?.standby < memory?.before?.standby)) fail('the standby memory did not shrink')

  const drive = (await read('optimizer.drives'))?.drives.find((d) => !d.reason && d.letter.startsWith((process.env.SystemDrive ?? 'C:')[0]))
  if (drive) {
    await read('optimizer.trim', { letters: [drive.letter] })
    let job
    for (let i = 0; i < 600 && (!job || job.running); i++) {
      await sleep(500)
      job = await read('optimizer.trimJob')
    }
    log('TRIM:', job?.runs)
    if (job?.runs[0]?.step !== 'done') fail('TRIM did not finish')
  }

  /** What undoes the change that a list shows now. */
  const undo = (find) => async () => ['app.revert', { id: (await find())?.changed?.id }]
  const dns = await read('optimizer.dns')
  log('DNS:', dns?.connection, '|', dns?.choice, dns?.servers, dns?.reason ?? '')
  if (dns && !dns.reason) {
    const servers = () => ps('Get-DnsClientServerAddress | Sort-Object InterfaceIndex, AddressFamily | ForEach-Object { "$($_.InterfaceAlias) $($_.AddressFamily) $($_.ServerAddresses)" }')
    await trip('DNS', servers, ['optimizer.setDns', { choice: dns.choice === 'quad9' ? 'cloudflare' : 'quad9' }], undo(() => read('optimizer.dns')))
  }

  const services = async () => (await read('optimizer.services'))?.services ?? []
  const service = (await services()).find((s) => !s.running && !s.changed && s.start === 'manual')
  if (service) {
    const start = () => run('reg', ['query', `HKLM\\SYSTEM\\CurrentControlSet\\Services\\${service.name}`])
    await trip(`service ${service.name}`, start, ['optimizer.setService', { name: service.name, start: 'disabled' }], undo(async () => (await services()).find((s) => s.name === service.name)))
  }

  // The card restarts to take the change, and the network with it, for a few seconds.
  const card = (await read('optimizer.cards'))?.find((c) => c.savings.some((x) => x.on))
  if (card) {
    const options = card.savings.filter((x) => x.on).map((x) => x.id)
    const state = () => run('reg', ['query', 'HKLM\\SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e972-e325-11ce-bfc1-08002be10318}', '/s'])
    await trip(`network card ${card.name}`, state, ['optimizer.setCard', { card: card.id, options, saving: false }], ['optimizer.setCard', { card: card.id, options, saving: true }])
  }
}

async function hibernation() {
  log('\n== Hibernation')
  const row = (await read('optimizer.status'))?.tweaks.find((r) => r.id === 'hibernation')
  const other = row?.choices.find((c) => c.id !== row.value)
  if (!row || row.fixed || row.changed || !other) return log('nothing to change:', row)
  const drive = process.env.SystemDrive ?? 'C:'
  const free = Number(ps(`(Get-PSDrive ${drive[0]}).Free`))
  if (free < 40e9) return log('skipped: only', mb(free), 'free, and Windows needs room to write the file again')
  // `HiberFileSize` and the date of the file change by themselves. The size, the kind and what the PC can do have to come back.
  const state = () =>
    [
      ...['HibernateEnabled', 'HiberFileSizePercent', 'HiberFileType'].map((v) => run('reg', ['query', 'HKLM\\SYSTEM\\CurrentControlSet\\Control\\Power', '/v', v])),
      run('reg', ['query', 'HKLM\\SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Power', '/v', 'HiberbootEnabled']),
      ps(`(Get-Item -Force ${drive}\\hiberfil.sys -ErrorAction SilentlyContinue).Length`),
      run('powercfg', ['/a']),
    ].join('\n')
  await trip('hibernation', state, ['optimizer.set', { items: [{ id: 'hibernation', value: other.id }] }], ['optimizer.undo', { tweak: 'hibernation' }])
}

console.log('Test of the Full Mode of alkaline. It takes about 3 minutes and puts everything back. Do not close this window.\n')
try {
  const info = await read('app.info')
  if (!info?.elevated) throw new Error('open the terminal as Administrator')
  log('version', info.brand.version, '|', new Date().toISOString())
  if (!allowed) log('skipped: the GPU limit, the fans and the Windows tweaks change the PC (--allow-changes)')
  const deep = words.includes('--hibernation') ? [hibernation] : []
  for (const part of [sensors, disks, history, events, fps, ...(allowed ? [gpu, fans, changes, tools, ...deep] : [])]) {
    if ((only && part.name !== only) || skip.includes(part.name)) continue
    const t = performance.now()
    await part().catch((e) => fail(e.stack ?? String(e)))
    log(`(${((performance.now() - t) / 1000).toFixed(0)} s)`)
  }
  // If a step stopped halfway, what it changed is put back here.
  const active = ((await read('app.changes')) ?? []).filter((e) => e.status === 'applied').map((e) => e.title)
  if (active.length) fail('changes still active, put back now:', active, await api('app.revertAll'))
} catch (e) {
  fail(e.message)
} finally {
  app.stdin.end()
  const code = await Promise.race([closed, sleep(20000).then(() => 'did not close in 20 s')])
  await sleep(1500)
  const left = `${run('logman', ['query', '-ets'])}\n${run('tasklist', ['/fo', 'csv', '/nh'])}`.split(/\r?\n/).filter((l) => /alkaline/i.test(l))
  log('\nend: exit code', code, '| left behind:', left)
  if (code !== 0) app.kill()
  log(failures ? `${failures} failures` : 'All good.')
  console.log('\nDone. This window closes by itself.')
}
await sleep(4000)
process.exit(failures ? 1 : 0)
