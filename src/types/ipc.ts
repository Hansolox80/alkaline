/**
 * Contract with the backend. Every command here exists in `src-tauri/src/routes.rs`; `cargo test contract` fails if
 * the two lists drift apart.
 */

import type { Lang } from '@/i18n'
import type { Change } from '@/lib/patch'
import type { Currency, TempUnit } from '@/lib/units'
import type * as Ai from './ai'

export type SensorValue =
  | { state: 'available'; value: number }
  | { state: 'requires_admin' }
  | { state: 'unsupported' }
  /** `value` carries the reason, ready to be shown. */
  | { state: 'unavailable'; value: string }

export interface ApiError {
  code: 'error' | 'requires_admin' | 'unsupported' | 'invalid' | 'no_sensor'
  message: string
}

/* ───────────── App ───────────── */

/** Separate window with the GPU turned on. The 3D scenes are opened by the test itself. */
export interface LabBoot {
  view: 'monitor' | 'stress' | 'bench'
  /** `\\.\DISPLAY1`; `null` = main monitor. */
  device: string | null
  options?: unknown
}

export interface PingTarget {
  name: string
  host: string
}

export type OverlayMetric = 'fps' | 'frametime' | 'low1' | 'graph' | 'cpu' | 'gpu' | 'ram' | 'vram'
export type OverlayField = 'load' | 'temp' | 'power' | 'clock'

export interface OverlayConfig {
  corner: 'tl' | 'tr' | 'bl' | 'br'
  size: 'small' | 'medium' | 'large'
  opacity: number
  metrics: OverlayMetric[]
  /** Columns shown in the CPU and GPU rows. */
  fields: OverlayField[]
  hotkey: boolean
}

export interface Config {
  /** The language of Windows until the person picks one. */
  language: Lang
  /** False until the first-run setup is finished or skipped. */
  onboarding_completed: boolean
  /** Asks Windows for Administrator every time alkaline opens. */
  always_admin: boolean
  theme: 'dark' | 'light'
  sidebarCollapsed: boolean
  intervalMs: number
  closeToTray: boolean
  startMinimized: boolean
  blackboxEnabled: boolean
  /** The Health Audit runs by itself when the dashboard opens. */
  auditOnOpen: boolean
  temperatureUnit: TempUnit
  currency: Currency
  /** In the chosen currency. */
  kwhPrice: number
  psuEfficiency: number
  hoursPerDay: number
  /** `null` = automatic, according to the type of PC. */
  otherWatts: number | null
  wakeDgpu: boolean
  pingTargets: PingTarget[]
  overlay: OverlayConfig
  widget: { size: WidgetStatus['size']; opacity: number; x: number | null; y: number | null; alwaysOnTop: boolean; restoreOnStart: boolean }
  remote: { port: number; code: string; restoreOnStart: boolean }
  serial: { port: string; baud: number; restoreOnStart: boolean }
  howmanyfpsKey: string
  howmanyfpsUrl: string
  howmanyfpsAuth: 'bearer' | 'x-api-key'
  lastTab: string
  window: { x: number; y: number; width: number; height: number; maximized: boolean } | null
  /** Changed only by the commands of the engines (`ai.setRuntime` and `ai.saveRuntime`). */
  ai: { runtime: string; programs: Record<string, { address: string; key: string; model: string }> }
}

type DeepPartial<T> = { [K in keyof T]?: T[K] extends (infer U)[] ? U[] : T[K] extends object ? DeepPartial<T[K]> : T[K] }
export type ConfigPatch = DeepPartial<Config>

/** The names of this version, formatted by `core/branding.rs`. */
export interface Brand {
  /** "1.0.0-beta.1" */
  version: string
  /** "1.0-b1" */
  short: string
  /** "alkaline 1.0-b1 — Lithium" */
  display: string
  codename: string | null
  channel: 'Base' | 'Reagent'
  repository: string
}

export interface AppInfo {
  brand: Brand
  elevated: boolean
  /** This Windows account can confirm the Administrator prompt by itself. `null` = Windows didn't say. */
  adminAccount: boolean | null
  /** The app runs under someone else's account (`app`), not the account of the person using the PC (`person`). */
  otherAccount: { app: string; person: string } | null
  /** How this copy came to the PC. `loose` = an executable by itself. */
  package: 'installed' | 'portable' | 'loose'
  /** Folder of the settings and, inside it, of the histories. */
  dataDir: string
  /** In the portable copy, where what undoes the changes in this Windows stays. `null` = in the same folder. */
  undoDir: string | null
  startedMs: number
  webview: string | null
  config: Config
  activeChanges: number
  /** Log of internal failures, if there are any. */
  errorLog: string | null
  /** Copy of a change history that could not be read. */
  lostHistory: string | null
}

export type Limit = 'thermal' | 'power' | 'current' | 'vrm' | 'reliability' | 'policy'

export interface CpuLive {
  name: string
  load: SensorValue
  cores: number[]
  topCore: number
  clockMhz: SensorValue
  clockAvgMhz: SensorValue
  coreClocks: number[]
  powerW: SensorValue
  temp: SensorValue
  tempSource: string | null
  limits: Limit[]
  limitsKnown: boolean
  perfLimit: SensorValue
  dpc: number
  isr: number
}

export type GpuVendor = 'nvidia' | 'amd' | 'intel' | 'other'

export interface GpuLive {
  id: string
  name: string
  vendor: GpuVendor
  integrated: boolean
  asleep: boolean
  temp: SensorValue
  hotspot: SensorValue
  memTemp: SensorValue
  load: SensorValue
  memLoad: SensorValue
  videoLoad: SensorValue
  coreMhz: SensorValue
  memMhz: SensorValue
  powerW: SensorValue
  powerLimitW: SensorValue
  voltage: SensorValue
  fanPct: SensorValue
  fanRpm: SensorValue
  vramUsed: SensorValue
  vramTotal: SensorValue
  /** RAM that the card is using as if it were its own. */
  vramShared: SensorValue
  limits: Limit[]
  limitsKnown: boolean
  idle: boolean
}

export interface Power {
  /** Sum of the parts that have a meter. On battery, what the battery itself measures. */
  measuredW: SensorValue
  source: 'battery' | 'components'
  /** On battery it's a measurement of the whole PC; plugged in, an estimate of the wall. */
  drawW: SensorValue
  missing: string[]
  costHour: SensorValue
  costMonth: SensorValue
}

export interface Fps {
  process: string
  pid: number
  fps: number
  frametimeMs: number
  low1: number | null
  low01: number | null
}

/** The local AI server, while it's on. */
export interface AiLive {
  model: string
  active: boolean
  speed: number | null
  vram: number | null
  used: number
  context: number
  hot: boolean
  spilled: boolean
}

export interface Snapshot {
  ts: number
  cpu: CpuLive
  gpus: GpuLive[]
  primaryGpu: number
  /** `committed` = promised to the open programs, in RAM or in the page file. */
  ram: { used: number; total: number; load: number; committed: number | null; commitLimit: number | null }
  net: { down: SensorValue; up: SensorValue }
  disk: { down: SensorValue; up: SensorValue }
  diskActive: SensorValue
  power: Power
  batteryPercent: number | null
  onAc: boolean | null
  fps: Fps | null
  ai: AiLive | null
  /** `anomalies` of the last 15 minutes, and the crash of the last 24 h. */
  blackbox: { recording: boolean; error: string | null; anomalies: number; recentIncident: number | null }
}

/** What the backend sends with each reading to the window that follows them: what changed since the one of `base`. */
export interface News {
  base: number
  changes: Change[]
  points: Point[]
  /** Nobody touched the PC for a minute. */
  alone?: boolean
}

export interface Point {
  ts: number
  cpuTemp: number | null
  gpuTemp: number | null
  gpuHotspot: number | null
  cpuLoad: number | null
  gpuLoad: number | null
  ramLoad: number
  drawW: number | null
}

/** Something that alkaline changes in Windows, in words. */
export interface ChangeLine {
  what: string
  /** Where it is: the key of a Registry value. */
  place: string | null
  before: string
  after: string
}

/** What was changed at once. Undoing it undoes every line. */
export interface ChangeEntry {
  id: number
  ts: number
  module: string
  title: string
  status: 'pending' | 'applied' | 'reverted'
  revertedTs: number | null
  needsReboot: boolean
  /** Windows has another value now: something outside alkaline changed it afterwards. */
  drifted: boolean
  lines: (ChangeLine & { drifted: boolean })[]
}

/* ───────────── Overview ───────────── */

export type Severity = 'critical' | 'warn' | 'info' | 'unknown' | 'ok'

export interface FindingAction {
  label: string
  kind: 'fix' | 'tab' | 'uri'
  target: string
  needsAdmin: boolean
  needsReboot: boolean
}

export interface Finding {
  id: string
  severity: Severity
  title: string
  summary: string
  impact: string
  action: FindingAction | null
}

export interface Audit {
  ts: number
  score: number
  /** Most of the items couldn't be checked, so the score says little and isn't shown. */
  partial: boolean
  findings: Finding[]
}

/* ───────────── Black Box ───────────── */

