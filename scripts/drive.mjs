// Abre o alkaline de verdade, com a depuração do WebView2 ligada, e executa um roteiro contra ele.
//   node scripts/drive.mjs <alkaline.exe> <roteiro.mjs> [pasta de saída]
// O roteiro recebe { api, go, shot, usage, close, sleep, log, save }. Os dados do app ficam na pasta de saída,
// então o histórico da pessoa não é tocado.
import { spawn, spawnSync } from 'node:child_process'
import { mkdirSync, writeFileSync } from 'node:fs'
import { cpus } from 'node:os'
import { join, resolve } from 'node:path'
import { pathToFileURL } from 'node:url'

const [exe, script, out = 'alkaline-val'] = process.argv.slice(2)
const dir = resolve(out)
mkdirSync(join(dir, 'dados'), { recursive: true })
const PORT = 9333

const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const lines = []
const log = (...a) => {
  const t = a.map((x) => (typeof x === 'string' ? x : JSON.stringify(x))).join(' ')
  lines.push(t)
  console.log(t)
}
const save = (name, value) => writeFileSync(join(dir, name), typeof value === 'string' || Buffer.isBuffer(value) ? value : JSON.stringify(value, null, 1))

const app = spawn(resolve(exe), ['--webview-args', `--remote-debugging-port=${PORT}`], { env: { ...process.env, ALKALINE_DATA_DIR: join(dir, 'dados') }, stdio: 'ignore' })
let ws
let id = 0
const pending = new Map()

async function connect() {
  let target
  for (let i = 0; i < 100 && !target; i++) {
    await sleep(200)
    target = await fetch(`http://127.0.0.1:${PORT}/json/list`)
      .then((r) => r.json())
      .then((l) => l.find((t) => t.type === 'page'))
      .catch(() => undefined)
  }
  if (!target) throw new Error('A janela não abriu')
  ws = new WebSocket(target.webSocketDebuggerUrl)
  await new Promise((ok, fail) => Object.assign(ws, { onopen: ok, onerror: fail }))
  ws.onmessage = (m) => {
    const d = JSON.parse(m.data)
    if (d.id) {
      pending.get(d.id)?.(d)
      pending.delete(d.id)
    } else if (d.method === 'Runtime.exceptionThrown') log('ERRO NA PÁGINA', d.params.exceptionDetails.exception?.description ?? d.params.exceptionDetails.text)
    else if (d.method === 'Runtime.consoleAPICalled' && d.params.type === 'error') log('console.error', d.params.args.map((a) => a.value ?? a.description).join(' '))
  }
  await cdp('Runtime.enable')
  await cdp('Page.enable')
}

const cdp = (method, params = {}) =>
  new Promise((r) => {
    pending.set(++id, r)
    ws.send(JSON.stringify({ id, method, params }))
  })

async function evaluate(expression) {
  const r = await cdp('Runtime.evaluate', { expression: `(async()=>{${expression}})()`, awaitPromise: true, returnByValue: true })
  if (r.result?.exceptionDetails) throw new Error(r.result.exceptionDetails.exception?.description ?? r.result.exceptionDetails.text)
  return r.result?.result?.value
}

/** Chama um comando do backend. Erros da API voltam como `{ error }`. */
const api = (cmd, args = null) =>
  evaluate(`try { return await window.__TAURI_INTERNALS__.invoke('api', { cmd: ${JSON.stringify(cmd)}, args: ${JSON.stringify(args)} }) } catch (e) { return { error: e } }`)

/** Abre uma aba clicando nela, como a pessoa faria. */
const go = async (tab, wait = 1500) => {
  const found = await evaluate(`
    const pause = () => new Promise((r) => setTimeout(r, 120))
    const hit = () => { const b = document.querySelector('[data-id="${tab}"]'); b?.click(); return Boolean(b) }
    if (hit()) return true
    for (const p of document.querySelectorAll('nav button')) { p.click(); await pause(); if (hit()) return true }
    return false`)
  if (!found) log(`ABA NÃO ENCONTRADA: ${tab}`)
  await sleep(wait)
}

const shot = async (name) => {
  const r = await cdp('Page.captureScreenshot', { format: 'png' })
  if (r.result?.data) save(`${name}.png`, Buffer.from(r.result.data, 'base64'))
}

/** Memória privada e CPU do app e dos processos do WebView2 abertos por ele. */
function processes() {
  const ps = `[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-CimInstance Win32_PerfRawData_PerfProc_Process | Select-Object Name,IDProcess,CreatingProcessID,WorkingSetPrivate,PercentProcessorTime | ConvertTo-Json -Compress`
  const all = JSON.parse(spawnSync('powershell', ['-NoProfile', '-Command', ps], { encoding: 'utf8', maxBuffer: 1 << 26 }).stdout)
  const mine = new Set([app.pid])
  for (let grew = true; grew; ) {
    grew = false
    for (const p of all) if (!mine.has(p.IDProcess) && mine.has(p.CreatingProcessID)) grew = !!mine.add(p.IDProcess)
  }
  // O Windows reaproveita números de processo: um programa antigo pode parecer aberto pelo app.
  return all.filter((p) => mine.has(p.IDProcess) && /^(alkaline|msedgewebview2)/i.test(p.Name))
}

async function usage(label, seconds = 20) {
  const t = performance.now()
  const a = new Map(processes().map((p) => [p.IDProcess, Number(p.PercentProcessorTime)]))
  const t0 = (t + performance.now()) / 2
  await sleep(seconds * 1000)
  const u = performance.now()
  const b = processes()
  const span = (u + performance.now()) / 2 - t0
  const cpu = b.reduce((s, p) => s + (a.has(p.IDProcess) ? Number(p.PercentProcessorTime) - a.get(p.IDProcess) : 0), 0) / 1e4 / span / cpus().length
  const mb = (v) => Math.round((Number(v) / 1048576) * 10) / 10
  log(`${label}: ${mb(b.reduce((s, p) => s + Number(p.WorkingSetPrivate), 0))} MB, CPU ${(cpu * 100).toFixed(2)}%`, b.map((p) => `${p.Name}=${mb(p.WorkingSetPrivate)}`).join(' '))
}

/** Fecha a janela como o botão X: o app continua na bandeja. */
const close = async () => {
  await evaluate(`setTimeout(() => window.__TAURI_INTERNALS__.invoke('api', { cmd: 'app.window', args: { action: 'close' } }), 50)`)
  await sleep(3000)
}

let code = 0
/** Registra uma falha sem interromper o roteiro; o processo termina com código 1. */
const fail = (text) => {
  log('FALHOU', text)
  code = 1
}
try {
  await connect()
  await sleep(2500)
  const run = (await import(pathToFileURL(resolve(script)))).default
  await run({ api, go, shot, usage, close, sleep, log, save, evaluate, fail })
} catch (e) {
  fail(e.stack ?? String(e))
} finally {
  app.kill()
  save('relatorio.txt', lines.join('\n'))
}
process.exit(code)
