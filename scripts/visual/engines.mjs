// The AI programs of the example PCs: which one is in use, how it is and what the screens of local AI show with it. The
// machine of the tests has none of them, so without this the checks would only see the screens of a PC without AI.
import { words } from './words.mjs'

const GB = 1024 ** 3
const MIN = 60_000

/* ───────────── Every way that the engine in use can be ───────────── */

/** A model that a program offers. Only some of them say how large it is and how it was made. */
const has = (name, gb = null, params = null, quant = null, context = null) => ({ name, size: gb && gb * GB, params, quant, context })
/** A model in the memory and what of it is on the card. `null` = the program doesn't say. */
const open = (name, gb, card, context = 8192) => ({ name, size: gb && gb * GB, vram: card === null ? null : card * GB, context })
const on = (version, models, loaded, more = {}) => ({ state: 'on', installed: true, running: true, version, models, loaded, frees: loaded.length > 0, model: (loaded[0] ?? models[0])?.name ?? null, ...more })
const elsewhere = (address) => ({ installed: true, typed: true, remote: true, address, url: `http://${address}/v1` })
const closed = { installed: true, starts: true }

const LIBRARY = [
  has('qwen3.5:9b', 5.3, '9.0B', 'Q4_K_M', 262_144),
  has('hf.co/unsloth/DeepSeek-R1-0528-Qwen3-8B-GGUF:Q4_K_M', 4.7, '8.2B', 'Q4_K_M', 131_072),
  has('gemma3:12b-it-qat', 8.1, '12.2B', 'Q4_0', 131_072),
  has('gpt-oss:20b', 12.8, '20.9B', 'MXFP4', 131_072),
  has('smollm2:135m', 0.25, '134.52M', 'F16', 8192),
]
const STUDIO = [has('qwen/qwen3.5-9b', 5.5, '9B', 'Q4_K_M', 262_144), has('mistralai/devstral-small-2-24b-2512', 13.4, '24B', 'Q4_K_M', 393_216)]
/** The ones that only speak the API of OpenAI give no more than the name. */
const SERVED = [has('openai/gpt-oss-120b', null, null, null, 131_072), has('Qwen/Qwen3.5-122B-A10B-Instruct-AWQ', null, null, null, 262_144)]
const FAMILIES = ['qwen3.5', 'llama3.3', 'gemma3', 'mistral-small3.2', 'deepseek-r1']
const MANY = Array.from({ length: 60 }, (_, i) => has(`${FAMILIES[i % 5]}:${4 + i}b-instruct-q${4 + (i % 5)}_K_M`, 2.1 + i * 0.7, `${4 + i}B`, `Q${4 + (i % 5)}_K_M`, 131_072))

/**
 * `chosen` = by the person; without it, `active` was chosen by alkaline. `rows` = what each program is, besides not being on
 * this PC. `server` = the one of alkaline, which is off when nothing says otherwise.
 */
