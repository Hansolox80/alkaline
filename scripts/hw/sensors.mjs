// Runs the sensors component on its own and sums up what it reads. Read-only: no fan receives an order.
//   node scripts/hw/sensors.mjs <alkaline-sensors.exe>
// Without Admin it opens and answers, with fewer sensors. It proves that the .NET of Windows loads everything.
import { spawn } from 'node:child_process'
import { createInterface } from 'node:readline'

const [cmd, ...args] = process.argv.slice(2)
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const started = performance.now()
const p = spawn(cmd, [...args, String(process.pid)], { stdio: ['pipe', 'pipe', 'inherit'] })
const lines = []
createInterface({ input: p.stdout }).on('line', (l) => {
  const d = JSON.parse(l)
  if (!lines.length) console.log(`first answer in ${Math.round(performance.now() - started)} ms`)
  lines.push(d)
})
const end = new Promise((r) => p.on('exit', (code) => r(code)))

await sleep(9000)
const alive = p.exitCode === null
const of = (type) => lines.filter((l) => Object.values(l).includes(type))
for (const l of lines.filter((l) => !('sensors' in l)).slice(0, 5)) console.log(JSON.stringify(l))
const data = lines.filter((l) => 'sensors' in l)
const last = data.at(-1)
console.log(`${data.length} readings, process ${alive ? 'open' : `ended with exit code ${p.exitCode}`}, ${of('error').length} errors`)
if (last) {
  const hw = Map.groupBy(last.sensors, (s) => s.hw)
  for (const [name, list] of hw) {
    const known = list.filter((s) => s.value !== null)
    console.log(`  ${name}: ${known.length} of ${list.length} with a value | ${known.slice(0, 6).map((s) => `${s.name} ${s.type} ${s.value}`).join(' | ')}`)
  }
  console.log(`  controllable fans: ${last.controls.length}, memory timings: ${last.timings.map((t) => t.text).join('; ') || 'none'}`)
}
// Closing the input is the sign that alkaline is gone: the component has to end on its own.
const t = performance.now()
p.stdin.end()
const code = await Promise.race([end, sleep(6000).then(() => 'did not end in 6 s')])
console.log(`end: exit code ${code} in ${Math.round(performance.now() - t)} ms`)
if (code !== 0) p.kill()
process.exit(code === 0 && data.length ? 0 : 1)
