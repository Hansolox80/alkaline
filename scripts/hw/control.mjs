// On the validation PC: GPU limit, fans, Eco Mode, BIOS Guide and the New PC assistant.
// With --allow-changes, three changes, all undone here and compared with the previous state: Eco Mode, opening with
// Windows and one tweak of the assistant. No fan and no GPU limit is touched.
import { spawnSync } from 'node:child_process'

const run1 = (exe, args) => spawnSync(exe, args, { encoding: 'latin1', maxBuffer: 1 << 26 }).stdout.trim()
const ps = (c) => spawnSync('powershell', ['-NoProfile', '-Command', `[Console]::OutputEncoding=[Text.Encoding]::UTF8; ${c}`], { encoding: 'utf8', maxBuffer: 1 << 26 }).stdout.trim()
const RUN = 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run'
const TWEAKS = ['HKCU\\Software\\Microsoft\\DirectX\\UserGpuPreferences', 'HKCU\\System\\GameConfigStore', 'HKCU\\Software\\Microsoft\\GameBar', 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\GameDVR', 'HKCU\\Control Panel\\Mouse']
const cpuPlan = () => run1('powercfg', ['/qh', 'SCHEME_CURRENT', 'SUB_PROCESSOR'])
// The Registry doesn't guarantee the order of the values: compare them sorted.
const values = (key) => run1('reg', ['query', key]).split(/\r?\n/).sort().join('\n')
const autostart = () => values(RUN)
const tweaks = () => TWEAKS.map(values).join('\n')
const gb = (b) => `${(b / 1024 ** 3).toFixed(2)} GB`

export default async function run({ api, go, shot, usage, sleep, log, save, fail, changes }) {
  await sleep(4000)
  const info = await api('app.info')
  log('version', info?.brand?.version, 'admin', info?.elevated)
  const read = async (cmd, args) => {
    const r = await api(cmd, args)
    if (r?.error) return fail(`${cmd}: ${r.error.message}`) ?? null
    return r
  }
  /** Changes, checks and undoes: the state of Windows has to come back identical. */
  const trip = async (name, state, on, off) => {
    const before = state()
    log(name, 'turn on', await api(...on))
    await sleep(800)
    const during = state()
    log(name, during === before ? 'NOTHING CHANGED' : 'changed Windows')
    log(name, 'undo', await api(...off))
    await sleep(800)
    if (state() !== before) fail(`${name}: the state did not go back to the original`)
    else log(name, 'state identical to the original')
    save(`${name}.txt`, `BEFORE\n${before}\n\nDURING\n${during}\n\nAFTER\n${state()}`)
    return during !== before
  }

  // Readings of each module
  for (const cmd of ['tuning.status', 'fans.status', 'eco.status', 'bios.info', 'app.autostart']) log(cmd, await read(cmd))
  await sleep(1500)
  const pc = await read('assistant.status', { force: true })
  for (const s of pc?.steps ?? []) log('assistant', `[${s.group}]`, s.state, s.title, '|', s.found, s.action ? `| ${s.action.kind ?? ''} ${s.action.target ?? ''}` : '')

  // Changes that are undone
  if (changes('Eco Mode') && !(await trip('eco', cpuPlan, ['eco.set', { on: true, level: 'light' }], ['eco.set', { on: false }]))) fail('Eco Mode did not limit the processor')
  if (changes('opening with Windows') && !(await trip('open-with-windows', autostart, ['app.setAutostart', { mode: 'normal' }], ['app.setAutostart', { mode: 'off' }]))) fail('the startup entry was not created')
  const step = pc?.steps.find((s) => s.state === 'todo' && ['tweak:windowed_optimizations', 'tweak:disable_game_dvr', 'tweak:game_mode'].includes(s.action?.target))
  if (step && changes('a tweak of the assistant')) await trip('assistant', tweaks, ['assistant.apply', { targets: [step.action.target] }], ['assistant.undo'])
  else if (!step) log('assistant: no simple tweak left to apply')
  log('changes still active', (await read('app.changes'))?.filter((e) => e.status === 'applied').map((e) => e.title))

  // Startup, USB, background programs and disk map
  const st = await read('startup.list')
  log('startup', st?.items.length, st?.items.map((i) => `${i.name}${i.enabled ? '' : ' (off)'}${i.missing ? ' (removed)' : ''}`))
  const usb = await read('usbcom.list')
  for (const g of usb?.groups ?? []) log('usb', g.present ? 'connected' : 'absent', g.kind, g.name, '|', g.manufacturer ?? '-', g.ports.length ? `| COM${g.ports}` : '', '|', g.parts.length)
  log('background', (await read('optimizer.apps'))?.apps.map((a) => a.title))
  for (const root of ['D:\\', 'C:\\']) {
    if (!(await read('diskmap.start', { root }))) continue
    let s
    for (let i = 0; i < 600; i++) {
      await sleep(500)
      s = await read('diskmap.status')
      if (!s?.running) break
    }
    log(root, `${s.files} files, ${gb(s.bytes)} of ${gb(s.used ?? 0)} used in ${s.seconds.toFixed(1)} s, ${s.denied} folders denied`)
    if (s.used && s.bytes > s.used * 1.005) fail(`${root}: the map adds up to more than the drive holds`)
    await go('tools.diskmap', 1500)
    await shot(`map-${root[0]}`)
  }

  for (const [tab, name] of [['overview.newpc', 'new-pc'], ['bench.tuning', 'power-limit'], ['bench.fans', 'fans'], ['bench.eco', 'eco-mode'], ['bench.bios', 'bios'], ['tools.startup', 'startup'], ['tools.usbcom', 'usb'], ['tools.optimizer', 'optimizer'], ['settings.permissions', 'permissions']]) {
    await go(tab, 2500)
    await shot(name)
  }
  await go('overview.panel', 40000)
  await usage('dashboard after visiting the screens', 20)
  log('dedicated GPU', ps("Get-CimInstance Win32_VideoController | ForEach-Object { \"$($_.Name) $($_.Status)\" }"))
}
