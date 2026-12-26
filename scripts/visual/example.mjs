// What the two example PCs of `pc.mjs` answer to the commands that depend on real hardware or on months of use. The names
// are long on purpose, the lists are full, and the texts come from the dictionaries of the backend.
import { number, words } from './words.mjs'

const GB = 1024 ** 3
const MB = 1024 ** 2
const MIN = 60_000
const HOUR = 60 * MIN
const DAY = 24 * HOUR
const on = (value) => ({ state: 'available', value })
const none = { state: 'unsupported' }
const range = (n, f) => Array.from({ length: n }, (_, i) => f(i))
const wave = (i, a, b, period) => a + ((b - a) * (1 + Math.sin(i / period))) / 2
const round = (v, digits = 0) => Number(v.toFixed(digits))
const pings = (avg, spread, lost = 0, sent = 60) => ({
  sent,
  lost,
  lossPct: (100 * lost) / sent,
  avg,
  min: round(avg - spread / 2, 1),
  max: round(avg + spread * 3, 1),
  median: round(avg - spread / 8, 1),
  p95: round(avg + spread * 2, 1),
  jitter: round(spread / 3, 1),
})
/** A QR code only has to look like one here: nobody reads it. */
/** Fifteen minutes of the Black Box, a reading each second and a half. */
const recorded = (end) => {
  const track = (a, b, period) => range(600, (i) => round(wave(i, a, b, period), 1))
  return {
    ts: range(600, (i) => end - (599 - i) * 1500),
    cpuTemp: track(58, 93, 41),
    gpuTemp: track(52, 78, 63),
    gpuHotspot: track(60, 104, 63),
    cpuClock: track(3900, 5120, 37),
    gpuClock: track(1905, 2740, 52),
    cpuLoad: track(12, 78, 41),
    gpuLoad: track(35, 99, 63),
    ramLoad: track(61, 96, 180),
    vramLoad: track(40, 88, 160),
    cpuPower: track(38, 142, 41),
    gpuPower: track(120, 460, 63),
    wallPower: track(260, 720, 52),
    fps: range(600, (i) => (i < 120 ? null : round(wave(i, 72, 118, 29), 1))),
  }
}
const qr = (size) => ({ size, path: range(size, (y) => range(size, (x) => ((x * 7 + y * 13 + x * y) % 3 === 0 ? `M${x} ${y}h1v1h-1z` : '')).join('')).join('') })

