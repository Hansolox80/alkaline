/** Contract of the local AI commands (`ai.*`), part of `ipc.ts`. Sizes are in bytes, unless said otherwise. */

import type { Currency } from '@/lib/units'
import type { AiBackend, GpuVendor } from './ipc'

/** What every long job says about itself. */
export interface JobState {
  running: boolean
  crashed?: boolean
}

/** Least and most: every estimate is a range. */
export type Range = [number, number]

/* ───────────── The PC and the calculators ───────────── */

/** GB/s for memories, MB/s for drives. */
export interface Speed {
  value: number
  source: 'measured' | 'calculated' | 'table'
}

export interface AiGpu {
  id: string
  name: string
  vendor: GpuVendor
  integrated: boolean
  asleep: boolean
  total: number
  free: number | null
  speed: Speed | null
  /** CUDA compute capability. */
  compute: [number, number] | null
  /** PCI Express: generation and lanes in use, and the same at most. */
  link: [number, number, number, number] | null
}

export interface AiDrive {
  letter: string
  model: string
  bus: string
  media: string
  speed: Speed | null
}

export type AiAxis = 'vram' | 'bandwidth' | 'ram' | 'acceleration' | 'instructions' | 'storage'

export interface AiHardware {
  gpus: AiGpu[]
  ram: { total: number; free: number; speed: Speed | null; channels: number | null; mts: number | null; kind: string | null }
  cpu: { name: string; cores: number; threads: number; pCores: number; eCores: number; features: string[]; best: number; batch: number }
  drive: AiDrive | null
  portable: boolean
  vulkan: string | null
  /** Bytes of the cards with every program closed. `null` = no card holds models. */
  usable: number | null
  /** `points` = `null` without a reading. The axis then doesn't count. */
  score: {
    total: number
    tier: 'excellent' | 'good' | 'basic' | 'limited'
    axes: { axis: AiAxis; points: number | null; weight: number }[]
  }
  /** Part of the model for each card that holds models. `null` with a single one. */
  split: number[] | null
  notes: string[]
}

export type AiCache = 'f16' | 'q8' | 'q4'

/** The numbers of a model that decide memory and speed. */
export interface AiModel {
  params: number
  layers: number
  embd: number
  heads: number
  vocab: number
  /** The longest conversation of its training. 0 = not said. */
  context: number
  keys: number
  windowKeys: number
  window: number
  state: number
  experts: number
  expertsUsed: number
  /** Parameters that work on each token, in a mixture of experts. 0 = all of them. */
  active: number
  expertShare: number
  lookupShare: number
  /** Released with the experts already in 4 bits: no other format is more precise. */
  native: boolean
}

/** Where the memory goes. The parts add up to `total`, which is never less than the file. */
export interface AiNeed {
  /** The whole file. */
  weights: number
  /** Part of the weights that is only looked up and stays in the RAM. */
  lookup: number
  cache: number
  work: number
  driver: number
  total: number
  /** What has to fit on the card for the model to run entirely there. */
  card: number
}

/** Entirely on the card, divided with the RAM, only in the RAM, or nowhere. */
export type AiFit = 'gpu' | 'split' | 'ram' | 'no'

export interface AiPlan {
  fit: AiFit
  onGpu: number
  layers: number
  /** Layers whose experts stay in the RAM. */
  cpuMoe: number
  share: number
  vram: number
  ram: number
  /** Tokens per second, estimated. `null` = it doesn't fit, or nothing says how fast the RAM is. */
  tokens: Range | null
}

export interface AiCell {
  quant: string
  bytes: number
  need: AiNeed
  plan: AiPlan
}

export interface AiRow {
  id: string
  name: string
  billions: number
  /** Billions that work on each token. `null` = all of them. */
  active: number | null
  /** Most layers keep a summary of the conversation instead of all of it. */
  summary: boolean
  cells: AiCell[]
}

export type AiPick = { kind: 'size'; billions: number } | { kind: 'known'; id: string } | { kind: 'file'; path: string }

export interface AiAnswer {
  name: string
  model: AiModel
  quant: string
  bytes: number
  /** The size comes from a real file. */
  exact: boolean
  need: AiNeed
  longest: number | null
  /** With the memory free at this moment, and with the other programs closed. */
  now: AiPlan
  clean: AiPlan
  /** `loss` = rise of the perplexity. `total` = everything in use, as in `need`. */
  quants: { id: string; bits: number; loss: number | null; bytes: number; exact: boolean; total: number; plan: AiPlan }[]
  /** What each number of layers on the card uses and gives. */
  curve: { layers: number; vram: number; tokens: Range | null }[]
  /** Estimated seconds to open it, from the drive and with the file still in the RAM (`null` = it can't keep the file). */
  load: { drive: AiDrive; seconds: number | null; again: number | null } | null
  vramTotal: number
  /** Counts as free what the model that alkaline has open takes (`open`), because it leaves first. */
  vramFree: number
  open: number
  ramTotal: number
  ramFree: number
}

