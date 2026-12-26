// Tests the sensors component with a fake board, so no fan of this PC is touched. Needs the .NET SDK, and Mono outside
// of Windows. Takes about half a minute.
//   node scripts/test-sensors.mjs
import { spawn, spawnSync } from 'node:child_process'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const project = fileURLToPath(new URL('../sidecar/test/test.csproj', import.meta.url))
const windows = process.platform === 'win32'
const nap = (seconds) => new Promise((done) => setTimeout(done, seconds * 1000))

if (!windows && spawnSync('mono', ['--version']).error) {
  console.log('skipped: this test needs Mono outside of Windows')
  process.exit(0)
}

const out = mkdtempSync(join(tmpdir(), 'alkaline-sensors-'))
const build = spawnSync('dotnet', ['build', project, '-c', 'Release', '-o', out, '--nologo', '-v', 'quiet'], { encoding: 'utf8', env: { ...process.env, DOTNET_CLI_TELEMETRY_OPTOUT: '1' } })
if (build.status !== 0) {
  console.log(build.stdout || build.error?.message)
  rmSync(out, { recursive: true, force: true })
  process.exit(1)
}

/**
 * Opens the component with a board that takes `ms` for each reading, sends the orders and returns what the fan did. How
 * else the board behaves is in `sidecar/test/FakeBoard.cs`.
 */
async function run(ms, orders, board = {}) {
  const exe = join(out, 'fake-sensors.exe')
  const p = spawn(windows ? exe : 'mono', windows ? [] : [exe], { env: { ...process.env, FAKE_READ_MS: String(ms), ...board } })
  let [fan, said] = ['', '']
  p.stderr.on('data', (b) => (fan += b))
  p.stdout.on('data', (b) => (said += b))
  const send = (order) => p.stdin.write(`${JSON.stringify(order)}\n`)
  const ended = new Promise((done) => p.on('exit', done))
  send({ cmd: 'interval', ms: 500 })
  /** Until the board gets something, for at most 20 s: on a busy PC the component takes longer to start. */
  const until = async (order) => {
    for (let i = 0; i < 400 && !fan.includes(order); i++) await nap(0.05)
  }
  await orders(send, until)
  p.stdin.end()
  const start = Date.now()
  const code = await ended
  const lines = said.trim().split(/\r?\n/).map((l) => JSON.parse(l))
  const errors = lines.filter((l) => l.type === 'error').map((l) => l.code)
  return { code, end: (Date.now() - start) / 1000, readings: lines.filter((l) => l.type === 'data').length, errors, fan: fan.trim().split(/\r?\n/).map((l) => [Number(l.split(' ')[0]), l.slice(l.indexOf(' ') + 1)]) }
}

const id = '/lpc/fake/control/0'
const set = (value) => ({ cmd: 'set', id, value })
const names = (r) => r.fan.map((x) => x[1]).join(', ')
const checks = []
const check = (name, ok, r) => checks.push([name, ok, r])

/** Changes the fan, gives it back, changes it again and closes. */
const usual = async (send) => {
  await nap(1)
  send(set(55))
  await nap(2)
  send({ cmd: 'default', id })
  await nap(1)
  send(set(20))
  await nap(1)
}
// The library writes the last speed again before the new one.
const expected = 'set 0, set 55, default, set 55, set 20, default, closed'

await Promise.all([
  run(20, usual).then((r) => check('a quick board follows the orders and gives the fan back', r.code === 0 && names(r) === expected && r.readings > 5, r)),
  // Each reading takes longer than the pace: the orders used to wait forever, and the fan stayed at the last speed.
  run(700, usual).then((r) => check('a slow board does the same', r.code === 0 && names(r) === expected && r.readings > 3, r)),
  run(20, async (send) => {
    await nap(1)
    send(set(55))
    await nap(23)
  }).then((r) => check('an order that nobody renews ends after 20 seconds', names(r) === 'set 0, set 55, default, closed' && r.fan[2][0] - r.fan[1][0] >= 20, r)),
  // The library waits 10 ms for the bus, and then does nothing without telling: the fan stayed at the last speed for good.
  run(20, usual, { FAKE_BUSY_MS: '300' }).then((r) => check('with the bus in use by another program, no order is lost', r.code === 0 && names(r) === expected && !r.errors.length, r)),
  run(20, async (send) => {
    await nap(1)
    send(set(55))
    await nap(9)
    send({ cmd: 'default', id })
    await nap(9)
  }, { FAKE_BUSY_MS: '2500' }).then((r) => check('an order that has to wait too long for the bus is told, and tried again', r.code === 0 && names(r) === 'set 0, set 55, default, closed' && r.errors.includes('busy'), r)),
  run(20, async (send, until) => {
    send(set(55))
    await until('set 55')
    // The next reading, half a second later, is the one that never ends.
    await nap(1)
  }, { FAKE_HANG: '1' }).then((r) => check('a reading that never ends leaves no fan at the last speed', names(r) === 'set 0, set 55, default' && r.end < 6, r)),
  // The fake board refuses 13% after it took the control of the fan.
  run(20, async (send) => {
    await nap(1)
    send(set(13))
    await nap(1)
  }).then((r) => check('a fan that the board took and then refused is given back', names(r) === 'set 0, set 13, default, closed', r)),
])
rmSync(out, { recursive: true, force: true })
for (const [name, ok, r] of checks) console.log(ok ? 'ok    ' : 'FAILED', name, ok ? '' : JSON.stringify(r))
process.exit(checks.every((c) => c[1]) ? 0 : 1)
