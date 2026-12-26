// On the validation PC: optimizer, startup, USB and COM, cleaner and disk map.
// Read-only. With --allow-changes, two exceptions that the script itself undoes: a Windows tweak turned on and off, and a
// startup entry created here only to test the switch.
import { spawnSync } from 'node:child_process'

const ps = (command) =>
  spawnSync('powershell', ['-NoProfile', '-Command', `[Console]::OutputEncoding=[Text.Encoding]::UTF8; ${command}`], { encoding: 'utf8', maxBuffer: 1 << 26 }).stdout.trim()
const reg = (...a) => spawnSync('reg', a, { encoding: 'latin1' }).stdout.trim()
const RUN = 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run'
const APPROVED = 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run'
const TEST = 'alkaline-test'
const gb = (b) => `${(b / 1024 ** 3).toFixed(2)} GB`
const mb = (b) => `${(b / 1024 ** 2).toFixed(0)} MB`

export default async function run({ api, go, shot, usage, sleep, log, save, fail, changes }) {
  await sleep(4000)
  const info = await api('app.info')
  log('version', info?.brand?.version, 'admin', info?.elevated)
  /** Answer of the backend; an error becomes a failure in the report and `null`. */
  const read = async (cmd, args) => {
    const r = await api(cmd, args)
    if (r?.error) return fail(`${cmd}: ${r.error.message}`) ?? null
    return r
  }

  // Games of stores that need a launch address of their own
  const games = (await read('library.list')) ?? []
  const apps = ps('Get-StartApps | ForEach-Object AppID').split(/\r?\n/)
  for (const g of games.filter((g) => ['xbox', 'roblox', 'riot'].includes(g.store) || /counter-strike/i.test(g.name))) {
    const d = await api('library.detail', { id: g.id })
    const id = g.launch?.replace('shell:AppsFolder\\', '')
    log('game', g.name, `[${g.store}]`, '| opens with', g.launch, g.store === 'xbox' ? `| in the Start menu: ${apps.includes(id)}` : '', '| exe', d.executables?.slice(0, 2))
  }
  const profiles = await read('profiles.status')
  log('plans', profiles?.plans.map((p) => p.name))

  // Optimizer
  const optimizer = await read('optimizer.status')
  const rows = optimizer?.tweaks ?? []
  for (const r of rows) log('tweak', r.id, '|', r.value, r.fixed ? '| cannot change' : '', r.note ?? '', r.pending ? '| waiting for a restart' : '')
  for (const p of optimizer?.profiles ?? []) {
    log('profile', p.id, '| left to change', p.left)
    for (const i of (await read('optimizer.preview', { items: p.items })) ?? []) {
      if (i.lines.length || i.reason) log('  ', i.id, i.value, i.reason ?? i.lines.map((l) => `${l.what}: ${l.before} -> ${l.after}`).join(', '))
    }
  }
  log('standby memory', await read('optimizer.memory'))
  log('TRIM', await read('optimizer.drives'))
  const dns = await read('optimizer.dns')
  log('DNS', dns?.connection, '|', dns?.choice, dns?.servers, dns?.reason ?? '')
  for (const c of (await read('optimizer.cards')) ?? []) log('network card', c.name, `(${c.model})`, c.savings.map((s) => `${s.id} ${s.on ? 'on' : 'off'}`))
  log('timer', await read('optimizer.timer'))
  for (const s of (await read('optimizer.services'))?.services ?? []) log('service', s.name, '|', s.start, s.running ? '| running' : '', s.keep ?? '')
  const pick = ['windowed_optimizations', 'disable_game_dvr', 'fullscreen_optimizations'].map((id) => rows.find((r) => r.id === id)).find((r) => r?.value === 'off' && !r.fixed && !r.needsAdmin)
  if (pick && changes(pick.id)) {
    const keys = ['HKCU\\Software\\Microsoft\\DirectX\\UserGpuPreferences', 'HKCU\\System\\GameConfigStore', 'HKCU\\Software\\Microsoft\\GameBar', 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\GameDVR']
    const state = () => keys.map((k) => reg('query', k)).join('\n')
    const before = state()
    log('turn on', pick.id, await api('optimizer.set', { items: [{ id: pick.id, value: 'on' }] }))
    if ((await read('optimizer.status'))?.tweaks.find((r) => r.id === pick.id)?.value !== 'on') fail(`${pick.id} did not turn on`)
    log('undo', await api('optimizer.undo', { tweak: pick.id }))
    if (state() !== before) fail(`the Registry did not go back to the original:\n${before}\n---\n${state()}`)
    else log('Registry identical to the original after undoing')
  } else if (!pick) log('no tweak that is off and needs no Admin; the test of turning on and undoing was skipped')
  const bg = await read('optimizer.apps')
  log('RAM', bg && `${gb(bg.ram.used)} of ${gb(bg.ram.total)}`, '| programs', bg?.apps.map((a) => `${a.title} ${mb(a.memory)}${a.loses ? ` (${a.loses})` : ''}`).join(' | '))

  // Startup
  const st = await read('startup.list')
  log('startup', st?.items.length, '| boot', st?.boot, '| impact needs Admin', st?.impactNeedsAdmin)
  for (const i of st?.items ?? []) log(' ', i.enabled ? 'on ' : 'off', `[${i.source}${i.machine ? ', everyone' : ''}]`, i.name, '|', i.publisher, i.missing ? '| REMOVED' : '', i.impact ? `| ${i.impact.level}` : '', '|', i.command)
  save('startup-windows.txt', [RUN, 'HKLM\\Software\\Microsoft\\Windows\\CurrentVersion\\Run', 'HKLM\\Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Run', APPROVED, APPROVED.replace('HKCU', 'HKLM')].map((k) => reg('query', k)).join('\n\n'))
  if (changes('a test startup entry')) {
    reg('add', RUN, '/v', TEST, '/t', 'REG_SZ', '/d', 'C:\\Windows\\System32\\charmap.exe', '/f')
    try {
      const find = (l) => l?.items?.find((i) => i.name.includes(TEST) || i.id.includes(TEST))
      const item = find(await read('startup.list'))
      if (!item) fail('the test entry did not show up')
      else {
        log('test entry', item)
        if (find(await read('startup.set', { id: item.id, on: false }))?.enabled !== false) fail('the entry did not turn off')
        log('off', reg('query', APPROVED, '/v', TEST).split(/\r?\n/).at(-1))
        if (find(await read('startup.set', { id: item.id, on: true }))?.enabled !== true) fail('the entry did not turn on again')
        log('on again', reg('query', APPROVED, '/v', TEST).split(/\r?\n/).at(-1) || '(no record, as in the beginning)')
      }
    } finally {
      reg('delete', RUN, '/v', TEST, '/f')
      reg('delete', APPROVED, '/v', TEST, '/f')
    }
  }
  log('changes of alkaline still active', (await read('app.changes'))?.filter((e) => e.status === 'applied').map((e) => e.title))

  // USB and COM ports: read-only
  const usb = await read('usbcom.list')
  log('USB', usb?.groups.length, 'devices |', usb?.groups.filter((g) => g.present).length, 'connected | ports', usb?.ports, '| undo', usb?.undo)
  for (const g of usb?.groups ?? []) log(' ', g.present ? 'connected' : 'absent   ', g.kind, g.name, '|', g.manufacturer, g.bluetooth ? '| Bluetooth' : '', g.ports.length ? `| COM${g.ports}` : '', '|', g.parts.length, 'entries |', g.lastSeen ? new Date(g.lastSeen).toISOString().slice(0, 10) : '-')
  log('Windows: USB devices', ps("$d = Get-PnpDevice | Where-Object InstanceId -match '^(USB|USBSTOR|BTHENUM|FTDIBUS)\\\\'; \"$(($d | Where-Object Present).Count) present, $(($d | Where-Object { -not $_.Present }).Count) absent\""), '| ports', ps("(Get-PnpDevice -Class Ports | ForEach-Object { \"$($_.FriendlyName) present=$($_.Present)\" }) -join '; '"))

  // Cleaner: only calculates
  await api('cleaner.start')
  let clean
  for (let i = 0; i < 120; i++) {
    await sleep(500)
    clean = await read('cleaner.status')
    if (!clean?.running) break
  }
  for (const i of clean?.items ?? []) log('cleanable', i.id, mb(i.bytes), i.files, 'files,', i.recent, 'recent,', i.needsAdmin ? 'needs Admin' : '', i.paths)

  // Disk map
  const volumes = (await read('diskmap.volumes')) ?? []
  log('volumes', volumes)
  for (const root of ['C:\\', 'D:\\']) {
    const s0 = await read('diskmap.start', { root })
    if (!s0) continue
    let s
    for (let i = 0; i < 600; i++) {
      await sleep(500)
      s = await read('diskmap.status')
      if (!s?.running) break
    }
    const v = await read('diskmap.view')
    log(root, `${s.files} files, ${gb(s.bytes)} of ${gb(s.used ?? 0)} used in ${s.seconds.toFixed(1)} s, ${s.denied} folders denied`)
    log('  largest', v?.blocks?.slice(0, 8).map((b) => `${b.name} ${gb(b.size)}`).join(' | '))
    await go('tools.diskmap', 1500)
    await shot(`map-${root[0]}`)
  }
  await usage('disk map open', 10)

  for (const [tab, name] of [['tools.optimizer', 'optimizer'], ['tools.startup', 'startup'], ['tools.usbcom', 'usb'], ['tools.cleaner', 'cleaner'], ['tools.changes', 'restore']]) {
    await go(tab, 2500)
    await shot(name)
  }
  await go('tools.optimizer', 1000)
  await usage('optimizer open', 10)
  log('restore points', await api('app.restorePoints'))

  // Processor states that Eco Mode may limit
  save('powercfg.txt', spawnSync('powercfg', ['/qh', 'SCHEME_CURRENT', 'SUB_PROCESSOR'], { encoding: 'latin1' }).stdout)
}
