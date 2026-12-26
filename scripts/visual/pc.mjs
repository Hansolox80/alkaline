// The example PCs of the visual checks. The container and the CI have no sensors, and a screen full of "not reported" says
// nothing about its layout. Only the test scripts read this file: the app never shows an example value.
//
// `patch(pc, cmd, answer, args)` receives the answer of the real app and returns it with the values of the example.
// `answer` is `null` when the real app had none.
import { clicked } from './clicks.mjs'
import { engines } from './engines.mjs'
import { answers } from './example.mjs'
import { standard } from './standard.mjs'

const GB = 1024 ** 3
const on = (value) => ({ state: 'available', value })
const none = { state: 'unsupported' }

/** A card for the calculators of local AI: memory in all and free (GB), and its speed (GB/s). */
const card = (name, gb, free, gbps, integrated = false) => ({ name, gb, free, gbps, integrated })

/**
 * The two PCs that the checks use: a hybrid laptop on battery power and a desktop with everything reported. `ai` goes to the
 * program with each question (see `hardware::example` in Rust), which does the sums of local AI for that hardware, and
 * `models` are the names of the database that the FPS estimate uses.
 */
export const PCS = {
  laptop: {
    cpu: 'Intel Core i7-12700H',
    gpus: ['NVIDIA GeForce RTX 3060 Laptop GPU', 'Intel(R) Iris(R) Xe Graphics'],
    models: { cpu: 'Core i7-12700H', gpu: 'GeForce RTX 3060 Laptop' },
    ram: 15.71,
    installed: 16,
    battery: true,
    ai: {
      gpus: [card('NVIDIA GeForce RTX 3060 Laptop GPU', 6, 4.6, 336), card('Intel(R) Iris(R) Xe Graphics', 0.125, 0.125, 51.2, true)],
      ram: { gb: 15.71, free: 6.9, mts: 3200, kind: 'DDR4' },
      cpu: { name: 'Intel Core i7-12700H', cores: 14, threads: 20, p: 6, e: 8, features: ['AVX', 'AVX2', 'FMA3', 'F16C', 'VNNI'] },
      drive: { model: 'KXG70ZNV1T02 NVMe KIOXIA 1024GB', mbps: 2104 },
      portable: true,
    },
  },
  desktop: {
    cpu: 'AMD Ryzen 9 9950X3D',
    gpus: ['NVIDIA GeForce RTX 5090'],
    models: { cpu: 'Ryzen 9 9950X3D', gpu: 'GeForce RTX 5090' },
    ram: 63.7,
    installed: 64,
    battery: false,
    ai: {
      gpus: [card('NVIDIA GeForce RTX 5090', 32, 21.4, 1792)],
      ram: { gb: 63.7, free: 38.2, mts: 6000, kind: 'DDR5' },
      cpu: { name: 'AMD Ryzen 9 9950X3D', cores: 16, threads: 32, features: ['AVX', 'AVX2', 'FMA3', 'F16C', 'AVX-512', 'VNNI'] },
      drive: { model: 'Samsung SSD 9100 PRO with Heatsink 4TB', mbps: 14210 },
      portable: false,
    },
  },
}

const wave = (t, a, b, period) => a + ((b - a) * (1 + Math.sin(t / period))) / 2

function gpu(pc, name, i, t) {
  const small = pc === PCS.laptop
  const integrated = i > 0
  const vram = integrated ? 0.125 : small ? 6 : 32
  const w = integrated ? none : on(wave(t, small ? 20 : 90, small ? 85 : 520, 9000))
  return {
    id: `example-${i}`,
    name,
    vendor: name.startsWith('NVIDIA') ? 'nvidia' : name.startsWith('AMD') ? 'amd' : 'intel',
    integrated,
    asleep: false,
    temp: integrated ? none : on(wave(t, 52, 71, 12000)),
    hotspot: integrated ? none : on(wave(t, 60, 82, 12000)),
    memTemp: integrated || small ? none : on(wave(t, 60, 84, 12000)),
    load: on(wave(t, 12, integrated ? 30 : 97, 7000)),
    memLoad: on(wave(t, 5, 60, 7000)),
    videoLoad: on(0),
    coreMhz: on(integrated ? 1150 : 1912),
    memMhz: on(integrated ? 1600 : 7001),
    powerW: w,
    powerLimitW: integrated ? none : on(small ? 130 : 575),
    voltage: integrated ? none : on(0.912),
    fanPct: small ? none : on(43),
    fanRpm: small ? none : on(1480),
    vramUsed: on(wave(t, vram * 0.2, vram * 0.8, 15000) * GB),
    vramTotal: on(vram * GB),
    vramShared: on((integrated ? 1.1 : 0.2) * GB),
    limits: integrated ? [] : ['power'],
    limitsKnown: !integrated,
    idle: false,
  }
}