export interface Anomaly {
  ts: number
  kind: 'cpu_hot' | 'gpu_hot' | 'hotspot_hot' | 'ram_full' | 'vram_full'
  peak: number
}

export interface BlackboxStatus {
  recording: boolean
  error: string | null
  coveredMs: number
  anomalies: Anomaly[]
  incidents: number
  recentIncident: number | null
}

type Track = (number | null)[]

export interface BlackboxSeries {
  ts: number[]
  cpuTemp: Track
  gpuTemp: Track
  gpuHotspot: Track
  cpuClock: Track
  gpuClock: Track
  cpuLoad: Track
  gpuLoad: Track
  ramLoad: Track
  vramLoad: Track
  cpuPower: Track
  gpuPower: Track
  wallPower: Track
  fps: Track
}

export interface Incident {
  id: number
  ts: number
  confirmed: boolean
  bugcheck: string | null
  clues: { level: 'crit' | 'warn' | 'info'; text: string }[]
  series: BlackboxSeries
}

/* ───────────── Hardware ───────────── */

export interface PcieLink {
  gen: number
  width: number
  maxGen: number
  maxWidth: number
}

export interface PhysicalDisk {
  index: number
  model: string
  serial: string | null
  firmware: string | null
  bus: string
  media: 'ssd' | 'hdd' | 'unknown'
  size: number
  removable: boolean
  letters: string[]
  link: PcieLink | null
  system: boolean
  /** Stopped by Windows to save power. */
  asleep: boolean
}

export interface Volume {
  letter: string
  label: string
  fs: string
  total: number
  free: number
  kind: 'fixed' | 'removable' | 'network' | 'cdrom' | 'ram'
  disk: number | null
  system: boolean
}

export type Health = 'healthy' | 'warning' | 'critical' | 'unknown'

export interface SmartAttr {
  id: number
  name: string
  current: number
  worst: number
  threshold: number
  raw: number
}

export interface Smart {
  status: Health
  reasons: string[]
  lifePct: SensorValue
  temp: SensorValue
  hours: SensorValue
  cycles: SensorValue
  written: SensorValue
  read: SensorValue
  errors: SensorValue
  unsafeShutdowns: SensorValue
  sparePct: SensorValue
  attrs: SmartAttr[]
  source: string | null
}

export interface Disks {
  disks: { disk: PhysicalDisk; smart: Smart }[]
  volumes: Volume[]
}

export interface Monitor {
  device: string
  name: string
  adapter: string
  primary: boolean
  current: { width: number; height: number; hz: number; bpp: number }
  maxHz: number
  /** The rate that Windows rises to by itself; `current` then holds the lower one. */
  dynamicHz: number | null
  native: [number, number] | null
  rates: number[]
  hdr: 'on' | 'off' | 'unsupported' | null
}

export interface Dimm {
  slot: string
  bank: string
  size: number | null
  kind: string | null
  form: string | null
  speed: number | null
  configured: number | null
  voltage: number | null
  manufacturer: string | null
  part: string | null
  serial: string | null
  rank: number | null
}

export interface SystemInfo {
  os: {
    name: string
    version: string | null
    build: string
    arch: string
    hostname: string
    username: string
    installMs: number | null
    bootMs: number
    uptimeMs: number
    uefi: boolean | null
    secureBoot: boolean | null
    tpm: string | null
    vbs: boolean | null
    hvci: boolean | null
  }
  cpu: {
    name: string
    vendor: string
    family: number
    model: number
    stepping: number
    microcode: string | null
    /** On hybrid CPUs, the one of the performance cores. */
    baseMhz: number | null
    eBaseMhz: number | null
    topology: {
      packages: number
      cores: number
      threads: number
      pCores: number
      eCores: number
      l1d: number
      l1i: number
      l2: number
      l3: number
    }
    features: string[]
    virtualization: boolean
    hypervisor: boolean
  }
  smbios: {
    version: string
    biosVendor: string | null
    biosVersion: string | null
    biosDate: string | null
    systemMaker: string | null
    systemProduct: string | null
    systemSerial: string | null
    boardMaker: string | null
    boardProduct: string | null
    boardVersion: string | null
    boardSerial: string | null
    chassis: string | null
    isPortable: boolean
    cpuSocket: string | null
    cpuMaxMhz: number | null
    memory: Dimm[]
    memoryMax: number | null
    slots: { name: string; kind: string; inUse: boolean | null; bus: number | null; device: number | null }[]
  }
  memory: {
    total: number
    installed: number
    kind: string | null
    configured: number | null
    channels: number | null
    /** Deduced from the speed and the voltage: no BIOS reports the XMP profile by itself. */
    mode: 'base' | 'rated' | 'profile' | null
    /** Standard timings (JEDEC) recorded in each module, such as "22-22-22-52 @ 3200 MT/s (JEDEC)". */
    timings: { slot: string; text: string }[]
  }
  gpus: {
    id: string
    name: string
    integrated: boolean
    vram: number
    driverVersion: string | null
    driverDateMs: number | null
  }[]
  monitors: Monitor[]
  disks: PhysicalDisk[]
  volumes: Volume[]
  nics: { name: string; description: string; mac: string | null; up: boolean; linkBps: number; kind: string }[]
}

export interface PciDevice {
  instanceId: string
  name: string
  class: string
  location: string | null
  link: PcieLink
  state: LinkState
}

/** `shared` = another function of the same device; `port` = the width comes from what is connected. */
export type LinkState = 'max' | 'saving' | 'narrow' | 'laptop' | 'shared' | 'port'

export interface UsbDevice {
  instanceId: string | null
  name: string
  class: string
  hub: string
  port: number
  vid: number
  pid: number
  version: string
  speedMbps: number | null
  isHub: boolean
  belowCapability: boolean
}

export type SensorKind =
  | 'temperature'
  | 'load'
  | 'clock'
  | 'power'
  | 'voltage'
  | 'current'
  | 'fan'
  | 'control'
  | 'data'
  | 'throughput'

export interface SensorRow {
  id: string
  hw: string
  name: string
  kind: SensorKind
  value: SensorValue
  source: string
  unit: string
  min: number | null
  max: number | null
}

export interface ProviderStatus {
  id: string
  name: string
  state: 'active' | 'requires_admin' | 'missing_component' | 'not_present' | 'failed'
  detail: string
}

export interface GpuSheet {
  id: string
  name: string
  vendor: GpuVendor
  integrated: boolean
  asleep: boolean
  architecture: string | null
  cores: number | null
  deviceId: string
  boardMaker: string | null
  revision: string
  vramBytes: number
  sharedBytes: number
  vramType: string | null
  busWidth: number | null
  bandwidthGbs: number | null
  clocks: { baseMhz: number | null; boostMhz: number | null; maxCoreMhz: number | null; memMhz: number | null }
  driverVersion: string | null
  driverPublic: string | null
  driverDateMs: number | null
  wddm: string | null
  featureLevel: string | null
  vbios: string | null
  link: PcieLink | null
  rebar: boolean | null
  hags: boolean | null
  limits: { currentW: number; defaultW: number | null; rangeW: [number, number] | null } | null
  tempSlowdown: number | null
  tempShutdown: number | null
  instanceId: string | null
}

export interface Battery {
  name: string
  manufacturer: string | null
  chemistry: string
  designMwh: SensorValue
  fullMwh: SensorValue
  currentMwh: SensorValue
  wearPct: SensorValue
  cycles: SensorValue
  voltageV: SensorValue
  rateW: SensorValue
  charging: boolean
  onAc: boolean
}

export interface Energy {
  hasBattery: boolean
  onAc: boolean | null
  power: Power
  components: { name: string; watts: SensorValue }[]
  rails: { name: string; volts: SensorValue }[]
  batteries: Battery[]
  baseWatts: number
  baseAuto: boolean
}

export interface CrashItem {
  id: string
  ts: number
  kind: 'bugcheck' | 'power' | 'whea' | 'video'
  severity: 'critical' | 'warn' | 'info'
  title: string
  what: string
  code: string | null
  name: string | null
  driver: string | null
  stack: string[]
  causes: string[]
  steps: string[]
  details: [string, string][]
  count: number
}

export interface AppCrash {
  app: string
  module: string | null
  code: string | null
  what: string
  hint: string | null
  count: number
  last: number
  hang: boolean
}

export interface CrashReport {
  days: number
  dumps: 'read' | 'requires_admin' | 'none'
  items: CrashItem[]
  apps: AppCrash[]
}

export interface LatencyStatus {
  detailed: boolean
  elapsedMs: number
  maxDpcUs: number | null
  maxIsrUs: number | null
  maxWakeUs: number
  over1ms: number | null
  dpcPct: number
  isrPct: number
  level: 'measuring' | 'great' | 'good' | 'warn' | 'bad'
  series: { ts: number[]; dpc: number[]; isr: number[]; wake: number[] }
  drivers: {
    name: string
    description: string | null
    company: string | null
    count: number
    maxUs: number
    avgUs: number
    totalMs: number
    hint: string | null
  }[]
}

export interface ThrottlePart {
  name: string
  known: boolean
  why: SensorValue | null
  reasons: { limit: Limit; active: boolean; seconds: number }[]
  spans: { limit: Limit; from: number; to: number }[]
  belowBaseSeconds: number
  baseMhz: number | null
  temp: SensorValue
  clock: SensorValue
  load: SensorValue
  power: SensorValue
  powerLimit: SensorValue
}

