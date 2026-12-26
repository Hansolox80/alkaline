// Memory and CPU of alkaline and of the WebView2 processes that it opens, by type of process.
//   node scripts/hw/memory.mjs <alkaline.exe>                       the window just opened, at rest, behind another one, minimized, and the tray
//   node scripts/hw/memory.mjs <alkaline.exe> name=arguments...     the window just opened, with other arguments for WebView2
// "At rest" is with nobody at the PC for a minute: a key or the mouse during the test puts the window back to work.
// The first number of each process is the private working set, the one of the Task Manager; the second, what it asked Windows
// for (private bytes). It changes nothing in Windows, and the settings of the person stay out of it.
import { spawn, spawnSync } from 'node:child_process'
import { mkdtempSync, writeFileSync } from 'node:fs'
import { cpus, tmpdir } from 'node:os'
import { join, resolve } from 'node:path'

const [exe, ...variants] = process.argv.slice(2)
const sleep = (s) => new Promise((r) => setTimeout(r, s * 1000))
const ps = (c) => spawnSync('powershell', ['-NoProfile', '-Command', `[Console]::OutputEncoding=[Text.Encoding]::UTF8; ${c}`], { encoding: 'utf8', maxBuffer: 1 << 26 }).stdout.trim()

function processes(root) {
  const all = JSON.parse(ps('Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,Name,CommandLine | ConvertTo-Json -Compress'))
  const perf = new Map(JSON.parse(ps('Get-CimInstance Win32_PerfRawData_PerfProc_Process | Select-Object IDProcess,WorkingSetPrivate,PrivateBytes,PercentProcessorTime | ConvertTo-Json -Compress')).map((p) => [p.IDProcess, p]))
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
      return { pid: p.ProcessId, name: p.Name.startsWith('msedge') ? (sub ?? type ?? 'browser') : p.Name, mb: Number(w.WorkingSetPrivate) / 1048576, asked: Number(w.PrivateBytes) / 1048576, cpu: Number(w.PercentProcessorTime) }
    })
}

/** Memory now, and the CPU of the next `seconds`: the share of the whole processor, as in the Task Manager. */
async function measure(name, pid, seconds) {
  const a = processes(pid)
  const t0 = performance.now()
  await sleep(seconds)
  const b = processes(pid)
  const span = performance.now() - t0
  for (const p of b) p.cpu = ((p.cpu - (a.find((x) => x.pid === p.pid)?.cpu ?? p.cpu)) / 1e4 / span / cpus().length) * 100
  const sum = (k) => b.reduce((s, p) => s + p[k], 0)
  console.log(`${name}: ${sum('mb').toFixed(1)} MB (${sum('asked').toFixed(1)}), CPU ${sum('cpu').toFixed(3)}% | ${b.map((p) => `${p.name} ${p.mb.toFixed(1)} (${p.asked.toFixed(1)}) ${p.cpu.toFixed(3)}%`).join(' | ')}`)
}

const USER = `Add-Type -Namespace W -Name U -MemberDefinition '[DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c); [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l); [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();'`
/** Does something to the window `$h` of the program. */
const window = (pid, what) => ps(`${USER}; $h = (Get-Process -Id ${pid}).MainWindowHandle; ${what}`)
const inFront = (pid) => window(pid, '[W.U]::GetForegroundWindow() -eq $h') === 'True'

async function open(args) {
  const data = mkdtempSync(join(tmpdir(), 'alkaline-mem-'))
  writeFileSync(join(data, 'config.json'), JSON.stringify({ onboarding_completed: true }))
  const app = spawn(resolve(exe), args, { env: { ...process.env, ALKALINE_DATA_DIR: data }, stdio: 'ignore' })
  await sleep(25)
  return app
}

for (const v of variants) {
  const [name, args] = [v.slice(0, v.indexOf('=')), v.slice(v.indexOf('=') + 1)]
  const app = await open(args ? ['--webview-args', args] : [])
  await measure(`${name}${inFront(app.pid) ? '' : ' (not in front)'}`, app.pid, 30)
  app.kill()
  await sleep(5)
}
if (variants.length === 0) {
  const app = await open([])
  const place = () => (inFront(app.pid) ? '' : ' (not in front)')
  await measure(`window just opened${place()}`, app.pid, 30)
  await sleep(20)
  await measure(`window at rest${place()}`, app.pid, 60)
  await sleep(120)
  await measure(`window at rest, four minutes later${place()}`, app.pid, 60)
  console.log(`  ${ps(`$p = Get-Process -Id ${app.pid}; "$($p.Threads.Count) threads, $($p.HandleCount) handles"`)}`)
  // Shown again without being activated: it's visible, and another program has the keyboard.
  window(app.pid, '[void][W.U]::ShowWindow($h, 6); Start-Sleep -Milliseconds 800; [void][W.U]::ShowWindow($h, 4)')
  await sleep(40)
  await measure(`window behind another program${inFront(app.pid) ? ' (IN FRONT)' : ''}`, app.pid, 30)
  window(app.pid, '[void][W.U]::ShowWindow($h, 6)')
  await sleep(35)
  await measure('minimized', app.pid, 30)
  window(app.pid, '[void][W.U]::PostMessage($h, 0x10, 0, 0)')
  await sleep(20)
  await measure('in the tray', app.pid, 60)
  app.kill()
  await sleep(5)
  const tray = await open(['--minimized'])
  await sleep(10)
  await measure('in the tray since the start', tray.pid, 60)
  tray.kill()
}
