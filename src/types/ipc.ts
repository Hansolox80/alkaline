/**
 * Contrato com o backend. Cada comando aqui existe em `src-tauri/src/routes.rs`;
 * `cargo test contract` falha se as duas listas divergirem.
 */

export type SensorValue =
  | { state: 'available'; value: number }
  | { state: 'requires_admin' }
  | { state: 'unsupported' }
  /** `value` traz o motivo, pronto para exibir. */
  | { state: 'unavailable'; value: string }

export interface ApiError {
  code: 'error' | 'requires_admin' | 'unsupported' | 'invalid' | 'no_sensor'
  message: string
}

/* ───────────── Aplicativo ───────────── */

/** Janela à parte com a GPU ligada. As cenas 3D são abertas pelo próprio teste. */
export interface LabBoot {
  view: 'monitor' | 'stress' | 'bench'
  /** `\\.\DISPLAY1`; `null` = monitor principal. */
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
  /** Colunas mostradas nas linhas de CPU e GPU. */
  fields: OverlayField[]
  hotkey: boolean
}

export interface Config {
  theme: 'dark' | 'light'
  sidebarCollapsed: boolean
  intervalMs: number
  closeToTray: boolean
  startMinimized: boolean
  blackboxEnabled: boolean
  kwhPrice: number
  psuEfficiency: number
  hoursPerDay: number
  /** `null` = automático conforme o tipo de PC. */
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
}

type DeepPartial<T> = { [K in keyof T]?: T[K] extends (infer U)[] ? U[] : T[K] extends object ? DeepPartial<T[K]> : T[K] }
export type ConfigPatch = DeepPartial<Config>

export interface AppInfo {
  version: string
  elevated: boolean
  /** O app roda com a conta de outra pessoa (`app`), não com a de quem usa o PC (`person`). */
  otherAccount: { app: string; person: string } | null
  dataDir: string
  startedMs: number
  webview: string | null
  config: Config
  activeChanges: number
  /** Registro de falhas internas, se houver alguma. */
  errorLog: string | null
  /** Cópia de um histórico de alterações que não pôde ser lido. */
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
  limits: Limit[]
  limitsKnown: boolean
  idle: boolean
}

export interface Power {
  measuredW: SensorValue
  source: 'battery' | 'components'
  wallW: SensorValue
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

export interface Snapshot {
  ts: number
  cpu: CpuLive
  gpus: GpuLive[]
  primaryGpu: number
  ram: { used: number; total: number; load: number }
  net: { down: SensorValue; up: SensorValue }
  disk: { down: SensorValue; up: SensorValue }
  diskActive: SensorValue
  power: Power
  batteryPercent: number | null
  onAc: boolean | null
  fps: Fps | null
}

export interface Point {
  ts: number
  cpuTemp: number | null
  gpuTemp: number | null
  gpuHotspot: number | null
  cpuLoad: number | null
  gpuLoad: number | null
  ramLoad: number
  wallW: number | null
}

export interface ChangeEntry {
  id: number
  ts: number
  module: string
  title: string
  target: string
  status: 'pending' | 'applied' | 'reverted'
  revertedTs: number | null
  needsReboot: boolean
}

/* ───────────── Visão geral ───────────── */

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
  findings: Finding[]
}

/* ───────────── Caixa-Preta ───────────── */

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
  source: string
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
  channel: string | null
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
    baseMhz: number | null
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
  narrow: boolean
  slow: boolean
}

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

/* ───────────── Rede ───────────── */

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
  /** Resposta típica, com os pacotes perdidos valendo como os mais lentos; `null` = a maioria se perdeu. */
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
  /** `down` e `up` são o aumento da resposta em ms; `null` = a maioria dos pacotes se perdeu. */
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

/* ───────────── Periféricos ───────────── */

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
  /** 0 = todos os processadores lógicos. */
  threads?: number
  /** 0 = até a pessoa parar. */
  seconds: number
  cpuLimit: number
  gpuLimit: number
  /** Aceita um teste curto sem leitura de temperatura. */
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

/* ───────────── Teste de RAM ───────────── */

export interface RamFault {
  ts: number
  test: string
  /** Posição dentro da área testada, em bytes. */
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

/** Opções que a janela da cena 3D recebe. */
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
  /** Quanto menor, melhor. */
  lower: boolean
}

export interface AiModel {
  size: string
  quant: string
  bytes: number
  /** Modelo, contexto e memória de trabalho. */
  need: number
  fit: 'gpu' | 'split' | 'ram' | 'no'
  /** Parte do modelo na VRAM, de 0 a 1. */
  onGpu: number
  tokens: [min: number, max: number] | null
}