const ENGINES = {
  /** A model that doesn't fit whole on the card. */
  ollama: { active: 'ollama', rows: { ollama: on('0.40.26', LIBRARY, [open('qwen3.5:9b', 6.6, 4.3)], { starts: true }), lmstudio: closed } },
  /** Another PC of the network, with a key. */
  remote: { chosen: 'custom', rows: { custom: { ...on(null, SERVED, [], { hasKey: true }), ...elsewhere('workstation.example.lan:8000') }, jan: closed } },
  /** The same kind of server, on this PC and chosen by alkaline: the longest name of the list. */
  typed: { active: 'custom', rows: { custom: { ...on('b10240', SERVED.slice(0, 1), [open(SERVED[0].name, null, null, 131_072)]), typed: true, address: '127.0.0.1:8080' } } },
  /** Dozens of models, and several in the memory of more than one program. */
  many: { active: 'ollama', rows: { ollama: on('0.40.26', MANY, MANY.slice(0, 5).map((m, i) => open(m.name, 5.2 + i, i === 3 ? 0 : 5.2 + i))), lmstudio: on('0.4.21', STUDIO, [open(STUDIO[1].name, null, null)]), koboldcpp: on('1.112', [has('koboldcpp/Qwen3.5-9B-Q4_K_M')], []) } },
  /** The server of alkaline: before the first message, opening, open, opened by a message, and one that closed by itself. */
  standby: { active: 'llama', rows: {} },
  loading: { active: 'llama', server: 'loading', rows: {} },
  llama: { active: 'llama', server: 'ready', rows: {} },
  guest: { chosen: 'llama', server: 'guest', rows: { ollama: closed } },
  failed: { chosen: 'llama', server: 'failed', rows: {} },
  /** The last key was wrong. */
  locked: { chosen: 'lmstudio', rows: { lmstudio: { ...closed, state: 'locked', running: true, hasKey: true } } },
  /** Closed here, and closed on another PC. */
  off: { chosen: 'ollama', rows: { ollama: closed } },
  silent: { chosen: 'ollama', rows: { ollama: elsewhere('192.168.0.77:11434') } },
  /** The program is open, but not its server. */
  waiting: { chosen: 'lmstudio', rows: { lmstudio: { ...closed, running: true } } },
  /** Another program took its port. */
  stranger: { chosen: 'koboldcpp', rows: { koboldcpp: { installed: true, state: 'stranger' } } },
  /** On, without any model. */
  empty: { active: 'ollama', rows: { ollama: on('0.40.26', [], []) } },
  /** The three that were chosen and can't be used yet: without an address, not on this PC, and to install from here. */
  nowhere: { chosen: 'custom', rows: {} },
  absent: { chosen: 'vllm', rows: {} },
  missing: { chosen: 'llama', rows: { llama: { installed: false } } },
  none: { active: null, rows: { llama: { installed: false } } },
}
export const NAMES = Object.keys(ENGINES)

/** What is missing for it to answer, as `help()` of `runtime.rs` says it. */
function help(say, r) {
  const { id, name, address } = r
  if (id === 'llama') return r.installed ? null : say('ai_runtime_no_llama')
  if (r.state === 'on') return r.models.length || r.model ? null : say('ai_runtime_empty', { name })
  if (r.state === 'locked') return say('ai_runtime_locked', { name })
  if (r.state === 'stranger') return say('ai_runtime_stranger', { address, name })
  if (!address) return say('ai_runtime_no_address')
  if (r.typed) return say('ai_runtime_silent', { address })
  if (!r.installed) return say('ai_runtime_absent', { name })
  if (r.starts && id === 'ollama') return say('ai_runtime_turns_on', { name })
  return ['ollama', 'lmstudio', 'koboldcpp', 'jan', 'gpt4all', 'textgen'].includes(id) ? say(`ai_turn_on_${id}`) : say('ai_turn_on_other', { name })
}

/* ───────────── What the models write ───────────── */

/** With everything that the screens know how to show: titles, lists, a table, code, a quote and a link. */
const ANSWER = `The card has **6 GB**, and this model takes *6.6 GB* with a conversation of 8K, so part of it stays in the RAM.

## What changes with the context

| Context | Conversation | Whole on the card |
|---|---:|:---:|
| 4K | 0.32 GB | yes |
| 8K | 0.64 GB | no, by 0.3 GB |
| 32K | 2.6 GB | no |

1. Reduce \`num_ctx\` to 4096.
2. Or close the browser, which holds 0.6 GB.
   - The tabs come back when it opens again.

\`\`\`powershell
ollama run qwen3.5:9b --verbose "Explain the difference between GDDR6 and GDDR6X in one paragraph, please"
\`\`\`

> A shorter context doesn't change the quality of short answers.

More in https://docs.ollama.com/faq.`
/** The next question of the same conversation gets another answer. */
const AFTER = `There are two ways, and the first one costs nothing:

1. Open a **shorter conversation**, with 4,096 tokens.
   - In Ollama: \`/set parameter num_ctx 4096\`
   - In LM Studio, in the settings of the model
2. Choose a smaller file, such as \`qwen3.5:4b\`.

> With less context, the model forgets the first messages sooner.`

const THOUGHT = 'The person asks why the model is slow. The report says that 4.3 of 6.6 GB are on the card, so the rest is in the RAM, which is about seven times slower here.\n\nI should suggest a shorter context first.'

const SILENT = { first: null, speed: null, reading: null, prompt: null, tokens: null, load: null, approx: false, end: null }
const DONE = { first: 214, speed: 31.8, reading: 910.2, prompt: 412, tokens: 268, load: 12.4, approx: false, end: 'done' }

