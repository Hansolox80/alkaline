// On the validation PC: a tour of the final version. Drivers, RGB, mini-widget, three laps around all the screens and the
// memory in the tray.
// Read-only. The mini-widget is turned on and off here; the Remote dashboard isn't, because opening the port would make
// Windows ask about the firewall on the person's screen. No color is sent to any component.
import { spawnSync } from 'node:child_process'
import { join, resolve } from 'node:path'

const ps = (c) => spawnSync('powershell', ['-NoProfile', '-Command', `[Console]::OutputEncoding=[Text.Encoding]::UTF8; ${c}`], { encoding: 'utf8', maxBuffer: 1 << 26 }).stdout.trim()

const TABS = `overview.panel overview.newpc overview.blackbox hw.system hw.buses hw.sensors hw.gpu hw.disks hw.energy hw.throttling
hw.memory hw.usage hw.crashes hw.latency hw.export games.fps games.bottleneck games.overlay games.profiles games.library bench.stress bench.ram
bench.benchmarks bench.snapshots bench.tuning bench.fans bench.eco bench.stability bench.bios net.lag net.bufferbloat net.usage net.ping
net.lan net.monitor net.mouse net.keyboard net.gamepad net.audio tools.optimizer tools.cleaner tools.diskmap tools.startup tools.drivers
tools.usbcom tools.rgb tools.remote tools.changes settings.general settings.components settings.permissions settings.about
ai.readiness ai.engines ai.models ai.bench ai.playground ai.optimize ai.api ai.guides`.split(/\s+/)

const NATIVE = `Add-Type -AssemblyName System.Drawing
Add-Type -Namespace W -Name U -MemberDefinition @'
public struct RECT { public int L, T, R, B; }
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
[DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
[DllImport("user32.dll")] public static extern uint GetGuiResources(IntPtr p, uint f);
'@
`

export default async function run({ api, go, shot, usage, close, sleep, log, evaluate, fail }) {
  await sleep(4000)
  const info = await api('app.info')
  log('version', info?.brand?.version, 'admin', info?.elevated, 'webview', info?.webview)
  const read = async (cmd, args) => {
    const r = await api(cmd, args)
    if (r?.error) return fail(`${cmd}: ${r.error.message}`) ?? null
    return r
  }
  await usage('just opened', 15)

  // Drivers: the local reading, without internet
  const d = await read('drivers.info')
  for (const g of d?.gpus ?? []) log('graphics card', g.name, g.version, g.basic ? 'BASIC DRIVER' : '', g.link?.url)
  log('motherboard', d?.board)
  for (const p of d?.problems ?? []) log('with a problem', p.code, p.name, '|', p.what, '|', p.software ? 'software' : 'hardware', p.link?.url ?? '')
  log('driver packages', d?.packages.length, '| without a date', d?.packages.filter((p) => !p.dateMs).length)

  // RGB: detection only
  const rgb = await read('rgb.status')
  log('rgb', rgb?.sources.map((s) => `${s.id} ${s.program} serving=${s.serving} ${s.state} ${s.error ?? ''}`), '| rivals', rgb?.rivals, '| components', rgb?.components.length)

  // Remote dashboard and serial display: off, only what they read from Windows
  const remote = await read('remote.status')
  log('remote | firewall', remote?.phone.firewall, '| port', remote?.phone.port, '| serial', remote?.display.ports)

  // Mini-widget: on, check, off
  await read('widget.enable', { on: true })
  await sleep(2500)
  for (const size of ['small', 'medium', 'large']) {
    await read('widget.config', { size })
    await sleep(1600)
    const file = join(resolve(process.argv[4] ?? 'alkaline-val'), `widget-${size}.png`)
    log('widget', size, ps(`${NATIVE}
$h = [W.U]::FindWindow('alkaline-widget', [NullString]::Value); if ($h -eq 0) { 'window not found'; exit }
$r = New-Object W.U+RECT; [void][W.U]::GetWindowRect($h, [ref]$r)
$b = New-Object Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T); $g = [Drawing.Graphics]::FromImage($b); $dc = $g.GetHdc()
$ok = [W.U]::PrintWindow($h, $dc, 2); $g.ReleaseHdc($dc); $b.Save('${file}'); "$($b.Width)x$($b.Height) at $($r.L),$($r.T) captured=$ok"`))
  }
  await usage('mini-widget on', 15)
  await read('widget.enable', { on: false })
  await sleep(800)
  log('widget off', ps(`${NATIVE} if ([W.U]::FindWindow('alkaline-widget', [NullString]::Value) -eq 0) { 'window closed' } else { 'STILL OPEN' }`))

  // Three laps around all the screens: Windows resources can't grow from one lap to the next
  const counts = () =>
    ps(`${NATIVE} $p = Get-Process alkaline | Sort-Object StartTime | Select-Object -Last 1; "$($p.HandleCount) handles, $($p.Threads.Count) threads, $([W.U]::GetGuiResources($p.Handle, 0)) GDI, $([W.U]::GetGuiResources($p.Handle, 1)) USER"`)
  log('before the laps', counts())
  for (let lap = 1; lap <= 3; lap++) {
    for (const tab of TABS) {
      await go(tab, lap === 1 ? 900 : 350)
      const wrong = await evaluate(`const t = document.querySelector('main')?.innerText ?? ''; return t.trim().length < 20 ? 'empty screen' : (/\\bNaN\\b|undefined|\\[object/.exec(t)?.[0] ?? '')`)
      if (wrong) fail(`${tab}: ${wrong}`)
    }
    await go('overview.panel', 15000)
    log(`lap ${lap}`, counts(), '| JS', await evaluate(`return (performance.memory.usedJSHeapSize / 1048576).toFixed(1) + ' MB'`))
  }
  await sleep(25000)
  await usage('dashboard after three laps around all the screens', 20)

  for (const [tab, name] of [['overview.panel', 'dashboard'], ['tools.drivers', 'drivers'], ['tools.rgb', 'rgb'], ['tools.remote', 'remote'], ['settings.general', 'settings'], ['settings.permissions', 'permissions'], ['settings.about', 'about'], ['hw.sensors', 'sensors']]) {
    await go(tab, 3000)
    await shot(name)
  }

  // Which program introduces itself as "GameInput"
  log('background', (await read('optimizer.apps'))?.apps.map((a) => `${a.title} (${a.count ?? 1})`))
  log('GameInput', ps(`Get-Process | Where-Object { $_.ProcessName -match 'GameInput' -or $_.Description -match 'GameInput' } | ForEach-Object { "$($_.ProcessName) | $($_.Description) | $($_.Path) | session $($_.SessionId) | window '$($_.MainWindowTitle)'" }`) || 'no process')
  log('active changes', (await read('app.changes'))?.filter((e) => e.status === 'applied').map((e) => e.title))
  log('internal failures', info?.errorLog ?? 'none')

  // Tray
  await close()
  await sleep(12000)
  await usage('in the tray', 20)
}
