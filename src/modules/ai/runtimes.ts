import type { I18n } from '@/i18n'
import { facts, mem, memPart, size } from '@/lib/format'
import { kept } from '@/lib/patch'
import { createStore, useStore } from '@/lib/store'
import type { AiLoaded, AiRuntime, AiRuntimes, AiTarget, RuntimeId, ServerKind } from '@/types/ai'

/** Who answers: a file that alkaline opens, or a model of another program. */
export type Target = { file: string } | AiTarget

/** Names of the servers of AI, the same in every language. */
export const SERVERS: Record<ServerKind, string> = {
  ollama: 'Ollama',
  lmstudio: 'LM Studio',
  llama: 'llama.cpp',
  koboldcpp: 'KoboldCpp',
  gpt4all: 'GPT4All',
  vllm: 'vLLM',
  comfyui: 'ComfyUI',
  webui: 'Stable Diffusion WebUI',
  openwebui: 'Open WebUI',
  textgen: 'TextGen',
  lemonade: 'Lemonade',
  invokeai: 'InvokeAI',
  sillytavern: 'SillyTavern',
  openai: 'OpenAI API',
  other: '?',
}

export const fileName = (path: string) => path.split(/[\\/]/).at(-1) ?? path

/** The programs that can run the models. The bar at the top of each screen keeps them up to date. */
const runtimes = createStore<AiRuntimes | null>(null)

export const setRuntimes = (now: AiRuntimes) => runtimes.set((before) => kept(before ?? undefined, now))

export const useRuntimes = () => useStore(runtimes)

const find = (all: AiRuntimes | null) => all?.rows.find((r) => r.id === all.active) ?? null

/** The program in use. `null` = this PC has none, or nobody asked yet. */
export const useRuntime = (): AiRuntime | null => find(useStore(runtimes))

/** The list of the selector: the automatic choice, who is on this PC and who could be. */
export function choices(t: I18n['t'], all: AiRuntimes): { value: RuntimeId | ''; label: string; group?: string }[] {
  const auto = all.chosen === null ? find(all) : null
  const here = (r: AiRuntime) => r.installed || r.typed || r.state !== 'off'
  const of = (rows: AiRuntime[], group: string) => rows.map((r) => ({ value: r.id, label: r.name, group }))
  return [
    { value: '', label: auto ? t('ai.rt.autoOf', { name: auto.name }) : t('ai.rt.auto') },
    ...of(all.rows.filter(here), t('ai.rt.here')),
    ...of(all.rows.filter((r) => !here(r)), t('ai.rt.others')),
  ]
}

export function stateOf(t: I18n['t'], r: AiRuntime): string {
  if (r.id === 'llama' && r.state === 'off') return t(r.installed ? 'ai.rt.standby' : 'ai.rt.absent')
  if (r.state === 'off') return t(r.running ? 'ai.rt.serverOff' : 'ai.rt.off')
  return t(`ai.rt.${r.state}`)
}

/** What an empty list of models says. A program that is off doesn't tell which ones it has. */
export const noModel = (t: I18n['t'], r: AiRuntime | null): string => (r && r.id !== 'llama' && r.state !== 'on' ? facts([r.name, stateOf(t, r)]) : t('ai.to.none'))

/** Where a model in the memory is. `null` = the program doesn't say. */
export function inMemory(t: I18n['t'], l: AiLoaded): string | null {
  if (l.vram === null) return l.size === null ? null : mem(l.size)
  if (l.vram === 0) return l.size === null ? null : t('ai.rt.inRam', { size: mem(l.size) })
  // Ollama counts a little differently in each of the two numbers.
  return l.size !== null && l.vram < l.size * 0.99 ? t('ai.rt.divided', { vram: memPart(l.vram, l.size), size: mem(l.size) }) : t('ai.rt.onCard', { size: mem(l.vram) })
}

/** What the program has at the moment, in one line: the models in the memory, or how many it could open. */
export function doing(t: I18n['t'], r: AiRuntime, memory = true): string {
  if (r.id === 'llama' && r.state === 'off') return r.installed ? t('ai.rt.onDemand') : ''
  if (r.state !== 'on') return ''
  if (memory && r.loaded.length) return t('ai.rt.open', { list: r.loaded.map((l) => facts([l.name, inMemory(t, l)])).join(', ') })
  return facts([r.version, r.models.length > 0 && t('ai.rt.models', { count: r.models.length })])
}

/** "qwen3:8b" and "smollm2:135m" already tell how many parameters they have. */
const tellsParams = (name: string) => /(^|[^a-z0-9.])\d+(\.\d+)?[bm]([^a-z0-9]|$)/i.test(name)

/** The models of a program: the ones in its memory come first. */
export function listed(r: AiRuntime): { model: string; label: string }[] {
  const open = (name: string) => r.loaded.some((l) => l.name === name)
  return [...r.models]
    .sort((a, b) => Number(open(b.name)) - Number(open(a.name)))
    .map((m) => ({ model: m.name, label: facts([m.name, !tellsParams(m.name) && m.params, m.quant, m.size && size(m.size)]) }))
}

/** The model that answers when nobody chose yet. */
export function firstOf(r: AiRuntime): AiTarget | null {
  const list = listed(r)
  const model = list.length && !list.some((m) => m.model === r.model) ? list[0]!.model : r.model
  return model ? { runtime: r.id, model } : null
}

export const idOf = (x: Target) => ('file' in x ? `f|${x.file}` : `r|${x.runtime}|${x.model ?? ''}`)

export const sameTarget = (a: Target | null, b: Target | null) => a !== null && b !== null && idOf(a) === idOf(b)

/** Short name of who answers, for whoever isn't in a list. */
export const speaker = (x: Target) => ('file' in x ? fileName(x.file).replace(/\.gguf$/i, '') : (x.model ?? ''))