export interface AiUpgrade {
  options: { name: string; vram: number; gbps: number }[]
  before: AiRow[]
  after: AiRow[]
  unlocked: number
  whole: number
}

/* ───────────── Engines ───────────── */

export type AcceleratorId = 'cuda' | 'vulkan' | 'rocm' | 'directml' | 'opencl' | 'npu'

export interface AiAccelerators {
  items: { id: AcceleratorId; present: boolean; asleep: boolean; version: string | null; detail: string | null }[]
  /** Instructions of the CPU that matter here: present and missing. */
  cpu: string[]
  missing: string[]
  drivers: { gpu: string; version: string | null; needs: { name: string; min: string; ok: boolean }[]; newer: string | null }[]
}

export type ProgramId =
  | 'ollama'
  | 'lmstudio'
  | 'llama'
  | 'jan'
  | 'gpt4all'
  | 'koboldcpp'
  | 'comfyui'
  | 'webui'
  | 'openwebui'
  | 'textgen'
  | 'anythingllm'
  | 'lemonade'
  | 'invokeai'
  | 'swarmui'
  | 'fooocus'
  | 'sdnext'
  | 'stabilitymatrix'
  | 'pinokio'
  | 'sillytavern'
  | 'msty'

export interface AiProgram {
  id: ProgramId
  name: string
  installed: boolean
  running: boolean
  version: string | null
  path: string | null
  /** `open` = other devices of the network can see it. */
  ports: { port: number; open: boolean }[]
  page: string
}

/** A model in the list of a program. */
export interface AiListed {
  /** What goes in the question. */
  name: string
  size: number | null
  /** As the program writes them: "8.0B", "Q4_K_M". */
  params: string | null
  quant: string | null
  /** Largest conversation that it accepts. */
  context: number | null
}

/** A model in the memory. `size` = in total, `vram` = on the card. */
export interface AiLoaded {
  name: string
  size: number | null
  vram: number | null
  context: number | null
}

/** The programs that can run the models for alkaline. `custom` = any other with the API of OpenAI. */
export type RuntimeId = 'ollama' | 'lmstudio' | 'koboldcpp' | 'jan' | 'gpt4all' | 'vllm' | 'textgen' | 'lemonade' | 'custom' | 'llama'

export interface AiRuntime {
  id: RuntimeId
  name: string
  /** `locked` = it asks for a key. `stranger` = something else answers at its address. */
  state: 'off' | 'on' | 'locked' | 'stranger'
  installed: boolean
  /** The program is open, even if its server is off. */
  running: boolean
  /** Where it answers and the usual place. `null` = nobody knows yet. */
  address: string | null
  usual: string | null
  /** The person typed this address. */
  typed: boolean
  /** On another PC of the network. */
  remote: boolean
  /** For the programs that speak the API of OpenAI. */
  url: string | null
  version: string | null
  models: AiListed[]
  loaded: AiLoaded[]
  /** The model of the next question: the last one used, or the one in the memory. */
  model: string | null
  hasKey: boolean
  /** alkaline can open it, and can take its models out of the memory. */
  starts: boolean
  frees: boolean
  /** What is missing for it to answer. `null` = nothing. */
  help: string | null
  page: string | null
}

export interface AiRuntimes {
  /** `null` = automatic. */
  chosen: RuntimeId | null
  /** The one in use. `null` = this PC has none. */
  active: RuntimeId | null
  rows: AiRuntime[]
}

export interface AiRuntimeTest {
  ok: boolean
  address: string | null
  /** Milliseconds. */
  latency: number | null
  version: string | null
  models: number
  problem: string | null
}

export interface AiOptions {
  model: string | null
  port: number
  context: number
  /** `null` = chosen by alkaline at the moment of opening, here and below. */
  gpuLayers: number | null
  cpuMoe: number | null
  threads: number | null
  cache: AiCache
  flash: boolean
  backend: AiBackend | null
}

/** The options with everything already chosen. */
export interface AiLaunch {
  model: string
  name: string
  port: number
  context: number
  gpuLayers: number
  layers: number
  cpuMoe: number
  threads: number
  batchThreads: number
  cache: AiCache
  flash: boolean
  backend: AiBackend
  label: string
  tag: string
}