export interface Throttling {
  cpu: ThrottlePart
  gpu: ThrottlePart | null
  planCap: number | null
  series: { ts: number[]; cpuClock: Track; gpuClock: Track; cpuTemp: Track; gpuTemp: Track; cpuPower: Track; gpuPower: Track }
}

export interface AppUsage {
  name: string
  title: string | null
  pids: number[]
  cpu: number
  memory: number
  gpu: number
  engine: string | null
  vram: number
  read: number
  write: number
  down: number | null
  up: number | null
  connections: number
  system: boolean
}

export interface PrivacyAccess {
  device: 'microphone' | 'webcam'
  app: string
  inUse: boolean
  started: number
  stopped: number | null
}

export interface ActivityStatus {
  ready: boolean
  diskExact: boolean
  apps: AppUsage[]
  privacy: PrivacyAccess[]
}

/** A program and the RAM that only it uses. */
export interface MemoryProgram {
  name: string
  title: string | null
  processes: number
  memory: number
  system: boolean
}

export interface MemoryUse {
  /** What Windows can use. The hardware keeps the difference to `installed`. */
  total: number
  installed: number | null
  used: number
  cached: number | null
  committed: number | null
  commitLimit: number | null
  /** They add up to `used`. */
  parts: { programs: number; compressed: number; graphics: number | null; windows: number | null; rest: number }
  programs: MemoryProgram[]
  /** Programs left out of the list. */
  others: number
}

/* ───────────── Network ───────────── */

export interface NetAdapter {
  name: string
  description: string
  kind: 'wifi' | 'ethernet' | 'mobile' | 'vpn' | 'other'
  index: number
  ip: string
  prefix: number
  gateway: string | null
  mac: string | null
  linkBps: number
}

export interface PingStats {
  sent: number
  lost: number
  lossPct: number
  avg: number | null
  min: number | null
  max: number | null
  /** Typical response, with lost packets counting as the slowest ones; `null` = most of them were lost. */
  median: number | null
  p95: number | null
  jitter: number | null
}

export interface LagStatus {
  running: boolean
  progress: number
  wifi: boolean
  adapter: string | null
  legs: { part: 'router' | 'provider' | 'internet'; host: string | null; samples: Track; stats: PingStats }[]
  verdict: { origin: 'none' | 'local' | 'provider' | 'internet' | 'offline'; title: string; text: string; tips: string[] } | null
  error: string | null
}

export interface BloatStatus {
  running: boolean
  phase: 'idle' | 'download' | 'upload' | 'done'
  progress: number
  samples: { t: number; ms: number | null; phase: BloatStatus['phase'] }[]
  idle: PingStats
  down: PingStats
  up: PingStats
  downBps: number | null
  upBps: number | null
  dataUsed: number
  /** `down` and `up` are the increase in response time in ms; `null` = most packets were lost. */
  grade: { grade: 'A+' | 'A' | 'B' | 'C' | 'D' | 'F'; down: number | null; up: number | null } | null
  wifi: boolean
  error: string | null
}

export interface PingLine {
  name: string
  host: string
  ip: string | null
  tcp: boolean
  error: string | null
  now: number | null
  stats: PingStats
  ts: number[]
  ms: Track
}

export interface ScanStatus {
  running: boolean
  progress: number
  range: string | null
  hosts: { ip: string; mac: string | null; random: boolean; name: string | null; role: 'this' | 'router' | 'device' }[]
  error: string | null
}

/* ───────────── Peripherals ───────────── */

export interface MouseStatus {
  hz: number | null
  nominal: number | null
  peak: number | null
  avgMs: number | null
  p5Ms: number | null
  p95Ms: number | null
  events: number
  intervals: number[]
  buttons: { id: 'left' | 'right' | 'middle' | 'side1' | 'side2'; down: boolean; clicks: number; chatter: number; minGap: number | null }[]
}

export interface KeysStatus {
  seq: number
  down: number[]
  seen: number[]
  maxDown: number
  presses: number
  chatter: [code: number, count: number][]
  repeat: { delayMs: number; perSecond: number | null } | null
  events: { seq: number; code: number; up: boolean; repeat: boolean; ms: number | null }[]
}

/* ───────────── Stress ───────────── */

export type LoadKind = 'mixed' | 'avx' | 'float' | 'integer'
export type StressOutcome = 'passed' | 'failed' | 'stopped'

export interface StressArgs {
  cpu: boolean
  gpu: boolean
  kind?: LoadKind
  /** 0 = every logical processor. */
  threads?: number
  /** 0 = until the person stops it. */
  seconds: number
  cpuLimit: number
  gpuLimit: number
  /** Accepts a short test without a temperature reading. */
  allowBlind?: boolean
}

export interface StressEnd {
  outcome: StressOutcome
  title: string
  text: string
}

export interface StressPeak {
  cpuTemp: number | null
  gpuTemp: number | null
  gpuHotspot: number | null
  cpuW: number | null
  gpuW: number | null
  cpuMhzMin: number | null
  gpuMhzMin: number | null
}

export interface HwEvent {
  ts: number
  text: string
}

export interface StressStatus {
  running: boolean
  starting: boolean
  elapsed: number
  seconds: number
  cpuLimit: number
  gpuLimit: number
  blind: boolean
  cpu: { kind: LoadKind; threads: number; checks: number; errors: number } | null
  gpu: { renderer: string | null; fps: number; frameMs: number; checks: number; artifacts: number } | null
  peak: StressPeak
  cpuLimits: Limit[]
  gpuLimits: Limit[]
  events: HwEvent[]
  series: Record<'cpuTemp' | 'gpuTemp' | 'cpuMhz' | 'gpuMhz' | 'cpuW' | 'gpuW', Track> & { ts: number[] }
  end: StressEnd | null
}

export interface StressHud {
  elapsed: number
  seconds: number
  cpuTemp: SensorValue
  gpuTemp: SensorValue
  gpuW: SensorValue
}

export interface StressEntry {
  ts: number
  cpu: boolean
  gpu: boolean
  kind: LoadKind
  planned: number
  elapsed: number
  peak: StressPeak
  end: StressEnd
}

/* ───────────── RAM test ───────────── */

export interface RamFault {
  ts: number
  test: string
  /** Position inside the tested area, in bytes. */
  offset: number
  expected: string
  found: string
  bits: number
}

export interface RamStatus {
  running: boolean
  starting: boolean
  elapsed: number
  bytes: number
  locked: boolean
  threads: number
  pass: number
  passes: number
  test: number
  tests: string[]
  progress: number
  processed: number
  rate: number
  errors: number
  faults: RamFault[]
  events: HwEvent[]
  end: StressEnd | null
}

/* ───────────── Benchmarks ───────────── */

export type BenchId = 'render' | 'scene' | 'physics' | 'memory' | 'disk' | 'ai'
export type BenchQuality = 'low' | 'medium' | 'high' | 'ultra'

export type BenchJob =
  | { id: 'render'; mode: 'multi' | 'single' | 'both'; seconds: number }
  | { id: 'scene'; width: number; height: number; quality: BenchQuality; seconds: number }
  | { id: 'physics'; grains: number }
  | { id: 'memory'; drive: string }
  | { id: 'disk'; drive: string; sizeMb: number }
  | { id: 'ai' }

/** Options that the 3D scene window receives. */
export interface BenchSceneOptions {
  width: number
  height: number
  quality: BenchQuality
  seconds: number
}

export interface Metric {
  id: string
  label: string
  value: number
  unit: string
  /** The lower, the better. */
  lower: boolean
}

export interface AiModel {
  size: string
  quant: string
  bytes: number
  /** Model, context and working memory. */
  need: number
  fit: 'gpu' | 'split' | 'ram' | 'no'
  /** Part of the model in VRAM, from 0 to 1. */
  onGpu: number
  tokens: [min: number, max: number] | null
}

export interface BenchEntry {
  ts: number
  id: BenchId
  config: string
  /** Only results with the same key are comparable. */
  key: string
  score: number | null
  metrics: Metric[]
  cpu: string
  gpu: string | null
  /** Block size in KB and latency in ns. */
  curve?: [kb: number, ns: number][]
  models?: AiModel[]
}

export interface BenchStatus {
  running: boolean
  id: BenchId | null
  phase: string
  progress: number
  live: Metric[]
  curve: [kb: number, ns: number][]
  /** Changes when there is a new image. */
  frame: number
  result: BenchEntry | null
  stopped: boolean
  error: string | null
}

export interface BenchDrive {
  letter: string
  label: string
  model: string | null
  media: string | null
  free: number
  system: boolean
}

export interface BenchSetup {
  drives: BenchDrive[]
  threads: number
  /** Dedicated card used in the AI test. */
  gpu: string | null
}

/* ───────────── Snapshots ───────────── */

export type FactGroup = 'hardware' | 'versions' | 'settings' | 'idle' | 'load' | 'scores'