/* ───────────── The answers ───────────── */

/** Completes the answers of an example PC, `base`, with an engine of the list above. `laptop` = it's the notebook. */
export function engines(base, name, { lang, busy, laptop, gpu }) {
  const e = ENGINES[name]
  if (!e) throw new Error(`There is no engine "${name}". The ones of the examples: ${NAMES.join(', ')}`)
  const say = words(lang)
  const active = e.chosen ?? e.active
  const files = base['ai.scan']().items
  return {
    ...base,
    ...programs(base, e, active, { say, laptop }),
    ...conversations(e.rows[active]?.models ?? [], active !== null, { say, busy, laptop }),
    ...library(files, { say, busy, laptop }),
    ...care(base, name, { say, laptop, gpu, model: e.rows[active]?.model ?? files[0].name }),
    'ai.settings': (r) => ({
      ...r,
      folders: ['E:\\Models that only this PC has\\a second folder with a long name'],
      ports: [8081],
      server: { ...r.server, model: files[0].path },
      sampling: { ...r.sampling, system: laptop ? 'Answer in short sentences, always in the language of the question.' : '' },
    }),
    // A test that ended with something to say, and one that couldn't start.
    'ai.bench': busy ? base['ai.bench'] : (r) => ({ ...r, ...(laptop ? { saved: ['r1', 'r2'], notes: [say('ai_note_slow', { n: 32_768 }), say('ai_note_hot_gpu', { temp: '88 °C', limit: '87 °C' })] } : { error: say('ai_bench_far') }) }),
  }
}

/** The programs, their servers and the one of alkaline. */
function programs(base, e, active, { say, laptop }) {
  const server = (r) => {
    const s = base['ai.server'](r)
    if (e.server === 'loading') return { ...s, phase: 'loading', spill: null }
    if (e.server === 'ready') return { ...s, stale: laptop }
    if (e.server === 'guest') return { ...s, guest: true, hot: { gpu: true, temp: 88, limit: 87 } }
    return { ...r, phase: e.server ?? 'off', error: e.server ? say('ai_fail_memory') : null }
  }
  /** alkaline knows its own server without asking. */
  const own = () => {
    const { phase, launch: l } = server(base['ai.server']({}))
    if (phase !== 'ready') return { installed: true }
    const address = `127.0.0.1:${l.port}`
    return { ...on(l.tag, [], [open(l.name, null, 5.4, l.context)], { model: l.name }), address, url: `http://${address}/v1` }
  }
  const rows = (r) =>
    r.rows.map((x) => {
      const row = { ...x, ...(x.id === 'llama' && own()), ...e.rows[x.id] }
      return { ...row, help: help(say, row) }
    })
  const PORTS = { ollama: 11_434, lmstudio: 1234, koboldcpp: 5001, llama: 9931, custom: 8080 }
  /** A server that somebody typed is only known by the API that it speaks. */
  const KINDS = { custom: 'openai' }
  const here = Object.entries({ llama: own(), ...e.rows }).filter(([, r]) => r.installed && !r.remote)
  const others = laptop
    ? {
        comfyui: { installed: true, running: true, version: '0.12.4', path: 'D:\\ComfyUI_windows_portable\\ComfyUI\\main.py', ports: [{ port: 8188, open: false }] },
        openwebui: { installed: true, running: true, version: '0.8.2', ports: [{ port: 3000, open: true }] },
        stabilitymatrix: { installed: true, version: '2.16.1' },
      }
    : { invokeai: { installed: true, version: '6.11.1' }, anythingllm: { installed: true, running: true, version: '1.10.0', path: 'C:\\Program Files\\AnythingLLM\\AnythingLLM.exe', ports: [{ port: 3001, open: false }] } }
  const found = {
    ...Object.fromEntries(here.map(([id, r]) => [id, { installed: true, running: r.running ?? false, version: r.version ?? null, path: `C:\\Users\\example\\AppData\\Local\\Programs\\${id}\\${id}.exe`, ports: r.state === 'on' ? [{ port: PORTS[id], open: id === 'ollama' }] : [] }])),
    ...others,
  }
  const answering = (port, kind, process, more) => ({ port, kind, process, program: kind === 'other' ? null : kind, version: null, latency: 3.4, healthy: true, loaded: [], models: [], chats: false, queue: null, frees: false, ...more })
  const servers = [
    ...here.filter(([, r]) => r.state === 'on').map(([id, r]) => answering(PORTS[id], KINDS[id] ?? id, id === 'llama' ? 'llama-server.exe' : KINDS[id] ? null : `${id}.exe`, { version: r.version, loaded: r.loaded, models: r.models, chats: true, frees: r.frees && id !== 'llama' })),
    ...(laptop
      ? [
          answering(8188, 'comfyui', 'python.exe', { version: '0.12.4', latency: 11.2, queue: [1, 3], frees: true }),
          answering(3000, 'openwebui', 'python.exe', { version: '0.8.2', latency: 41.7 }),
          answering(5000, 'other', 'AlienFXSubAgentWithALongName.exe', { latency: null, healthy: false }),
        ]
      : []),
  ]
  return {
    'ai.runtimes': (r) => ({ chosen: e.chosen ?? null, active, rows: rows(r) }),
    'ai.testRuntime': (_, a) => {
      const r = e.rows[a?.id] ?? {}
      const address = a?.address || r.address || '127.0.0.1:11434'
      if (r.state !== 'on') return { ok: false, address, latency: null, version: null, models: 0, problem: say('ai_runtime_silent', { address }) }
      return { ok: true, address, latency: 3.4, version: r.version, models: r.models.length, problem: null }
    },
    'ai.programs': (r) => r.map((p) => ({ ...p, ...found[p.id] })),
    'ai.endpoints': () => servers,
    'ai.server': server,
  }
}