export interface AiServer {
  phase: 'off' | 'loading' | 'ready' | 'failed'
  /** Opened by a message, and not by the person: it closes by itself. */
  guest: boolean
  error: string | null
  launch: AiLaunch | null
  /** The choices changed after it opened. */
  stale: boolean
  since: number
  loadSeconds: number | null
  live: {
    active: boolean
    waiting: number
    /** Tokens of the conversation in the memory. */
    used: number
    speed: number | null
    vram: number | null
    shared: number | null
    ram: number | null
  }
  /** `measured` = tokens written with a reading of the consumption. */
  session: { prompt: number; tokens: number; seconds: number; wh: number; measured: number; missing: AiMissing }
  hot: { gpu: boolean; temp: number; limit: number } | null
  /** Bytes of the model that ended up in the RAM because the card is full. */
  spill: number | null
}

export interface AiEnv {
  vars: {
    name: string
    kind: 'choice' | 'folder'
    default: string
    options: string[]
    about: string
    value: string | null
    machine: string | null
    changed: boolean
  }[]
  /** Ollama is open: it only reads the variables when it starts. */
  running: boolean
}

export interface AiVram {
  gpu: string | null
  asleep: boolean
  total: number
  used: number | null
  /** Without a `window`, a program ends at once when it's closed. */
  users: { exe: string; title: string; processes: number; dedicated: number; shared: number; closable: boolean; window: boolean }[]
}

/* ───────────── Models ───────────── */

export type AiSource =
  | 'ollama'
  | 'lmstudio'
  | 'huggingface'
  | 'jan'
  | 'gpt4all'
  | 'llama'
  | 'comfyui'
  | 'webui'
  | 'textgen'
  | 'invokeai'
  | 'swarmui'
  | 'fooocus'
  | 'sdnext'
  | 'stabilitymatrix'
  | 'downloads'
  | 'custom'

export type AiRole = 'text' | 'embedding' | 'senses' | 'adapter' | 'other'

export interface AiFile {
  path: string
  files: string[]
  name: string
  source: AiSource
  format: 'gguf' | 'safetensors' | 'onnx'
  bytes: number
  /** Space that it takes on the drive: less if Windows compresses it, and nothing if it's only in the cloud. */
  disk: number
  cloud: boolean
  modified: number
  head: {
    arch: string
    quant: string | null
    params: number
    layers: number
    context: number
    experts: number
    role: AiRole
    template: boolean
  } | null
  problem: string | null
  /** Parts of the model that aren't in the folder. */
  missing: number
  /** Names in Ollama. */
  tags: string[]
  /** A piece of models of Ollama (the part that sees, an adapter, a draft): it goes away with them. */
  part: boolean
  /** Other names of the same content, without more space. */
  links: string[]
  repo: string | null
  /** The hash that it should have, written in the name by Ollama and by Hugging Face. */
  official: string | null
  /** The hash that it has, once the whole content was read. Of a model in parts, the one of each part, joined by "+". */
  sha256: string | null
}

export interface AiScan extends JobState {
  /** 0 = never. */
  at: number
  folder: string
  items: AiFile[]
  leftovers: {
    path: string
    files: string[]
    source: AiSource
    why: 'partial' | 'orphan'
    bytes: number
    modified: number
    /** It may belong to a download that is still going on. */
    recent: boolean
  }[]
  /** Copies of the same model. `sure` = the hash proves it. */
  groups: { paths: string[]; bytes: number; sure: boolean }[]
  sources: { source: AiSource; bytes: number; count: number }[]
  drives: { letter: string; models: number; used: number; total: number }[]
}

export type AiIntegrity = { state: 'ok' } | { state: 'truncated'; missing: number } | { state: 'scrambled' } | { state: 'unknown' }

export interface AiInspection {
  info: {
    version: number
    role: AiRole
    parts: number
    bytes: number
    arch: string
    name: string | null
    author: string | null
    license: string | null
    quant: string | null
    bits: number
    model: AiModel
    /** Attention heads with a key of their own: least and most among the layers. */
    kvHeads: Range | null
    feedForward: number | null
    tokenizer: string | null
    /** Letters of the chat template. */
    chatTemplate: number | null
    /** Type, number of tensors and bytes. */
    kinds: [string, number, number][]
  }
  parts: { path: string; bytes: number; integrity: AiIntegrity }[]
}

export interface AiFileTask extends JobState {
  action: 'check' | 'move' | null
  path: string
  name: string
  phase: 'read' | 'copy' | 'verify'
  done: number
  total: number
  seconds: number
  checked: { path: string; bytes: number; sha256: string; integrity: AiIntegrity | null; expected: string | null }[]
  to: string | null
  error: string | null
  over: boolean
}