export interface Fact {
  /** The same in every snapshot that measures the same thing in the same way. */
  id: string
  group: FactGroup
  section?: string
  label: string
  text?: string
  value?: number
  unit?: string
  better?: 'lower' | 'higher'
}

export interface Snap {
  id: string
  ts: number
  name: string
  note: string
  facts: Fact[]
  /** Caveats of the measurements. */
  remarks: string[]
}

export interface SnapArgs {
  name: string
  note: string
  /** `0` = don't measure at idle. */
  idleSeconds: number
  load: { cpu: boolean; gpu: boolean; seconds: number } | null
  cpuLimit: number
  gpuLimit: number
  allowBlind?: boolean
  bench: ({ use: 'last'; ts: number } | { use: 'now'; job: BenchJob })[]
}

export interface SnapStatus {
  running: boolean
  steps: { title: string; state: 'waiting' | 'running' | 'done' | 'failed' }[]
  progress: number
  detail: string
  saved: string | null
  stopped: boolean
  error: string | null
}

/** A section that failed carries `error` in place of the data. */
export type Section<T> = T | { error: string }

export interface Report {
  brand: Brand
  generatedMs: number
  anonymized: boolean
  elevated: boolean
  system: Section<SystemInfo>
  buses: Section<{ pcie: PciDevice[]; usb: UsbDevice[] }>
  gpus: Section<GpuSheet[]>
  disks: Section<Disks>
  energy: Section<Energy>
  sensors: Section<SensorRow[]>
  audit: Section<Audit>
  /** The benchmarks come without the readings of each second. */
  ai: Section<{ hardware: Ai.AiHardware; runs: Ai.AiRun[] }>
}

/* ───────────── Games ───────────── */

export type Resolution = '1080p' | '1440p' | '4k'
export type Quality = 'low' | 'medium' | 'high' | 'ultra'
export type Genre = 'competitive' | 'aaa' | 'open' | 'sim'

export interface Detected {
  /** As Windows shows it. */
  name: string
  /** Equivalent model in the local database; `null` when there is none. */
  known: string | null
  /** The name doesn't tell the exact model, so the ranges are wider. */
  loose: boolean
}

export interface EstimateOptions {
  cpu: Detected
  gpu: Detected
  cpus: string[]
  gpus: string[]
}

export interface Estimate {
  id: string
  name: string
  genre: Genre
  /** Middle of the estimate, to order the list. The screen shows the range. */
  fps: number
  low: number
  high: number
  /** `game` = limit of the game itself. */
  limit: 'gpu' | 'cpu' | 'game'
  /** The preset asks for more video memory than the card has. */
  vram: boolean
  lock: number | null
}

export interface OverlayStatus {
  on: boolean
  fpsError: ApiError | null
  hotkeyTaken: boolean
  fps: Fps | null
}

/** `loading` = loading screen, menu or a program that barely draws. */
export type Verdict = 'cpu' | 'gpu' | 'vram' | 'none' | 'loading' | 'unknown'

export interface BottleneckNow {
  process: string | null
  fps: Fps | null
  fpsError: ApiError | null
  /** Card that the reading is about: on a laptop with two, the one that is working. */
  gpu: string | null
  /** Busiest thread of the program, in % of one core. */
  thread: number | null
  monitorHz: number | null
  verdict: Verdict
  text: string
  tips: string[]
}

export interface BottleneckSession {
  running: boolean
  seconds: number
  phase: '' | 'waiting' | 'measuring'
  process: string | null
  elapsed: number
  fpsError: ApiError | null
  /** Identifier of the finished report. */
  done: number | null
  error: string | null
}

export interface AvgMax {
  avg: number
  max: number
}

export interface Smoothness {
  avg: number
  low1: number
  low01: number
}

export interface BottleneckReport {
  id: number
  process: string
  seconds: number
  /** Seconds of loading screens and menus, left out of the rest. */
  skipped: number
  verdict: Verdict
  mixed: boolean
  title: string
  text: string
  tips: string[]
  shares: [Verdict, number][]
  fps: Smoothness | null
  cpu: AvgMax | null
  core: AvgMax | null
  thread: AvgMax | null
  gpu: AvgMax | null
  vram: AvgMax | null
  ram: AvgMax | null
  cpuTemp: AvgMax | null
  gpuTemp: AvgMax | null
}

export type StoreId = 'steam' | 'epic' | 'gog' | 'ea' | 'ubisoft' | 'rockstar' | 'battlenet' | 'riot' | 'roblox' | 'xbox'

export interface Game {
  id: string
  name: string
  store: StoreId
  path: string
  /** Size reported by the store. */
  declared: number | null
  lastPlayed: number | null
  /** Store address that starts the game. Without it, alkaline opens the executable in the folder. */
  launch: string | null
}

export interface GameSizes {
  running: boolean
  /** `workshop` is the part of the total that is in the Steam Workshop. */
  sizes: Record<string, { bytes: number; files: number; workshop: number }>
  current: string | null
}

export interface GameDetail {
  saves: { path: string; bytes: number; files: number; modified: number; source: string; certain: boolean }[]
  junk: { id: string; kind: 'logs' | 'crashes' | 'shaders' | 'webcache'; title: string; path: string; bytes: number; files: number }[]
  executables: string[]
  running: boolean
}

export interface Freed {
  bytes: number
  files: number
  /** Files in use or protected, left in place. */
  kept: number
  keptBytes: number
}

export type TweakId =
  | 'game_mode'
  | 'disable_game_dvr'
  | 'hags'
  | 'windowed_optimizations'
  | 'mpo'
  | 'games_priority'
  | 'foreground'
  | 'fullscreen_optimizations'
  | 'power_plan'
  | 'core_parking'
  | 'turbo'
  | 'power_throttling'
  | 'usb_suspend'
  | 'pcie_savings'
  | 'fast_startup'
  | 'hibernation'
  | 'ntfs_metadata'
  | 'memory_compression'
  | 'nagle'
  | 'network_throttling'
  | 'delivery_optimization'
  | 'disable_mouse_accel'
  | 'accessibility_shortcuts'
  | 'audio_ducking'
  | 'background_apps'
  | 'suggestions'
  | 'telemetry'
  | 'web_search'

export type TweakGroup = 'graphics' | 'processor' | 'memory' | 'network' | 'input' | 'privacy'
export type TweakChoice = 'off' | 'on' | 'default' | 'stable' | 'short' | 'even' | 'balanced' | 'high' | 'ultimate' | 'efficient'
/** When Windows starts using a new choice. */
export type TweakStarts = 'now' | 'sign_in' | 'restart'

export interface TweakItem {
  id: TweakId
  value: TweakChoice
}

export interface TweakRow {
  id: TweakId
  group: TweakGroup
  level: 'safe' | 'advanced'
  title: string
  detail: string
  /** When it helps and what it costs. */
  more: string
  /** Names of what it changes in Windows. */
  writes: string[]
  /** The first one is how Windows comes. */
  choices: { id: TweakChoice; name: string }[]
  /** `null`: something else is in use, or this PC doesn't have the setting. `note` says which. */
  value: TweakChoice | null
  note: string | null
  /** There is nothing to choose on this PC, and `note` says why. */
  fixed: boolean
  needsAdmin: boolean
  starts: TweakStarts
  /** Already chosen, waiting for Windows to restart. */
  pending: boolean
  /** When alkaline changed it, if it can still be undone. */
  changed: number | null
}

export type TweakProfileId = 'competitive' | 'daily' | 'cool' | 'private'

export interface TweakProfile {
  id: TweakProfileId
  items: TweakItem[]
  /** How many still aren't like this, among the ones that this PC has. */
  left: number
}

export interface OptimizerStatus {
  tweaks: TweakRow[]
  profiles: TweakProfile[]
  /** How many changes "Restore all" would undo. */
  changes: number
}

/** What choosing `value` would change. */
export interface TweakPlanned extends TweakItem {
  title: string
  /** Name of the choice. */
  name: string
  /** Empty when it's already like this, or when `reason` says why it can't be. */
  lines: ChangeLine[]
  reason: string | null
  needsAdmin: boolean
  starts: TweakStarts
}

export interface MemoryLists {
  /** Given right away to whoever asks for memory. */
  standby: number
  free: number
}

export interface TrimDrive {
  letter: string
  label: string
  total: number
  model: string
  bus: string
  media: 'ssd' | 'hdd' | 'unknown'
  /** Why it stays out. */
  reason: string | null
  /** When it was optimized for the last time, by Windows or from here. */
  last: number | null
}

export interface TrimJob {
  running: boolean
  crashed?: boolean
  runs: { letter: string; step: 'waiting' | 'running' | 'done' | 'failed'; started: number | null; ended: number | null; error: string | null }[]
}

/** A change that can still be undone: `app.revert` takes its number. */
export interface Undoable {
  id: number
  ts: number
}

export type DnsChoice = 'automatic' | 'cloudflare' | 'google' | 'quad9' | 'other'

export interface DnsStatus {
  /** Name of the connection that reaches the internet. */
  connection: string | null
  choice: DnsChoice
  /** Servers in use now, in order. */
  servers: string[]
  options: { id: DnsChoice; name: string; about: string; servers: string[] }[]
  /** Why it can't be changed here. */
  reason: string | null
  changed: Undoable | null
}

