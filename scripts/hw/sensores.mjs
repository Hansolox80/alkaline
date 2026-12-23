// Roda o componente de sensores sozinho e resume o que ele lê. Só leitura: nenhuma ventoinha recebe ordem.
//   node scripts/hw/sensores.mjs <alkaline-sensors.exe>
// Sem Admin ele abre e responde, com menos sensores. Serve para provar que o .NET do Windows carrega tudo.
import { spawn } from 'node:child_process'
import { createInterface } from 'node:readline'

const [cmd, ...args] = process.argv.slice(2)
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const started = performance.now()
const p = spawn(cmd, [...args, String(process.pid)], { stdio: ['pipe', 'pipe', 'inherit'] })
const lines = []
createInterface({ input: p.stdout }).on('line', (l) => {
  const d = JSON.parse(l)
  if (!lines.length) console.log(`primeira resposta em ${Math.round(performance.now() - started)} ms`)
  lines.push(d)
})
const end = new Promise((r) => p.on('exit', (code) => r(code)))

await sleep(9000)
const alive = p.exitCode === null
const of = (type) => lines.filter((l) => Object.values(l).includes(type))
for (const l of lines.filter((l) => !('sensors' in l)).slice(0, 5)) console.log(JSON.stringify(l))
const data = lines.filter((l) => 'sensors' in l)
const last = data.at(-1)
console.log(`${data.length} leituras, processo ${alive ? 'aberto' : `encerrado com o código ${p.exitCode}`}, ${of('error').length} erros`)
if (last) {
  const hw = Map.groupBy(last.sensors, (s) => s.hw)
  for (const [name, list] of hw) {
    const known = list.filter((s) => s.value !== null)
    console.log(`  ${name}: ${known.length} de ${list.length} com valor | ${known.slice(0, 6).map((s) => `${s.name} ${s.type} ${s.value}`).join(' | ')}`)
  }
  console.log(`  ventoinhas controláveis: ${last.controls.length}, tempos da memória: ${last.timings.map((t) => t.text).join('; ') || 'nenhum'}`)
}
// Fechar a entrada é o aviso de que o alkaline saiu: ele precisa terminar sozinho.
const t = performance.now()
p.stdin.end()
const code = await Promise.race([end, sleep(6000).then(() => 'não terminou em 6 s')])
console.log(`fim: código ${code} em ${Math.round(performance.now() - t)} ms`)
if (code !== 0) p.kill()
process.exit(code === 0 && data.length ? 0 : 1)
