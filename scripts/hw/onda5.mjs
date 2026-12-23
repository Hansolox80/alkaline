// Roteiro da onda 5 no PC de validação.
// Só leitura, com duas exceções que são desfeitas no próprio roteiro: um ajuste do Windows ligado e desligado,
// e uma entrada de inicialização criada aqui só para testar o interruptor.
import { spawnSync } from 'node:child_process'

const ps = (command) =>
  spawnSync('powershell', ['-NoProfile', '-Command', `[Console]::OutputEncoding=[Text.Encoding]::UTF8; ${command}`], { encoding: 'utf8', maxBuffer: 1 << 26 }).stdout.trim()
const reg = (...a) => spawnSync('reg', a, { encoding: 'latin1' }).stdout.trim()
const RUN = 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run'
const APPROVED = 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run'
const TEST = 'alkaline-teste'
const gb = (b) => `${(b / 1024 ** 3).toFixed(2)} GB`
const mb = (b) => `${(b / 1024 ** 2).toFixed(0)} MB`

export default async function run({ api, go, shot, usage, sleep, log, save, fail }) {
  await sleep(4000)
  const info = await api('app.info')
  log('versão', info?.version, 'admin', info?.elevated)
  /** Resposta do backend; erro vira falha no relatório e `null`. */
  const read = async (cmd, args) => {
    const r = await api(cmd, args)
    if (r?.error) return fail(`${cmd}: ${r.error.message}`) ?? null
    return r
  }

  // Correções da onda 4
  const games = (await read('library.list')) ?? []
  const apps = ps('Get-StartApps | ForEach-Object AppID').split(/\r?\n/)
  for (const g of games.filter((g) => ['xbox', 'roblox', 'riot'].includes(g.store) || /counter-strike/i.test(g.name))) {
    const d = await api('library.detail', { id: g.id })
    const id = g.launch?.replace('shell:AppsFolder\\', '')
    log('jogo', g.name, `[${g.store}]`, '| abre com', g.launch, g.store === 'xbox' ? `| no menu Iniciar: ${apps.includes(id)}` : '', '| exe', d.executables?.slice(0, 2))
  }
  const profiles = await read('profiles.status')
  log('planos', profiles?.plans.map((p) => p.name))

  // Otimizador
  const rows = (await read('optimizer.status')) ?? []
  for (const r of rows) log('ajuste', r.id, '| ligado', r.on, r.reason ?? '', r.pending ? '| espera reiniciar' : '')
  const pick = ['windowed_optimizations', 'disable_game_dvr', 'game_mode'].map((id) => rows.find((r) => r.id === id)).find((r) => r?.on === false && !r.needsAdmin)
  if (pick) {
    const keys = ['HKCU\\Software\\Microsoft\\DirectX\\UserGpuPreferences', 'HKCU\\System\\GameConfigStore', 'HKCU\\Software\\Microsoft\\GameBar', 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\GameDVR']
    const state = () => keys.map((k) => reg('query', k)).join('\n')
    const before = state()
    log('ligar', pick.id, await api('optimizer.set', { tweaks: [pick.id], on: true }))
    if ((await read('optimizer.status'))?.find((r) => r.id === pick.id)?.on !== true) fail(`${pick.id} não ligou`)
    log('desfazer', await api('optimizer.undo', { tweak: pick.id }))
    if (state() !== before) fail(`o Registro não voltou ao original:\n${before}\n---\n${state()}`)
    else log('Registro idêntico ao original depois de desfazer')
  } else log('nenhum ajuste desligado que dispense Admin; teste de ligar e desfazer pulado')
  const bg = await read('optimizer.apps')
  log('RAM', bg && `${gb(bg.ram.used)} de ${gb(bg.ram.total)}`, '| programas', bg?.apps.map((a) => `${a.title} ${mb(a.memory)}${a.loses ? ` (${a.loses})` : ''}`).join(' | '))

  // Inicialização
  const st = await read('startup.list')
  log('inicialização', st?.items.length, '| boot', st?.boot, '| impacto pede Admin', st?.impactNeedsAdmin)
  for (const i of st?.items ?? []) log(' ', i.enabled ? 'on ' : 'off', `[${i.source}${i.machine ? ', todos' : ''}]`, i.name, '|', i.publisher, i.missing ? '| REMOVIDO' : '', i.impact ? `| ${i.impact.level}` : '', '|', i.command)
  save('inicializacao-windows.txt', [RUN, 'HKLM\\Software\\Microsoft\\Windows\\CurrentVersion\\Run', 'HKLM\\Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Run', APPROVED, APPROVED.replace('HKCU', 'HKLM')].map((k) => reg('query', k)).join('\n\n'))
  reg('add', RUN, '/v', TEST, '/t', 'REG_SZ', '/d', 'C:\\Windows\\System32\\charmap.exe', '/f')
  try {
    const find = (l) => l?.items?.find((i) => i.name.includes(TEST) || i.id.includes(TEST))
    const item = find(await read('startup.list'))
    if (!item) fail('a entrada de teste não apareceu')
    else {
      log('entrada de teste', item)
      if (find(await read('startup.set', { id: item.id, on: false }))?.enabled !== false) fail('a entrada não desligou')
      log('desligada', reg('query', APPROVED, '/v', TEST).split(/\r?\n/).at(-1))
      if (find(await read('startup.set', { id: item.id, on: true }))?.enabled !== true) fail('a entrada não religou')
      log('religada', reg('query', APPROVED, '/v', TEST).split(/\r?\n/).at(-1) || '(sem registro, como no início)')
    }
  } finally {
    reg('delete', RUN, '/v', TEST, '/f')
    reg('delete', APPROVED, '/v', TEST, '/f')
  }
  log('alterações do alkaline ainda ativas', (await read('app.changes'))?.filter((e) => e.status === 'applied').map((e) => e.title))

  // USB e portas COM: só leitura
  const usb = await read('usbcom.list')
  log('USB', usb?.groups.length, 'aparelhos |', usb?.groups.filter((g) => g.present).length, 'conectados | portas', usb?.ports, '| desfazer', usb?.undo)
  for (const g of usb?.groups ?? []) log(' ', g.present ? 'conectado' : 'ausente  ', g.kind, g.name, '|', g.manufacturer, g.bluetooth ? '| Bluetooth' : '', g.ports.length ? `| COM${g.ports}` : '', '|', g.parts.length, 'entradas |', g.lastSeen ? new Date(g.lastSeen).toISOString().slice(0, 10) : '-')
  log('Windows: dispositivos USB', ps("$d = Get-PnpDevice | Where-Object InstanceId -match '^(USB|USBSTOR|BTHENUM|FTDIBUS)\\\\'; \"$(($d | Where-Object Present).Count) presentes, $(($d | Where-Object { -not $_.Present }).Count) ausentes\""), '| portas', ps("(Get-PnpDevice -Class Ports | ForEach-Object { \"$($_.FriendlyName) presente=$($_.Present)\" }) -join '; '"))

  // Limpador: só calcula
  await api('cleaner.start')
  let clean
  for (let i = 0; i < 120; i++) {
    await sleep(500)
    clean = await read('cleaner.status')
    if (!clean?.running) break
  }
  for (const i of clean?.items ?? []) log('limpável', i.id, mb(i.bytes), i.files, 'arquivos,', i.recent, 'recentes,', i.needsAdmin ? 'pede Admin' : '', i.paths)

  // Mapa de disco
  const volumes = (await read('diskmap.volumes')) ?? []
  log('unidades', volumes)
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
    log(root, `${s.files} arquivos, ${gb(s.bytes)} de ${gb(s.used ?? 0)} usados em ${s.seconds.toFixed(1)} s, ${s.denied} pastas negadas`)
    log('  maiores', v?.blocks?.slice(0, 8).map((b) => `${b.name} ${gb(b.size)}`).join(' | '))
    await go('tools.diskmap', 1500)
    await shot(`mapa-${root[0]}`)
  }
  await usage('mapa de disco aberto', 10)

  for (const [tab, name] of [['tools.optimizer', 'otimizador'], ['tools.startup', 'inicializacao'], ['tools.usbcom', 'usb'], ['tools.cleaner', 'limpador'], ['tools.changes', 'restaurar']]) {
    await go(tab, 2500)
    await shot(name)
  }
  await go('tools.optimizer', 1000)
  await usage('otimizador aberto', 10)
  log('pontos de restauração', await api('app.restorePoints'))

  // Estados do processador que o Modo Eco poderá limitar
  save('powercfg.txt', spawnSync('powercfg', ['/qh', 'SCHEME_CURRENT', 'SUB_PROCESSOR'], { encoding: 'latin1' }).stdout)
}