/** The chat and the arena. A PC in the middle of everything never finishes an answer. */
function conversations(models, any, { say, busy, laptop }) {
  const reply = { text: '', thinking: '', have: [ANSWER.length, THOUGHT.length], reading: null, stats: DONE, context: 8192, vram: 4.3 * GB, error: null, running: busy }
  const side = (name, quant, phase, text, stats, more) => ({ name, quant, phase, text, thinking: '', stats, load: null, vram: null, error: null, ...more })
  const [a, b] = models.length > 1 ? models : [{ name: 'Qwen3-8B-Instruct-Q4_K_M', quant: 'Q4_K_M' }, { name: 'DeepSeek-R1-0528-Qwen3-8B-abliterated-i1-GGUF.IQ4_XS', quant: 'IQ4_XS' }]
  const first = side(a.name, a.quant, 'done', ANSWER, DONE, { load: 12.4, vram: 4.3 * GB, thinking: THOUGHT })
  const second = laptop
    ? side(b.name, b.quant, 'done', ANSWER.slice(0, 420), { ...DONE, speed: 21.4, load: null, end: 'length' }, { vram: 4.7 * GB })
    : side(b.name, b.quant, 'failed', '', SILENT, { error: say('ai_server_refused', { reason: `model "${b.name}" not found, try pulling it first` }) })
  let questions = 0
  const halfway = [{ ...first, phase: 'writing', text: ANSWER.slice(0, 230), stats: { ...SILENT, first: 312, speed: 44.1, prompt: 38, tokens: 61 } }, side(b.name, b.quant, 'waiting', '', SILENT)]
  return {
    'ai.ask': () => (questions++ % 2 ? { ...reply, text: AFTER } : { ...reply, text: ANSWER, thinking: THOUGHT }),
    'ai.answer': () => reply,
    'ai.stopAnswer': () => ({ ...reply, stats: { ...DONE, end: 'stopped' }, running: false }),
    'ai.arena': (r) => (any ? { running: busy, prompt: 'Why is this model slower than the other one on my PC?', seed: 1_204_881, sides: busy ? halfway : [first, second] } : r),
  }
}