function snapshot(pc, real) {
  const t = real.ts
  const threads = pc === PCS.laptop ? 20 : 32
  const gpus = pc.gpus.map((n, i) => gpu(pc, n, i, t))
  const used = wave(t, 0.55, 0.78, 20000) * pc.ram * GB
  return {
    ...real,
    cpu: {
      ...real.cpu,
      name: pc.cpu,
      load: on(wave(t, 8, 64, 8000)),
      cores: Array.from({ length: threads }, (_, i) => wave(t + i * 700, 3, 99, 5000)),
      topCore: 3,
      clockMhz: on(4588),
      clockAvgMhz: on(3910),
      coreClocks: Array.from({ length: threads }, (_, i) => 3100 + ((i * 137) % 1500)),
      powerW: on(wave(t, 18, 88, 8000)),
      temp: on(wave(t, 58, 93, 8000)),
      tempSource: 'package',
      limits: [],
      limitsKnown: true,
      perfLimit: on(100),
      dpc: 0.3,
      isr: 0.1,
    },
    gpus,
    primaryGpu: 0,
    ram: { used, total: pc.ram * GB, load: (used / (pc.ram * GB)) * 100, committed: used * 1.3, commitLimit: pc.ram * 1.6 * GB },
    net: { down: on(12_400_000), up: on(1_830_000) },
    disk: { down: on(182_000_000), up: on(24_500_000) },
    diskActive: on(11),
    power: power(pc, gpus[0].powerW.value, wave(t, 18, 88, 8000)),
    batteryPercent: pc.battery ? 78 : null,
    onAc: !pc.battery,
    fps: { process: 'Cyberpunk2077.exe', pid: 4242, fps: 87.4, frametimeMs: 11.4, low1: 61.2, low01: 44.8 },
    blackbox: { ...real.blackbox, recording: true, error: null, anomalies: 1 },
  }
}

function power(pc, gpuW, cpuW) {
  const base = pc.battery ? 0 : 45
  const draw = pc.battery ? cpuW + gpuW + 19 : (cpuW + gpuW + base) / 0.9
  const hour = (pc.battery ? draw / 0.9 : draw) / 1000
  return {
    measuredW: on(pc.battery ? draw : cpuW + gpuW),
    source: pc.battery ? 'battery' : 'components',
    drawW: on(draw),
    missing: [],
    costHour: on(hour * 0.85),
    costMonth: on(hour * 0.85 * 8 * 30),
  }
}

/** Settings that only a real PC has, as Windows brings them. */
const EXAMPLE = {
  hags: { value: 'on' },
  power_plan: { value: 'balanced' },
  core_parking: { value: 'off' },
  turbo: { value: 'default' },
  usb_suspend: { value: 'off' },
  pcie_savings: { value: 'off' },
  memory_compression: { value: 'off' },
}
const missing = (x) => x.fixed && x.value === null && x.id in EXAMPLE

