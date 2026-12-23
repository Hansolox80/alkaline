// Roteiro da onda 3 no PC de validação: consumo do app, seis benchmarks, stress curto e snapshots.
export default async function run({ api, go, shot, usage, close, sleep, log, save, fail }) {
  await sleep(4000)
  await usage('painel aberto')
  const info = await api('app.info')
  log('versão', info?.version, 'admin', info?.elevated)

  // Um teste lento é interrompido, para não impedir os seguintes.
  const wait = async (module, limit) => {
    for (let i = 0; i < limit * 2; i++) {
      await sleep(500)
      const s = await api(`${module}.status`)
      if (!s?.running) return s
    }
    await api(`${module}.stop`)
    for (let i = 0; i < 40 && (await api(`${module}.status`))?.running; i++) await sleep(500)
    fail(`${module}: tempo esgotado depois de ${limit} s`)
    return { error: 'tempo esgotado' }
  }
  const results = []
  const bench = async (job, limit = 120) => {
    const r = await api('bench.start', job)
    if (r?.error) return log('BENCH', job.id, r.error.message ?? r.error)
    const s = await wait('bench', limit)
    const e = s.result
    if (!e) return log('BENCH', job.id, 'sem resultado:', s.error ?? 'interrompido', s.phase ?? '')
    results.push(e)
    log(`${job.id} | ${e.config} | ${e.gpu ?? e.cpu} | ${e.score ?? '-'} pts |`, e.metrics.map((m) => `${m.id}=${m.value}${m.unit}`).join(' '))
    if (e.models) for (const m of e.models) log('  modelo', m)
  }
  // Os testes começam pela API, fora da tela: reabrir a aba traz os resultados.
  const picture = async (name) => {
    await go('bench.snapshots', 300)
    await go('bench.benchmarks')
    await shot(name)
  }
  await bench({ id: 'ai' })
  await bench({ id: 'memory', drive: 'C:' })
  await picture('benchmarks-memoria')
  await bench({ id: 'disk', drive: 'C:', sizeMb: 1024 })
  await picture('benchmarks-disco')
  await bench({ id: 'render', mode: 'both', seconds: 10 })
  await picture('benchmarks-render')
  await bench({ id: 'physics', grains: 500000 }, 180)
  await picture('benchmarks-fisica')
  await bench({ id: 'scene', width: 1920, height: 1080, quality: 'low', seconds: 15 })
  await bench({ id: 'scene', width: 1920, height: 1080, quality: 'high', seconds: 15 })
  await picture('benchmarks-cena')
  await bench({ id: 'scene', width: 1920, height: 1080, quality: 'ultra', seconds: 15 })
  save('benchmarks.json', results)

  const power = (await api('app.live', { since: 0 }))?.snapshot?.onAc
  if (power === false) log('Na bateria: stress pulado')
  else {
    for (const [cpu, gpu] of [[true, false], [false, true]]) {
      const r = await api('stress.start', { cpu, gpu, kind: 'mixed', threads: 0, seconds: 20, cpuLimit: 95, gpuLimit: 88, allowBlind: true })
      if (r?.error) { log('STRESS', cpu ? 'cpu' : 'gpu', r.error.message); continue }
      const s = await wait('stress', 60)
      log('stress', cpu ? 'cpu' : 'gpu', s.end, 'picos', s.peak, 'gpu', s.gpu, 'cpu', s.cpu, 'limites', s.cpuLimits, s.gpuLimits)
    }
    await go('bench.stress')
    await shot('stress')
  }

  const last = results.at(-1)
  for (const name of ['Primeiro', 'Segundo']) {
    const r = await api('snapshots.start', { name, note: '', idleSeconds: 10, load: null, cpuLimit: 95, gpuLimit: 88, bench: last ? [{ use: 'last', ts: last.ts }] : [] })
    if (r?.error) log('SNAPSHOT', r.error.message)
    const s = await wait('snapshots', 240)
    if (s.error) log('SNAPSHOT', s.error)
  }
  const snaps = await api('snapshots.list')
  save('snapshots.json', snaps)
  for (const f of snaps?.at?.(-1)?.facts ?? []) log('  fato', f.id, '|', f.label, '|', f.text ?? `${f.value} ${f.unit}`)
  log('ressalvas', snaps?.at?.(-1)?.remarks)
  await go('bench.snapshots')
  await shot('snapshots')

  await go('overview.panel', 4000)
  await usage('painel depois dos testes')
  await go('hw.sensors', 3000)
  await usage('sensores abertos', 10)
  await close()
  await usage('bandeja')
}