/** The answers of one PC, in one language. `busy` = in the middle of every test and every download. */
export function answers(pc, lang, busy) {
  const say = words(lang)
  const n = number(lang)
  const pt = lang === 'pt-BR'
  const laptop = pc.battery
  const now = Date.now()
  const gpu = pc.gpus[0]
  const action = (label, kind, target, more = {}) => ({ label, kind, target, needsAdmin: false, needsReboot: false, ...more })

  const monitors = laptop
    ? [
        { device: '\\\\.\\DISPLAY1', name: say('display_built_in'), adapter: pc.gpus[1], primary: true, current: { width: 2560, height: 1440, hz: 60, bpp: 32 }, maxHz: 240, dynamicHz: null, native: [2560, 1440], rates: [60, 120, 165, 240], hdr: 'unsupported' },
        { device: '\\\\.\\DISPLAY2', name: 'LG ULTRAGEAR+ 45GR95QE-B', adapter: gpu, primary: false, current: { width: 3440, height: 1440, hz: 240, bpp: 32 }, maxHz: 240, dynamicHz: null, native: [3440, 1440], rates: [60, 100, 120, 144, 175, 200, 240], hdr: 'on' },
      ]
    : [
        { device: '\\\\.\\DISPLAY1', name: 'ASUS ROG Swift OLED PG32UCDM', adapter: gpu, primary: true, current: { width: 3840, height: 2160, hz: 240, bpp: 32 }, maxHz: 240, dynamicHz: null, native: [3840, 2160], rates: [24, 30, 48, 50, 60, 100, 120, 144, 165, 200, 240], hdr: 'on' },
        { device: '\\\\.\\DISPLAY2', name: 'DELL U2723QE', adapter: gpu, primary: false, current: { width: 3840, height: 2160, hz: 60, bpp: 32 }, maxHz: 60, dynamicHz: null, native: [3840, 2160], rates: [30, 60], hdr: 'off' },
      ]

  const link = (gen, width, maxGen = gen, maxWidth = width) => ({ gen, width, maxGen, maxWidth })
  const disk = (index, model, bus, media, size, letters, more = {}) => ({ index, model, serial: `S6${index}ZNF0T${7 * (index + 3)}1842K`, firmware: '4B2QJXD7', bus, media, size, removable: false, letters, link: null, system: index === 0, asleep: false, ...more })
  const disks = [
    disk(0, laptop ? 'KXG70ZNV1T02 NVMe KIOXIA 1024GB' : 'Samsung SSD 9100 PRO with Heatsink 4TB', 'NVMe', 'ssd', laptop ? 1_024_209_543_168 : 4_000_787_030_016, ['C:'], { link: laptop ? link(4, 4) : link(5, 4) }),
    disk(1, 'Samsung SSD 870 QVO 8TB', 'SATA', 'ssd', 8_001_563_222_016, ['D:', 'E:']),
    disk(2, 'ST16000NM001G-2KK103', 'SATA', 'hdd', 16_000_900_661_248, ['F:'], { asleep: laptop }),
    disk(3, 'SanDisk Extreme Portable SSD V2', 'USB', 'ssd', 2_000_398_934_016, ['G:'], { removable: true }),
  ]
  const attr = (id, current, worst, threshold, raw) => ({ id, name: say(`smart_attr_${id}`), current, worst, threshold, raw })
  const smart = [
    { status: 'healthy', reasons: [], lifePct: on(97), temp: on(48), hours: on(4312), cycles: on(1204), written: on(38.42e12), read: on(61.07e12), errors: on(0), unsafeShutdowns: on(37), sparePct: on(100), attrs: [], source: say('smart_source_nvme') },
    {
      status: 'warning',
      reasons: [say('smart_worn'), say('smart_reallocated', { n: 12 })],
      lifePct: on(17),
      temp: on(39),
      hours: on(26_871),
      cycles: on(842),
      written: on(2.61e15),
      read: on(1.94e15),
      errors: on(0),
      unsafeShutdowns: on(118),
      sparePct: on(34),
      attrs: [attr(5, 98, 98, 10, 12), attr(9, 94, 94, 0, 26_871), attr(12, 99, 99, 0, 842), attr(190, 61, 45, 0, 39), attr(199, 100, 100, 0, 0), attr(241, 99, 99, 0, 5_097_656_250)],
      source: 'ATA S.M.A.R.T.',
    },
    { status: 'critical', reasons: [say('smart_pending', { n: 184 }), say('smart_uncorrectable', { n: 26 })], lifePct: none, temp: laptop ? { state: 'unavailable', value: say('smart_asleep') } : on(44), hours: on(51_022), cycles: on(3105), written: none, read: none, errors: on(26), unsafeShutdowns: none, sparePct: none, attrs: [attr(1, 71, 64, 44, 12_884_901), attr(5, 88, 88, 36, 184), attr(197, 92, 90, 0, 184), attr(198, 92, 90, 0, 26)], source: 'ATA S.M.A.R.T.' },
    { status: 'unknown', reasons: [], lifePct: none, temp: none, hours: none, cycles: none, written: none, read: none, errors: none, unsafeShutdowns: none, sparePct: none, attrs: [], source: null },
  ]
  const volume = (letter, label, total, free, diskIndex, more = {}) => ({ letter, label, fs: 'NTFS', total, free, kind: 'fixed', disk: diskIndex, system: letter === 'C:', ...more })
  const volumes = [
    volume('C:', 'Windows', disks[0].size * 0.97, 41.2 * GB, 0),
    volume('D:', 'Games and programs', 5.4e12, 1.93e12, 1),
    volume('E:', 'Video editing', 2.6e12, 88e9, 1),
    volume('F:', 'Backup', 16e12, 9.71e12, 2),
    volume('G:', 'SANDISK', 2e12, 1.44e12, 3, { fs: 'exFAT', kind: 'removable' }),
    volume('Z:', 'NAS', 24e12, 3.1e12, null, { kind: 'network' }),
  ]

  const card = (name, i) => {
    const small = laptop && i === 0
    const inside = laptop && i > 0
    return {
      id: `example-${i}`,
      name,
      vendor: name.startsWith('NVIDIA') ? 'nvidia' : 'intel',
      integrated: inside,
      asleep: false,
      architecture: inside ? 'Xe-LP (Gen 12)' : small ? 'Ampere (GA106)' : 'Blackwell (GB202)',
      cores: inside ? 96 : small ? 3840 : 21_760,
      deviceId: inside ? '8086:46A6' : small ? '10DE:2520' : '10DE:2B85',
      boardMaker: inside ? 'Dell Inc.' : small ? 'Dell Inc.' : 'ASUSTeK Computer Inc.',
      revision: 'A1',
      vramBytes: (inside ? 0.125 : small ? 6 : 32) * GB,
      sharedBytes: (pc.ram / 2) * GB,
      vramType: inside ? null : small ? 'GDDR6' : 'GDDR7',
      busWidth: inside ? null : small ? 192 : 512,
      bandwidthGbs: inside ? null : small ? 336 : 1792,
      clocks: { baseMhz: small ? 900 : 2017, boostMhz: small ? 1425 : 2407, maxCoreMhz: small ? 2100 : 3090, memMhz: small ? 7001 : 14_001 },
      driverVersion: inside ? '31.0.101.5592' : '32.0.15.9186',
      driverPublic: inside ? null : '591.86',
      driverDateMs: now - (inside ? 640 : 19) * DAY,
      wddm: '3.2',
      featureLevel: inside ? '12_1' : '12_2',
      vbios: inside ? null : small ? '94.06.13.00.B7' : '98.02.2E.00.55',
      link: inside ? null : small ? link(4, 8, 4, 16) : link(5, 16),
      rebar: !inside,
      hags: !inside,
      limits: inside ? null : small ? { currentW: 130, defaultW: 80, rangeW: [1, 130] } : { currentW: 575, defaultW: 575, rangeW: [400, 600] },
      tempSlowdown: inside ? null : small ? 102 : 90,
      tempShutdown: inside ? null : small ? 105 : 95,
      instanceId: `PCI\\VEN_10DE&DEV_2520&SUBSYS_0A861028&REV_A1\\4&2A7E1D${i}&0&0008`,
    }
  }

  const row = (id, hw, name, kind, unit, value, source, span = 0.2) => ({ id, hw, name, kind, value: on(value), source, unit, min: round(value * (1 - span), 2), max: round(value * (1 + span), 2) })
  const board = laptop ? 'Alienware 0N3TN7' : 'ASUS ROG CROSSHAIR X870E HERO BTF (Nuvoton NCT6799D)'
  const deep = 'LibreHardwareMonitor'
  const threads = laptop ? 20 : 32
  const sensors = [
    row('cpu/temp', pc.cpu, 'CPU', 'temperature', '°C', 71.3, deep),
    row('cpu/load', pc.cpu, say('sensor_load_total'), 'load', '%', 36.4, 'Windows', 0.9),
    row('cpu/clock', pc.cpu, say('sensor_clock_max'), 'clock', 'MHz', 4588, 'Windows'),
    row('cpu/power', pc.cpu, 'CPU Package', 'power', 'W', 61.4, deep),
    ...range(threads / 2, (i) => row(`cpu/core${i}`, pc.cpu, `CPU Core #${i + 1}`, 'temperature', '°C', 58 + ((i * 7) % 19), deep)),
    ...range(threads / 2, (i) => row(`cpu/clock${i}`, pc.cpu, `CPU Core #${i + 1}`, 'clock', 'MHz', 3100 + ((i * 137) % 1500), deep)),
    ...range(8, (i) => row(`board/v${i}`, board, ['Vcore', '+12V', '+5V', '+3.3V', 'DIMM', 'VDDCR SOC', 'VDD MISC', 'CMOS Battery'][i], 'voltage', 'V', [1.312, 12.096, 5.04, 3.328, 1.35, 1.05, 1.1, 3.02][i], deep, 0.02)),
    ...range(7, (i) => row(`board/fan${i}`, board, ['CPU Fan', 'CPU Optional Fan', 'Chassis Fan #1', 'Chassis Fan #2', 'Chassis Fan #3', 'AIO Pump', 'Water Pump+'][i], 'fan', 'RPM', [1480, 1495, 980, 1002, 975, 3120, 0][i], deep)),
    ...range(6, (i) => row(`gpu/${i}`, gpu, ['GPU Core', 'GPU Hot Spot', 'GPU Memory Junction', 'GPU Power', 'GPU Core Clock', 'GPU Memory Used'][i], ['temperature', 'temperature', 'temperature', 'power', 'clock', 'data'][i], ['°C', '°C', '°C', 'W', 'MHz', 'GB'][i], [66.2, 78.4, 84, 311.7, 2610, 11.42][i], 'NVML')),
    ...disks.slice(0, 2).map((d, i) => row(`disk/${i}`, d.model, say('smart_attr_190'), 'temperature', '°C', 41 + i * 6, deep)),
    { ...row('net/down', laptop ? 'Killer(R) Wi-Fi 6E AX1675i 160MHz Wireless Network Adapter (211NGW)' : 'Marvell AQtion 10Gbit Network Adapter', 'Download', 'throughput', 'MB/s', 11.8, 'Windows'), min: 0, max: 98.4 },
    { id: 'chipset/temp', hw: board, name: 'Chipset', kind: 'temperature', value: { state: 'unavailable', value: say('sensor_warming_up') }, source: deep, unit: '°C', min: null, max: null },
  ]

  const usage = [
    ['Cyberpunk2077.exe', 'Cyberpunk 2077 (C) 2020 by CD Projekt RED', 1, 31.4, 5.9, 92.1, '3D', 5.1, 22.4, 1.2, 18, 12, 6, false],
    ['chrome.exe', 'Google Chrome', 41, 6.2, 3.1, 4.4, 'VideoDecode', 0.6, 1.1, 0.4, 3200, 210, 48, false],
    ['Code.exe', 'Visual Studio Code', 12, 2.1, 1.4, 0.3, '3D', 0.2, 0.2, 0.1, 14, 6, 9, false],
    ['ollama.exe', 'Ollama', 3, 1.9, 2.2, 11.8, 'Compute_0', 4.4, 0, 0, 0, 0, 2, false],
    ['Discord.exe', 'Discord', 6, 1.6, 0.6, 1.2, '3D', 0.1, 0, 0.1, 22, 24, 11, false],
    ['System', null, 1, 1.2, 0.2, 0, null, 0, 0.3, 3.6, 4, 2, 7, true],
    ['MsMpEng.exe', 'Antimalware Service Executable', 1, 0.9, 0.3, 0, null, 0, 6.1, 0.2, 0, 0, 2, true],
    ['steamwebhelper.exe', 'Steam Client WebHelper', 7, 0.7, 0.5, 0.6, '3D', 0.1, 0, 0, 1, 1, 5, false],
    ['NVIDIA Broadcast.exe', 'NVIDIA Broadcast', 2, 0.6, 0.4, 3.9, 'Compute_1', 0.7, 0, 0, 0, 0, 1, false],
    ['svchost.exe', 'Host Process for Windows Services', 84, 0.6, 0.9, 0, null, 0, 0.1, 0.2, 9, 3, 31, true],
    ...range(24, (i) => [`BackgroundTaskHost${i}.exe`, `Background program number ${i + 1}`, 1, 0.1, 0.05, 0, null, 0, 0, 0, null, null, 0, i % 3 === 0]),
  ].map(([name, title, count, cpu, memory, load, engine, vram, read, write, down, up, connections, system], i) => ({
    name,
    title,
    pids: range(count, (k) => 1200 + i * 96 + k * 4),
    cpu,
    memory: memory * GB,
    gpu: load,
    engine,
    vram: vram * GB,
    read: read * MB,
    write: write * MB,
    down: down === null ? null : down * 1024,
    up: up === null ? null : up * 1024,
    connections,
    system,
  }))

  const stressSeries = {
    ts: range(240, (i) => now - (240 - i) * 1000),
    cpuTemp: range(240, (i) => round(52 + 41 * (1 - Math.exp(-i / 30)), 1)),
    gpuTemp: range(240, (i) => round(44 + 34 * (1 - Math.exp(-i / 45)), 1)),
    cpuMhz: range(240, (i) => round(wave(i, 3900, 4400, 9))),
    gpuMhz: range(240, (i) => round(wave(i, 1650, 1912, 12))),
    cpuW: range(240, (i) => round(wave(i, 88, 109, 7), 1)),
    gpuW: range(240, (i) => round(wave(i, 104, 126, 11), 1)),
  }
  const peak = { cpuTemp: 93, gpuTemp: 78, gpuHotspot: 91, cpuW: 109, gpuW: 126, cpuMhzMin: 3900, gpuMhzMin: 1650 }
  const passed = { outcome: 'passed', title: say('stress_passed'), text: say('stress_passed_text', { time: '15 min' }) }
  const unstable = { outcome: 'failed', title: say('ramtest_whea'), text: say('stress_whea', { what: say('hw_cpu') }) }
  const hot = { outcome: 'failed', title: say('stress_too_hot', { what: say('stress_hotspot'), temp: '105 °C' }), text: say('stress_too_hot_text', { limit: '105 °C', time: '6 min 12 s' }) }

  const metric = (id, label, value, unit, lower = false) => ({ id, label, value, unit, lower })
  // Two sizes per octave, from 16 KB to 256 MB.
  const cacheCurve = range(29, (i) => [(i % 2 ? 24 : 16) * 2 ** Math.floor(i / 2), i < 4 ? 1.1 : i < 13 ? 3.4 : i < 21 ? 12.8 : 82.6])
  const bench = (id, ago, config, score, metrics, more = {}) => ({ ts: now - ago, id, config, key: `${id}/${config}`, score, metrics, cpu: pc.cpu, gpu, ...more })
  /** Render, disk and the others give back what `modules/bench` does: same names, same units, same order. */
  const diskName = `C: (${disks[0].model})`
  const small = (id, name, speed, avg, p99) => [
    metric(id, say(name), speed, 'MB/s'),
    metric(`${id}.avg`, say('bench_avg'), avg, 'µs', true),
    metric(`${id}.p99`, say('bench_p99'), p99, 'µs', true),
  ]
  const diskMetrics = (part = 1) => [
    metric('seq8.read', say('disk_seq8_read'), round(7142.8 * part, 1), 'MB/s'),
    metric('seq8.write', say('disk_seq8_write'), round(6388.1 * part, 1), 'MB/s'),
    metric('seq1.read', say('disk_seq1_read'), 4120.4, 'MB/s'),
    metric('seq1.write', say('disk_seq1_write'), 5207.9, 'MB/s'),
    metric('rnd32.read', say('disk_rnd32_read'), 912.4, 'MB/s'),
    metric('rnd32.write', say('disk_rnd32_write'), 688.7, 'MB/s'),
    ...small('rnd1.read', 'disk_rnd1_read', 88.2, 46.4, 128.5),
    ...small('rnd1.write', 'disk_rnd1_write', 214.6, 19.1, 61.2),
  ]
  const render = (ago, multi, single) =>
    bench('render', ago, say('bench_with_time', { name: say('bench_both'), time: '30 s' }), multi, [metric('multi', say('bench_multi'), multi, 'pts'), metric('single', say('bench_single'), single, 'pts'), metric('ratio', say('bench_ratio'), round(multi / single, 2), '×')])
  const scene = (ago, fps, low) =>
    bench('scene', ago, say('bench_scene_config', { w: 1920, h: 1080, name: say('quality_ultra'), time: '1 min' }), fps * 2.0736, [metric('score', say('fact_score'), round(fps * 2.0736, 1), 'pts'), metric('fps', say('bench_fps'), fps, 'FPS'), metric('low1', say('bench_low1'), low, 'FPS')])
  const benchResults = [
    render(9 * DAY, 17_980, 1462),
    render(2 * HOUR, 18_422, 1487),
    scene(6 * DAY, 139.8, 96.4),
    scene(3 * HOUR, 142.6, 98.1),
    bench('physics', DAY, say('bench_million'), 20_661, [metric('score', say('fact_score'), 20_661, 'pts'), metric('steps', say('bench_steps'), 206.6, '/s'), metric('time', say('bench_time'), 2.42, 's', true)]),
    bench('memory', DAY, say('bench_loading', { drive: diskName }), null, [metric('l1', say('bench_l1'), 1.1, 'ns', true), metric('l2', say('bench_l2'), 3.4, 'ns', true), metric('l3', say('bench_l3'), 12.8, 'ns', true), metric('ram', say('bench_ram_label'), 82.6, 'ns', true), metric('read', say('bench_read'), 71.4, 'GB/s'), metric('write', say('bench_write'), 68.9, 'GB/s'), metric('copy', say('bench_copy'), 64.2, 'GB/s'), metric('load', say('bench_load'), 0.94, 's', true), metric('pack', say('bench_read'), 3.18, 'GB/s'), metric('unpack', say('bench_unpack'), 9.71, 'GB/s'), metric('files', say('bench_files'), 6418, '/s')], { curve: cacheCurve }),
    bench('disk', 32 * DAY, `${diskName} · 1 GB`, null, diskMetrics(1.02)),
    bench('disk', 2 * DAY, `${diskName} · 1 GB`, null, diskMetrics()),
    bench('ai', 3 * DAY, gpu, null, [metric('ram', say('bench_ram_read'), 58.8, 'GB/s'), metric('vram', say('bench_vram'), 312.4, 'GB/s'), metric('up', say('bench_bus_up'), 12.6, 'GB/s'), metric('down', say('bench_bus_down'), 11.9, 'GB/s'), metric('budget', say('bench_budget'), 5.63, 'GB')], {
      models: [
        ['1.7B', 1.1, 'gpu', 1, [92, 141]],
        ['8B', 4.9, 'gpu', 1, [38, 55]],
        ['14B', 9, 'split', 0.52, [9, 14]],
        ['32B', 19.8, 'ram', 0, [2.1, 3.3]],
        ['70B', 42.5, 'no', 0, null],
      ].map(([size, bytes, fit, onGpu, tokens]) => ({ size, quant: 'Q4_K_M', bytes: bytes * GB, need: (bytes + 1.2) * GB, fit, onGpu, tokens })),
    }),
  ]

  const fact = (id, group, label, more, section) => ({ id, group, label, ...(section ? { section } : {}), ...more })
  const snap = (id, name, note, ago, shift) => ({
    id,
    ts: now - ago,
    name,
    note,
    facts: [
      fact('cpu', 'hardware', say('fact_cpu'), { text: say('fact_cpu_text', { name: pc.cpu, cores: laptop ? 14 : 16, threads }) }),
      fact('gpu', 'hardware', say('fact_gpu'), { text: gpu }),
      fact('ram', 'hardware', 'RAM', { text: say('fact_ram', { size: `${pc.installed} GB`, n: 2 }) }),
      fact('driver', 'versions', say('fact_driver', { name: gpu }), { text: shift ? '580.97' : '591.86' }),
      fact('bios', 'versions', 'BIOS', { text: shift ? '1.24.0' : '1.25.0' }),
      fact('plan', 'settings', say('fact_plan'), { text: shift ? say('fact_balanced') : say('fact_performance') }),
      fact('idle.cpu', 'idle', say('fact_cpu_temp'), { value: 48 + shift, unit: '°C', better: 'lower' }),
      fact('idle.gpu', 'idle', say('fact_gpu_temp'), { value: 41 + shift, unit: '°C', better: 'lower' }),
      fact('load.cpu', 'load', say('fact_cpu_peak'), { value: 91 + shift, unit: '°C', better: 'lower' }, say('fact_load', { name: ['CPU', 'GPU'], time: '10 min' })),
      fact('load.clock', 'load', say('fact_cpu_clock'), { value: 3912 - shift * 40, unit: 'MHz', better: 'higher' }, say('fact_load', { name: ['CPU', 'GPU'], time: '10 min' })),
      fact('load.gpu', 'load', say('fact_gpu_peak'), { value: 78 + shift, unit: '°C', better: 'lower' }, say('fact_load', { name: ['CPU', 'GPU'], time: '10 min' })),
      fact('score', 'scores', say('bench_multi'), { value: 18_422 - shift * 120, unit: 'pts', better: 'higher' }, say('bench_render')),
    ],
    remarks: shift ? [say('snapshot_busy', { load: 14 })] : [],
  })

  const games = [
    ['steam', 'Cyberpunk 2077', 91.4, 1],
    ['steam', 'Counter-Strike 2', 58.2, 0.2],
    ['epic', 'Alan Wake 2: Deluxe Edition', 88.9, 41],
    ['xbox', 'Microsoft Flight Simulator 2024 – Aviator Edition', 212.7, 12],
    ['steam', "Baldur's Gate 3", 146.1, 96],
    ['battlenet', 'Call of Duty®: Black Ops 7 – Vault Edition (Campaign, Multiplayer and Zombies)', 189.3, 3],
    ['gog', 'The Witcher 3: Wild Hunt – Game of the Year Edition', 68.4, 402],
    ['ea', 'EA SPORTS FC™ 26', 51.8, 7],
    ['ubisoft', "Assassin's Creed® Shadows", 118.6, 88],
    ['rockstar', 'Red Dead Redemption 2', 119.9, 260],
    ['riot', 'VALORANT', 41.7, 0.5],
    ['roblox', 'Roblox', 1.2, 5],
    ['steam', '黒神話：悟空 (Black Myth: Wukong)', 131.2, null],
    ['steam', 'Coração do Sertão: Edição de Colecionador', 12.4, null],
  ].map(([store, name, size, ago], i) => ({ id: `${store}:${i}`, name, store, path: `D:\\${store === 'steam' ? 'SteamLibrary\\steamapps\\common' : 'Games'}\\${name.replace(/[:®™]/g, '')}`, declared: size * GB, lastPlayed: ago === null ? null : now - ago * DAY, launch: store === 'rockstar' ? null : `${store}://run/${i}` }))
  const sizes = { running: busy, sizes: Object.fromEntries(games.slice(0, busy ? 4 : 14).map((g, i) => [g.id, { bytes: g.declared * 1.03, files: 41_200 + i * 977, workshop: i === 1 ? 6.2 * GB : 0 }])), current: busy ? games[4].name : null }

  const running = (exe, title, memory, processes, more = {}) => ({ exe, title, path: `C:\\Program Files\\${title}\\${exe}`, memory: memory * GB, processes, window: true, ...more })
  const plans = [
    { guid: '381b4222-f694-41f0-9685-ff5bb260df2e', name: say('fact_balanced'), active: true },
    { guid: '8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c', name: say('plan_high'), active: false },
  ]
  const curves = [
    { id: 1, name: say('curve_silent'), sources: ['cpu', 'gpu'], mix: 'max', points: [[40, 20], [60, 30], [75, 50], [85, 75], [92, 100]], hysteresis: 4 },
    { id: 2, name: say('curve_balanced'), sources: ['cpu', 'gpu'], mix: 'max', points: [[35, 25], [50, 35], [65, 55], [78, 80], [88, 100]], hysteresis: 4 },
    { id: 3, name: say('curve_performance'), sources: ['gpu'], mix: 'average', points: [[30, 40], [45, 55], [60, 75], [75, 95], [82, 100]], hysteresis: 3 },
  ]
  /** What a curve asks for at a temperature. */
  const demand = ({ points }, at) => {
    const i = points.findIndex(([t]) => t >= at)
    const [[t0, p0], [t1, p1]] = [points[i - 1], points[i]]
    return round(p0 + ((at - t0) / (t1 - t0)) * (p1 - p0))
  }
  const followed = curves.map((c) => ({ temp: c.sources[0] === 'cpu' ? 71 : 66, held: c.sources[0] === 'cpu' ? 70 : 65 })).map((x, i) => ({ ...x, percent: demand(curves[i], x.held) }))
  const lights = [
    { id: 1, name: 'White only', components: 5, current: true },
    { id: 2, name: 'Processor temperature on the fans', components: 3, current: false },
  ]

  const report = (id, process, verdict, ago, shares) => ({
    id: now - ago - id,
    process,
    seconds: 612,
    skipped: 74,
    verdict,
    mixed: false,
    title: say(`bottleneck_${verdict}`),
    text: say('bottleneck_share', { name: say(`bottleneck_at_${verdict}`), p: shares[0][1], time: '10 min 12 s', text: say(verdict === 'gpu' ? 'verdict_gpu' : 'verdict_thread') }),
    tips: verdict === 'gpu' ? [say('tip_upscaling'), say('tip_effects'), say('tip_resolution')] : [say('tip_view_distance'), say('tip_close_programs'), say('tip_xmp')],
    shares,
    fps: { avg: 87.4, low1: 61.2, low01: 44.8 },
    cpu: { avg: 48, max: 77 },
    core: { avg: 91, max: 100 },
    thread: { avg: 64, max: 98 },
    gpu: { avg: 96, max: 100 },
    vram: { avg: 81, max: 94 },
    ram: { avg: 72, max: 79 },
    cpuTemp: { avg: 78, max: 91 },
    gpuTemp: { avg: 68, max: 74 },
  })

  const lagDone = {
    running: busy,
    progress: busy ? 0.42 : 1,
    wifi: laptop,
    adapter: laptop ? 'Killer(R) Wi-Fi 6E AX1675i 160MHz Wireless Network Adapter (211NGW)' : 'Marvell AQtion 10Gbit Network Adapter',
    legs: [
      ['router', '192.168.0.1', laptop ? 14.2 : 0.6, laptop ? 22 : 0.4, laptop ? 3 : 0],
      ['provider', '177.32.110.1', 8.4, 3.1, 0],
      ['internet', '1.1.1.1', 13.8, 4.6, 1],
    ].map(([part, host, avg, spread, lost]) => ({ part, host, samples: range(busy ? 24 : 60, (i) => (lost && i % 23 === 7 ? null : round(wave(i, avg - spread / 2, avg + spread * 1.6, 2.3), 1))), stats: pings(avg, spread, lost) })),
    verdict: busy ? null : laptop ? { origin: 'local', title: say('lag_wifi'), text: say('lag_wifi_text'), tips: [say('lag_tip_wired'), say('lag_tip_band'), say('lag_tip_channel')] } : { origin: 'none', title: say('lag_none'), text: say('lag_none_text'), tips: [say('lag_tip_repeat'), say('lag_tip_bloat')] },
    error: null,
  }

  const usb = (port, name, kind, speed, more = {}) => ({ instanceId: `USB\\VID_046D&PID_C547\\${port}`, name, class: kind, hub: 'USB Root Hub (USB 3.0)', port, vid: 0x046d, pid: 0xc547, version: speed > 480 ? '3.2' : '2.0', speedMbps: speed, isHub: false, belowCapability: false, ...more })
  const pcie = (name, kind, l, state, place) => ({ instanceId: `PCI\\${name}`, name, class: say(`class_${kind}`), location: place, link: l, state })

  const driverLink = (label, url) => ({ label, url })
  const clean = (id, group, files, bytes, more = {}) => ({ id, group, title: say(`clean_${id}`), detail: say(`clean_${id === 'bin' ? 'bin' : id}_detail`), paths: [`C:\\Users\\example\\AppData\\Local\\${id}`], bytes: bytes * GB, files, recent: 0, needsAdmin: false, optional: group === 'optional', ...more })
  const cleanItems = [
    { ...clean('steam', 'shaders', 9120, 6.8), title: say('clean_nvidia'), detail: say('clean_shaders'), id: 'nvidia', paths: ['C:\\Users\\example\\AppData\\Local\\NVIDIA\\DXCache', 'C:\\Users\\example\\AppData\\LocalLow\\NVIDIA\\PerDriverVersion\\DXCache'] },
    { ...clean('steam', 'shaders', 712, 0.4), title: say('clean_directx'), detail: say('clean_shaders'), id: 'directx' },
    clean('steam', 'shaders', 21_877, 3.1),
    clean('temp', 'temp', 4120, 2.2, { recent: 37 }),
    clean('wintemp', 'temp', 911, 0.7, { needsAdmin: true }),
    clean('reports', 'temp', 64, 0.1),
    clean('update', 'update', 1204, 5.6, { needsAdmin: true }),
    clean('dumps', 'optional', 3, 1.9, { needsAdmin: true }),
    clean('bin', 'optional', 402, 14.2, { paths: [] }),
  ]

  const block = (id, name, size, inner = []) => ({ id, kind: 'dir', name, size: size * GB, files: Math.round(size * 210), inner: inner.map(([label, part], i) => ({ id: id * 100 + i, name: label, size: part * GB })) })
  const program = (exe, title, dedicated, more = {}) => ({ exe, title, processes: 1, dedicated: dedicated * GB, shared: 0.05 * GB, closable: true, window: true, ...more })

  const task = (id, step, done, total, more = {}) => ({ id, step, done, total, error: null, restart: false, log: [say('comp_log_download', { url: 'https://github.com/ggml-org/llama.cpp/releases' })], ...more })

  const run = (id, ago, kind, model, more = {}) => ({
    id,
    ts: now - ago,
    kind,
    runtime: null,
    clock: false,
    model,
    quant: 'Q4_K_M',
    arch: 'qwen3',
    params: 8.2e9,
    bytes: 4.68 * GB,
    backend: 'cuda12',
    label: 'CUDA 12.4',
    tag: 'b7472',
    context: 8192,
    gpuLayers: 36,
    layers: 36,
    cpuMoe: 0,
    threads: 6,
    onCard: null,
    cache: 'f16',
    flash: true,
    gpu,
    cpu: pc.cpu,
    onAc: true,
    load: 3.2,
    vram: 5.4 * GB,
    ram: 0.8 * GB,
    speed: { pp512: 1822.4, pp2048: 1764.1, tg128: 48.9, tg512: 47.2, ttft: 312, tpot: 21.2, p95: 24.8, p99: 31.4 },
    energy: { watts: 118.4, rest: 21.6, whole: false, missing: { cpu: false, gpu: false }, perWatt: 0.41, kwhMillion: 0.67 },
    curve: [],
    heat: null,
    ...more,
  })
  const runs = [
    run('r1', 2 * HOUR, 'speed', 'Qwen3-8B-Instruct'),
    run('r2', 5 * HOUR, 'speed', 'qwen3.5:9b', { runtime: 'ollama', backend: null, label: 'Ollama', tag: '0.40.26', onCard: 0.86, quant: 'Q4_K_M', params: 9.1e9, bytes: 5.6 * GB, speed: { pp512: 910.2, pp2048: null, tg128: 31.8, tg512: 30.9, ttft: 540, tpot: 32.4, p95: 38.1, p99: 47.7 } }),
    run('r3', DAY, 'context', 'Qwen3-8B-Instruct', { curve: [2048, 4096, 8192, 16_384, 32_768].map((context, i) => ({ context, reading: 1800 - i * 210, writing: 49 - i * 6.2, vram: (4.9 + i * 0.4) * GB, shared: i === 4 ? 0.6 * GB : 0, layers: i === 4 ? 31 : 36, onCard: null })) }),
    run('r4', 3 * DAY, 'sustained', 'DeepSeek-R1-0528-Qwen3-8B-abliterated-i1-GGUF', {
      heat: { seconds: 600, first: 48.1, last: 41.6, thermal: 22, power: 61, verdict: 'throttled', samples: range(120, (i) => ({ t: i * 5, speed: round(48 - i * 0.05, 1), gpu: round(60 + 18 * (1 - Math.exp(-i / 20)), 1), hotspot: round(70 + 21 * (1 - Math.exp(-i / 20)), 1), memory: null, cpu: round(58 + 9 * (1 - Math.exp(-i / 25)), 1), mhz: round(wave(i, 1500, 1880, 9)), watts: round(wave(i, 98, 126, 6), 1) })) },
    }),
  ]

  const model = (name, source, bytes, more = {}) => ({
    path: `D:\\Models\\${name}.gguf`,
    files: [`D:\\Models\\${name}.gguf`],
    name,
    source,
    format: 'gguf',
    bytes: bytes * GB,
    disk: bytes * GB,
    cloud: false,
    modified: now - 11 * DAY,
    head: { arch: 'qwen3', quant: 'Q4_K_M', params: 8.2e9, layers: 36, context: 40_960, experts: 0, role: 'text', template: true },
    problem: null,
    missing: 0,
    tags: [],
    part: false,
    links: [],
    repo: null,
    official: null,
    sha256: null,
    ...more,
  })
  const models = [
    model('Qwen3-8B-Instruct-Q4_K_M', 'huggingface', 4.68, { repo: 'Qwen/Qwen3-8B-GGUF', official: 'a'.repeat(64), sha256: 'a'.repeat(64) }),
    model('DeepSeek-R1-0528-Qwen3-8B-abliterated-i1-GGUF.IQ4_XS', 'lmstudio', 4.22),
    model('qwen3.5', 'ollama', 5.6, { tags: ['qwen3.5:9b', 'qwen3.5:latest'], path: 'C:\\Users\\example\\.ollama\\models\\blobs\\sha256-0f1e2d', official: 'b'.repeat(64) }),
    model('nomic-embed-text-v1.5.f16', 'jan', 0.26, { head: { arch: 'nomic-bert', quant: 'F16', params: 137e6, layers: 12, context: 2048, experts: 0, role: 'embedding', template: false } }),
    model('sd_xl_base_1.0', 'comfyui', 6.46, { format: 'safetensors', head: null, path: 'D:\\ComfyUI\\models\\checkpoints\\sd_xl_base_1.0.safetensors' }),
    model('gpt-oss-120b-MXFP4-00001-of-00002', 'downloads', 59.8, { files: ['1', '2'], missing: 1, head: { arch: 'gpt-oss', quant: 'MXFP4', params: 117e9, layers: 36, context: 131_072, experts: 128, role: 'text', template: true } }),
    model('Llama-3.1-8B-Instruct-Q8_0 (copy)', 'custom', 7.95, { problem: say('gguf_header') }),
  ]
  const scanned = {
    running: busy,
    at: busy ? 0 : now - 4 * MIN,
    folder: busy ? 'D:\\Models\\huggingface\\hub\\models--Qwen--Qwen3-8B-GGUF\\snapshots' : '',
    items: models,
    leftovers: [
      { path: 'C:\\Users\\example\\.ollama\\models\\blobs\\sha256-9f8e7d6c5b4a-partial', files: ['1'], source: 'ollama', why: 'partial', bytes: 3.1 * GB, modified: now - 40 * DAY, recent: false },
      { path: 'C:\\Users\\example\\.cache\\huggingface\\hub\\models--mistralai--Devstral-Small-2-24B\\blobs\\4be2', files: ['1'], source: 'huggingface', why: 'orphan', bytes: 13.6 * GB, modified: now - 2 * HOUR, recent: true },
    ],
    groups: [{ paths: [models[0].path, models[1].path], bytes: 4.22 * GB, sure: false }],
    sources: [['huggingface', 4.68, 1], ['lmstudio', 4.22, 1], ['ollama', 5.6, 1], ['jan', 0.26, 1], ['comfyui', 6.46, 1], ['downloads', 59.8, 1], ['custom', 7.95, 1]].map(([source, bytes, count]) => ({ source, bytes: bytes * GB, count })),
    drives: [{ letter: 'C:', models: 5.6 * GB, used: 890 * GB, total: 931 * GB }, { letter: 'D:', models: 83 * GB, used: 3100 * GB, total: 5029 * GB }],
  }
  const launch = { model: models[0].path, name: models[0].name, port: 9931, context: 8192, gpuLayers: 36, layers: 36, cpuMoe: 0, threads: 6, batchThreads: 14, cache: 'f16', flash: true, backend: 'cuda12', label: 'CUDA 12.4', tag: 'b7472' }
  const totals = { since: now - 41 * DAY, prompt: 1_204_881, tokens: 482_310, seconds: 11_204, wh: 341.2, measured: 471_200, missing: { cpu: false, gpu: false } }

  const problem = (code, name, kind, more = {}) => ({ id: name, name, maker: null, kind: say(`kind_${kind}`), code, what: say(`problem_${code}`), fix: say('fix_install'), software: false, disabled: false, hardwareId: 'USB\\VID_0BDA&PID_B00A&REV_0110&MI_00', link: driverLink(say('link_catalog'), 'https://www.catalog.update.microsoft.com'), ...more })
  const pack = (name, kind, provider, version, ago, devices) => ({ name, kind: say(`kind_${kind}`), provider, version, dateMs: ago === null ? null : now - ago * DAY, devices, link: devices > 1 ? driverLink(provider, 'https://www.intel.com') : null })

  const group = (id, name, kind, present, more = {}) => ({ id, name, apart: null, kind, manufacturer: null, present, bluetooth: false, lastSeen: present ? null : now - 200 * DAY, ports: [], parts: [{ instanceId: `USB\\${id}`, name, class: 'USB', present }, { instanceId: `HID\\${id}`, name: 'HID-compliant consumer control device', class: 'HIDClass', present }], ...more })
  const effect = (e, color = '#A5C0B2') => ({ effect: e, color, brightness: 80, speed: 40 })
  const light = (key, source, name, vendor, kind, zones, ability, more = {}) => ({ key, source, name, vendor, kind, zones: zones.map(([label, leds, max = leds]) => ({ name: label, leds, min: leds === max ? leds : 0, max })), ability, native: ['fixed', 'breathing', 'rainbow'], info: [['Firmware', '1.03.17'], ['Serial', 'A1B2-C3D4-E5F6']], choice: { look: effect('fixed'), zones: {} }, now: '#A5C0B2', error: null, ...more })

  const cpuRows = (limits) => ['thermal', 'power', 'current', 'vrm', 'reliability', 'policy'].map((limit) => ({ limit, active: limit === limits[0], seconds: limits.includes(limit) ? 74.2 : 0 }))
  const dimm = (slot, bank, speed, configured, part) => ({ slot, bank, size: (pc.installed / 2) * GB, kind: laptop ? 'DDR4' : 'DDR5', form: laptop ? 'SODIMM' : 'DIMM', speed, configured, voltage: laptop ? 1.2 : 1.4, manufacturer: laptop ? 'SK Hynix' : 'G.Skill International', part, serial: '1C2E5A3F', rank: 2 })
  const service = (name, port, avg, spread, more = {}) => ({ name, host: port, ip: '104.156.250.36', tcp: false, error: null, now: avg + 2, stats: pings(avg, spread), ts: range(120, (i) => now - (120 - i) * 1000), ms: range(120, (i) => (i % 29 === 11 ? null : round(wave(i, avg - spread, avg + spread, 3), 1))), ...more })
  const found = (id, severity, title, summary, impact = '', act = null) => ({ id, severity, title, summary, impact, action: act })
  const step = (id, part, title, why, state, what, act = null, manual = false) => ({ id, group: part, title, why, state, found: what, action: act, manual, ts: state === 'done' && manual ? now - 2 * DAY : null })

  /** On the desktop, the last check of the drivers had no internet: what was known stays, beside the reason. */
  const unanswered = laptop ? null : say('http_offline')

  const all = {
    'system.info': () => ({
      os: { name: 'Windows 11 Pro for Workstations', version: '26H2', build: '28120.2152', arch: '64-bit', hostname: 'DESKTOP-ALKALINE-01', username: 'example', installMs: now - 402 * DAY, bootMs: now - 9 * DAY, uptimeMs: 9 * DAY + 4 * HOUR, uefi: true, secureBoot: true, tpm: '2.0', vbs: true, hvci: true },
      cpu: {
        name: pc.cpu,
        vendor: laptop ? 'GenuineIntel' : 'AuthenticAMD',
        family: laptop ? 6 : 26,
        model: laptop ? 154 : 68,
        stepping: 3,
        microcode: laptop ? '0x434' : '0xB404023',
        baseMhz: laptop ? 2300 : 4300,
        eBaseMhz: laptop ? 1700 : null,
        topology: { packages: 1, cores: laptop ? 14 : 16, threads, pCores: laptop ? 6 : 0, eCores: laptop ? 8 : 0, l1d: 544 * 1024, l1i: 704 * 1024, l2: 11.5 * MB, l3: laptop ? 24 * MB : 128 * MB },
        features: laptop ? ['SSE4.2', 'AES-NI', 'AVX', 'AVX2', 'FMA3', 'F16C', 'SHA', 'VNNI'] : ['SSE4.2', 'AES-NI', 'AVX', 'AVX2', 'FMA3', 'F16C', 'AVX-512', 'SHA', 'VNNI', 'BF16', 'VP2INTERSECT'],
        virtualization: true,
        hypervisor: true,
      },
      smbios: {
        version: '3.7',
        biosVendor: laptop ? 'Alienware' : 'American Megatrends International, LLC.',
        biosVersion: laptop ? '1.25.0' : '1804',
        biosDate: laptop ? '09/12/2026' : '11/20/2026',
        systemMaker: laptop ? 'Alienware' : 'ASUS',
        systemProduct: laptop ? 'Alienware x15 R1' : 'System Product Name',
        systemSerial: '8XK2QR3',
        boardMaker: laptop ? 'Alienware' : 'ASUSTeK COMPUTER INC.',
        boardProduct: laptop ? '0N3TN7' : 'ROG CROSSHAIR X870E HERO BTF',
        boardVersion: 'A01',
        boardSerial: '/8XK2QR3/CNCMK0013A00F1/',
        chassis: say(laptop ? 'chassis_laptop' : 'chassis_tower'),
        isPortable: laptop,
        cpuSocket: laptop ? 'BGA1744' : 'AM5',
        cpuMaxMhz: laptop ? 4700 : 5700,
        memory: laptop ? [dimm('DIMM A', 'BANK 0', 3200, 3200, 'HMAA1GS6CJR6N-XN'), dimm('DIMM B', 'BANK 1', 3200, 3200, 'HMAA1GS6CJR6N-XN')] : [dimm('DIMM_A2', 'P0 CHANNEL A', 6000, 6000, 'F5-6000J2836G32G'), dimm('DIMM_B2', 'P0 CHANNEL B', 6000, 6000, 'F5-6000J2836G32G')],
        memoryMax: (laptop ? 64 : 256) * GB,
        slots: laptop ? [] : [['PCIEX16(G5)_1', 'PCI Express 5 x16', true], ['PCIEX16(G5)_2', 'PCI Express 5 x8', false], ['M.2_1', 'M.2 Socket 3', true], ['M.2_2', 'M.2 Socket 3', false]].map(([name, kind, inUse], i) => ({ name, kind, inUse, bus: i + 1, device: 0 })),
      },
      memory: {
        total: pc.ram * GB,
        installed: pc.installed * GB,
        kind: laptop ? 'DDR4' : 'DDR5',
        configured: laptop ? 3200 : 6000,
        channels: 2,
        mode: laptop ? 'rated' : 'profile',
        timings: laptop ? [{ slot: 'DIMM A', text: '22-22-22-52 @ 3200 MT/s (JEDEC)' }, { slot: 'DIMM B', text: '22-22-22-52 @ 3200 MT/s (JEDEC)' }] : [{ slot: 'DIMM_A2', text: '40-40-40-77 @ 4800 MT/s (JEDEC)' }, { slot: 'DIMM_B2', text: '40-40-40-77 @ 4800 MT/s (JEDEC)' }],
      },
      gpus: pc.gpus.map((name, i) => ({ id: `example-${i}`, name, integrated: i > 0, vram: card(name, i).vramBytes, driverVersion: card(name, i).driverVersion, driverDateMs: card(name, i).driverDateMs })),
      monitors,
      disks,
      volumes,
      nics: [
        { name: laptop ? 'Wi-Fi' : 'Ethernet', description: lagDone.adapter, mac: '4C:EB:42:1A:9F:03', up: true, linkBps: laptop ? 1_201_000_000 : 10_000_000_000, kind: laptop ? 'wifi' : 'ethernet' },
        { name: 'Ethernet 2', description: 'Killer E3100G 2.5 Gigabit Ethernet Controller', mac: 'A0:36:BC:7D:11:C4', up: false, linkBps: 0, kind: 'ethernet' },
        { name: 'vEthernet (WSL (Hyper-V firewall))', description: 'Hyper-V Virtual Ethernet Adapter', mac: '00:15:5D:8A:0C:71', up: true, linkBps: 10_000_000_000, kind: 'ethernet' },
      ],
    }),
    'system.buses': () => ({
      pcie: [
        pcie(gpu, 'video', laptop ? link(4, 8, 4, 16) : link(5, 16), laptop ? 'laptop' : 'max', 'PCIEX16(G5)_1'),
        pcie('NVIDIA High Definition Audio', 'audio', link(4, 8, 4, 16), 'shared', 'PCIEX16(G5)_1'),
        pcie('KIOXIA NVMe Controller', 'storage', link(4, 4), 'max', 'M.2_1'),
        pcie('Samsung NVMe Controller', 'storage', link(3, 2, 4, 4), 'narrow', 'M.2_2'),
        pcie('Killer(R) Wi-Fi 6E AX1675i 160MHz Wireless Network Adapter (211NGW)', 'network', link(1, 1, 3, 1), 'saving', null),
        pcie('Realtek PCIe Card Reader', 'cards', link(1, 1, 2, 1), 'saving', null),
        pcie('PCI Express Root Port #9 - 7A38', 'bridge', link(1, 1, 3, 4), 'port', null),
      ],
      usb: [
        usb(1, 'Logitech G PRO X SUPERLIGHT 2 LIGHTSPEED Wireless Gaming Mouse', 'HIDClass', 12),
        usb(2, 'SanDisk Extreme Portable SSD V2', 'DiskDrive', 480, { belowCapability: true, version: '2.1' }),
        usb(3, 'Generic USB Hub', 'USB', 5000, { isHub: true }),
        usb(4, 'Focusrite Scarlett 2i2 (4th Gen)', 'MEDIA', 480),
        usb(5, 'Elgato Cam Link 4K', 'Camera', 5000),
        usb(6, 'USB-SERIAL CH340 (COM7)', 'Ports', 12),
      ],
    }),
    'sensors.list': () => sensors,
    'sensors.providers': (r) => {
      const at = { nvml: say('gpu_nvidia_ok'), sidecar: say('sidecar_active', { v: '0.9.6' }) }
      return r.map((p) => (at[p.id] ? { ...p, state: 'active', detail: at[p.id] } : p))
    },
    'gpu.list': () => pc.gpus.map(card),
    'disks.list': () => ({ disks: disks.map((d, i) => ({ disk: d, smart: smart[i] })), volumes }),
    'peripherals.monitors': () => monitors,
    'activity.status': () => ({
      ready: true,
      diskExact: true,
      apps: usage,
      privacy: [
        { device: 'microphone', app: 'Discord', inUse: true, started: now - 42 * MIN, stopped: null },
        { device: 'webcam', app: 'NVIDIA Broadcast', inUse: true, started: now - 40 * MIN, stopped: null },
        { device: 'microphone', app: 'Microsoft Teams (work or school)', inUse: false, started: now - 3 * DAY, stopped: now - 3 * DAY + 55 * MIN },
        { device: 'webcam', app: 'Google Chrome', inUse: false, started: now - 12 * DAY, stopped: now - 12 * DAY + 9 * MIN },
        ...[['OBS Studio', 14, true], ['Slack', 16], ['Zoom Workplace', 21], ['Windows Voice Recorder', 34]].flatMap(([app, days, inUse = false]) =>
          ['microphone', 'webcam'].map((device) => ({ device, app, inUse, started: now - days * DAY, stopped: inUse ? null : now - days * DAY + 20 * MIN })),
        ),
      ],
    }),
    'crashes.list': () => ({
      days: 90,
      dumps: 'read',
      items: [
        { id: 'c1', ts: now - 3 * DAY, kind: 'bugcheck', severity: 'critical', title: say('bsod_0a'), what: say('crash_bsod_driver', { driver: 'nvlddmkm.sys' }), code: '0x0000000A', name: 'IRQL_NOT_LESS_OR_EQUAL', driver: 'nvlddmkm.sys', stack: ['ntoskrnl.exe', 'nvlddmkm.sys', 'dxgkrnl.sys', 'watchdog.sys'], causes: [say('cause_driver'), say('cause_ram_unstable_xmp'), say('cause_antivirus')], steps: [say('crash_start_with', { driver: 'nvlddmkm.sys' }), say('step_clean_video_driver'), say('step_disable_xmp'), say('step_ram_test')], details: [[say('crash_parameter', { n: 1 }), '0xFFFFF80214A3B5C0'], [say('crash_parameter', { n: 2 }), '0x0000000000000002'], [say('crash_dump_file'), 'C:\\Windows\\Minidump\\122326-9812-01.dmp']], count: 1 },
        { id: 'c2', ts: now - 6 * DAY, kind: 'power', severity: 'warn', title: say('crash_no_warning'), what: say('crash_unclean'), code: null, name: null, driver: null, stack: [], causes: [say('cause_power_cut'), say('cause_psu'), say('cause_overheat')], steps: [say('step_black_box'), say('step_reproduce'), say('step_outlet')], details: [], count: 1 },
        { id: 'c3', ts: now - 8 * DAY, kind: 'whea', severity: 'info', title: say('crash_pcie', { what: say('crash_pcie_device') }), what: say('crash_whea_fixed'), code: null, name: null, driver: null, stack: [], causes: [say('cause_hardware')], steps: [say('step_all_firmware')], details: [[say('crash_pcie_address'), '0:29.0']], count: 1284 },
        { id: 'c4', ts: now - 11 * DAY, kind: 'video', severity: 'warn', title: say('crash_nvidia_reset'), what: say('crash_video_reset'), code: null, name: null, driver: 'nvlddmkm', stack: [], causes: [say('cause_video_driver'), say('cause_gpu_overclock'), say('cause_gpu_heat')], steps: [say('step_clean_video_driver'), say('step_gpu_defaults'), say('step_gpu_temps')], details: [], count: 3 },
      ],
      apps: [
        { app: 'Cyberpunk2077.exe', module: 'nvwgf2umx.dll', code: '0xC0000005', what: say('exception_access'), hint: say('hint_nvidia'), count: 14, last: now - 2 * DAY, hang: false },
        { app: 'EscapeFromTarkov_BE.exe', module: 'BEClient_x64.dll', code: '0xC0000409', what: say('exception_corrupted'), hint: say('hint_anticheat'), count: 3, last: now - 5 * DAY, hang: false },
        { app: 'explorer.exe', module: null, code: null, what: say('exception_hang'), hint: null, count: 1, last: now - 20 * DAY, hang: true },
      ],
    }),
    'latency.status': () => ({
      detailed: true,
      elapsedMs: 184_000,
      maxDpcUs: 1284.6,
      maxIsrUs: 212.3,
      maxWakeUs: 1688.2,
      over1ms: 7,
      dpcPct: 0.42,
      isrPct: 0.09,
      level: 'warn',
      series: { ts: range(240, (i) => now - (240 - i) * 500), dpc: range(240, (i) => (i % 61 === 40 ? 1284.6 : round(wave(i, 40, 210, 5), 1))), isr: range(240, (i) => round(wave(i, 9, 60, 4), 1)), wake: range(240, (i) => round(wave(i, 120, 460, 6), 1)) },
      drivers: [
        ['nvlddmkm.sys', 'NVIDIA Windows Kernel Mode Driver, Version 591.86', 'NVIDIA Corporation', 84_120, 1284.6, 14.2, say('hint_dpc_nvidia')],
        ['ndis.sys', 'Network Driver Interface Specification (NDIS)', 'Microsoft Corporation', 41_877, 412.9, 8.8, say('hint_dpc_network')],
        ['storport.sys', 'Microsoft Storage Port Driver', 'Microsoft Corporation', 12_004, 188.1, 6.1, say('hint_dpc_storage')],
        ['RTKVHD64.sys', 'Realtek(r) High Definition Audio Function Driver', 'Realtek Semiconductor Corp.', 9120, 96.4, 5.2, say('hint_dpc_audio')],
        ['ntoskrnl.exe', 'NT Kernel & System', 'Microsoft Corporation', 210_776, 81.3, 1.9, null],
        ['vgk.sys', null, null, 1820, 61.2, 4.4, say('hint_dpc_anticheat')],
      ].map(([name, description, company, count, maxUs, avgUs, hint]) => ({ name, description, company, count, maxUs, avgUs, totalMs: (count * avgUs) / 1000, hint })),
    }),
    'throttling.status': () => {
      const ts = range(600, (i) => now - (600 - i) * 1000)
      return {
        cpu: { name: pc.cpu, known: true, why: null, reasons: cpuRows(['thermal', 'power']), spans: [{ limit: 'thermal', from: ts[220], to: ts[294] }, { limit: 'power', from: ts[320], to: ts[590] }], belowBaseSeconds: 12.4, baseMhz: laptop ? 2300 : 4300, temp: on(93), clock: on(3912), load: on(88), power: on(88.4), powerLimit: on(115) },
        gpu: { name: gpu, known: true, why: null, reasons: cpuRows(['power', 'reliability']), spans: [{ limit: 'power', from: ts[60], to: ts[590] }], belowBaseSeconds: 0, baseMhz: 900, temp: on(71), clock: on(1650), load: on(97), power: on(124.6), powerLimit: on(130) },
        planCap: laptop ? 99 : null,
        series: { ts, cpuClock: range(600, (i) => round(wave(i, 3400, 4500, 21))), gpuClock: range(600, (i) => round(wave(i, 1500, 1912, 33))), cpuTemp: range(600, (i) => round(wave(i, 71, 95, 40), 1)), gpuTemp: range(600, (i) => round(wave(i, 61, 73, 60), 1)), cpuPower: range(600, (i) => round(wave(i, 52, 114, 18), 1)), gpuPower: range(600, (i) => round(wave(i, 88, 130, 26), 1)) },
      }
    },
    'blackbox.status': (r) => ({
      ...r,
      recording: true,
      error: null,
      coveredMs: 15 * MIN,
      anomalies: [{ ts: now - 11 * MIN, kind: 'hotspot_hot', peak: 104 }, { ts: now - 6 * MIN, kind: 'ram_full', peak: 96 }, { ts: now - 2 * MIN, kind: 'cpu_hot', peak: 97 }],
    }),
    'blackbox.history': () => recorded(now),
    'blackbox.incidents': () => [{ id: 3, ts: now - 3 * DAY }, { id: 2, ts: now - 6 * DAY }, { id: 1, ts: now - 41 * DAY }],
    'blackbox.incident': (_, a) => ({
      id: a?.id ?? 3,
      ts: now - 3 * DAY,
      confirmed: true,
      bugcheck: a?.id === 2 ? null : '0x0000000A IRQL_NOT_LESS_OR_EQUAL',
      clues: [
        { level: 'crit', text: say('blackbox_hot', { name: say('blackbox_hotspot'), t: laptop ? '101 °C' : '107 °C' }) },
        { level: 'warn', text: say('blackbox_ram', { p: 96 }) },
        { level: 'info', text: say('blackbox_heavy') },
      ],
      series: recorded(now - 3 * DAY),
    }),
    'bottleneck.now': (r) => ({ ...r, process: 'Cyberpunk2077.exe', fps: { process: 'Cyberpunk2077.exe', pid: 4242, fps: 87.4, frametimeMs: 11.4, low1: 61.2, low01: 44.8 }, fpsError: null, gpu, thread: 71, monitorHz: 240, verdict: 'gpu', text: say('verdict_gpu'), tips: [say('tip_upscaling'), say('tip_effects'), say('tip_resolution')] }),
    'bottleneck.status': () => ({ running: busy, seconds: 600, phase: busy ? 'measuring' : '', process: busy ? 'Cyberpunk2077.exe' : null, elapsed: busy ? 214 : 0, fpsError: null, done: null, error: null }),
    'bottleneck.history': () => [report(1, 'Cyberpunk2077.exe', 'gpu', 2 * HOUR, [['gpu', 84], ['cpu', 9], ['none', 7]]), report(2, 'cs2.exe', 'cpu', DAY, [['cpu', 71], ['none', 29]])],
    'library.list': () => games,
    'library.status': () => sizes,
    'library.detail': () => ({
      saves: [
        { path: 'C:\\Users\\example\\Saved Games\\CD Projekt Red\\Cyberpunk 2077', bytes: 0.31 * GB, files: 214, modified: now - DAY, source: 'PCGamingWiki', certain: true },
        { path: 'C:\\Users\\example\\AppData\\Local\\CD Projekt Red\\Cyberpunk 2077', bytes: 0.02 * GB, files: 9, modified: now - 6 * DAY, source: 'Steam Cloud', certain: false },
      ],
      junk: [
        { id: 'shaders', kind: 'shaders', title: say('clean_steam'), path: 'D:\\SteamLibrary\\steamapps\\shadercache\\1091500', bytes: 1.4 * GB, files: 2210 },
        { id: 'logs', kind: 'logs', title: say('junk_logs'), path: 'C:\\Users\\example\\AppData\\Local\\REDEngine\\ReportQueue', bytes: 0.2 * GB, files: 81 },
      ],
      executables: ['bin\\x64\\Cyberpunk2077.exe', 'REDprelauncher.exe'],
      running: false,
    }),
    'profiles.status': () => ({
      profiles: [
        { id: 1, name: 'Cyberpunk 2077', exe: 'D:\\SteamLibrary\\steamapps\\common\\Cyberpunk 2077\\bin\\x64\\Cyberpunk2077.exe', enabled: true, power: plans[1].guid, close: ['chrome.exe', 'Discord.exe', 'OneDrive.exe'], reopen: true, overlay: true, gpu: 'max', fanCurve: 3, rgb: 2 },
        { id: 2, name: 'Microsoft Flight Simulator 2024 – Aviator Edition', exe: 'C:\\XboxGames\\Microsoft Flight Simulator 2024\\Content\\FlightSimulator2024.exe', enabled: true, power: null, close: [], reopen: false, overlay: false, gpu: null, fanCurve: null, rgb: null },
        { id: 3, name: 'VALORANT', exe: 'C:\\Riot Games\\VALORANT\\live\\ShooterGame\\Binaries\\Win64\\VALORANT-Win64-Shipping.exe', enabled: false, power: plans[1].guid, close: ['chrome.exe'], reopen: true, overlay: false, gpu: null, fanCurve: null, rgb: null },
      ],
      active: { profile: 1, name: 'Cyberpunk 2077', exe: 'Cyberpunk2077.exe', since: now - 47 * MIN, fans: true, closed: ['chrome.exe', 'OneDrive.exe'], reopen: true, overlay: true },
      log: [
        { ts: now - 47 * MIN, profile: 'Cyberpunk 2077', text: say('profile_opened', { changes: [say('profile_plan', { name: plans[1].name }), say('profile_gpu'), say('profile_fans'), say('profile_closed', { apps: ['chrome.exe', 'OneDrive.exe'] })].join('; ') }) },
        { ts: now - 26 * HOUR, profile: 'VALORANT', text: say('profile_ended', { changes: [say('profile_plan_back'), say('profile_reopened', { apps: ['chrome.exe'] })].join('; ') }) },
        { ts: now - 27 * HOUR, profile: 'VALORANT', text: say('profile_opened', { changes: say('profile_kept', { apps: ['chrome.exe'] }) }) },
      ],
      plans,
      curves: curves.map(({ id, name }) => ({ id, name })),
      lights: lights.map(({ id, name }) => ({ id, name })),
    }),
    'profiles.apps': () => [running('chrome.exe', 'Google Chrome', 3.1, 41), running('Discord.exe', 'Discord', 0.6, 6), running('OneDrive.exe', 'Microsoft OneDrive', 0.2, 1, { window: false }), running('wallpaper64.exe', 'Wallpaper Engine', 0.4, 2, { window: false })],
    'stress.status': (r) => ({
      ...r,
      running: busy,
      elapsed: busy ? 412 : 900,
      seconds: 900,
      cpuLimit: 95,
      gpuLimit: 88,
      cpu: { kind: 'mixed', threads, checks: 48_210, errors: 0 },
      gpu: { renderer: `ANGLE (NVIDIA, ${gpu} (0x00002520) Direct3D11 vs_5_0 ps_5_0, D3D11)`, fps: 61.8, frameMs: 16.2, checks: 2210, artifacts: 0 },
      peak,
      cpuLimits: busy ? ['thermal'] : [],
      gpuLimits: busy ? ['power'] : [],
      events: laptop && !busy ? [{ ts: now - 5 * MIN, text: say('hw_cpu') }] : [],
      series: stressSeries,
      end: busy ? null : laptop ? unstable : passed,
    }),
    'stress.history': () => [
      { ts: now - 2 * HOUR, cpu: true, gpu: true, kind: 'mixed', planned: 900, elapsed: 900, peak, end: passed },
      { ts: now - 5 * DAY, cpu: true, gpu: true, kind: 'avx', planned: 3600, elapsed: 372, peak: { ...peak, gpuHotspot: 105 }, end: hot },
      { ts: now - 40 * DAY, cpu: true, gpu: false, kind: 'integer', planned: 0, elapsed: 7212, peak: { ...peak, gpuTemp: null, gpuHotspot: null, gpuW: null, gpuMhzMin: null }, end: { outcome: 'stopped', title: say('test_stopped'), text: say('stress_stopped', { time: '2 h 0 min' }) } },
    ],
    'ramtest.room': () => ({ total: pc.ram * GB, free: pc.ram * 0.62 * GB, usable: pc.ram * 0.57 * GB }),
    'ramtest.status': (r) => ({
      ...r,
      running: busy,
      elapsed: 1284,
      bytes: pc.ram * 0.55 * GB,
      locked: true,
      threads,
      pass: 2,
      passes: 4,
      test: 3,
      tests: ['pattern_address', 'pattern_solid', 'pattern_checker', 'pattern_walking', 'pattern_random', 'pattern_move'].map((k) => say(k)),
      progress: busy ? 0.61 : 1,
      processed: pc.ram * 9 * GB,
      rate: 18.4 * GB,
      errors: 3,
      faults: range(3, (i) => ({ ts: now - (9 - i) * MIN, test: say('pattern_random'), offset: 0x1a2a1b0c0 + i * 4096, expected: '5A5A5A5A5A5A5A5A', found: '5A5A5A5A5A5A7A5A', bits: 1 })),
      events: [],
      end: busy ? null : { outcome: 'failed', title: say('ramtest_errors', { n: 3 }), text: say('ramtest_failed') },
    }),
    'bench.setup': () => ({ drives: volumes.slice(0, 4).map((v) => ({ letter: v.letter, label: v.label, model: disks[v.disk].model, media: disks[v.disk].media, free: v.free, system: v.system })), threads, gpu }),
    'bench.status': (r) => (busy ? { ...r, running: true, id: 'disk', phase: say('disk_rnd32_read'), progress: 0.58, live: diskMetrics().slice(0, 5), curve: [], frame: 0, result: null } : r),
    'bench.results': () => benchResults,
    'snapshots.list': () => [snap('s1', 'Before', '', 9 * DAY, 9), snap('s2', 'After the new thermal paste and the BIOS update', 'Arctic MX-6', 2 * HOUR, 0)],
    'snapshots.status': (r) =>
      busy
        ? { ...r, running: true, steps: [{ title: say('snapshot_step_facts'), state: 'done' }, { title: say('snapshot_step_idle', { time: '2 min' }), state: 'running' }, { title: say('snapshot_step_load', { target: 'CPU + GPU', time: '10 min' }), state: 'waiting' }, { title: say('bench_render'), state: 'waiting' }], progress: 0.27, detail: say('snapshot_hands_off', { time: '1 min 12 s' }) }
        : r,
    'tuning.status': () => [
      laptop
        ? { key: 'example-0', name: gpu, vendor: 'nvidia', limit: { unit: 'mhz', min: 900, max: 2100, default: 2100, current: 1650, step: 15 }, enforcedW: 130, note: say('gpuctl_by_clock'), levels: [['silent', 1200], ['balanced', 1650], ['standard', 2100], ['max', 2100]].map(([id, value]) => ({ id, value })), changed: true, keep: true, heldBy: null }
        : { key: 'example-0', name: gpu, vendor: 'nvidia', limit: { unit: 'watts', min: 400, max: 600, default: 575, current: 460, step: 5 }, enforcedW: 460, note: null, levels: [['silent', 400], ['balanced', 460], ['standard', 575], ['max', 600]].map(([id, value]) => ({ id, value })), changed: true, keep: false, heldBy: null },
    ],
    'fans.status': (r) => ({
      ...r,
      on: true,
      running: true,
      reason: null,
      curves,
      sources: [
        { id: 'cpu', name: 'CPU', hw: pc.cpu, temp: on(71) },
        { id: 'gpu', name: 'GPU', hw: gpu, temp: on(66) },
        { id: 'board/chipset', name: 'Chipset', hw: board, temp: on(54) },
        { id: 'disk/0', name: say('smart_attr_190'), hw: disks[0].model, temp: on(48) },
      ],
      fans: ['CPU Fan', 'Chassis Fan #1', 'Chassis Fan #2', 'AIO Pump', say('gpuctl_fan', { name: gpu, n: 1 })].map((name, i) => ({ id: `fan${i}`, name, hw: i === 4 ? gpu : board, control: laptop ? 'boost' : 'duty', min: i === 3 ? 60 : 20, rpm: [1240, 980, 1720, 2880, 1910][i], percent: i === 1 ? 41 : Math.max(i === 3 ? 60 : 20, followed[i % 3].percent), curve: i === 1 ? null : (i % 3) + 1, target: i === 1 ? null : Math.max(i === 3 ? 60 : 20, followed[i % 3].percent), error: i === 2 ? say('fans_no_answer') : null })),
      live: Object.fromEntries(curves.map((c, i) => [c.id, { ...followed[i], critical: false, note: c.id === 3 ? say('fans_gpu_asleep') : null }])),
      asked: { by: 'game', curve: 3 },
    }),
    'app.autostart': (r) => ({ ...r, mode: 'normal', other: laptop ? { path: 'C:\\Users\\example\\Downloads\\alkaline.exe', exists: false } : null }),
    'eco.status': (r) => ({ ...r, on: true, level: 'quiet', since: now - 3 * HOUR, cpu: [80, 80], otherPlan: laptop, gpus: [{ name: gpu, value: laptop ? '1.470 MHz' : '402 W' }], gpuNeedsAdmin: false, gpuError: laptop ? say('gpuctl_by_clock') : null }),
    'bios.info': (r) => ({ ...r, system: laptop ? 'Alienware x15 R1' : 'ASUS System Product Name', board: laptop ? 'Alienware 0N3TN7' : 'ASUSTeK COMPUTER INC. ROG CROSSHAIR X870E HERO BTF', version: laptop ? '1.25.0' : '1804', date: '2026-11-20', notebook: laptop, cpu: pc.cpu, maker: laptop ? 'intel' : 'amd', family: laptop ? 6 : 26, model: laptop ? 154 : 68, microcode: '0x434', key: { key: laptop ? 'F2' : 'Del', how: null }, ram: { current: laptop ? 3200 : 4800, rated: laptop ? 3200 : 6000, kind: laptop ? 'DDR4' : 'DDR5' }, rebar: pc.gpus.map((name, i) => ({ gpu: name, on: i === 0 ? !laptop : null })), uefi: true, secureBoot: true }),
    'network.info': () => ({ adapter: { name: laptop ? 'Wi-Fi' : 'Ethernet', description: lagDone.adapter, kind: laptop ? 'wifi' : 'ethernet', index: 12, ip: '192.168.0.42', prefix: 24, gateway: '192.168.0.1', mac: '4C:EB:42:1A:9F:03', linkBps: laptop ? 1_201_000_000 : 10_000_000_000 } }),
    'network.lagStatus': () => lagDone,
    'network.bloatStatus': () => ({
      running: busy,
      // The upload has just begun, so the name of its divider has no room on the right.
      phase: busy ? 'upload' : 'done',
      progress: busy ? 0.6 : 1,
      samples: range(busy ? 97 : 160, (i) => ({ t: i * 0.2, ms: i % 47 === 30 ? null : round(i < 30 ? wave(i, 11, 16, 2) : i < 95 ? wave(i, 60, 128, 3) : wave(i, 24, 44, 3), 1), phase: i < 30 ? 'idle' : i < 95 ? 'download' : 'upload' })),
      idle: pings(13.8, 3, 0, 30),
      down: pings(94.2, 28, 2, 65),
      up: pings(33.1, 12, 0, 65),
      downBps: 612_000_000,
      upBps: 318_000_000,
      dataUsed: 1.24 * GB,
      grade: busy ? null : { grade: 'C', down: 80.4, up: 19.3 },
      wifi: laptop,
      error: null,
    }),
    'network.ping': () => [
      service('São Paulo', 'sao-br-ping.vultr.com', 11.2, 3),
      service('Miami', 'fl-us-ping.vultr.com', 118.4, 6),
      service('Frankfurt', 'fra-de-ping.vultr.com', 212.9, 9),
      service('Voice server of the community', 'voice.example-of-a-long-address.com:9987', 24.1, 4, { tcp: true }),
      { ...service('Riot', 'br1.api.riotgames.com', 0, 0), ip: null, now: null, error: say('ip_not_found', { host: 'br1.api.riotgames.com' }), stats: { ...pings(0, 0, 60), avg: null, min: null, max: null, median: null, p95: null, jitter: null }, ms: range(120, () => null) },
    ],
    'network.scanStatus': () => ({
      running: busy,
      progress: busy ? 0.63 : 1,
      range: '192.168.0.0/24',
      hosts: [
        ['192.168.0.1', 'TP-Link Archer BE900', 'router'],
        ['192.168.0.42', 'DESKTOP-ALKALINE-01', 'this'],
        ['192.168.0.51', 'Galaxy-S26-Ultra-de-Exemplo.local', 'device', true],
        ['192.168.0.60', 'LG-webOS-TV-OLED65C4PSA', 'device'],
        ['192.168.0.61', null, 'device'],
        ['192.168.0.77', 'EPSON-L3250-Series-0A1B2C', 'device'],
        ...range(12, (i) => [`192.168.0.${100 + i}`, i % 3 ? `tasmota-${i}` : null, 'device']),
      ].map(([ip, name, role, random = false], i) => ({ ip, mac: `A4:77:33:${String(10 + i)}:9F:03`, random, name, role })),
      error: null,
    }),
    'peripherals.mouse': () => ({ hz: 3988, nominal: 4000, peak: 4012, avgMs: 0.25, p5Ms: 0.24, p95Ms: 0.27, events: 18_422, intervals: range(200, (i) => round(wave(i, 0.23, 0.29, 3), 3)), buttons: ['left', 'right', 'middle', 'side1', 'side2'].map((id, i) => ({ id, down: i === 0, clicks: [41, 12, 3, 0, 1][i], chatter: i === 0 ? 2 : 0, minGap: i === 0 ? 38 : null })) }),
    'peripherals.keys': (r) => ({ ...r, seq: 40, seen: [30, 31, 32, 17, 57, 42, 29, 28], down: [17, 30], maxDown: 6, presses: 211, chatter: [[31, 2]], repeat: { delayMs: 252, perSecond: 30.3 }, events: range(20, (i) => ({ seq: 20 + i, code: [30, 31, 32, 17][i % 4], up: i % 2 === 1, repeat: false, ms: i % 2 ? 82 : null })) }),
    'optimizer.apps': () => ({
      apps: [
        { ...running('chrome.exe', 'Google Chrome', 3.1, 41), loses: say('loses_tabs') },
        { ...running('Discord.exe', 'Discord', 0.6, 6), loses: say('loses_messages') },
        { ...running('iCUE.exe', 'CORSAIR iCUE5 Software', 0.5, 4, { window: false }), loses: say('loses_lighting') },
        { ...running('steam.exe', 'Steam', 0.4, 8), loses: say('loses_steam') },
        { ...running('OneDrive.exe', 'Microsoft OneDrive', 0.2, 1, { window: false }), loses: say('loses_sync') },
        { ...running('AdobeCollabSync.exe', 'Acrobat Collaboration Synchronizer 26.1', 0.1, 2, { window: false }), loses: say('loses_updates') },
        { ...running('UnknownVendorHelper.exe', 'UnknownVendorHelper', 0.1, 1, { window: false }), loses: null },
      ],
      closed: [running('Spotify.exe', 'Spotify', 0.5, 5)],
      ram: { used: pc.ram * 0.74 * GB, total: pc.ram * GB },
    }),
    // The drives of `pc.mjs`: the first two are SSDs.
    // The longest of its choices, which few of the services come with.
    'optimizer.services': (r) => ({ ...r, services: r.services.map((s, i) => (i === 1 ? { ...s, start: 'delayed', running: true } : s)) }),
    'optimizer.trimJob': () => {
      const run = (letter, step, started, ended, error = null) => ({ letter, step, started: started && now - started, ended: ended && now - ended, error })
      return busy ? { running: true, runs: [run('C:', 'done', 74_000, 61_000), run('D:', 'running', 61_000, null)] } : { running: false, runs: laptop ? [run('C:', 'done', 74_000, 61_000), run('D:', 'failed', 61_000, 58_000, say('trim_failed', { code: 5 }))] : [] }
    },
    'overlay.status': (r) =>
      busy
        ? { on: true, fps: null, hotkeyTaken: true, fpsError: { code: 'requires_admin', message: say('error_admin', { what: say('fps_measuring') }) } }
        : laptop
          ? { ...r, on: true, fps: { process: 'Cyberpunk2077.exe', pid: 18_204, fps: 87.4, frametimeMs: 11.4, low1: 61.2, low01: 44.9 } }
          : r,
    'optimizer.cards': (r) => r.map((c) => ({ ...c, name: laptop ? 'Wi-Fi' : 'Ethernet', model: lagDone.adapter, wifi: laptop })),
    'cleaner.status': (r) => (busy ? { ...r, running: true, phase: 'clean', current: say('clean_steam'), items: cleanItems, scanned: true } : { ...r, running: false, phase: 'scan', items: cleanItems, scanned: true }),
    'diskmap.volumes': () => volumes.filter((v) => v.kind === 'fixed'),
    'diskmap.status': () => (busy ? { running: true, root: 'C:\\', files: 412_877, bytes: 311 * GB, used: 890 * GB, seconds: 9.4, done: false, denied: 0, error: null } : { running: false, root: 'C:\\', files: 1_204_118, bytes: 871 * GB, used: 890 * GB, seconds: 21.7, done: true, denied: 14, error: null }),
    'diskmap.view': () => ({
      id: 0,
      path: 'C:\\',
      size: 871 * GB,
      files: 1_204_118,
      crumbs: [{ id: 0, name: 'C:\\' }],
      blocks: [
        block(1, 'Games', 402, [['SteamLibrary', 210], ['Epic Games', 112], ['XboxGames', 80]]),
        block(2, 'Users', 211, [['AppData', 98], ['Videos', 61], ['Downloads', 40], ['Documents', 12]]),
        block(3, 'Windows', 48, [['WinSxS', 14], ['System32', 18], ['Installer', 9]]),
        block(4, 'Program Files', 91, [['Adobe', 28], ['Microsoft Office', 9], ['NVIDIA Corporation', 6]]),
        block(5, 'Program Files (x86)', 36, [['Steam', 12], ['Microsoft', 8]]),
        block(6, 'ProgramData', 27, [['Package Cache', 11], ['NVIDIA Corporation', 6]]),
        { id: null, kind: 'files', name: say('diskmap_here'), size: 41 * GB, files: 4, inner: [] },
        { id: null, kind: 'rest', name: say('diskmap_rest', { n: 18 }), size: 15 * GB, files: 18_221, inner: [] },
      ],
      big: [
        ['C:\\pagefile.sys', 24, 0],
        ['C:\\Users\\example\\Videos\\Gravações\\2026-11-02 21-14-08 Cyberpunk 2077 sessão completa sem cortes.mkv', 21.4, 54],
        ['C:\\hiberfil.sys', 6.4, 0],
        ['C:\\Users\\example\\AppData\\Local\\Packages\\CanonicalGroupLimited.Ubuntu_79rhkp1fndgsc\\LocalState\\ext4.vhdx', 18.8, 1],
      ].map(([path, size, ago]) => ({ path, size: size * GB, modified: now - ago * DAY })),
    }),
    'startup.list': () => ({
      items: [
        ['Steam', 'Valve Corporation', 'run', true, 'high', 2210],
        ['Discord', 'Discord Inc.', 'run', true, 'high', 1804],
        ['OneDrive', 'Microsoft Corporation', 'run', true, 'medium', 611],
        ['Alienware Command Center Background Process', 'Dell Inc.', 'task', true, 'medium', 540],
        ['Adobe Acrobat Update Task', 'Adobe Inc.', 'task', true, 'low', 40],
        ['Realtek HD Audio Universal Service', 'Realtek Semiconductor', 'run', true, 'low', 88],
        ['Epic Games Launcher', 'Epic Games, Inc.', 'run', false, null, 0],
        ['Spotify', 'Spotify AB', 'app', false, null, 0],
        ['OldPrinterMonitor', null, 'folder', true, null, 0],
        ...range(9, (i) => [`Background helper number ${i + 1}`, null, i % 2 ? 'task' : 'run', i % 3 !== 0, 'low', 12 + i]),
      ].map(([name, publisher, source, enabled, level, ms], i) => ({ id: `s${i}`, name, publisher, command: `"C:\\Program Files (x86)\\${name}\\${name.replace(/ /g, '')}.exe" --processStart --minimized --autostart`, path: `C:\\Program Files (x86)\\${name}\\${name.replace(/ /g, '')}.exe`, missing: name === 'OldPrinterMonitor', source, machine: i % 4 === 3, enabled, needsAdmin: i % 4 === 3, changed: i === 6, impact: level ? { cpuMs: ms, diskBytes: ms * 40_000, level } : null })),
      boot: { ts: now - 9 * DAY, totalMs: 48_200, afterDesktopMs: 21_400, current: true },
      impactNeedsAdmin: false,
    }),
    'drivers.info': () => ({
      gpus: pc.gpus.map((name, i) => ({ id: `example-${i}`, name, vendor: card(name, i).vendor, version: i ? '31.0.101.5592' : '580.97', dateMs: now - (i ? 640 : 120) * DAY, basic: false, link: driverLink(i ? 'Intel' : 'NVIDIA', 'https://www.nvidia.com/drivers'), latest: i ? null : { version: '591.86', date: '2026-12-08', url: 'https://www.nvidia.com/drivers', size: '812 MB' }, newer: i ? null : true, note: i ? say('drivers_intel_browser') : unanswered })),
      board: { maker: laptop ? 'Alienware' : 'ASUS', model: laptop ? 'Alienware x15 R1' : 'ROG CROSSHAIR X870E HERO BTF', notebook: laptop, version: laptop ? '1.24.0' : '1804', date: '2026-04-11', serviceTag: laptop ? '8XK2QR3' : null, links: [driverLink(say('link_support', { name: laptop ? 'Dell' : 'ASUS' }), 'https://www.dell.com/support'), driverLink(say('link_chipset', { name: laptop ? 'Intel' : 'AMD' }), 'https://www.intel.com')], latest: laptop ? null : { version: '1902', date: '2026-09-12', url: 'https://www.asus.com/support', size: '24 MB' }, newer: laptop ? null : true, note: unanswered },
      problems: [problem(28, 'Bluetooth USB Host Controller', 'bluetooth', { maker: 'Realtek Semiconductor Corp.' }), problem(43, 'Unknown USB Device (Device Descriptor Request Failed)', 'usb', { fix: say('fix_port') }), problem(10, 'Virtual Audio Cable 4', 'audio', { software: true, fix: say('fix_software'), link: null }), problem(48, 'Network Traffic Shaping Filter', 'network', { hardwareId: 'ms_trafficfilter', fix: say('fix_newer') }), problem(22, 'Intel(R) Wireless Bluetooth(R)', 'bluetooth', { disabled: true, fix: say('fix_enable') })],
      packages: [
        pack('Killer(R) Wi-Fi 6E AX1675i 160MHz Wireless Network Adapter (211NGW)', 'network', 'Intel', '23.110.0.5', 210, 1),
        pack('Realtek(R) Audio', 'audio', 'Realtek Semiconductor Corp.', '6.0.9797.1', 402, 2),
        pack('Intel(R) Management Engine Interface #1', 'chipset', 'Intel', '2422.6.3.0', 540, 4),
        pack('Samsung NVMe Controller', 'storage', 'Samsung Electronics Co., Ltd', '3.3.0.2003', 1890, 1),
        pack('Goodix fingerprint', 'biometric', 'Goodix', '3.4.82.310', null, 1),
      ],
      offers: [{ name: 'Realtek Semiconductor Corp. - Bluetooth - 1.10.1061.3009', provider: 'Realtek Semiconductor Corp.', kind: say('kind_bluetooth'), version: '1.10.1061.3009', dateMs: now - 60 * DAY, bytes: 41 * MB }, { name: 'Dell, Inc. - Firmware - 1.25.0', provider: 'Dell, Inc.', kind: say('kind_firmware'), version: '1.25.0', dateMs: now - 90 * DAY, bytes: 24 * MB }],
      offersError: unanswered,
      checkedAt: now - 20 * MIN,
    }),
    'drivers.status': () => (busy ? { running: true, step: say('drivers_windows_update'), percent: 62 } : { running: false, step: null, percent: 0 }),
    'usbcom.list': () => ({
      groups: [
        group('g1', 'USB-SERIAL CH340', 'serial', true, { ports: [7], manufacturer: 'wch.cn' }),
        group('g2', 'Silicon Labs CP210x USB to UART Bridge', 'serial', false, { ports: [3, 4, 5, 9], manufacturer: 'Silicon Laboratories Inc.' }),
        group('g3', 'SanDisk Extreme Portable SSD V2', 'storage', false),
        group('g5', 'WH-1000XM6 Hands-Free AG Audio', 'audio', false, { bluetooth: true }),
        group('g6', 'Galaxy S26 Ultra', 'phone', false, { apart: say('usb_code', { code: '04E8:6860' }), manufacturer: 'Samsung' }),
        group('g7', 'Galaxy S26 Ultra', 'phone', false, { apart: say('usb_code', { code: '04E8:6866' }), manufacturer: 'Samsung' }),
        group('g8', 'Logitech BRIO Ultra HD Pro Webcam', 'camera', true),
        group('g9', 'Kingston DataTraveler 3.0', 'storage', false, { apart: say('usb_serial', { number: '…B8E30A5C' }), manufacturer: 'Kingston' }),
        group('g10', 'Kingston DataTraveler 3.0', 'storage', false, { apart: say('usb_serial', { number: '…41D7F0A2' }), manufacturer: 'Kingston' }),
        group('g11', 'Razer DeathAdder V3 HyperSpeed', 'input', true, { apart: say('usb_place', { port: 3, hub: 1 }), manufacturer: 'Razer' }),
        group('g12', 'Razer DeathAdder V3 HyperSpeed', 'input', false, { apart: say('usb_place', { port: 11, hub: 12 }), manufacturer: 'Razer' }),
        group('g13', 'Xbox Wireless Controller', 'input', false, { bluetooth: true, apart: say('usb_address', { address: 'C8:3F:26:AA:BB:0C' }), manufacturer: 'Microsoft' }),
        group('g14', 'Xbox Wireless Controller', 'input', false, { bluetooth: true, apart: say('usb_address', { address: 'C8:3F:26:AA:BB:0D' }), manufacturer: 'Microsoft' }),
        ...range(9, (i) => group(`p${i}`, `USB Composite Device (${i + 1})`, 'other', false)),
      ],
      ports: [[3, 'absent', 'Silicon Labs CP210x USB to UART Bridge'], [4, 'absent', 'Silicon Labs CP210x USB to UART Bridge'], [5, 'absent', 'Silicon Labs CP210x USB to UART Bridge'], [7, 'used', 'USB-SERIAL CH340'], [9, 'absent', 'Silicon Labs CP210x USB to UART Bridge'], [11, 'stuck', null], [12, 'stuck', null]].map(([number_, state, device]) => ({ number: number_, state, device })),
      undo: 2,
    }),
    'usbcom.status': () => (busy ? { running: true, done: 3, total: 11, current: 'Silicon Labs CP210x USB to UART Bridge', failed: [] } : { running: false, done: 0, total: 0, current: null, failed: [] }),
    'rgb.status': (r) => ({
      ...r,
      on: true,
      hardware: true,
      sources: [
        { id: 'openrgb', program: 'open', serving: true, state: 'connected', version: '1.1', error: null },
        { id: 'icue', program: 'installed', serving: false, state: 'failed', version: null, error: say('icue_connection_refused') },
        { id: 'chroma', program: 'missing', serving: false, state: 'absent', version: null, error: null },
      ],
      rivals: [{ name: 'SignalRGB', controls: say('rival_several'), exe: 'SignalRgb.exe' }, { name: 'Alienware Command Center', controls: say('rival_alienware'), exe: null }],
      components: [
        light('c1', 'openrgb', 'ASUS ROG CROSSHAIR X870E HERO BTF', 'ASUS', 'Motherboard', [['Aura Mainboard', 5], ['Aura Addressable 1', 60, 120], ['Aura Addressable 2', 0, 120]], 'per_led'),
        light('c2', 'openrgb', 'G.Skill Trident Z5 Royal Neo', 'G.Skill', 'DRAM', [['DRAM', 8]], 'slow', { choice: { look: effect('breathing', '#7E8793'), zones: {} } }),
        light('c3', 'openrgb', 'NVIDIA GeForce RTX 5090 ROG Astral', 'ASUS', 'GPU', [['GPU', 22]], 'per_led', { choice: { look: effect('gpu_temp'), zones: {} } }),
        light('c4', 'icue', 'CORSAIR K100 RGB Optical-Mechanical Gaming Keyboard', 'Corsair', 'Keyboard', [['Keyboard', 193], ['Logo', 4]], 'per_led', { choice: null, now: null }),
        light('c5', 'openrgb', 'Unknown USB device 1462:7E26', 'MSI', 'Unknown', [], 'none', { choice: null, now: null, error: say('openrgb_no_color') }),
      ],
      presets: lights,
      readings: { cpuTemp: true, gpuTemp: true },
      fps: 30,
    }),
    'rgb.console': () => range(12, (i) => ({ seq: i, ts: now - (12 - i) * 1000, source: i % 5 ? 'openrgb' : 'icue', text: `UpdateLEDs device=${i % 4} leds=${[5, 8, 22, 193][i % 4]} took ${1 + (i % 7)} ms` })),
    'remote.status': (r) => ({
      phone: {
        on: true,
        port: 7070,
        restoreOnStart: true,
        addresses: [{ name: laptop ? 'Wi-Fi' : 'Ethernet', kind: say(laptop ? 'link_wifi' : 'link_cable'), url: 'http://192.168.0.42:7070/#k=Zt8wPq41', qr: qr(29) }, { name: 'vEthernet (WSL (Hyper-V firewall))', kind: say('link_cable'), url: 'http://172.28.112.1:7070/#k=Zt8wPq41', qr: qr(29) }],
        clients: [{ id: 1, ip: '192.168.0.51', device: 'Android · Chrome', since: now - 14 * MIN }],
        firewall: 'ask',
      },
      display: { ...r.display, port: 'COM7', restoreOnStart: true, ports: [{ name: 'COM1', label: null }, { name: 'COM7', label: 'USB-SERIAL CH340' }], live: { connected: true, error: null, last: '{"c":36,"ct":71,"g":92,"gt":66,"r":78,"v":43,"d":1235,"u":84,"f":87}', sent: 2210 } },
    }),
    'widget.status': (r) => ({ ...r, on: true, size: 'medium' }),
    'app.restorePoints': () => ({ enabled: true, points: [{ id: 41, name: 'alkaline', ts: now - 3 * HOUR }, { id: 40, name: 'Windows Update', ts: now - 6 * DAY }] }),
    'assistant.status': (r) => ({
      ...r,
      notebook: laptop,
      changes: 3,
      steps: [
        step('monitor.a', 'screen', say('audit_hz_low', { name: monitors[0].name, hz: 60 }), say('audit_hz_why'), 'todo', say('audit_hz_accepts', { hz: 240, w: 2560, h: 1440 }), action(say('audit_hz_use', { hz: 240 }), 'fix', 'monitor.a')),
        ...r.steps.filter((s) => !s.id.startsWith('monitor.') && s.id !== 'ram.speed'),
        step('ram.speed', 'bios', say('audit_ram_at', { speed: 4800 }), say('audit_ram_why'), 'todo', say('audit_ram_rated', { speed: 6000, how: say('audit_ram_xmp') }), action(say('action_bios_guide'), 'tab', 'bench.bios')),
        step('rebar', 'bios', say('newpc_rebar_on'), say('newpc_rebar_why'), 'done', gpu),
        step('devices', 'drivers', say('audit_devices', { n: 2 }), say('audit_devices_why'), 'todo', 'Bluetooth USB Host Controller, Unknown USB Device', action(say('action_drivers'), 'tab', 'tools.drivers')),
      ],
    }),
    'overview.audit': (r) => ({
      ...r,
      score: 67,
      partial: false,
      findings: [
        found('crash', 'critical', say('audit_bsods', { n: 2 }), say('audit_bsod_last', { when: say('audit_yesterday') }), say('audit_bsod_why'), action(say('action_translate_crash'), 'tab', 'hw.crashes')),
        found('disk.2', 'critical', say('audit_disk', { model: disks[2].model }), smart[2].reasons.join(' · '), say('audit_disk_why'), action(say('action_disk'), 'tab', 'hw.disks')),
        found('monitor.a', 'warn', say('audit_hz_low', { name: monitors[0].name, hz: 60 }), say('audit_hz_accepts', { hz: 240, w: 2560, h: 1440 }), say('audit_hz_why'), action(say('audit_hz_use', { hz: 240 }), 'fix', 'monitor.a')),
        found('cpu.limited', 'warn', say('audit_cpu_limited', { p: 99 }), say('audit_plan_limits', { name: say('fact_balanced') }), say('audit_cpu_limited_why', { p: 99, base: say('audit_base_clock', { ghz: n(2.3, 1) }) }), action(say('action_full_cpu'), 'fix', 'cpu', { needsAdmin: true })),
        found('space', 'warn', say('audit_space_low', { letter: 'C:', p: 96 }), say('audit_space_free', { size: `${n(41.2, 1)} GB` }), say('audit_space_why'), action(say('action_free_space'), 'tab', 'tools.cleaner')),
        ...r.findings.filter((f) => f.severity === 'ok'),
        found('battery', 'info', say('audit_battery', { p: 91 }), say('audit_battery_text'), say('audit_battery_why'), action(say('action_battery'), 'tab', 'hw.energy')),
      ],
    }),
    'ai.vram': (r) => ({
      ...r,
      gpu,
      asleep: false,
      total: (laptop ? 6 : 32) * GB,
      used: (laptop ? 4.6 : 21) * GB,
      users: [program('Cyberpunk2077.exe', 'Cyberpunk 2077 (C) 2020 by CD Projekt RED', 2.4), program('chrome.exe', 'Google Chrome', 0.6, { processes: 41 }), program('NVIDIA Broadcast.exe', 'NVIDIA Broadcast', 0.7, { window: false }), program('dwm.exe', 'Desktop Window Manager', 0.4, { closable: false, window: false })],
    }),
    'ai.runs': () => runs,
    'ai.bench': (r) => (busy ? { ...r, running: true, kind: 'speed', step: say('ai_step_writing', { n: 512, i: 2, total: 5 }), done: 41, total: 90, live: 47.9, run: null } : r),
    'ai.scan': () => scanned,
    'ai.server': (r) =>
      busy
        ? { ...r, phase: 'loading', launch, since: now - 4000 }
        : { ...r, phase: 'ready', launch, since: now - 38 * MIN, loadSeconds: 3.2, live: { active: true, waiting: 1, used: 3120, speed: 47.6, vram: 5.4 * GB, shared: 0.3 * GB, ram: 0.8 * GB }, session: { prompt: 18_220, tokens: 9_412, seconds: 204, wh: 6.4, measured: 9_412, missing: { cpu: false, gpu: false } }, hot: null, spill: 0.4 * GB },
    'ai.serverLog': () => ({ next: 14, lines: range(14, (i) => `0.0${i}.123.456 I srv  update_slots: id ${i % 4} | task ${i} | prompt processing progress, n_tokens = ${i * 128}, batch.n_tokens = 128, progress = 0.${40 + i}`) }),
    'ai.env': (r) => ({ ...r, running: true, vars: r.vars.map((v, i) => ({ ...v, value: i === 0 ? 'D:\\Models\\ollama\\a folder with a long name for the models' : v.value, changed: i === 0 })) }),
    'ai.ports': (r) => ({ ...r, rows: [
      { port: 11_434, process: 'ollama.exe', program: 'Ollama', reach: 'network', advice: say('ai_close_ollama'), ours: false },
      { port: 8080, process: 'llama-server.exe', program: 'llama.cpp', reach: 'local', advice: null, ours: false },
      { port: 7860, process: 'python.exe', program: 'Automatic1111 / Forge', reach: 'blocked', advice: null, ours: false },
      { port: 9935, process: 'alkaline.exe', program: 'alkaline', reach: 'network', advice: null, ours: true },
    ] }),
    'ai.share': () => ({ on: true, port: 9935, key: 'alk-7Q2M-X9PD-41KF-ZT8W', addresses: [{ name: laptop ? 'Wi-Fi' : 'Ethernet', kind: say(laptop ? 'link_wifi' : 'link_cable'), url: 'http://192.168.0.42:9935/v1', qr: qr(33) }], guests: [{ ip: '192.168.0.51', device: 'Android · Chrome', last: now - 2 * MIN, questions: 14 }], firewall: 'open' }),
    'ai.savings': (r) => ({ ...r, totals, cost: 0.0648, kwh: 0.3412, perMillion: 0.1344, measured: 97.7, cloud: r.cloud.map((c, i) => ({ ...c, cost: [0.36, 4.21, 18.9][i], saved: [0.3, 4.14, 18.83][i] })) }),
    'components.status': (r) => ({
      ...r,
      running: busy,
      online: { checkedMs: now - 20 * MIN, error: null },
      tasks: busy
        ? [task('llama', 'downloading', 41 * MB, 233 * MB), task('openrgb', 'approval', 21 * MB, 21 * MB), task('vcredist', 'failed', 0, 25 * MB, { error: say('comp_code', { code: 1603 }) }), task('vulkan', 'done', 1, 1, { restart: true }), task('pawnio', 'queued', 0, null)]
        : [],
      items: r.items.map((c) => ({ ...c, ...{ pawnio: busy ? { state: 'missing', version: null, pending: true } : { state: 'installed', version: '2.2.0', pending: false, note: null }, webview2: { state: 'installed', version: '143.0.3650.96', pending: false }, openrgb: { state: 'outdated', version: '1.0', latest: '1.1', pending: false }, vcredist: { state: 'restart', version: '14.50.35719.0', pending: false, note: say('comp_restart') }, vulkan: { state: 'installed', version: '1.4.341', pending: false, note: say('comp_vulkan_drivers', { count: 2 }) }, llama: { state: 'installed', version: 'b7472', pending: false, backend: 'cuda12', builds: [{ tag: 'b7472', backend: 'cuda12', bytes: 812 * MB }, { tag: 'b7201', backend: 'vulkan', bytes: 94 * MB }] } }[c.id] })),
    }),
  }
  // The report repeats what the other screens show.
  all['export.report'] = (r) => ({ ...r, system: all['system.info'](), buses: all['system.buses'](), gpus: all['gpu.list'](), disks: all['disks.list'](), sensors: all['sensors.list'](), audit: all['overview.audit'](r.audit) })
  return all
}
