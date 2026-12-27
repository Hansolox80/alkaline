// On the validation PC: the Local AI pillar with real models.
//   ALKALINE_MODEL=<file.gguf>    model for the server, the chat, the arena and the benchmarks (a small one is enough)
//   ALKALINE_MODEL_B=<file.gguf>  second model of the arena (the same one without it)
// Nothing changes in Windows: no variable, power plan or firewall rule is written, no program is closed and the sharing on
// the network stays off. The engine goes to the data folder of this test and is removed in the end.
const gb = (b) => (b == null ? '-' : `${(b / 1024 ** 3).toFixed(2)} GB`)
const n1 = (v) => (v == null ? '-' : v.toFixed(1))

export default async function run({ api, go, shot, sleep, log, save, fail }) {
  await sleep(3000)
  const read = async (cmd, args) => {
    const t = performance.now()
    const r = await api(cmd, args)
    if (r?.error?.code) return fail(`${cmd}: ${r.error.message}`) ?? null
    const ms = performance.now() - t
    if (ms > 1500) log(`  slow: ${cmd} took ${ms.toFixed(0)} ms`)
    return r
  }
  /** Asks until `over` says that it ended. */
  const until = async (cmd, over, limit, on = () => {}) => {
    for (const end = performance.now() + limit * 1000; ; await sleep(300)) {
      const s = await read(cmd)
      if (s) on(s)
      if (!s || over(s)) return s
      if (performance.now() > end) return fail(`${cmd}: ran out of time after ${limit} s`) ?? s
    }
  }

  log('THE PC')
  const h = await read('ai.hardware')
  for (const g of h?.gpus ?? []) log('  gpu', g.name, gb(g.total), 'free', gb(g.free), g.speed, g.compute, 'link', g.link, g.asleep ? 'asleep' : '')
  log('  ram', gb(h?.ram.total), 'free', gb(h?.ram.free), h?.ram.speed, h?.ram.channels, h?.ram.kind, h?.ram.mts)
  log('  cpu', h?.cpu)
  log('  drive', h?.drive, 'vulkan', h?.vulkan)
  log('  score', h?.score.total, h?.score.tier, h?.score.axes.map((a) => `${a.axis} ${a.points ?? '-'}`).join(', '))
  log('  notes', h?.notes)
  for (const r of (await read('ai.matrix')) ?? []) log('  ', r.name, r.cells.map((c) => `${c.quant} ${c.plan.fit} ${n1(c.plan.tokens?.[0])}-${n1(c.plan.tokens?.[1])}`).join(' | '))
  const acc = await read('ai.accelerators')
  log('ACCELERATORS', acc?.items, 'cpu', acc?.cpu, 'missing', acc?.missing)
  log('  drivers', acc?.drivers)
  log('PROGRAMS', (await read('ai.programs'))?.filter((p) => p.installed || p.running).map((p) => [p.id, p.version, p.running, p.ports]))
  const vram = await read('ai.vram')
  log('VIDEO MEMORY', vram?.gpu, gb(vram?.used), 'of', gb(vram?.total), vram?.users.map((u) => `${u.exe} ${gb(u.dedicated)}${u.closable ? ' (closable)' : ''}`).join(', '))
  log('VARIABLES', (await read('ai.env'))?.vars.filter((v) => v.value || v.machine).map((v) => [v.name, v.value, v.machine]))
  log('PORTS', (await read('ai.ports'))?.rows.map((r) => [r.port, r.process, r.reach]))
  log('ENDPOINTS', (await read('ai.endpoints'))?.map((e) => [e.port, e.kind, e.version, e.latency, e.healthy, e.models.length]))

  log('MODELS')
  await read('ai.scanStart')
  const scan = await until('ai.scan', (s) => !s.running, 120)
  for (const i of scan?.items ?? []) log('  ', i.source, i.format, i.name, gb(i.bytes), i.head?.quant ?? '-', i.head?.arch ?? '-', i.problem ?? '', i.tags.join(' '))
  log('  sources', scan?.sources, 'leftovers', scan?.leftovers.length, 'groups', scan?.groups.length)

  const model = process.env.ALKALINE_MODEL
  if (!model) return log('no model in ALKALINE_MODEL: the rest was skipped')
  const look = await read('ai.inspect', { path: model })
  log('MODEL', look?.info.arch, look?.info.quant, look?.info.model, 'parts', look?.parts)
  log('  drive', await read('ai.measureDrive', { path: model }))
  await read('ai.fileStart', { action: 'check', path: model })
  log('  check', (await until('ai.file', (s) => !s.running, 300))?.checked)
  const calc = await read('ai.calc', { pick: { kind: 'file', path: model }, quant: look?.info.quant ?? 'Q4_K_M', context: 4096, batch: 512, cache: 'f16', flash: true })
  log('  needs', calc?.need, 'now', calc?.now, 'load', calc?.load?.seconds)

  let engine = (await read('components.status'))?.items.find((i) => i.id === 'llama')
  const builds = engine?.builds ?? []
  if (!builds.length) {
    log('INSTALLING THE ENGINE')
    await read('components.install', { ids: ['llama'] })
    const s = await until('components.status', (s) => !s.running, 1200)
    if (s?.tasks[0]?.step !== 'done') return fail(`the engine ended as ${s?.tasks[0]?.step}: ${s?.tasks[0]?.error}`)
    engine = s.items.find((i) => i.id === 'llama')
  }
  log('  engine', engine?.version, engine?.backend, engine?.builds)

  log('SERVER')
  const settings = await read('ai.settings')
  await read('ai.save', { server: { ...settings.server, model, context: 4096 } })
  await read('ai.serverStart')
  const on = await until('ai.server', (s) => s.phase !== 'loading', 180)
  log('  ', on?.phase, on?.error, on?.launch, 'load', on?.loadSeconds, on?.live)
  if (on?.phase !== 'ready') {
    log((await read('ai.serverLog', { after: 0 }))?.lines.slice(-40).join('\n'))
    return fail('the server did not get ready')
  }
  log('  predicted card', gb(on.launch.gpuLayers ? calc?.now.vram : 0), 'measured', gb(on.live.vram))

  log('CHAT')
  const chat = async (to, content) => {
    await read('ai.ask', { to, messages: [{ role: 'user', content }], sampling: { ...settings.sampling, maxTokens: 600, seed: 7, think: false } })
    let have = [0, 0]
    let [text, thinking] = ['', '']
    for (const end = performance.now() + 120000; performance.now() < end; await sleep(100)) {
      const r = await read('ai.answer', { text: have[0], thinking: have[1] })
      if (!r) return null
      text += r.text
      thinking += r.thinking
      have = r.have
      if (!r.running) return { ...r, text, thinking }
    }
    return fail('the answer did not end') ?? null
  }
  const own = { runtime: 'llama' }
  const said = await chat(own, 'Say in one short sentence what a graphics card does.')
  log('  ', said?.text, said?.stats, 'context', said?.context, 'vram', gb(said?.vram), said?.error ?? '')
  // Some models reason even when asked not to.
  if (said?.thinking) log('   reasoned:', said.thinking.length, 'characters')
  if (!said?.text && !said?.thinking) fail('the chat came back empty')
  // Cutting an answer in the middle.
  await read('ai.ask', { to: own, messages: [{ role: 'user', content: 'Count from one to five hundred, in words.' }], sampling: { ...settings.sampling, maxTokens: 400, think: false } })
  await sleep(1500)
  await read('ai.stopAnswer', { text: 0, thinking: 0 })
  const cut = await until('ai.server', (s) => !s.live.active, 15)
  log('  stopped, server active:', cut?.live.active)
  if (cut?.live.active !== false) fail('the answer went on after it was stopped')
  log('  tokens', await read('ai.tokens', { text: 'How many tokens are in this sentence?' }))
  log('  commands', await read('ai.commands'))
  const d = await read('ai.diagnosis', { health: true, crashes: true, temps: true, bottleneck: true })
  save('ai-diagnosis.txt', `${d?.system}\n\n${d?.text}`)
  await sleep(1500)
  log('  session', (await read('ai.server'))?.session, 'endpoints', (await read('ai.endpoints'))?.map((e) => [e.port, e.kind, e.models]))
  log('  live', (await read('app.live', { since: 0 }))?.snapshot.ai)
  for (const tab of ['readiness', 'engines', 'models', 'playground', 'optimize', 'api', 'guides']) {
    await go(`ai.${tab}`, 2500)
    await shot(`ai-${tab}`)
  }

  log('ARENA')
  const b = process.env.ALKALINE_MODEL_B ?? model
  await read('ai.arenaStart', { prompt: 'What is the capital of Brazil?', sampling: { ...settings.sampling, maxTokens: 40, seed: 7, think: false }, sides: [{ file: model }, { file: b }] })
  const arena = await until('ai.arena', (s) => !s.running, 300)
  for (const s of arena?.sides ?? []) log('  ', s.name, s.quant, s.phase, s.text, s.stats, 'load', s.load, gb(s.vram), s.error ?? '')

  log('BENCHMARKS')
  for (const job of [{ kind: 'speed' }, { kind: 'context', largest: 8192 }, { kind: 'sustained', minutes: 1 }]) {
    await read('ai.benchStart', job)
    let step = ''
    const s = await until('ai.bench', (s) => !s.running, 600, (s) => {
      if (s.step && s.step !== step) log('   ', (step = s.step), n1(s.live))
    })
    log('  ', job.kind, s?.error ?? '', s?.notes, s?.run && { ...s.run, heat: s.run.heat && { ...s.run.heat, samples: s.run.heat.samples.length } })
    if (!s?.saved.length) fail(`the ${job.kind} benchmark saved nothing`)
  }
  await go('ai.bench', 2500)
  await shot('ai-bench')
  // The server was on, so it comes back by itself after each test.
  const back = await until('ai.server', (s) => s.phase !== 'loading', 120)
  log('  server after the tests', back?.phase)
  if (back?.phase !== 'ready') fail('the server did not come back')
  log('SAVINGS', await read('ai.savings'))
  await read('ai.serverStop')
  if ((await read('ai.server'))?.phase !== 'off') fail('the server stayed on')
  if (!builds.length) for (const x of engine?.builds ?? []) await read('components.remove', { tag: x.tag, backend: x.backend })
}
