// On the validation PC: the components manager.
// Nothing changes in Windows: no installer runs. Only the AI engine is installed, in the data folder of this test, and removed.
import { spawnSync } from 'node:child_process'
import { existsSync, readdirSync } from 'node:fs'
import { join } from 'node:path'

const reg = (key, value) => spawnSync('reg', ['query', key, '/v', value], { encoding: 'latin1' }).stdout.match(/REG_\w+\s+(.+)/)?.[1].trim()
const mb = (b) => `${(b / 1024 ** 2).toFixed(0)} MB`

export default async function run({ api, go, shot, sleep, log, fail, data }) {
  await sleep(4000)
  const read = async (cmd, args) => {
    const r = await api(cmd, args)
    if (r?.error) return fail(`${cmd}: ${r.error.message}`) ?? null
    return r
  }
  const app = await read('app.info')
  log('version', app?.brand.version, 'admin', app?.elevated)

  const show = (s) => {
    for (const i of s?.items ?? []) log(' ', i.id, i.state, i.version ?? '-', i.latest ? `newest ${i.latest}` : '', i.pending ? `pending ${mb(i.bytes)}` : '', i.backend ?? '', i.note ?? '')
  }
  log('what the app sees')
  show(await read('components.status'))
  log('what Windows says')
  const EDGE = 'SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
  log('  webview2', reg(`HKLM\\${EDGE}`, 'pv') ?? '-')
  log('  vcredist', reg('HKLM\\SOFTWARE\\Microsoft\\VisualStudio\\14.0\\VC\\Runtimes\\x64', 'Version') ?? '-')
  log('  .NET release', reg('HKLM\\SOFTWARE\\Microsoft\\NET Framework Setup\\NDP\\v4\\Full', 'Release') ?? '-')
  log('  vulkan-1.dll', existsSync(join(process.env.SystemRoot, 'System32', 'vulkan-1.dll')))

  const online = await read('components.check')
  log('official pages', online?.online)
  show(online)
  await go('settings.components')
  await shot('components')

  // The build that fits this PC and the smallest one, both started once by the app itself.
  for (const backend of [undefined, 'cpu']) {
    const t = performance.now()
    await read('components.install', { ids: ['llama'], backend })
    let s, seen = ''
    do {
      await sleep(500)
      s = await read('components.status')
      const task = s?.tasks[0]
      if (task && task.step !== seen) log('  ', (seen = task.step), `${((performance.now() - t) / 1000).toFixed(1)} s`)
    } while (s?.running)
    const task = s?.tasks[0]
    if (task?.step !== 'done') fail(`the AI engine (${backend ?? 'best'}) ended as ${task?.step}: ${task?.error}`)
    log('  log', task?.log)
  }
  const engine = (await read('components.status'))?.items.find((i) => i.id === 'llama')
  log('engine', engine?.version, engine?.builds)
  // The app leaves the list out when it's empty.
  if (engine?.builds?.length !== 2) fail('expected two builds of the AI engine')
  // Installed behind the screen's back: it reads the state again when it opens.
  await go('overview.panel')
  await go('settings.components')
  await shot('components-engine')
  for (const b of engine?.builds ?? []) await read('components.remove', { tag: b.tag, backend: b.backend })
  if ((await read('components.status'))?.items.find((i) => i.id === 'llama')?.builds?.length) fail('a build of the AI engine stayed')
  const left = join(data, 'runtime', 'llama')
  if (existsSync(left) && readdirSync(left).length) fail(`files stayed in ${left}`)
}
