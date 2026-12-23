// Roteiro da parte 2 da onda 5 no PC de validação.
// Três alterações, todas desfeitas aqui e conferidas contra o estado anterior: Modo Eco, abrir com o Windows e um
// ajuste do assistente. Nenhuma ventoinha nem limite da GPU é tocado.
import { spawnSync } from 'node:child_process'

const run1 = (exe, args) => spawnSync(exe, args, { encoding: 'latin1', maxBuffer: 1 << 26 }).stdout.trim()
const ps = (c) => spawnSync('powershell', ['-NoProfile', '-Command', `[Console]::OutputEncoding=[Text.Encoding]::UTF8; ${c}`], { encoding: 'utf8', maxBuffer: 1 << 26 }).stdout.trim()
const RUN = 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run'
const TWEAKS = ['HKCU\\Software\\Microsoft\\DirectX\\UserGpuPreferences', 'HKCU\\System\\GameConfigStore', 'HKCU\\Software\\Microsoft\\GameBar', 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\GameDVR', 'HKCU\\Control Panel\\Mouse']
const cpuPlan = () => run1('powercfg', ['/qh', 'SCHEME_CURRENT', 'SUB_PROCESSOR'])
// O Registro não garante a ordem dos valores: comparar em ordem fixa.
const values = (key) => run1('reg', ['query', key]).split(/\r?\n/).sort().join('\n')
const autostart = () => values(RUN)
const tweaks = () => TWEAKS.map(values).join('\n')
const gb = (b) => `${(b / 1024 ** 3).toFixed(2)} GB`

export default async function run({ api, go, shot, usage, sleep, log, save, fail }) {
  await sleep(4000)
  const info = await api('app.info')
  log('versão', info?.version, 'admin', info?.elevated)
  const read = async (cmd, args) => {
    const r = await api(cmd, args)
    if (r?.error) return fail(`${cmd}: ${r.error.message}`) ?? null
    return r
  }
  /** Muda, confere e desfaz: o estado do Windows precisa voltar idêntico. */
  const trip = async (name, state, on, off) => {
    const before = state()
    log(name, 'ligar', await api(...on))
    await sleep(800)
    const during = state()
    log(name, during === before ? 'NADA MUDOU' : 'mudou o Windows')
    log(name, 'desfazer', await api(...off))
    await sleep(800)
    if (state() !== before) fail(`${name}: o estado não voltou ao original`)
    else log(name, 'estado idêntico ao original')
    save(`${name}.txt`, `ANTES\n${before}\n\nDURANTE\n${during}\n\nDEPOIS\n${state()}`)
    return during !== before
  }

  // Leituras dos módulos novos
  for (const cmd of ['tuning.status', 'fans.status', 'eco.status', 'bios.info', 'app.autostart']) log(cmd, await read(cmd))
  await sleep(1500)
  const pc = await read('assistant.status', { force: true })
  for (const s of pc?.steps ?? []) log('assistente', `[${s.group}]`, s.state, s.title, '|', s.found, s.action ? `| ${s.action.kind ?? ''} ${s.action.target ?? ''}` : '')

  // Alterações desfeitas
  if (!(await trip('eco', cpuPlan, ['eco.set', { on: true, level: 'light' }], ['eco.set', { on: false }]))) fail('o Modo Eco não limitou o processador')
  if (!(await trip('abrir-com-windows', autostart, ['app.setAutostart', { mode: 'normal' }], ['app.setAutostart', { mode: 'off' }]))) fail('a entrada de inicialização não foi criada')
  const step = pc?.steps.find((s) => s.state === 'todo' && ['tweak:windowed_optimizations', 'tweak:disable_game_dvr', 'tweak:game_mode'].includes(s.action?.target))
  if (step) await trip('assistente', tweaks, ['assistant.apply', { targets: [step.action.target] }], ['assistant.undo'])
  else log('assistente: nenhum ajuste simples pendente')
  log('alterações ainda ativas', (await read('app.changes'))?.filter((e) => e.status === 'applied').map((e) => e.title))

  // Correções da parte 1
  const st = await read('startup.list')
  log('inicialização', st?.items.length, st?.items.map((i) => `${i.name}${i.enabled ? '' : ' (desligado)'}${i.missing ? ' (removido)' : ''}`))
  const usb = await read('usbcom.list')
  for (const g of usb?.groups ?? []) log('usb', g.present ? 'conectado' : 'ausente', g.kind, g.name, '|', g.manufacturer ?? '-', g.ports.length ? `| COM${g.ports}` : '', '|', g.parts.length)
  log('segundo plano', (await read('optimizer.apps'))?.apps.map((a) => a.title))
  for (const root of ['D:\\', 'C:\\']) {
    if (!(await read('diskmap.start', { root }))) continue
    let s
    for (let i = 0; i < 600; i++) {
      await sleep(500)
      s = await read('diskmap.status')
      if (!s?.running) break
    }
    log(root, `${s.files} arquivos, ${gb(s.bytes)} de ${gb(s.used ?? 0)} usados em ${s.seconds.toFixed(1)} s, ${s.denied} pastas negadas`)
    if (s.used && s.bytes > s.used * 1.005) fail(`${root}: o mapa soma mais do que o disco tem`)
    await go('tools.diskmap', 1500)
    await shot(`mapa-${root[0]}`)
  }

  for (const [tab, name] of [['overview.newpc', 'pc-novo'], ['bench.tuning', 'power-limit'], ['bench.fans', 'ventoinhas'], ['bench.eco', 'modo-eco'], ['bench.bios', 'bios'], ['tools.startup', 'inicializacao'], ['tools.usbcom', 'usb'], ['tools.optimizer', 'otimizador'], ['tools.settings', 'configuracoes']]) {
    await go(tab, 2500)
    await shot(name)
  }
  await go('overview.panel', 40000)
  await usage('painel depois de visitar as telas', 20)
  log('GPU dedicada', ps("Get-CimInstance Win32_VideoController | ForEach-Object { \"$($_.Name) $($_.Status)\" }"))
}
