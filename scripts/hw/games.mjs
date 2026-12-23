// On the validation PC: FPS estimate, bottleneck, overlay, profiles and game library.
// With --allow-changes, a profile switches the power plan for a few seconds and puts it back.
import { spawn, spawnSync } from 'node:child_process'
import { join } from 'node:path'

export default async function run({ api, go, shot, usage, sleep, log, save, evaluate, fail, changes }) {
  await sleep(4000)
  const info = await api('app.info')
  log('version', info?.brand?.version, 'admin', info?.elevated)

  // FPS estimate
  const o = await api('estimate.options')
  log('estimate | CPU', o.cpu, '| GPU', o.gpu)
  if (!o.cpu?.known || !o.gpu?.known) fail('the hardware of this PC is not in the local database')
  for (const quality of ['low', 'ultra']) {
    const t = await api('estimate.table', { cpu: null, gpu: null, resolution: '1080p', quality })
    if (t?.error) fail(`estimate.table: ${t.error.message}`)
    else log(quality, t.length, 'games |', t.filter((g) => ['cp2077', 'cs2', 'fortnite', 'gtav', 'rdr2'].includes(g.id)).map((g) => `${g.name} ${g.fps} (${g.low}-${g.high}) ${g.limit}${g.vram ? ' not enough VRAM' : ''}`).join(' | '))
  }
  await go('games.fps')
  await shot('fps')

  // Bottleneck: two readings, so that the second one has the usage of the threads
  await go('games.bottleneck', 3000)
  log('bottleneck', await api('bottleneck.now'))
  await shot('bottleneck')

  // Overlay
  log('overlay', await api('overlay.set', { on: true }))
  await go('games.overlay', 3500)
  log('overlay on', await api('overlay.status'))
  await usage('overlay on', 10)
  await shot('overlay')
  log('overlay off', await api('overlay.set', { on: false }))

  // Library: read-only
  const games = await api('library.list')
  if (games?.error) fail(`library.list: ${games.error.message}`)
  else {
    log('games', games.length, games.map((g) => `${g.name} [${g.store}]`).join(' | '))
    const details = []
    for (const g of games.slice(0, 12)) {
      const d = await api('library.detail', { id: g.id })
      details.push({ g, d })
      log(' ', g.name, '| folder', g.path, '| saves', d.saves?.map((s) => `${s.path} (${s.source})`), '| junk', d.junk?.map((j) => `${j.title} ${(j.bytes / 1048576).toFixed(0)} MB`), '| exe', d.executables?.[0])
    }
    save('games.json', details)
    await go('games.library', 1000)
    const t = Date.now()
    for (let i = 0; i < 60; i++) {
      await sleep(1000)
      const s = await api('library.status')
      if (!s.running) break
    }
    const s = await api('library.status')
    log(`measured in ${((Date.now() - t) / 1000).toFixed(0)} s, finished: ${!s.running}`, Object.entries(s.sizes).map(([id, x]) => `${id} ${(x.bytes / 1073741824).toFixed(1)} GB (store ${((games.find((g) => g.id === id)?.declared ?? 0) / 1073741824).toFixed(1)})`).join(' | '))
    await evaluate(`document.querySelector('tbody button')?.click()`)
    await sleep(2500)
    await shot('library')
  }

  // Profile with a harmless program in the role of the game
  if (changes('a game profile with a power plan')) {
    const plans = () => spawnSync('powercfg', ['/list'], { encoding: 'latin1' }).stdout
    const before = plans()
    const exe = join(process.env.WINDIR, 'System32', 'charmap.exe')
    const st = await api('profiles.status')
    const high = '8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c'
    const r = await api('profiles.save', { id: 0, name: 'Test', exe, enabled: true, power: st.plans.find((p) => p.guid === high)?.guid ?? st.plans[0].guid, close: [], reopen: true, overlay: true })
    if (r?.error) fail(`profiles.save: ${r.error.message}`)
    else {
      const p = spawn(exe, [], { stdio: 'ignore' })
      await sleep(5000)
      const on = await api('profiles.status')
      log('profile in use', on.active, on.log[0]?.text)
      log('overlay', (await api('overlay.status')).on, '| plans meanwhile', plans())
      if (!on.active) fail('the profile did not start')
      await go('games.profiles')
      await shot('profiles')
      p.kill()
      await sleep(5000)
      const off = await api('profiles.status')
      log('afterwards', off.active, off.log[0]?.text)
      if (off.active) fail('the profile did not stop')
      if (plans() !== before) fail(`the list of power plans changed:\n${before}\n${plans()}`)
      await api('profiles.delete', { id: off.profiles.at(-1).id })
    }
  }
  log('programs that can be closed', (await api('profiles.apps')).slice?.(0, 12).map((a) => `${a.title} (${a.exe})`))
  await go('overview.panel', 3000)
  await usage('dashboard')
}
