// Roteiro da onda 6 e da versão final no PC de validação.
// Só leituras. O mini-widget é ligado e desligado aqui; o painel remoto não é ligado, porque abrir a porta faria o
// Windows perguntar sobre o firewall na tela da pessoa. Nenhuma cor é enviada a componente nenhum.
import { spawnSync } from 'node:child_process'
import { join, resolve } from 'node:path'

const ps = (c) => spawnSync('powershell', ['-NoProfile', '-Command', `[Console]::OutputEncoding=[Text.Encoding]::UTF8; ${c}`], { encoding: 'utf8', maxBuffer: 1 << 26 }).stdout.trim()

const TABS = `overview.panel overview.newpc overview.blackbox hw.system hw.buses hw.sensors hw.gpu hw.disks hw.energy hw.throttling
hw.usage hw.crashes hw.latency hw.export games.fps games.bottleneck games.overlay games.profiles games.library bench.stress bench.ram
bench.benchmarks bench.snapshots bench.tuning bench.fans bench.eco bench.stability bench.bios net.lag net.bufferbloat net.usage net.ping
net.lan net.monitor net.mouse net.keyboard net.gamepad net.audio tools.optimizer tools.cleaner tools.diskmap tools.startup tools.drivers
tools.usbcom tools.rgb tools.remote tools.changes tools.settings`.split(/\s+/)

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
  log('versão', info?.version, 'admin', info?.elevated, 'webview', info?.webview)
  const read = async (cmd, args) => {
    const r = await api(cmd, args)
    if (r?.error) return fail(`${cmd}: ${r.error.message}`) ?? null
    return r
  }
  await usage('recém-aberto', 15)

  // Drivers: a leitura local, sem internet
  const d = await read('drivers.info')
  for (const g of d?.gpus ?? []) log('placa de vídeo', g.name, g.version, g.basic ? 'DRIVER BÁSICO' : '', g.link?.url)
  log('placa-mãe', d?.board)
  for (const p of d?.problems ?? []) log('com problema', p.code, p.name, '|', p.what, '|', p.software ? 'programa' : 'peça', p.link?.url ?? '')
  log('pacotes de driver', d?.packages.length, '| sem data', d?.packages.filter((p) => !p.dateMs).length)

  // RGB: só detecção
  const rgb = await read('rgb.status')
  log('rgb', rgb?.sources.map((s) => `${s.id} ${s.program} respondendo=${s.serving} ${s.state} ${s.error ?? ''}`), '| concorrentes', rgb?.rivals, '| componentes', rgb?.components.length)

  // Painel remoto e serial: desligados, só o que eles leem do Windows
  const remote = await read('remote.status')
  log('remoto | firewall', remote?.phone.firewall, '| porta', remote?.phone.port, '| serial', remote?.display.ports)

  // Mini-widget: liga, confere, desliga
  await read('widget.enable', { on: true })
  await sleep(2500)
  for (const size of ['small', 'medium', 'large']) {
    await read('widget.config', { size })
    await sleep(1600)
    const file = join(resolve(process.argv[4] ?? 'alkaline-val'), `widget-${size}.png`)
    log('widget', size, ps(`${NATIVE}
$h = [W.U]::FindWindow('alkaline-widget', [NullString]::Value); if ($h -eq 0) { 'janela não encontrada'; exit }
$r = New-Object W.U+RECT; [void][W.U]::GetWindowRect($h, [ref]$r)
$b = New-Object Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T); $g = [Drawing.Graphics]::FromImage($b); $dc = $g.GetHdc()
$ok = [W.U]::PrintWindow($h, $dc, 2); $g.ReleaseHdc($dc); $b.Save('${file}'); "$($b.Width)x$($b.Height) em $($r.L),$($r.T) captura=$ok"`))
  }
  await usage('mini-widget ligado', 15)
  await read('widget.enable', { on: false })
  await sleep(800)
  log('widget desligado', ps(`${NATIVE} if ([W.U]::FindWindow('alkaline-widget', [NullString]::Value) -eq 0) { 'janela fechada' } else { 'AINDA ABERTA' }`))

  // Três voltas por todas as telas: recursos do Windows não podem crescer de uma volta para outra
  const counts = () =>
    ps(`${NATIVE} $p = Get-Process alkaline | Sort-Object StartTime | Select-Object -Last 1; "$($p.HandleCount) handles, $($p.Threads.Count) threads, $([W.U]::GetGuiResources($p.Handle, 0)) GDI, $([W.U]::GetGuiResources($p.Handle, 1)) USER"`)
  log('antes das voltas', counts())
  for (let lap = 1; lap <= 3; lap++) {
    for (const tab of TABS) {
      await go(tab, lap === 1 ? 900 : 350)
      const wrong = await evaluate(`const t = document.querySelector('main')?.innerText ?? ''; return t.trim().length < 20 ? 'tela vazia' : (/\\bNaN\\b|undefined|\\[object/.exec(t)?.[0] ?? '')`)
      if (wrong) fail(`${tab}: ${wrong}`)
    }
    await go('overview.panel', 15000)
    log(`volta ${lap}`, counts(), '| JS', await evaluate(`return (performance.memory.usedJSHeapSize / 1048576).toFixed(1) + ' MB'`))
  }
  await sleep(25000)
  await usage('painel depois de três voltas em todas as telas', 20)

  for (const [tab, name] of [['overview.panel', 'painel'], ['tools.drivers', 'drivers'], ['tools.rgb', 'rgb'], ['tools.remote', 'remoto'], ['tools.settings', 'configuracoes'], ['hw.sensors', 'sensores']]) {
    await go(tab, 3000)
    await shot(name)
  }

  // Dúvida da rodada anterior: qual programa se apresenta como "GameInput"
  log('segundo plano', (await read('optimizer.apps'))?.apps.map((a) => `${a.title} (${a.count ?? 1})`))
  log('GameInput', ps(`Get-Process | Where-Object { $_.ProcessName -match 'GameInput' -or $_.Description -match 'GameInput' } | ForEach-Object { "$($_.ProcessName) | $($_.Description) | $($_.Path) | sessão $($_.SessionId) | janela '$($_.MainWindowTitle)'" }`) || 'nenhum processo')
  log('alterações ativas', (await read('app.changes'))?.filter((e) => e.status === 'applied').map((e) => e.title))
  log('falhas internas', info?.errorLog ?? 'nenhuma')

  // Bandeja
  await close()
  await sleep(12000)
  await usage('na bandeja', 20)
}