export interface DnsTiming {
  /** `null` is the server that is in use now. */
  id: DnsChoice | null
  server: string
  /** Median of the answers. `null` when it didn't answer. */
  ms: number | null
  lost: number
  asked: number
}

export interface NetworkCard {
  id: string
  name: string
  model: string
  wifi: boolean
  connected: boolean
  savings: {
    id: string
    name: string
    about: string
    on: boolean
    /** Only counts while the PC sleeps. */
    asleep: boolean
  }[]
}

/** Resolution of the Windows timer, in ms. */
export interface SystemTimer {
  now: number
  coarsest: number
  finest: number
  /** Some program is holding a finer timer. */
  held: boolean
}

export type ServiceStart = 'automatic' | 'delayed' | 'manual' | 'disabled'

export interface OptionalService {
  name: string
  /** In the language of Windows. */
  label: string
  about: string
  start: ServiceStart
  running: boolean
  changed: Undoable | null
  /** Why it shouldn't be disabled on this PC. */
  keep: string | null
}

export interface BackgroundApps {
  /** `loses` says what stops working while the program is closed. */
  apps: (RunningApp & { loses: string | null })[]
  /** Closed by alkaline and not reopened yet, with the memory they were using. */
  closed: RunningApp[]
  ram: { used: number; total: number }
}

export interface RestorePoints {
  /** System Protection turned on; `null` when Windows doesn't say. */
  enabled: boolean | null
  points: RestorePoint[]
}

export interface RestorePoint {
  id: number
  name: string
  ts: number | null
}

export interface StartupItem {
  id: string
  name: string
  publisher: string | null
  command: string
  path: string | null
  /** The program no longer exists. */
  missing: boolean
  source: 'run' | 'folder' | 'task' | 'app'
  /** Applies to every user of the PC. */
  machine: boolean
  enabled: boolean
  needsAdmin: boolean
  changed: boolean
  impact: { cpuMs: number; diskBytes: number; level: 'low' | 'medium' | 'high' } | null
}

export interface StartupList {
  items: StartupItem[]
  /** `current`: measured in this boot of the PC, not in an earlier one. */
  boot: { ts: number; totalMs: number; afterDesktopMs: number; current: boolean } | null
  impactNeedsAdmin: boolean
}

export type DeviceKind = 'serial' | 'storage' | 'audio' | 'camera' | 'input' | 'phone' | 'network' | 'printer' | 'other'

export interface UsbGroup {
  id: string
  name: string
  /** What tells it from another one with the same name: its USB port or code, serial number or Bluetooth address. */
  apart: string | null
  kind: DeviceKind
  manufacturer: string | null
  present: boolean
  /** Paired over Bluetooth: removing it may require pairing again. */
  bluetooth: boolean
  lastSeen: number | null
  ports: number[]
  parts: { instanceId: string; name: string; class: string; present: boolean }[]
}

export interface UsbList {
  groups: UsbGroup[]
  /** `used` (device connected), `absent` (disconnected) or `stuck` (nobody uses it). */
  ports: { number: number; state: 'used' | 'absent' | 'stuck'; device: string | null }[]
  /** Removals that can still be undone. */
  undo: number
}

export interface UsbJob {
  running: boolean
  done: number
  total: number
  current: string | null
  failed: string[]
}

export interface CleanItem {
  id: string
  group: 'shaders' | 'temp' | 'update' | 'optional'
  title: string
  detail: string
  /** Empty for the Recycle Bin. */
  paths: string[]
  bytes: number
  files: number
  /** Too recent to delete; they stay in place. */
  recent: number
  needsAdmin: boolean
  /** It doesn't come back by itself: it only goes when the person chooses it. */
  optional: boolean
}

export interface CleanerStatus {
  running: boolean
  phase: '' | 'scan' | 'clean'
  current: string | null
  items: CleanItem[]
  scanned: boolean
  result: { freed: Freed; items: ({ title: string } & Freed)[]; freeBefore: number; freeAfter: number } | null
}

export type ComponentId = 'pawnio' | 'webview2' | 'llama' | 'openrgb' | 'vcredist' | 'sensors' | 'vulkan'

/** What does the math in the AI engine. Each one is a build of its own. */
export type AiBackend = 'cuda13' | 'cuda12' | 'vulkan' | 'cpu'

/** A build of the AI engine downloaded by alkaline. */
export interface AiBuild {
  tag: string
  backend: AiBackend
  /** Size on the drive. */
  bytes: number
}

export interface Component {
  id: ComponentId
  /** Name of the product, the same in every language. */
  name: string
  /** `restart`: installed, and Windows only uses it after a restart. `blocked`: it can't be installed from the app. */
  state: 'installed' | 'missing' | 'outdated' | 'restart' | 'blocked'
  version: string | null
  /** Newer version, when there is one worth installing. */
  latest: string | null
  /** Missing, or too old for what needs it. */
  pending: boolean
  /** Approximate size of the download. */
  bytes: number
  admin: boolean
  note: string | null
  page: string
  /** What the button installs, for the AI engine. */
  backend?: AiBackend
  builds?: AiBuild[]
}

export interface ComponentTask {
  id: ComponentId
  step: 'queued' | 'downloading' | 'verifying' | 'approval' | 'installing' | 'done' | 'failed' | 'canceled'
  done: number
  total: number | null
  error: string | null
  /** Windows needs a restart to finish. */
  restart: boolean
  log: string[]
}

export interface ComponentsStatus {
  running: boolean
  crashed?: boolean
  tasks: ComponentTask[]
  items: Component[]
  /** Last question to the official pages, made only by a click. */
  online: { checkedMs: number | null; error: string | null }
}

export interface DiskMapStatus {
  running: boolean
  root: string
  files: number
  bytes: number
  /** Used space of the drive. `null` when measuring a folder. */
  used: number | null
  seconds: number
  done: boolean
  /** Folders that Windows didn't allow reading. */
  denied: number
  error: string | null
}

export interface DiskBlock {
  /** Folder that can be opened. `null` in "Files here" and "Other folders". */
  id: number | null
  kind: 'dir' | 'files' | 'rest'
  name: string
  size: number
  files: number
  inner: DiskInner[]
}

export interface DiskInner {
  id: number | null
  name: string
  size: number
  /** Only in blocks large enough for one more level. */
  inner?: DiskInner[]
}

export interface DiskView {
  id: number
  path: string
  size: number
  files: number
  crumbs: { id: number; name: string }[]
  blocks: DiskBlock[]
  big: { path: string; size: number; modified: number }[]
}

export interface GameProfile {
  id: number
  name: string
  exe: string
  enabled: boolean
  /** GUID of the power plan; `null` = leave as it is. */
  power: string | null
  close: string[]
  reopen: boolean
  overlay: boolean
  /** Level of the GPU power (or clock) limit; `null` = leave as it is. */
  gpu: GpuPreset | null
  /** Curve applied to every fan; `null` = leave as it is. */
  fanCurve: number | null
  /** Lighting preset; `null` = leave as it is. */
  rgb: number | null
}

export interface ProfilesStatus {
  profiles: GameProfile[]
  active: { profile: number; name: string; exe: string; since: number; fans: boolean; closed: string[]; reopen: boolean; overlay: boolean } | null
  log: { ts: number; profile: string; text: string }[]
  plans: { guid: string; name: string; active: boolean }[]
  curves: { id: number; name: string }[]
  /** Lighting presets saved in the RGB screen. */
  lights: { id: number; name: string }[]
}

export interface RunningApp {
  exe: string
  title: string
  path: string
  memory: number
  processes: number
  window: boolean
}

/* ───────────── GPU limit, Eco Mode and fans ───────────── */

export type GpuPreset = 'silent' | 'balanced' | 'standard' | 'max'

/** `watts` (maximum power draw), `percent` (offset from the default, AMD) or `mhz` (maximum clock). */
export type GpuLimitUnit = 'watts' | 'percent' | 'mhz'

export interface GpuTuning {
  key: string
  name: string
  vendor: GpuVendor
  limit: { unit: GpuLimitUnit; min: number; max: number; default: number; current: number; step: number } | null
  enforcedW: number | null
  note: string | null
  levels: { id: GpuPreset; value: number }[]
  changed: boolean
  /** Apply again after the PC restarts. */
  keep: boolean
  /** Who controls the limit now, when it isn't the tuning screen. */
  heldBy: 'eco' | 'profiles' | null
}

export type EcoLevel = 'light' | 'quiet' | 'minimum'

export interface EcoStatus {
  on: boolean
  level: EcoLevel
  since: number | null
  levels: { level: EcoLevel; cpuPercent: number; gpuPercent: number }[]
  /** Maximum processor state in effect: [plugged in, battery], in %. */
  cpu: [number, number] | null
  /** The power plan changed after the mode was turned on. */
  otherPlan: boolean
  gpus: { name: string; value: string }[]
  gpuNeedsAdmin: boolean
  /** Why a card was left out. The CPU limit applies anyway. */
  gpuError: string | null
}

export interface FanCurve {
  /** `0` = new; the backend picks the code. */
  id: number
  name: string
  /** `cpu`, `gpu` or the code of a sensor. More than one = mixed curve. */
  sources: string[]
  mix: 'max' | 'average'
  /** [temperature °C, speed %] */
  points: [number, number][]
  hysteresis: number
}

