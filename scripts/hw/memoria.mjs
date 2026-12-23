// Memória privada e CPU da janela aberta, por tipo de processo, com variações de argumentos do WebView2.
//   node scripts/hw/memoria.mjs <alkaline.exe> [nome=argumentos...]
// Sem variações na linha de comando, usa a lista abaixo. Não altera nada no Windows.
import { spawn, spawnSync } from 'node:child_process'
import { mkdtempSync } from 'node:fs'
import { cpus, tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

const [exe, ...extra] = process.argv.slice(2)
const VARIANTS = extra.length
  ? extra.map((e) => [e.slice(0, e.indexOf('=')), e.slice(e.indexOf('=') + 1)])
  : [
      ['atual', ''],
      ['semi-space', '--js-flags=--max-semi-space-size=1'],
      ['tamanho', '--js-flags="--optimize-for-size --max-semi-space-size=1"'],
      ['lite', '--js-flags=--lite-mode'],
      ['gpu-no-processo', '--in-process-gpu'],
      ['rede-no-processo', '--enable-features=NetworkServiceInProcess2'],
      ['sem-crashpad', '--disable-breakpad --disable-crash-reporter'],
    ]
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const ps = (c) => spawnSync('powershell', ['-NoProfile', '-Command', `[Console]::OutputEncoding=[Text.Encoding]::UTF8; ${c}`], { encoding: 'utf8', maxBuffer: 1 << 26 }).stdout

function processes(root) {
  const all = JSON.parse(ps('Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,Name,CommandLine | ConvertTo-Json -Compress'))
  const perf = new Map(JSON.parse(ps('Get-CimInstance Win32_PerfRawData_PerfProc_Process | Select-Object IDProcess,WorkingSetPrivate,PercentProcessorTime | ConvertTo-Json -Compress')).map((p) => [p.IDProcess, p]))
  const mine = new Set([root])
  for (let grew = true; grew; ) {
    grew = false
    for (const p of all) if (!mine.has(p.ProcessId) && mine.has(p.ParentProcessId)) grew = !!mine.add(p.ProcessId)
  }
  return all
    .filter((p) => mine.has(p.ProcessId) && perf.has(p.ProcessId))
    .map((p) => {
      const type = /--type=([\w-]+)/.exec(p.CommandLine ?? '')?.[1]
      const sub = /--utility-sub-type=([\w.]+)/.exec(p.CommandLine ?? '')?.[1]?.split('.').at(-1)
      const w = perf.get(p.ProcessId)
      return { pid: p.ProcessId, name: p.Name.startsWith('msedge') ? (sub ?? type ?? 'navegador') : p.Name, mb: Number(w.WorkingSetPrivate) / 1048576, cpu: Number(w.PercentProcessorTime) }
    })
}

for (const [name, args] of VARIANTS) {
  const app = spawn(resolve(exe), args ? ['--webview-args', args] : [], { env: { ...process.env, ALKALINE_DATA_DIR: mkdtempSync(join(tmpdir(), 'alkaline-mem-')) }, stdio: 'ignore' })
  await sleep(25000)
  const a = processes(app.pid)
  const t0 = performance.now()
  await sleep(15000)
  const b = processes(app.pid)
  const span = performance.now() - t0
  const cpu = b.reduce((s, p) => s + p.cpu - (a.find((x) => x.pid === p.pid)?.cpu ?? p.cpu), 0) / 1e4 / span / cpus().length
  console.log(`${name}: ${b.reduce((s, p) => s + p.mb, 0).toFixed(1)} MB, CPU ${(cpu * 100).toFixed(2)}% | ${b.map((p) => `${p.name} ${p.mb.toFixed(1)}`).join(' | ')}`)
  if (name === VARIANTS[0][0]) {
    console.log('  módulos do alkaline.exe:', ps(`(Get-Process -Id ${app.pid}).Modules | Sort-Object ModuleMemorySize -Descending | Select-Object -First 45 | ForEach-Object { "$($_.ModuleName) $([math]::Round($_.ModuleMemorySize/1MB,1))" }`).trim().split(/\r?\n/).join(', '))
    console.log('  threads:', ps(`(Get-Process -Id ${app.pid}).Threads.Count`).trim(), 'handles:', ps(`(Get-Process -Id ${app.pid}).HandleCount`).trim())
  }
  app.kill()
  await sleep(5000)
}
