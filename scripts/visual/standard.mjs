// alkaline without Administrator, as most people open it: what an example PC stops telling then. The answers that depend only
// on the program come from a copy of it that runs that way (`--standard <port>`, with ALKALINE_STANDARD=1).
import { words } from './words.mjs'

const LOCKED = { state: 'requires_admin' }
const UNKNOWN = { state: 'unsupported' }
const all = (o, value, keep = []) => Object.fromEntries(Object.entries(o).map(([k, v]) => [k, v && typeof v === 'object' && 'state' in v && !keep.includes(k) ? value : v]))

const HIDDEN = {
  'app.live': (r) => ({
    snapshot: { ...r.snapshot, fps: null, cpu: { ...r.snapshot.cpu, temp: LOCKED, tempSource: null, limits: [], limitsKnown: false } },
    points: r.points.map((p) => ({ ...p, cpuTemp: null })),
  }),
  // The sensors that need the driver don't come at all.
  'sensors.list': (r) => r.filter((s) => s.id === 'cpu/temp' || s.source !== 'LibreHardwareMonitor').map((s) => (s.id === 'cpu/temp' ? { ...s, value: LOCKED, min: null, max: null, source: 'Windows' } : s)),
  // The driver of the card answers everybody.
  'sensors.providers': (r, real) => real.map((p) => (p.id === 'nvml' ? r.find((x) => x.id === 'nvml') : p)),
  'fans.status': (_, real) => real,
  'app.restorePoints': (_, real) => real,
  'throttling.status': (r) => ({
    ...r,
    cpu: { ...r.cpu, known: false, why: LOCKED, reasons: r.cpu.reasons.map((x) => ({ ...x, active: false, seconds: 0 })), spans: [], temp: LOCKED, powerLimit: UNKNOWN },
    series: { ...r.series, cpuTemp: r.series.cpuTemp.map(() => null) },
  }),
  // The NVMe ones tell their health to everybody.
  'disks.list': (r) => ({ ...r, disks: r.disks.map((d) => (d.disk.bus === 'SATA' ? { ...d, smart: { ...all(d.smart, LOCKED, ['temp']), status: 'unknown', reasons: [], attrs: [], source: null } } : d)) }),
  'activity.status': (r) => ({ ...r, diskExact: false, apps: r.apps.map((a) => ({ ...a, down: null, up: null })) }),
  'crashes.list': (r) => ({ ...r, dumps: 'requires_admin', items: r.items.map((c) => ({ ...c, driver: c.kind === 'bugcheck' ? null : c.driver, stack: [] })) }),
  'latency.status': (r) => ({ ...r, detailed: false, maxDpcUs: null, maxIsrUs: null, over1ms: null, drivers: [], series: { ...r.series, dpc: [], isr: [] } }),
  'blackbox.history': (r) => ({ ...r, cpuTemp: r.cpuTemp.map(() => null), fps: r.fps.map(() => null) }),
  'startup.list': (r) => ({ items: r.items.map((x) => ({ ...x, impact: null, needsAdmin: x.machine })), boot: null, impactNeedsAdmin: true }),
  'bottleneck.now': (r, _, error) => ({ ...r, fps: null, fpsError: error }),
  'bottleneck.status': (r, _, error) => ({ ...r, fpsError: error }),
  'overlay.status': (r, _, error) => ({ ...r, fps: null, fpsError: error }),
}

/** `given` = what the example PC says, `real` = what the program itself says without the rights. */
export function standard(cmd, given, real, lang) {
  if (!HIDDEN[cmd] || !given) return given
  const say = words(lang)
  return HIDDEN[cmd](given, real, { code: 'requires_admin', message: say('error_admin', { what: say('fps_measuring') }) })
}