export interface BenchEntry {
  ts: number
  id: BenchId
  config: string
  /** Só resultados com a mesma chave são comparáveis. */
  key: string
  score: number | null
  metrics: Metric[]
  cpu: string
  gpu: string | null
  /** Tamanho do bloco em KB e latência em ns. */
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
  /** Muda quando há imagem nova. */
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
  /** Placa dedicada usada no teste de IA. */
  gpu: string | null
}

/* ───────────── Snapshots ───────────── */

export type FactGroup = 'hardware' | 'versions' | 'settings' | 'idle' | 'load' | 'scores'

export interface Fact {
  /** Igual em todo snapshot que mede a mesma coisa do mesmo jeito. */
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
  /** Ressalvas das medições. */
  remarks: string[]
}

export interface SnapArgs {
  name: string
  note: string
  /** `0` = não medir em repouso. */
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

/** Uma seção que falhou traz `error` no lugar dos dados. */
export type Section<T> = T | { error: string }

export interface Report {
  app: string
  version: string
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
}

/* ───────────── Jogos ───────────── */

export type Resolution = '1080p' | '1440p' | '4k'
export type Quality = 'low' | 'medium' | 'high' | 'ultra'
export type Genre = 'competitive' | 'aaa' | 'open' | 'sim'

export interface EstimateOptions {
  /** `known` = modelo equivalente na base local; `null` quando não há. */
  cpu: { name: string; known: string | null }
  gpu: { name: string; known: string | null }
  cpus: string[]
  gpus: string[]
}

export interface Estimate {
  id: string
  name: string
  genre: Genre
  fps: number
  low: number
  high: number
  /** `game` = limite do próprio jogo. */
  limit: 'gpu' | 'cpu' | 'game'
  /** O preset pede mais memória de vídeo do que a placa tem. */
  vram: boolean
  lock: number | null
}

export interface OverlayStatus {
  on: boolean
  fpsError: ApiError | null
  hotkeyTaken: boolean
  fps: Fps | null
}

export type Verdict = 'cpu' | 'gpu' | 'vram' | 'none' | 'unknown'

export interface BottleneckNow {
  process: string | null
  fps: Fps | null
  fpsError: ApiError | null
  /** Thread mais ocupada do programa, em % de um núcleo. */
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
  /** Identificador do relatório pronto. */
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
  /** Tamanho informado pela loja. */
  declared: number | null
  lastPlayed: number | null
  /** Endereço da loja que inicia o jogo. Sem ele, o alkaline abre o executável da pasta. */
  launch: string | null
}

export interface GameSizes {
  running: boolean
  /** `workshop` é a parte do total que está na Oficina Steam. */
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
  /** Arquivos em uso ou protegidos, mantidos no lugar. */
  kept: number
  keptBytes: number
}

export type TweakId = 'high_performance' | 'game_mode' | 'disable_game_dvr' | 'hags' | 'windowed_optimizations' | 'disable_mouse_accel'

export interface TweakRow {
  id: TweakId
  title: string
  detail: string
  /** `null` quando não dá para saber; `reason` diz por quê. */
  on: boolean | null
  reason: string | null
  needsAdmin: boolean
  needsReboot: boolean
  /** Já escolhido, à espera de reiniciar o Windows. */
  pending: boolean
  /** Quando o alkaline alterou este ajuste, se ainda dá para desfazer. */
  changed: number | null
}

export interface BackgroundApps {
  /** `loses` diz o que para de funcionar enquanto o programa estiver fechado. */
  apps: (RunningApp & { loses: string | null })[]
  /** Fechados pelo alkaline e ainda não reabertos, com a memória que ocupavam. */
  closed: RunningApp[]
  ram: { used: number; total: number }
}

export interface RestorePoints {
  /** Proteção do Sistema ligada; `null` quando o Windows não informa. */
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
  /** O programa não existe mais. */
  missing: boolean
  source: 'run' | 'folder' | 'task' | 'app'
  /** Vale para todos os usuários do PC. */
  machine: boolean
  enabled: boolean
  needsAdmin: boolean
  changed: boolean
  impact: { cpuMs: number; diskBytes: number; level: 'low' | 'medium' | 'high' } | null
}

export interface StartupList {
  items: StartupItem[]
  /** `current`: medida da vez em que o PC ligou agora, e não de uma anterior. */
  boot: { ts: number; totalMs: number; afterDesktopMs: number; current: boolean } | null
  impactNeedsAdmin: boolean
}

export type DeviceKind = 'serial' | 'storage' | 'audio' | 'camera' | 'input' | 'phone' | 'network' | 'printer' | 'other'

export interface UsbGroup {
  id: string
  name: string
  kind: DeviceKind
  manufacturer: string | null
  present: boolean
  /** Pareado por Bluetooth: remover pode exigir parear de novo. */
  bluetooth: boolean
  lastSeen: number | null
  ports: number[]
  parts: { instanceId: string; name: string; class: string; present: boolean }[]
}

export interface UsbList {
  groups: UsbGroup[]
  /** `used` (aparelho conectado), `absent` (desconectado) ou `stuck` (ninguém usa). */
  ports: { number: number; state: 'used' | 'absent' | 'stuck'; device: string | null }[]
  /** Remoções que ainda podem ser desfeitas. */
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
  group: 'shaders' | 'temp' | 'update'
  title: string
  detail: string
  paths: string[]
  bytes: number
  files: number
  /** Recentes demais para apagar; ficam no lugar. */
  recent: number
  needsAdmin: boolean
}

export interface CleanerStatus {
  running: boolean
  phase: '' | 'scan' | 'clean'
  current: string | null
  items: CleanItem[]
  scanned: boolean
  result: { freed: Freed; items: ({ title: string } & Freed)[]; freeBefore: number; freeAfter: number } | null
}

export interface DiskMapStatus {
  running: boolean
  root: string
  files: number
  bytes: number
  /** Espaço usado da unidade. `null` ao medir uma pasta. */
  used: number | null
  seconds: number
  done: boolean
  /** Pastas que o Windows não deixou ler. */
  denied: number
  error: string | null
}

export interface DiskBlock {
  /** Pasta que pode ser aberta. `null` em "Arquivos aqui" e "Outras pastas". */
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
  /** Só nos blocos grandes o bastante para mais um nível. */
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
  /** GUID do plano de energia; `null` = não mexer. */
  power: string | null
  close: string[]
  reopen: boolean
  overlay: boolean
  /** Nível do limite de energia (ou de clock) da GPU; `null` = não mexer. */
  gpu: GpuPreset | null
  /** Curva aplicada a todas as ventoinhas; `null` = não mexer. */
  fanCurve: number | null
  /** Predefinição de luzes; `null` = não mexer. */
  rgb: number | null
}

export interface ProfilesStatus {
  profiles: GameProfile[]
  active: { profile: number; name: string; exe: string; since: number; fans: boolean; closed: string[]; reopen: boolean; overlay: boolean } | null
  log: { ts: number; profile: string; text: string }[]
  plans: { guid: string; name: string; active: boolean }[]
  curves: { id: number; name: string }[]
  /** Predefinições de luzes salvas na tela RGB. */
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

/* ───────────── Limite da GPU, Modo Eco e ventoinhas ───────────── */

export type GpuPreset = 'silent' | 'balanced' | 'standard' | 'max'

/** `watts` (consumo máximo), `percent` (variação sobre o padrão, AMD) ou `mhz` (clock máximo). */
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
  /** Aplicar de novo depois de reiniciar o PC. */
  keep: boolean
  /** Quem controla o limite agora, quando não é a tela de ajuste. */
  heldBy: string | null
}

export type EcoLevel = 'light' | 'quiet' | 'minimum'

export interface EcoStatus {
  on: boolean
  level: EcoLevel
  since: number | null
  levels: { level: EcoLevel; cpuPercent: number; gpuPercent: number }[]
  /** Estado máximo do processador em vigor: [tomada, bateria], em %. */
  cpu: [number, number] | null
  /** O plano de energia mudou depois que o modo foi ligado. */
  otherPlan: boolean
  gpus: { name: string; value: string }[]
  gpuNeedsAdmin: boolean
  /** Por que uma placa ficou de fora. O limite da CPU vale mesmo assim. */
  gpuError: string | null
}

export interface FanCurve {
  /** `0` = nova; o backend escolhe o código. */
  id: number
  name: string
  /** `cpu`, `gpu` ou o código de um sensor. Mais de um = curva mista. */
  sources: string[]
  mix: 'max' | 'average'
  /** [temperatura °C, rotação %] */
  points: [number, number][]
  hysteresis: number
}

export interface Fan {
  id: string
  name: string
  hw: string
  /** `boost` soma ao controle do firmware (Alienware): 0% é o automático. */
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
  /** Curva pedida pelo perfil do jogo aberto. */
  game: number | null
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
  /** AAAA-MM-DD */
  date: string | null
  url: string
  size: string | null
}

interface Checked {
  /** Da última consulta à internet. */
  latest: LatestDriver | null
  newer: boolean | null
  /** Por que não há versão para comparar. */
  note: string | null
}

export interface GpuDriver extends Checked {
  id: string
  name: string
  vendor: GpuVendor
  version: string | null
  dateMs: number | null
  /** O Windows está usando o driver de vídeo básico. */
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
  /** Criado por um programa, não é uma peça do PC. */
  software: boolean
  disabled: boolean
  hardwareId: string | null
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

/* ───────────── BIOS e assistente ───────────── */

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
  /** Só a pessoa pode dizer se está certo. */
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
  /** A versão portátil mudou de pasta. */
  moved: boolean
}

/* ───────────── Tabela de comandos ───────────── */

export type RgbEffect = 'fixed' | 'breathing' | 'rainbow' | 'cpu_temp' | 'gpu_temp' | 'cpu_load' | 'audio' | 'off'
export type RgbSource = 'openrgb' | 'icue' | 'chroma'
export interface RgbLook {
  effect: RgbEffect
  /** "#RRGGBB" */
  color: string
  /** 0 a 100. */
  brightness: number
  /** 1 a 100. */
  speed: number
}
export interface RgbZone {
  name: string
  leds: number
  /** Iguais = tamanho fixo. */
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
  /** `slow`: cada mudança é gravada na memória do componente. */
  ability: 'per_led' | 'single' | 'slow' | 'none'
  /** Efeitos que o próprio componente sabe fazer. */
  native: RgbEffect[]
  /** Dados técnicos: nome e valor. */
  info: [string, string][]
  /** `null` = o alkaline não mexe nele. */
  choice: { look: RgbLook; zones: Record<string, RgbLook> } | null
  /** Cor média enviada por último. */
  now: string | null
  error: string | null
}
export interface RgbSourceInfo {
  id: RgbSource
  program: 'open' | 'installed' | 'missing'
  /** O servidor do programa está respondendo. */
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
    /** O melhor endereço primeiro. Vazio com o painel desligado ou sem rede. */
    addresses: { name: string; kind: string; url: string; qr: { size: number; path: string } | null }[]
    clients: { id: number; ip: string; device: string; since: number }[]
    /** `null` = o Windows não informou. */
    firewall: 'open' | 'blocked' | 'ask' | null
  }
  display: {
    port: string
    baud: number
    restoreOnStart: boolean
    ports: { name: string; label: string | null }[]
    bauds: number[]
    /** `null` = desligado. */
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
  /** Outros programas abertos que controlam as mesmas luzes. */
  rivals: { name: string; controls: string; exe: string | null }[]
  components: RgbComponent[]
  presets: { id: number; name: string; components: number; current: boolean }[]
  readings: { cpuTemp: boolean; gpuTemp: boolean }
  /** Um perfil de jogo escolheu estas luzes. */
  held: boolean
  /** Quadros enviados por segundo. */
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
  'app.live': { args: { since: number }; res: { snapshot: Snapshot; points: Point[] } }
  'app.setConfig': { args: ConfigPatch; res: Config }
  'app.elevate': { args: { tab: string }; res: null }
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
  'sensors.history': { args: { ids: string[] }; res: (number | null)[][] }
  'sensors.providers': { args: void; res: ProviderStatus[] }
  'gpu.list': { args: void; res: GpuSheet[] }
  'disks.list': { args: { force?: boolean } | void; res: Disks }
  'energy.status': { args: void; res: Energy }

  'crashes.list': { args: void; res: CrashReport }
  'latency.status': { args: void; res: LatencyStatus }
  'latency.reset': { args: void; res: null }
  'throttling.status': { args: void; res: Throttling }
  'activity.status': { args: void; res: ActivityStatus }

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
  'optimizer.status': { args: void; res: TweakRow[] }
  'optimizer.set': { args: { tweaks: TweakId[]; on: boolean }; res: { changed: number; needsReboot: boolean; failed: { title: string; message: string }[] } }
  'optimizer.undo': { args: { tweak: TweakId }; res: number }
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
  'cleaner.status': { args: void; res: CleanerStatus }
  'cleaner.start': { args: void; res: CleanerStatus }
  'cleaner.stop': { args: void; res: null }
  'cleaner.clean': { args: { ids: string[] }; res: CleanerStatus }
  'diskmap.volumes': { args: void; res: Volume[] }
  'diskmap.status': { args: void; res: DiskMapStatus }
  'diskmap.start': { args: { root: string }; res: DiskMapStatus }
  'diskmap.stop': { args: void; res: null }
  'diskmap.view': { args: { dir: number } | void; res: DiskView }
  'export.report': { args: { anonymize: boolean }; res: Report }
  'export.save': { args: { ext: 'html' | 'json' | 'png' | 'csv' | 'txt'; name: string; data: string }; res: { path: string | null } }
}

export type Command = keyof Commands