export interface Fan {
  id: string
  name: string
  hw: string
  /** `boost` adds to the firmware control (Alienware): 0% is automatic. */
  control: 'duty' | 'boost'
  min: number
  rpm: number | null
  percent: number | null
  curve: number | null
  target: number | null
  error: string | null
}

export interface FansStatus {
  on: boolean
  running: boolean
  curves: FanCurve[]
  fans: Fan[]
  sources: { id: string; name: string; hw: string; temp: SensorValue }[]
  live: Record<string, { temp: number | null; held: number | null; percent: number | null; critical: boolean; note: string | null }>
  /** One curve for all the fans, in place of the choices of the screen. */
  asked: { by: 'game' | 'ai'; curve: number } | null
  reason: string | null
  critical: { cpu: number; gpu: number }
}

/* ───────────── Drivers ───────────── */

export interface OfficialLink {
  label: string
  url: string
}

export interface LatestDriver {
  version: string
  /** YYYY-MM-DD */
  date: string | null
  url: string
  size: string | null
}

interface Checked {
  /** From the last online check. */
  latest: LatestDriver | null
  newer: boolean | null
  /** Why there is no version to compare with. */
  note: string | null
}

export interface GpuDriver extends Checked {
  id: string
  name: string
  vendor: GpuVendor
  version: string | null
  dateMs: number | null
  /** Windows is using the basic display driver. */
  basic: boolean
  link: OfficialLink
}

export interface BoardDriver extends Checked {
  maker: string | null
  model: string | null
  notebook: boolean
  version: string | null
  date: string | null
  serviceTag: string | null
  links: OfficialLink[]
}

export interface DeviceProblem {
  id: string
  name: string
  maker: string | null
  kind: string
  code: number
  what: string
  fix: string
  /** Created by a program, not a part of the PC. */
  software: boolean
  disabled: boolean
  hardwareId: string
  link: OfficialLink | null
}

export interface DriverPackage {
  name: string
  kind: string
  provider: string
  version: string | null
  dateMs: number | null
  devices: number
  link: OfficialLink | null
}

export interface DriverOffer {
  name: string
  provider: string | null
  kind: string
  version: string | null
  dateMs: number | null
  bytes: number | null
}

export interface DriversInfo {
  gpus: GpuDriver[]
  board: BoardDriver
  problems: DeviceProblem[]
  packages: DriverPackage[]
  offers: DriverOffer[] | null
  offersError: string | null
  checkedAt: number | null
}

export interface DriversCheck {
  running: boolean
  step: string | null
  percent: number
}

/* ───────────── BIOS and assistant ───────────── */

export interface BiosInfo {
  system: string | null
  board: string | null
  version: string | null
  date: string | null
  notebook: boolean
  cpu: string
  maker: 'intel' | 'amd' | 'other'
  family: number
  model: number
  microcode: string | null
  key: { key: string; how: string | null } | null
  ram: { current: number; rated: number; kind: string | null } | null
  rebar: { gpu: string; on: boolean | null }[]
  virtualization: boolean
  uefi: boolean | null
  secureBoot: boolean | null
}

export interface AssistantStep {
  id: string
  group: 'screen' | 'performance' | 'bios' | 'drivers' | 'devices' | 'thermal'
  title: string
  why: string
  state: 'done' | 'todo' | 'unknown'
  found: string
  action: FindingAction | null
  /** Only the person can tell whether it is right. */
  manual: boolean
  ts: number | null
}

export interface AssistantStatus {
  steps: AssistantStep[]
  notebook: boolean
  changes: number
}

export interface Autostart {
  mode: 'off' | 'normal' | 'full'
  /** Windows opens another executable: a copy that is still there, or the old place of a portable one that changed folders. */
  other: { path: string; exists: boolean } | null
}

/* ───────────── Command table ───────────── */

export type RgbEffect = 'fixed' | 'breathing' | 'rainbow' | 'cpu_temp' | 'gpu_temp' | 'cpu_load' | 'audio' | 'off'
export type RgbSource = 'openrgb' | 'icue' | 'chroma'
export interface RgbLook {
  effect: RgbEffect
  /** "#RRGGBB" */
  color: string
  /** 0 to 100. */
  brightness: number
  /** 1 to 100. */
  speed: number
}
export interface RgbZone {
  name: string
  leds: number
  /** Equal = fixed size. */
  min: number
  max: number
}
export interface RgbComponent {
  key: string
  source: RgbSource
  name: string
  vendor: string
  kind: string
  zones: RgbZone[]
  /** `slow`: every change is written to the memory of the component. */
  ability: 'per_led' | 'single' | 'slow' | 'none'
  /** Effects that the component itself can do. */
  native: RgbEffect[]
  /** Technical data: name and value. */
  info: [string, string][]
  /** `null` = alkaline leaves it alone. */
  choice: { look: RgbLook; zones: Record<string, RgbLook> } | null
  /** Average color last sent. */
  now: string | null
  error: string | null
}
export interface RgbSourceInfo {
  id: RgbSource
  program: 'open' | 'installed' | 'missing'
  /** The program's server is answering. */
  serving: boolean
  state: 'absent' | 'connected' | 'failed'
  version: string | null
  error: string | null
}
export interface RemoteStatus {
  phone: {
    on: boolean
    port: number
    restoreOnStart: boolean
    /** The best address first. Empty with the dashboard off or without a network. */
    addresses: { name: string; kind: string; url: string; qr: { size: number; path: string } | null }[]
    clients: { id: number; ip: string; device: string; since: number }[]
    /** `null` = Windows didn't say. */
    firewall: 'open' | 'blocked' | 'ask' | null
  }
  display: {
    port: string
    baud: number
    restoreOnStart: boolean
    ports: { name: string; label: string | null }[]
    bauds: number[]
    /** `null` = off. */
    live: { connected: boolean; error: string | null; last: string | null; sent: number } | null
  }
}

export interface WidgetStatus {
  on: boolean
  size: 'small' | 'medium' | 'large'
  opacity: number
  alwaysOnTop: boolean
  restoreOnStart: boolean
}

export interface RgbStatus {
  on: boolean
  restoreOnStart: boolean
  hardware: boolean
  port: number
  sources: RgbSourceInfo[]
  /** Other open programs that control the same lights. */
  rivals: { name: string; controls: string; exe: string | null }[]
  components: RgbComponent[]
  presets: { id: number; name: string; components: number; current: boolean }[]
  readings: { cpuTemp: boolean; gpuTemp: boolean }
  /** A game profile chose these lights. */
  held: boolean
  /** Frames sent per second. */
  fps: number
}
export interface RgbLine {
  seq: number
  ts: number
  source: RgbSource
  text: string
}

export interface Commands {
  'app.info': { args: void; res: AppInfo }
  /** With `base`, the reading that the window already has, only what changed since then comes back. */
  'app.live': { args: { since: number; follow?: boolean }; res: { snapshot: Snapshot; points: Point[] } }
  'app.unfollow': { args: void; res: null }
  'app.setConfig': { args: ConfigPatch; res: Config }
  /** `setup` = step of the Setup Wizard to go on from. */
  'app.elevate': { args: { tab: string; setup?: number }; res: null }
  'app.window': { args: { action: 'minimize' | 'toggleMaximize' | 'close' | 'tray' | 'quit' | 'state' }; res: boolean }
  'app.lab': { args: LabBoot; res: null }
  'app.labClose': { args: void; res: null }
  'app.open': { args: { target: string }; res: null }
  'app.reveal': { args: { target: string }; res: null }
  'app.changes': { args: void; res: ChangeEntry[] }
  'app.revert': { args: { id: number }; res: null }
  'app.revertAll': { args: void; res: { count: number; errors: string[] } }
  'app.pickFolder': { args: void; res: string | null }
  'app.restorePoints': { args: void; res: RestorePoints }
  'app.createRestorePoint': { args: { name: string }; res: RestorePoint }
  'app.autostart': { args: void; res: Autostart }
  'app.setAutostart': { args: { mode: Autostart['mode'] }; res: Autostart }

  'overview.audit': { args: { force?: boolean } | void; res: Audit }
  'overview.fix': { args: { target: string }; res: { changed: number; needsReboot: boolean } }
  'assistant.status': { args: { force?: boolean } | void; res: AssistantStatus }
  'assistant.apply': { args: { targets: string[] }; res: { changed: number; needsReboot: boolean; failed: { target: string; message: string }[] } }
  'assistant.undo': { args: void; res: number }
  'assistant.mark': { args: { id: string; done: boolean }; res: null }
  'assistant.validate': { args: void; res: null }

  'blackbox.status': { args: void; res: BlackboxStatus }
  'blackbox.history': { args: void; res: BlackboxSeries }
  'blackbox.enable': { args: { on: boolean }; res: null }
  'blackbox.incidents': { args: void; res: { id: number; ts: number }[] }
  'blackbox.incident': { args: { id: number }; res: Incident }
  'blackbox.deleteIncident': { args: { id: number }; res: null }

