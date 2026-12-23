// On the validation PC: memory and CPU of the app, the six benchmarks, a short stress test and snapshots.
export default async function run({ api, go, shot, usage, close, sleep, log, save, fail }) {
  await sleep(4000)
  await usage('dashboard open')
  const info = await api('app.info')
  log('version', info?.brand?.version, 'admin', info?.elevated)

  // A slow test is interrupted, so that it doesn't block the next ones.
  const wait = async (module, limit) => {
    for (let i = 0; i < limit * 2; i++) {
      await sleep(500)
      const s = await api(`${module}.status`)
      if (!s?.running) return s
    }
    await api(`${module}.stop`)
    for (let i = 0; i < 40 && (await api(`${module}.status`))?.running; i++) await sleep(500)
    fail(`${module}: ran out of time after ${limit} s`)
    return { error: 'out of time' }
  }
  const results = []
  const bench = async (job, limit = 120) => {
    const r = await api('bench.start', job)
    if (r?.error) return log('BENCH', job.id, r.error.message ?? r.error)
    const s = await wait('bench', limit)
    const e = s.result
    if (!e) return log('BENCH', job.id, 'no result:', s.error ?? 'interrupted', s.phase ?? '')
    results.push(e)
    log(`${job.id} | ${e.config} | ${e.gpu ?? e.cpu} | ${e.score ?? '-'} pts |`, e.metrics.map((m) => `${m.id}=${m.value}${m.unit}`).join(' '))
    if (e.models) for (const m of e.models) log('  model', m)
  }
  // The tests start through the API, outside the screen: reopening the tab brings the results.
  const picture = async (name) => {
    await go('bench.snapshots', 300)
    await go('bench.benchmarks')
    await shot(name)
  }
  await bench({ id: 'ai' })
  await bench({ id: 'memory', drive: 'C:' })
  await picture('benchmarks-memory')
  await bench({ id: 'disk', drive: 'C:', sizeMb: 1024 })
  await picture('benchmarks-disk')
  await bench({ id: 'render', mode: 'both', seconds: 10 })
  await picture('benchmarks-render')
  await bench({ id: 'physics', grains: 500000 }, 180)
  await picture('benchmarks-physics')
  await bench({ id: 'scene', width: 1920, height: 1080, quality: 'low', seconds: 15 })
  await bench({ id: 'scene', width: 1920, height: 1080, quality: 'high', seconds: 15 })
  await picture('benchmarks-scene')
  await bench({ id: 'scene', width: 1920, height: 1080, quality: 'ultra', seconds: 15 })
  save('benchmarks.json', results)

  const power = (await api('app.live', { since: 0 }))?.snapshot?.onAc
  if (power === false) log('On battery: stress test skipped')
  else {
    for (const [cpu, gpu] of [[true, false], [false, true]]) {
      const r = await api('stress.start', { cpu, gpu, kind: 'mixed', threads: 0, seconds: 20, cpuLimit: 95, gpuLimit: 88, allowBlind: true })
      if (r?.error) { log('STRESS', cpu ? 'cpu' : 'gpu', r.error.message); continue }
      const s = await wait('stress', 60)
      log('stress', cpu ? 'cpu' : 'gpu', s.end, 'peaks', s.peak, 'gpu', s.gpu, 'cpu', s.cpu, 'limits', s.cpuLimits, s.gpuLimits)
    }
    await go('bench.stress')
    await shot('stress')
  }

  const last = results.at(-1)
  for (const name of ['First', 'Second']) {
    const r = await api('snapshots.start', { name, note: '', idleSeconds: 10, load: null, cpuLimit: 95, gpuLimit: 88, bench: last ? [{ use: 'last', ts: last.ts }] : [] })
    if (r?.error) log('SNAPSHOT', r.error.message)
    const s = await wait('snapshots', 240)
    if (s.error) log('SNAPSHOT', s.error)
  }
  const snaps = await api('snapshots.list')
  save('snapshots.json', snaps)
  for (const f of snaps?.at?.(-1)?.facts ?? []) log('  fact', f.id, '|', f.label, '|', f.text ?? `${f.value} ${f.unit}`)
  log('remarks', snaps?.at?.(-1)?.remarks)
  await go('bench.snapshots')
  await shot('snapshots')

  await go('overview.panel', 4000)
  await usage('dashboard after the tests')
  await go('hw.sensors', 3000)
  await usage('sensors open', 10)
  await close()
  await usage('tray')
}