const patches = {
  'app.live': (pc, r) => {
    const snapshot_ = snapshot(pc, r.snapshot)
    const last = snapshot_.ts
    const points = Array.from({ length: 300 }, (_, i) => {
      const ts = last - (299 - i) * 1000
      return {
        ts,
        cpuTemp: wave(ts, 58, 93, 8000),
        gpuTemp: wave(ts, 52, 71, 12000),
        gpuHotspot: wave(ts, 60, 82, 12000),
        cpuLoad: wave(ts, 8, 64, 8000),
        gpuLoad: wave(ts, 12, 97, 7000),
        ramLoad: wave(ts, 55, 78, 20000),
        drawW: wave(ts, 60, 190, 8000),
      }
    })
    return { snapshot: snapshot_, points }
  },
  'energy.status': (pc, r) => {
    const s = snapshot(pc, { ...r, ts: Date.now(), cpu: {}, blackbox: {} })
    return {
      ...r,
      hasBattery: pc.battery,
      onAc: !pc.battery,
      power: s.power,
      components: [
        { name: pc.cpu, watts: s.cpu.powerW },
        { name: pc.gpus[0], watts: s.gpus[0].powerW },
      ],
      rails: pc.battery ? [] : [['+12V', 12.096], ['+5V', 5.04], ['+3.3V', 3.328]].map(([name, v]) => ({ name, volts: on(v) })),
      batteries: pc.battery
        ? [
            {
              name: 'DELL 70N2F95',
              manufacturer: 'SMP',
              chemistry: 'Li-ion',
              designMwh: on(86000),
              fullMwh: on(78432),
              wearPct: on(8.8),
              cycles: on(212),
              currentMwh: on(61180),
              voltageV: on(11.86),
              rateW: on(-s.power.drawW.value),
              charging: false,
              onAc: false,
            },
          ]
        : [],
      baseWatts: pc.battery ? 14 : 45,
      baseAuto: true,
    }
  },
  'optimizer.status': (pc, r) => {
    const tweaks = r.tweaks.map((x) => (missing(x) ? { ...x, ...EXAMPLE[x.id], fixed: false, note: null } : x))
    const row = (id) => tweaks.find((x) => x.id === id)
    const profiles = r.profiles.map((p) => ({ ...p, left: p.items.filter((i) => !row(i.id).fixed && row(i.id).value !== i.value).length }))
    return { ...r, tweaks, profiles }
  },
  'optimizer.preview': (pc, r) =>
    r.map((x) => {
      const e = EXAMPLE[x.id]
      if (!e || !x.reason) return x
      return { ...x, reason: null, lines: e.value === x.value ? [] : [{ what: x.title, place: null, before: '1', after: '0' }] }
    }),
  'optimizer.memory': (pc) => ({ now: { standby: pc.ram * 0.19 * GB, free: pc.ram * 0.07 * GB }, total: pc.ram * GB }),
  'optimizer.drives': (pc, r) => {
    const day = 86_400_000
    const drive = (letter, label, total, bus, media, last) => ({ letter, label, total: total * 1e9, model: '', bus, media, reason: null, last })
    return {
      drives: [
        drive('C:', 'Windows', 999.4, 'NVMe', 'ssd', Date.now() - 3 * day),
        drive('D:', 'Games', 2000.3, 'SATA', 'ssd', Date.now() - 11 * day),
        // The reason comes from the app, in the language of the screen.
        { ...drive('E:', 'Backup', 4000.7, 'USB', 'hdd', null), reason: r.drives.find((d) => d.reason)?.reason ?? null },
      ],
      weekly: true,
      automatic: true,
    }
  },
  'estimate.options': (pc, r) => ({ ...r, cpu: { name: pc.cpu, known: pc.models.cpu, loose: false }, gpu: { name: pc.gpus[0], known: pc.models.gpu, loose: false } }),
  'optimizer.dns': (pc, r) => ({ ...r, connection: pc.battery ? 'Wi-Fi' : 'Ethernet', servers: ['192.168.0.1'], reason: null }),
  'optimizer.testDns': () =>
    [
      [null, '192.168.0.1', 18.2],
      ['cloudflare', '1.1.1.1', 9.4],
      ['google', '8.8.8.8', 14.7],
      ['quad9', '9.9.9.9', 22.9],
    ].map(([id, server, ms], i) => ({ id, server, ms, lost: i === 3 ? 1 : 0, asked: 5 })),
  'optimizer.timer': () => ({ now: 0.5, coarsest: 15.625, finest: 0.5, held: true }),
  'activity.memory': (pc, r) => {
    const total = pc.ram * GB
    const used = total * 0.74
    return {
      ...r,
      total,
      installed: pc.installed * GB,
      used,
      cached: total * 0.21,
      committed: used * 1.34,
      commitLimit: total * 1.6,
      parts: { programs: used * 0.61, compressed: used * 0.05, graphics: used * 0.08, windows: used * 0.14, rest: used * 0.12 },
      programs: [
        ['chrome.exe', 'Google Chrome', 0.18, 41],
        ['Cyberpunk2077.exe', 'Cyberpunk 2077 (C) 2020 by CD Projekt RED', 0.16, 1],
        ['ollama.exe', 'Ollama', 0.11, 3],
        ['Discord.exe', 'Discord', 0.05, 6],
        ['Code.exe', 'Visual Studio Code', 0.04, 12],
        ['explorer.exe', 'Windows Explorer', 0.02, 1],
        ['steamwebhelper.exe', 'Steam Client WebHelper', 0.02, 7],
        ['svchost.exe', 'Host Process for Windows Services', 0.02, 84],
      ].map(([name, title, share, processes], i) => ({ name, title, memory: used * share, processes, system: i > 6 })),
      others: 63,
    }
  },
}

