// Roteiro da onda 4 no PC de validação: FPS estimado, gargalo, overlay, perfis e biblioteca de jogos.
// Não altera nada de forma permanente: o plano de energia muda por alguns segundos e volta.
import { spawn, spawnSync } from 'node:child_process'
import { join } from 'node:path'

const run4 = async ({ api, go, shot, usage, sleep, log, save, evaluate, fail }) => {
  await sleep(4000)
  const info = await api('app.info')
  log('versão', info?.version, 'admin', info?.elevated)

  // FPS estimado
  const o = await api('estimate.options')
  log('estimativa | CPU', o.cpu, '| GPU', o.gpu)
  if (!o.cpu?.known || !o.gpu?.known) fail('hardware deste PC não reconhecido na base local')
  for (const quality of ['low', 'ultra']) {
    const t = await api('estimate.table', { cpu: null, gpu: null, resolution: '1080p', quality })
    if (t?.error) fail(`estimate.table: ${t.error.message}`)
    else log(quality, t.length, 'jogos |', t.filter((g) => ['cp2077', 'cs2', 'fortnite', 'gtav', 'rdr2'].includes(g.id)).map((g) => `${g.name} ${g.fps} (${g.low}-${g.high}) ${g.limit}${g.vram ? ' pouca VRAM' : ''}`).join(' | '))
  }
  await go('games.fps')
  await shot('fps')

  // Gargalo: duas leituras, para a segunda ter o uso das threads
  await go('games.bottleneck', 3000)
  log('gargalo', await api('bottleneck.now'))
  await shot('gargalo')

  // Overlay
  log('overlay', await api('overlay.set', { on: true }))
  await go('games.overlay', 3500)
  log('overlay ligado', await api('overlay.status'))
  await usage('overlay ligado', 10)
  await shot('overlay')
  log('overlay desligado', await api('overlay.set', { on: false }))

  // Biblioteca: só leitura
  const games = await api('library.list')
  if (games?.error) fail(`library.list: ${games.error.message}`)
  else {
    log('jogos', games.length, games.map((g) => `${g.name} [${g.store}]`).join(' | '))
    const details = []
    for (const g of games.slice(0, 12)) {
      const d = await api('library.detail', { id: g.id })
      details.push({ g, d })
      log(' ', g.name, '| pasta', g.path, '| saves', d.saves?.map((s) => `${s.path} (${s.source})`), '| lixo', d.junk?.map((j) => `${j.title} ${(j.bytes / 1048576).toFixed(0)} MB`), '| exe', d.executables?.[0])
    }
    save('jogos.json', details)
    await go('games.library', 1000)
    const t = Date.now()
    for (let i = 0; i < 60; i++) {
      await sleep(1000)
      const s = await api('library.status')
      if (!s.running) break
    }
    const s = await api('library.status')
    log(`medição em ${((Date.now() - t) / 1000).toFixed(0)} s, terminou: ${!s.running}`, Object.entries(s.sizes).map(([id, x]) => `${id} ${(x.bytes / 1073741824).toFixed(1)} GB (loja ${((games.find((g) => g.id === id)?.declared ?? 0) / 1073741824).toFixed(1)})`).join(' | '))
    await evaluate(`document.querySelector('tbody button')?.click()`)
    await sleep(2500)
    await shot('jogos')
  }

  // Perfil com um programa inofensivo no papel do jogo
  const plans = () => spawnSync('powercfg', ['/list'], { encoding: 'latin1' }).stdout
  const before = plans()
  const exe = join(process.env.WINDIR, 'System32', 'charmap.exe')
  const st = await api('profiles.status')
  const high = '8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c'
  const r = await api('profiles.save', { id: 0, name: 'Teste', exe, enabled: true, power: st.plans.find((p) => p.guid === high)?.guid ?? st.plans[0].guid, close: [], reopen: true, overlay: true })
  if (r?.error) fail(`profiles.save: ${r.error.message}`)
  else {
    const p = spawn(exe, [], { stdio: 'ignore' })
    await sleep(5000)
    const on = await api('profiles.status')
    log('perfil em uso', on.active, on.log[0]?.text)
    log('overlay', (await api('overlay.status')).on, '| planos durante', plans())
    if (!on.active) fail('o perfil não entrou em uso')
    await go('games.profiles')
    await shot('perfis')
    p.kill()
    await sleep(5000)
    const off = await api('profiles.status')
    log('depois', off.active, off.log[0]?.text)
    if (off.active) fail('o perfil não saiu de uso')
    if (plans() !== before) fail(`a lista de planos de energia mudou:\n${before}\n${plans()}`)
    await api('profiles.delete', { id: off.profiles.at(-1).id })
  }
  log('programas que podem ser fechados', (await api('profiles.apps')).slice?.(0, 12).map((a) => `${a.title} (${a.exe})`))
  await go('overview.panel', 3000)
  await usage('painel')
}
export default run4