/** What the header of each file says, and the check or the move of one of them. */
function library(files, { say, busy, laptop }) {
  const [f, other] = files
  const task = { running: false, action: 'check', path: f.path, name: f.name, phase: 'read', done: f.bytes, total: f.bytes, seconds: 9.8, checked: [], to: null, error: null, over: true }
  const checked = (file, integrity) => ({ path: file.path, bytes: file.bytes, sha256: 'd98cdcbd03e17ce47681435b5150e34c1417f50b5c0019dd560e4882c5745785', integrity, expected: null })
  const moving = { ...task, action: 'move', phase: 'verify', running: true, done: f.bytes * 0.4, seconds: 4.1, over: false }
  const compared = { ...task, checked: [checked(f, { state: 'ok' }), checked(other, { state: 'truncated', missing: 1.2 * GB })] }
  const refused = { ...task, action: 'move', error: say('ai_move_space', { need: '13.6', free: '4.2' }) }
  const header = (file) => {
    const { arch, quant, params, layers, context, experts, role, template } = file.head ?? f.head
    const mixed = experts > 0
    return {
      version: 3,
      role,
      parts: file.files.length,
      bytes: file.bytes,
      arch,
      name: `${file.name} (converted from the original weights)`,
      author: 'Qwen',
      license: 'apache-2.0',
      quant,
      bits: 4.89,
      model: { params, layers, embd: 4096, heads: 32, vocab: 151_936, context, keys: 0, windowKeys: 0, window: mixed ? 0 : 4096, state: 0, experts, expertsUsed: mixed ? 4 : 0, active: mixed ? 5.1e9 : 0, expertShare: mixed ? 0.96 : 0, lookupShare: 0, native: mixed },
      kvHeads: role === 'embedding' ? null : [mixed ? 8 : 4, 8],
      feedForward: 12_288,
      tokenizer: 'gpt2 (qwen2)',
      chatTemplate: template ? 4116 : null,
      kinds: [['Q4_K', 217, file.bytes * 0.91], ['Q6_K', 36, file.bytes * 0.08], ['F32', 146, file.bytes * 0.01]],
    }
  }
  return {
    'ai.file': () => (busy ? moving : laptop ? compared : refused),
    'ai.commands': (_, a) => {
      const file = files.find((x) => x.path === a?.options?.model) ?? f
      const l = { model: file.path, name: file.name, port: 9931, context: 8192, gpuLayers: laptop ? 27 : 37, layers: 37, cpuMoe: file.head?.experts ? 14 : 0, threads: 8, batchThreads: 16, cache: 'q8', flash: true, backend: 'cuda', label: 'CUDA 12.4', tag: 'b10240' }
      const program = (exe) => `& 'C:\\Users\\José da Silva\\AppData\\Local\\alkaline\\llama\\${exe}'`
      const common = `-m '${file.path}' -c 8192 -ngl ${l.gpuLayers}${l.cpuMoe ? ` -ncmoe ${l.cpuMoe}` : ''} -t 8 -tb 16 -fa on -ctk q8_0 -ctv q8_0`
      return {
        launch: l,
        server: `${program('llama-server.exe')} ${common} --host 127.0.0.1 --port 9931`,
        cli: `${program('llama-cli.exe')} ${common}`,
        modelfile: `FROM "${file.path}"\nPARAMETER num_ctx 8192\nPARAMETER num_gpu ${l.gpuLayers}\nPARAMETER num_thread 8\nPARAMETER temperature 0.7\nPARAMETER top_p 0.95\nPARAMETER top_k 40\nPARAMETER min_p 0.05\nPARAMETER repeat_penalty 1.1\nSYSTEM \"\"\"Answer in short sentences, always in the language of the question.\"\"\"\n`,
        ollama: `$env:OLLAMA_FLASH_ATTENTION = '1'\n$env:OLLAMA_KV_CACHE_TYPE = 'q8_0'\nollama create qwen3-8b-instruct-q4-k-m -f .\\Modelfile\nollama run qwen3-8b-instruct-q4-k-m`,
      }
    },
    'ai.inspect': (_, a) => {
      const file = files.find((x) => x.path === a?.path) ?? f
      return { info: header(file), parts: file.files.map((path) => ({ path, bytes: file.bytes / file.files.length, integrity: { state: 'ok' } })) }
    },
  }
}