/** What has to be asked in another way, because the program would answer about the PC of the tests. */
export const ask = (pc, cmd, args) => (cmd === 'estimate.table' ? { ...args, cpu: args.cpu ?? pc.models.cpu, gpu: args.gpu ?? pc.models.gpu } : args)

const ready = new Map()

/** Where the rows of each list that can be long are. */
const LONG = { 'sensors.list': null, 'library.list': null, 'app.changes': null, 'startup.list': 'items', 'drivers.info': 'packages', 'usbcom.list': 'groups', 'activity.status': 'apps', 'crashes.list': 'items', 'network.scanStatus': 'hosts' }

/** The same rows again and again, each one with a name of its own, until there are `n`. */
function crowded(cmd, answer, n) {
  const list = LONG[cmd]
  const rows = list ? answer[list] : answer
  const row = (_, i) => {
    const like = rows[i % rows.length]
    const own = { id: typeof like.id === 'number' ? i + 1 : `${cmd}-${i}`, ip: `10.0.${i >> 8}.${i & 255}` }
    for (const k of ['name', 'title']) if (like[k]) own[k] = `${i + 1} ${like[k]}`
    return { ...like, ...own }
  }
  const many = rows.length ? Array.from({ length: n }, row) : rows
  return list ? { ...answer, [list]: many } : many
}

/** States that few PCs have, for the one of the long lists. */
const RARE = {
  'app.autostart': (r) => ({ ...r, mode: 'normal', other: { path: 'D:\\Portable programs\\alkaline-1.1.0-beta.1-portable-win64\\alkaline.exe', exists: true } }),
  'eco.status': (r) => ({ ...r, on: false, since: null, otherPlan: false, cpu: [99, 99], gpus: [], gpuError: null }),
  'system.info': (r) => ({
    ...r,
    memory: { ...r.memory, configured: 4800, mode: 'base' },
    smbios: { ...r.smbios, memory: r.smbios.memory.map((m) => ({ ...m, configured: 4800 })) },
  }),
}

/** Everything that the example PC answers without asking the program. */
function all(pc, engine, lang, busy) {
  if (!pc) return clicked({ ram: 16 })
  const base = { ...clicked(pc), ...answers(pc, lang, busy) }
  return engine ? engines(base, engine, { lang, busy, laptop: pc === PCS.laptop, gpu: pc.gpus[0] }) : base
}

/** The commands that have an example. */
export const EXAMPLES = new Set(Object.keys(all(PCS.laptop, 'ollama', 'en', false)))

/**
 * `busy` = in the middle of every test and every download. `crowd` = how many rows each long list has. `engine` = the AI
 * program in use, one of the names of `engines.mjs`. `elevated` = with the rights of an Administrator.
 */
export function patch(pc, cmd, answer, args, { elevated = true, ...how } = {}) {
  const given = example(pc, cmd, answer, args, how)
  return pc && !elevated ? standard(cmd, given, answer, how.lang) : given
}

function example(pc, cmd, answer, args, { lang = 'en', busy = false, crowd = 0, engine = null }) {
  const key = `${pc?.cpu}/${lang}/${busy}/${engine}`
  if (!ready.has(key)) ready.set(key, all(pc, engine, lang, busy))
  if (pc && patches[cmd]) return patches[cmd](pc, answer, args)
  const given = ready.get(key)[cmd]?.(answer, args) ?? answer
  if (!crowd) return given
  if (RARE[cmd]) return RARE[cmd](given)
  return cmd in LONG ? crowded(cmd, given, crowd) : given
}