export interface AiDeleted {
  paths: string[]
  /** Names deleted by Ollama. Their file stays while another name uses it. */
  names: string[]
  bytes: number
  /** Larger than the Recycle Bin: they stay in place. */
  tooBig: string[]
  failed: { path: string; error: string }[]
}

export type AiTask = 'chat' | 'code' | 'reasoning' | 'vision' | 'translation' | 'audio' | 'image' | 'light'

export interface AiCard {
  id: string
  name: string
  maker: string
  page: string
  repo: string
  license: string
  tasks: AiTask[]
  rank: number
  about: string
  billions: number
  context: number
  /** Billions that work on each token. `null` = all of them. */
  active: number | null
  /** Extra file for images or sound. */
  extra: number
  files: AiCell[]
  /** Position in `files` of the best one for this PC. */
  best: number
}

/* ───────────── Benchmarks ───────────── */

/** Parts of the PC without a reading of the consumption: the real one is higher. */
export interface AiMissing {
  cpu: boolean
  gpu: boolean
}

export interface AiRun {
  id: string
  ts: number
  kind: 'speed' | 'context' | 'sustained'
  /** Program of the person that ran it. `null` = llama.cpp, opened by alkaline for the test. */
  runtime: RuntimeId | null
  /** The program doesn't measure itself: the times are of a clock of alkaline. */
  clock: boolean
  model: string
  quant: string | null
  arch: string
  params: number
  bytes: number
  backend: AiBackend | null
  label: string
  tag: string
  context: number
  gpuLayers: number
  layers: number
  cpuMoe: number
  threads: number
  /** Part of the model on the card, from 0 to 1, in the programs that don't count layers. */
  onCard: number | null
  cache: AiCache
  flash: boolean
  gpu: string | null
  /** Empty = the model ran on another PC. */
  cpu: string
  onAc: boolean | null
  load: number
  vram: number | null
  ram: number | null
  /** Tokens per second; the times are in milliseconds. */
  speed: {
    pp512: number | null
    pp2048: number | null
    tg128: number | null
    tg512: number | null
    ttft: number | null
    tpot: number | null
    p95: number | null
    p99: number | null
  }
  /** `rest` = consumption before the test. `whole` = of the whole PC, from the battery. */
  energy: { watts: number; rest: number; whole: boolean; missing: AiMissing; perWatt: number; kwhMillion: number | null } | null
  curve: {
    context: number
    reading: number
    writing: number
    vram: number | null
    shared: number | null
    layers: number
    onCard: number | null
  }[]
  heat: {
    seconds: number
    first: number
    last: number
    /** % of the time with the clock held back by heat and by the power limit. `null` = the hardware doesn't say. */
    thermal: number | null
    power: number | null
    /** `stopped` = it reached the temperature limit of the person before the end. */
    verdict: 'good' | 'warm' | 'throttled' | 'stopped'
    samples: {
      t: number
      speed: number
      gpu: number | null
      hotspot: number | null
      memory: number | null
      cpu: number | null
      mhz: number | null
      watts: number | null
    }[]
  } | null
}

export interface AiBench extends JobState {
  kind: AiRun['kind']
  step: string | null
  done: number
  total: number
  live: number | null
  run: AiRun | null
  /** Runs saved by this test. */
  saved: string[]
  notes: string[]
  error: string | null
  stopped: boolean
}

/* ───────────── Playground ───────────── */

export interface AiMessage {
  role: 'system' | 'user' | 'assistant'
  content: string
}

export type ServerKind =
  | 'ollama'
  | 'lmstudio'
  | 'llama'
  | 'koboldcpp'
  | 'comfyui'
  | 'webui'
  | 'openwebui'
  | 'textgen'
  | 'lemonade'
  | 'invokeai'
  | 'sillytavern'
  | 'gpt4all'
  | 'vllm'
  | 'openai'
  | 'other'

/** Who answers. Without a model, the one that the program has open. */
export interface AiTarget {
  runtime: RuntimeId
  model: string | null
}

export interface AiSampling {
  temperature: number
  topP: number
  topK: number
  minP: number
  repeatPenalty: number
  /** Longest answer: 16 to 32,768. */
  maxTokens: number
  seed: number | null
  think: boolean
  system: string
  /** How Ollama opens the model: size of the conversation, layers on the card and threads. `null` = Ollama chooses. */
  context: number | null
  gpuLayers: number | null
  threads: number | null
}

export interface AiStats {
  /** Milliseconds until the first token. */
  first: number | null
  speed: number | null
  reading: number | null
  prompt: number | null
  tokens: number | null
  load: number | null
  /** Counted here, because the server didn't say. */
  approx: boolean
  end: 'done' | 'length' | 'stopped' | null
}