/** The drivers, the modes of the PC and the guide that solves problems. */
function care(base, name, { say, laptop, gpu, model }) {
  const old = name === 'locked' || name === 'missing'
  const asleep = name === 'off'
  const accelerator = (id, version, detail = null) => ({ id, present: Boolean(version ?? detail), asleep: false, version, detail })
  const vulkan = { name: 'Vulkan', min: '1.2', ok: true }
  const mode = (now, more) => ({ mode: now, since: now === 'off' ? null : Date.now() - 47 * MIN, closed: [], notes: [], curves: [], elevated: true, ...more })
  const modes = {
    remote: mode('off', { curves: base['fans.status']({}).curves.map(({ id, name }) => ({ id, name })) }),
    loading: mode('dedicated', { closed: ['chrome.exe', 'Discord.exe', 'steamwebhelper.exe'], notes: [say('ai_mode_kept', { names: 'Adobe Photoshop 2026, Visual Studio Code' })] }),
    locked: mode('quiet', { elevated: false }),
  }
  const fix = (state, about, text, args, tab = null) => ({ state, title: say(`ai_fix_${about}_title`), text: say(`ai_fix_${text}`, args), tab })
  const problems = {
    memory: [
      fix('bad', 'apps', 'apps_bad', { used: '4.6 GB', total: '6 GB' }, 'ai.engines'),
      fix('bad', 'size', 'size_split', { name: model, need: '6.6 GB', free: '1.4 GB' }, 'ai.readiness'),
      fix('bad', 'layers', 'layers_bad', { count: 36, fit: 21 }, 'ai.engines'),
      fix('ok', 'context', 'context_ok', { tokens: '8,192', size: '0.6 GB' }),
      fix('ok', 'flash', 'flash_ok'),
    ],
    slow: [
      fix('bad', 'card', 'card_part', { part: 65 }, 'ai.readiness'),
      fix('unknown', 'spill', 'server_off', {}, 'ai.engines'),
      fix('ok', 'threads', 'threads_ok', { used: 6, fast: 6 }),
      fix('bad', 'power', 'power_bad'),
      fix('bad', 'limits', 'limits_bad', { reason: say('limit_thermal') }, 'hw.throttling'),
      fix('ok', 'speed', 'speed_ok', { now: 31.8, low: 28, high: 41 }),
    ],
    garbled: [
      fix('ok', 'template', 'template_ok'),
      fix('ok', 'bits', 'bits_ok', { bits: '4.9' }),
      fix('unknown', 'file', 'files_elsewhere', { model }, 'ai.models'),
      fix('ok', 'sampling', 'sampling_ok', { temperature: '0.70', penalty: '1.00' }),
    ],
    stuck: [
      fix('ok', 'engine', 'engine_ok', { name: 'Ollama', address: '127.0.0.1:11434' }),
      fix('bad', 'drive', 'drive_hdd', { letter: 'E:' }, 'ai.models'),
      fix('ok', 'ram', 'ram_ok', { need: '2.3 GB', free: '6.9 GB' }),
      fix('ok', 'port', 'port_ok', { port: 9931 }),
    ],
  }
  return {
    'ai.accelerators': (r) => ({
      ...r,
      items: [
        asleep ? { ...accelerator('cuda', null), present: true, asleep } : accelerator('cuda', old ? '12.7' : '13.1', say('ai_compute', { version: laptop ? '8.6' : '12.0' })),
        accelerator('vulkan', '1.4.341.0'),
        accelerator('rocm', null),
        accelerator('directml', '1.15.4.0'),
        accelerator('opencl', '3.0.6.0'),
        accelerator('npu', null, laptop ? 'Intel(R) AI Boost Neural Processing Unit' : null),
      ],
      cpu: ['AVX2', 'FMA3', 'F16C', ...(laptop ? [] : ['AVX-512']), 'VNNI'],
      missing: laptop ? ['AVX-512'] : [],
      drivers: [
        { gpu, version: old ? '566.36' : '580.97', needs: [{ name: 'CUDA 13', min: '580', ok: !old }, { name: 'CUDA 12', min: '551.61', ok: true }, vulkan], newer: laptop ? '591.86' : null },
        ...(laptop ? [{ gpu: 'Intel(R) Iris(R) Xe Graphics', version: '31.0.101.5592', needs: [vulkan], newer: null }] : []),
      ],
    }),
    'ai.mode': () => modes[name] ?? mode('off'),
    'ai.trouble': (_, a) => problems[a?.problem] ?? [],
  }
}