  'system.info': { args: void; res: SystemInfo }
  'system.buses': { args: void; res: { pcie: PciDevice[]; usb: UsbDevice[] } }
  'sensors.list': { args: void; res: SensorRow[] }
  'sensors.reset': { args: void; res: null }
  'sensors.history': { args: { ids: string[] }; res: { times: number[]; values: (number | null)[][] } }
  'sensors.providers': { args: void; res: ProviderStatus[] }
  'gpu.list': { args: void; res: GpuSheet[] }
  /** Someone is looking at the live values of the cards: for some seconds, the slow ones are read each time too. */
  'gpu.look': { args: void; res: null }
  'disks.list': { args: { force?: boolean } | void; res: Disks }
  'energy.status': { args: void; res: Energy }

  'crashes.list': { args: void; res: CrashReport }
  'latency.status': { args: void; res: LatencyStatus }
  'latency.reset': { args: void; res: null }
  'throttling.status': { args: void; res: Throttling }
  'activity.status': { args: void; res: ActivityStatus }
  'activity.memory': { args: { top: number }; res: MemoryUse }

  'stress.start': { args: StressArgs; res: null }
  'stress.status': { args: void; res: StressStatus }
  'stress.stop': { args: void; res: null }
  'stress.beat': { args: { renderer: string; fps: number; frameMs: number; checks: number; artifacts: number; error: string | null }; res: StressHud | null }
  'stress.history': { args: void; res: StressEntry[] }
  'stress.clearHistory': { args: void; res: null }

  'ramtest.room': { args: void; res: { total: number; free: number; usable: number } }
  'ramtest.start': { args: { percent: number; passes: number }; res: null }
  'ramtest.status': { args: void; res: RamStatus }
  'ramtest.stop': { args: void; res: null }
  'bench.setup': { args: void; res: BenchSetup }
  'bench.start': { args: BenchJob; res: null }
  'bench.status': { args: void; res: BenchStatus }
  'bench.stop': { args: void; res: null }
  'bench.beat': { args: { renderer: string; fps: number; progress: number; frames: number[]; error: string | null }; res: boolean }
  'bench.results': { args: void; res: BenchEntry[] }
  'bench.deleteResult': { args: { ts: number }; res: null }
  'snapshots.list': { args: void; res: Snap[] }
  'snapshots.start': { args: SnapArgs; res: null }
  'snapshots.status': { args: void; res: SnapStatus }
  'snapshots.stop': { args: void; res: null }
  'snapshots.rename': { args: { id: string; name: string; note: string }; res: null }
  'snapshots.delete': { args: { id: string }; res: null }

  'estimate.options': { args: void; res: EstimateOptions }
  'estimate.table': { args: { cpu: string | null; gpu: string | null; resolution: Resolution; quality: Quality }; res: Estimate[] }
  'estimate.online': { args: { cpu: string; gpu: string; game: string; resolution: Resolution; quality: Quality }; res: { avg: number; low1: number | null } }
  'library.list': { args: void; res: Game[] }
  'library.measure': { args: { force?: boolean } | void; res: GameSizes }
  'library.status': { args: void; res: GameSizes }
  'library.stop': { args: void; res: GameSizes }
  'library.detail': { args: { id: string }; res: GameDetail }
  'library.clean': { args: { id: string; items: string[] }; res: Freed }
  'library.launch': { args: { id: string }; res: null }
  'profiles.status': { args: void; res: ProfilesStatus }
  'profiles.save': { args: GameProfile; res: ProfilesStatus }
  'profiles.delete': { args: { id: number }; res: ProfilesStatus }
  'profiles.apps': { args: void; res: RunningApp[] }
  'profiles.pickExe': { args: void; res: string | null }
  'bottleneck.now': { args: void; res: BottleneckNow }
  'bottleneck.start': { args: { seconds: number }; res: BottleneckSession }
  'bottleneck.status': { args: void; res: BottleneckSession }
  'bottleneck.stop': { args: void; res: BottleneckSession }
  'bottleneck.history': { args: void; res: BottleneckReport[] }
  'bottleneck.delete': { args: { id: number }; res: BottleneckReport[] }
  'overlay.status': { args: void; res: OverlayStatus }
  'overlay.set': { args: { on: boolean }; res: OverlayStatus }
  'overlay.hotkey': { args: { on: boolean }; res: OverlayStatus }

  'network.info': { args: void; res: { adapter: NetAdapter | null } }
  'network.lagStart': { args: void; res: null }
  'network.lagStatus': { args: void; res: LagStatus }
  'network.lagStop': { args: void; res: null }
  'network.bloatStart': { args: void; res: null }
  'network.bloatStatus': { args: void; res: BloatStatus }
  'network.bloatStop': { args: void; res: null }
  'network.ping': { args: void; res: PingLine[] }
  'network.scanStart': { args: void; res: null }
  'network.scanStatus': { args: void; res: ScanStatus }
  'network.scanStop': { args: void; res: null }
  'peripherals.monitors': { args: void; res: Monitor[] }
  'peripherals.mouse': { args: void; res: MouseStatus }
  'peripherals.mouseReset': { args: void; res: null }
  'peripherals.keys': { args: { since?: number; wait?: boolean } | void; res: KeysStatus }
  'peripherals.keysReset': { args: void; res: null }