export interface AiReply {
  /** Only what is new since `have`. */
  text: string
  thinking: string
  have: [number, number]
  /** Tokens of the prompt already read, and in total. */
  reading: [number, number] | null
  stats: AiStats
  context: number | null
  vram: number | null
  error: string | null
  running: boolean
}

export interface AiArena extends JobState {
  prompt: string
  seed: number | null
  sides: {
    name: string
    quant: string | null
    phase: 'waiting' | 'loading' | 'writing' | 'done' | 'failed'
    text: string
    thinking: string
    stats: AiStats
    load: number | null
    vram: number | null
    error: string | null
  }[]
}

/* ───────────── Care, network and costs ───────────── */

export interface AiPrice {
  input: number
  output: number
}

export interface AiPrices {
  currency: Currency
  small: AiPrice
  medium: AiPrice
  large: AiPrice
}

export interface AiTotals {
  /** 0 = nothing yet. */
  since: number
  prompt: number
  tokens: number
  seconds: number
  wh: number
  measured: number
  missing: AiMissing
}

export interface AiGuard {
  on: boolean
  gpu: number
  cpu: number
  stop: boolean
}

export interface AiSettings {
  folders: string[]
  /** Where new models go. `null` = the folder chosen by alkaline. */
  main: string | null
  server: AiOptions
  guard: AiGuard
  sampling: AiSampling
  prices: AiPrices | null
  totals: AiTotals
  share: { port: number; code: string }
  ports: number[]
  drives: Record<string, number>
  /** The prices in use: the ones of the person or the starting ones. */
  cloud: AiPrices
}

export interface AiMode {
  mode: 'off' | 'dedicated' | 'quiet'
  since: number | null
  closed: string[]
  notes: string[]
  curves: { id: number; name: string }[]
  elevated: boolean
}

export interface AiPorts {
  rows: {
    port: number
    process: string
    program: string | null
    reach: 'local' | 'blocked' | 'network'
    advice: string | null
    /** alkaline's own sharing. */
    ours: boolean
  }[]
  checked: number[]
}

export interface AiEndpoint {
  port: number
  kind: ServerKind
  process: string | null
  program: ProgramId | null
  version: string | null
  /** Milliseconds. */
  latency: number | null
  healthy: boolean
  loaded: AiLoaded[]
  models: AiListed[]
  /** It answers conversations. */
  chats: boolean
  /** Work going on and waiting, in the programs that have a queue. */
  queue: [number, number] | null
  /** `ai.freeMemory` can take its models out of the memory. */
  frees: boolean
}

export interface AiShare {
  on: boolean
  port: number
  key: string | null
  addresses: { name: string; kind: string; url: string; qr: { size: number; path: string } | null }[]
  guests: { ip: string; device: string; last: number; questions: number }[]
  firewall: 'open' | 'blocked' | 'ask' | null
}

export interface AiSavings {
  totals: AiTotals
  kwhPrice: number
  /** `null` = without a reading of the consumption. */
  cost: number | null
  kwh: number | null
  perMillion: number | null
  /** Part of the tokens with a reading of the consumption, in %. */
  measured: number
  cloud: { tier: 'small' | 'medium' | 'large'; price: AiPrice; cost: number; saved: number | null }[]
}

/* ───────────── Guides ───────────── */

export interface AiPicked {
  list: { model: AiCard; quant: string; bytes: number; plan: AiPlan; ollama: string; llama: string }[]
  slow: boolean
  /** Tokens per second that the choice was looking for. */
  enough: number
  /** Memory that the smallest one needs, when none fits. */
  needs: number | null
}

export interface AiStep {
  state: 'ok' | 'bad' | 'unknown'
  title: string
  text: string
  tab: string | null
}

export interface AiMediaFormat {
  id: string
  bytes: number
  total: number
  fit: AiFit
  /** Bytes that don't fit on the card. */
  outside: number
  /** Per image. */
  seconds: Range | null
}

export interface AiMedia {
  gpu: string | null
  vram: number
  images: {
    id: string
    name: string
    maker: string
    page: string
    license: string
    commercial: boolean
    steps: number
    encoder: number
    work: number
    decode: number
    tiled: boolean
    control: number | null
    formats: AiMediaFormat[]
    best: string | null
  }[]
  /** `gpu` and `cpu` in minutes for each hour of audio. */
  audio: {
    id: string
    name: string
    page: string
    formats: AiMediaFormat[]
    best: string | null
    gpu: Range | null
    cpu: Range
  }[]
}