  'tuning.status': { args: void; res: GpuTuning[] }
  'tuning.set': { args: { gpu: string; value: number | null; unit: GpuLimitUnit; keep: boolean }; res: GpuTuning[] }
  'remote.status': { args: void; res: RemoteStatus }
  'remote.enable': { args: { on: boolean }; res: RemoteStatus }
  'remote.config': { args: { port?: number; restoreOnStart?: boolean }; res: RemoteStatus }
  'remote.renew': { args: void; res: RemoteStatus }
  'remote.allow': { args: void; res: RemoteStatus }
  'remote.display': { args: { on?: boolean; port?: string; baud?: number; restoreOnStart?: boolean }; res: RemoteStatus }
  'widget.status': { args: void; res: WidgetStatus }
  'widget.enable': { args: { on: boolean }; res: WidgetStatus }
  'widget.config': { args: { size?: WidgetStatus['size']; opacity?: number; alwaysOnTop?: boolean; restoreOnStart?: boolean; recenter?: boolean }; res: WidgetStatus }
  'rgb.status': { args: void; res: RgbStatus }
  'rgb.enable': { args: { on: boolean }; res: RgbStatus }
  'rgb.set': { args: { key?: string; zone?: number; look?: RgbLook }; res: RgbStatus }
  'rgb.config': { args: { port?: number; restoreOnStart?: boolean; hardware?: boolean }; res: RgbStatus }
  'rgb.open': { args: { source: RgbSource }; res: null }
  'rgb.choose': { args: void; res: RgbStatus | null }
  'rgb.refresh': { args: void; res: RgbStatus }
  'rgb.resize': { args: { key: string; zone: number; leds: number }; res: RgbStatus }
  'rgb.savePreset': { args: { name: string }; res: RgbStatus }
  'rgb.applyPreset': { args: { id: number }; res: RgbStatus }
  'rgb.deletePreset': { args: { id: number }; res: RgbStatus }
  'rgb.console': { args: void; res: RgbLine[] }
  'rgb.clearConsole': { args: void; res: null }
  'drivers.info': { args: void; res: DriversInfo }
  'drivers.check': { args: void; res: DriversCheck }
  'drivers.status': { args: void; res: DriversCheck }
  'drivers.stop': { args: void; res: null }
  'eco.status': { args: void; res: EcoStatus }
  'eco.set': { args: { on: boolean; level?: EcoLevel }; res: EcoStatus }
  'fans.status': { args: void; res: FansStatus }
  'fans.save': { args: { curves: FanCurve[]; assign: Record<string, number> }; res: FansStatus }
  'fans.power': { args: { on: boolean }; res: FansStatus }
  'fans.identify': { args: { id: string }; res: null }
  'bios.info': { args: void; res: BiosInfo }
  'bios.restart': { args: void; res: null }
  'optimizer.status': { args: void; res: OptimizerStatus }
  'optimizer.preview': { args: { items: TweakItem[] }; res: TweakPlanned[] }
  'optimizer.set': { args: { items: TweakItem[] }; res: { changed: number; needsReboot: boolean; failed: { title: string; message: string }[] } }
  'optimizer.undo': { args: { tweak: TweakId }; res: number }
  'optimizer.undoAll': { args: void; res: { count: number; errors: string[] } }
  'optimizer.memory': { args: void; res: { now: MemoryLists | null; total: number } }
  'optimizer.emptyStandby': { args: void; res: { before: MemoryLists | null; after: MemoryLists | null } }
  'optimizer.drives': { args: void; res: { drives: TrimDrive[]; weekly: boolean | null; automatic: boolean } }
  'optimizer.trim': { args: { letters: string[] }; res: null }
  'optimizer.trimJob': { args: void; res: TrimJob }
  'optimizer.dns': { args: void; res: DnsStatus }
  'optimizer.setDns': { args: { choice: DnsChoice }; res: null }
  'optimizer.testDns': { args: void; res: DnsTiming[] }
  'optimizer.flushDns': { args: void; res: null }
  'optimizer.cards': { args: void; res: NetworkCard[] }
  'optimizer.setCard': { args: { card: string; options: string[]; saving: boolean }; res: null }
  'optimizer.timer': { args: void; res: SystemTimer | null }
  'optimizer.services': { args: void; res: { services: OptionalService[]; choices: { id: ServiceStart; name: string }[] } }
  'optimizer.setService': { args: { name: string; start: ServiceStart }; res: null }
  'optimizer.apps': { args: void; res: BackgroundApps }
  'optimizer.close': { args: { apps: string[] }; res: { closed: string[]; kept: string[]; freed: number } }
  'optimizer.reopen': { args: { apps: string[] }; res: string[] }
  'startup.list': { args: void; res: StartupList }
  'startup.set': { args: { id: string; on: boolean }; res: StartupList }
  'usbcom.list': { args: void; res: UsbList }
  'usbcom.status': { args: void; res: UsbJob }
  'usbcom.remove': { args: { ids: string[] }; res: UsbJob }
  'usbcom.free': { args: { ports: number[] }; res: UsbList }
  'usbcom.undo': { args: void; res: UsbJob }
  'components.status': { args: void; res: ComponentsStatus }
  'components.check': { args: void; res: ComponentsStatus }
  'components.install': { args: { ids: ComponentId[]; backend?: AiBackend }; res: null }
  'components.stop': { args: void; res: null }
  'components.remove': { args: { tag: string; backend: AiBackend }; res: ComponentsStatus }
  'cleaner.status': { args: void; res: CleanerStatus }
  'cleaner.start': { args: void; res: CleanerStatus }
  'cleaner.stop': { args: void; res: null }
  'cleaner.clean': { args: { ids: string[] }; res: CleanerStatus }
  'diskmap.volumes': { args: void; res: Volume[] }
  'diskmap.status': { args: void; res: DiskMapStatus }
  'diskmap.start': { args: { root: string }; res: DiskMapStatus }
  'diskmap.stop': { args: void; res: null }
  'diskmap.view': { args: { dir: number } | void; res: DiskView }
  'ai.settings': { args: void; res: Ai.AiSettings }
  'ai.save': {
    args: Partial<Pick<Ai.AiSettings, 'folders' | 'server' | 'guard' | 'sampling' | 'ports'>> & { prices?: Ai.AiPrices }
    res: Ai.AiSettings
  }
  'ai.resetTotals': { args: void; res: Ai.AiSettings }
  'ai.hardware': { args: void; res: Ai.AiHardware }
  'ai.matrix': { args: void; res: Ai.AiRow[] }
  'ai.calc': {
    args: { pick: Ai.AiPick; quant: string | null; context: number; batch: number; cache: Ai.AiCache; flash: boolean }
    res: Ai.AiAnswer
  }
  'ai.upgrade': { args: { gpu?: [string, number] | null; ram?: number | null }; res: Ai.AiUpgrade }
  'ai.measureDrive': { args: { path?: string | null } | void; res: Ai.AiDrive }
  'ai.accelerators': { args: void; res: Ai.AiAccelerators }
  'ai.programs': { args: void; res: Ai.AiProgram[] }
  'ai.runtimes': { args: void; res: Ai.AiRuntimes }
  /** `null` = automatic. */
  'ai.setRuntime': { args: { id: Ai.RuntimeId | null }; res: Ai.AiRuntimes }
  /** An empty `address` or `key` goes back to none. What isn't sent stays as it was. */
  'ai.saveRuntime': { args: { id: Ai.RuntimeId; address?: string; key?: string; model?: string }; res: Ai.AiRuntimes }
  'ai.testRuntime': { args: { id: Ai.RuntimeId; address?: string; key?: string }; res: Ai.AiRuntimeTest }
  'ai.startRuntime': { args: { id: Ai.RuntimeId }; res: Ai.AiRuntimes }
  /** Takes one model, or all of them, out of the memory of the program. */
  'ai.unload': { args: { id: Ai.RuntimeId; model?: string }; res: Ai.AiRuntimes }
  'ai.server': { args: void; res: Ai.AiServer }
  'ai.serverLog': { args: { after: number }; res: { next: number; lines: string[] } }
  /** `message` = the chat needs the model: it closes by itself some time after the last request. */
  'ai.serverStart': { args: void | { message: boolean }; res: Ai.AiServer }
  /** It no longer closes by itself. */
  'ai.serverKeep': { args: void; res: Ai.AiServer }
  'ai.serverStop': { args: void; res: Ai.AiServer }
  'ai.env': { args: void; res: Ai.AiEnv }
  'ai.setEnv': { args: { name: string; value: string | null }; res: Ai.AiEnv }
  'ai.vram': { args: void; res: Ai.AiVram }
  'ai.closeVram': { args: { names: string[] }; res: { closed: string[]; kept: string[] } }
  'ai.scan': { args: void; res: Ai.AiScan }
  'ai.scanStart': { args: void; res: Ai.AiScan }
  'ai.scanStop': { args: void; res: Ai.AiScan }
  'ai.inspect': { args: { path: string }; res: Ai.AiInspection }
  'ai.chooseFile': { args: void; res: string | null }
  'ai.file': { args: void; res: Ai.AiFileTask }
  /** `also` = other models for the same check. */
  'ai.fileStart': { args: { action: 'check'; path: string; also?: string[] } | { action: 'move'; path: string; to: string }; res: Ai.AiFileTask }
  'ai.fileStop': { args: void; res: Ai.AiFileTask }
  /** `names` = models of Ollama that the person agreed to delete. */
  'ai.deleteFiles': { args: { paths: string[]; forever: boolean; names?: string[] }; res: Ai.AiDeleted }
  'ai.official': { args: { path: string; repo: string }; res: { file: string; sha256: string; bytes: number }[] }
  'ai.catalog': { args: void; res: Ai.AiCard[] }
  'ai.bench': { args: void; res: Ai.AiBench }
  'ai.benchStart': {
    args: {
      kind: Ai.AiRun['kind']
      /** Another program than llama.cpp, and which of its models. */
      runtime?: Ai.RuntimeId
      model?: string | null
      options?: Ai.AiOptions
      full?: boolean
      backends?: AiBackend[]
      largest?: number
      minutes?: number
    }
    res: Ai.AiBench
  }
  'ai.benchStop': { args: void; res: Ai.AiBench }
  'ai.runs': { args: void; res: Ai.AiRun[] }
  'ai.deleteRun': { args: { id: string }; res: Ai.AiRun[] }
  'ai.ask': { args: { to: Ai.AiTarget; messages: Ai.AiMessage[]; sampling?: Ai.AiSampling }; res: Ai.AiReply }
  'ai.answer': { args: { text: number; thinking: number }; res: Ai.AiReply }
  'ai.stopAnswer': { args: { text: number; thinking: number }; res: Ai.AiReply }
  'ai.arena': { args: void; res: Ai.AiArena }
  'ai.arenaStart': {
    args: { prompt: string; sampling?: Ai.AiSampling; sides: ({ file: string } | Ai.AiTarget)[] }
    res: Ai.AiArena
  }
  'ai.arenaStop': { args: void; res: Ai.AiArena }
  'ai.diagnosis': {
    args: { health: boolean; crashes: boolean; temps: boolean; bottleneck: boolean } | void
    res: { system: string; text: string }
  }
  'ai.commands': {
    args: { options?: Ai.AiOptions } | void
    res: { launch: Ai.AiLaunch; server: string; cli: string; modelfile: string; ollama: string }
  }
  'ai.tokens': {
    /** `to` = who counts. Without it, the server of alkaline. */
    args: { text: string; to?: Ai.AiTarget }
    /** `model` = who counted. `null` = estimated here. */
    res: { tokens: number; model: string | null; letters: number; words: number; context: number | null }
  }
  'ai.mode': { args: void; res: Ai.AiMode }
  'ai.setMode': {
    args: { mode: Ai.AiMode['mode']; close?: string[]; reopen?: boolean; power?: boolean; curve?: number | null; level?: EcoLevel }
    res: Ai.AiMode
  }
  'ai.ports': { args: void; res: Ai.AiPorts }
  'ai.endpoints': { args: void; res: Ai.AiEndpoint[] }
  'ai.freeMemory': { args: { port: number }; res: void }
  'ai.share': { args: void; res: Ai.AiShare }
  'ai.setShare': { args: { on?: boolean; port?: number; renew?: boolean }; res: Ai.AiShare }
  'ai.allowShare': { args: void; res: Ai.AiShare }
  'ai.savings': { args: void; res: Ai.AiSavings }
  'ai.pick': { args: { task: Ai.AiTask; priority: 'speed' | 'balance' | 'quality' }; res: Ai.AiPicked }
  'ai.trouble': { args: { problem: 'memory' | 'slow' | 'garbled' | 'stuck' }; res: Ai.AiStep[] }
  'ai.media': { args: { width: number; height: number; control: boolean; loras: number } | void; res: Ai.AiMedia }
  'export.report': { args: { anonymize: boolean }; res: Report }
  'export.save': { args: { ext: 'html' | 'json' | 'png' | 'csv' | 'txt' | 'md'; name: string; data: string }; res: { path: string | null } }
}

export type Command = keyof Commands
