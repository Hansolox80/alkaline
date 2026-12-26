import { describe, expect, it } from 'vitest'
import { facts } from '@/lib/format'
import type { AiListed, AiRuntime, AiRuntimes } from '@/types/ai'
import { choices, doing, firstOf, inMemory, listed, noModel, sameTarget, speaker, stateOf } from './runtimes'

/** The key and its values, instead of the text of a language. */
const t = ((key: string, vars?: Record<string, string | number>) => [key, ...Object.values(vars ?? {})].join('|')) as never

const listing = (name: string, more: Partial<AiListed> = {}): AiListed => ({ name, size: null, params: null, quant: null, context: null, ...more })

const row = (id: AiRuntime['id'], more: Partial<AiRuntime> = {}): AiRuntime => ({
  id,
  name: { ollama: 'Ollama', lmstudio: 'LM Studio', llama: 'llama.cpp', vllm: 'vLLM' }[id as string] ?? id,
  state: 'off',
  installed: false,
  running: false,
  address: null,
  usual: null,
  typed: false,
  remote: false,
  url: null,
  version: null,
  models: [],
  loaded: [],
  model: null,
  hasKey: false,
  starts: false,
  frees: false,
  help: null,
  page: null,
  ...more,
})

const ollama = row('ollama', {
  state: 'on',
  installed: true,
  models: [listing('llama3.1:8b', { params: '8.0B', quant: 'Q4_K_M', size: 4_900_000_000 }), listing('qwen3.5:9b')],
  loaded: [{ name: 'qwen3.5:9b', size: 7e9, vram: 5e9, context: 8192 }],
  model: 'qwen3.5:9b',
})
const all: AiRuntimes = { chosen: null, active: 'ollama', rows: [ollama, row('lmstudio', { installed: true }), row('vllm'), row('custom'), row('llama')] }

describe('active engine', () => {
  it('the automatic choice says which one it chose', () => {
    const [auto, ...rest] = choices(t, all)
    expect(auto).toMatchObject({ value: '', label: 'ai.rt.autoOf|Ollama' })
    expect(rest.map((o) => [o.value, o.group])).toEqual([
      ['ollama', 'ai.rt.here'],
      ['lmstudio', 'ai.rt.here'],
      ['vllm', 'ai.rt.others'],
      ['custom', 'ai.rt.others'],
      ['llama', 'ai.rt.others'],
    ])
  })

  it('nobody found leaves the automatic choice without a name', () => {
    const none = choices(t, { chosen: null, active: null, rows: [row('ollama'), row('llama')] })
    expect(none[0]!.label).toBe('ai.rt.auto')
  })

  it('an empty list says whether the program has no model or only is off', () => {
    expect(noModel(t, { ...ollama, models: [] })).toBe('ai.to.none')
    expect(noModel(t, row('ollama', { installed: true }))).toBe(facts(['Ollama', 'ai.rt.off']))
    expect(noModel(t, row('vllm', { state: 'locked' }))).toBe(facts(['vLLM', 'ai.rt.locked']))
    // The files of llama.cpp are found without opening it.
    expect(noModel(t, row('llama', { installed: true }))).toBe('ai.to.none')
    expect(noModel(t, null)).toBe('ai.to.none')
  })

  it('an address typed by the person counts as here', () => {
    const typed = choices(t, { ...all, rows: [row('vllm', { typed: true, address: '192.168.0.9:8000' })] })
    expect(typed[1]!.group).toBe('ai.rt.here')
  })

  it('the models in the memory come first, with what tells one from the other', () => {
    expect(listed(ollama).map((o) => [o.model, o.label])).toEqual([
      ['qwen3.5:9b', 'qwen3.5:9b'],
      ['llama3.1:8b', 'llama3.1:8b · Q4_K_M · 4.6\u00a0GB'],
    ])
  })

  it('the size in parameters appears only when the name does not say it', () => {
    const label = (name: string) => listed(row('lmstudio', { models: [listing(name, { params: '8.2B', quant: 'Q4_K_M' })] }))[0]!.label
    expect(label('qwen3-8b')).toBe('qwen3-8b · Q4_K_M')
    expect(label('smollm2:135m')).toBe('smollm2:135m · Q4_K_M')
    expect(label('mistral-nemo')).toBe('mistral-nemo · 8.2B · Q4_K_M')
    expect(label('phi4:latest')).toBe('phi4:latest · 8.2B · Q4_K_M')
  })

  it('starts with the last model used, or with the first of the list when it is gone', () => {
    expect(firstOf(ollama)).toEqual({ runtime: 'ollama', model: 'qwen3.5:9b' })
    expect(firstOf({ ...ollama, model: 'deleted:1b' })).toEqual({ runtime: 'ollama', model: 'qwen3.5:9b' })
    expect(firstOf(row('ollama', { state: 'on' }))).toBeNull()
    // KoboldCpp with a password hides the name of the model, and it still answers.
    expect(firstOf(row('koboldcpp', { state: 'on', model: 'hidden' }))).toEqual({ runtime: 'koboldcpp', model: 'hidden' })
  })

  it('tells how much of the model is on the card', () => {
    expect(inMemory(t, { name: 'a', size: 7e9, vram: 7e9, context: null })).toBe('ai.rt.onCard|6.5 GB')
    expect(inMemory(t, { name: 'a', size: 7e9, vram: 5e9, context: null })).toBe('ai.rt.divided|4.7|6.5 GB')
    expect(inMemory(t, { name: 'a', size: 7e9, vram: 0, context: null })).toBe('ai.rt.inRam|6.5 GB')
    // Both numbers in the same unit: "0.3 of 419 MB" would say another thing.
    expect(inMemory(t, { name: 'a', size: 439_835_687, vram: 268_959_744, context: null })).toBe('ai.rt.divided|257|419 MB')
    expect(inMemory(t, { name: 'a', size: null, vram: null, context: null })).toBeNull()
  })

  it('says the state in one word', () => {
    expect(stateOf(t, ollama)).toBe('ai.rt.on')
    expect(stateOf(t, row('jan', { state: 'locked' }))).toBe('ai.rt.locked')
    expect(stateOf(t, row('jan', { running: true }))).toBe('ai.rt.serverOff')
    expect(stateOf(t, row('jan'))).toBe('ai.rt.off')
    // The one of alkaline doesn't have to be turned on.
    expect(stateOf(t, row('llama', { installed: true }))).toBe('ai.rt.standby')
    expect(stateOf(t, row('llama'))).toBe('ai.rt.absent')
  })

  it('tells what it is doing in one line', () => {
    const on = row('ollama', { state: 'on', version: '0.21.3', models: [listing('a'), listing('b')] })
    expect(doing(t, on)).toBe('0.21.3 · ai.rt.models|2')
    // What is in the memory matters more than the rest.
    expect(doing(t, ollama)).toBe('ai.rt.open|qwen3.5:9b · ai.rt.divided|4.7|6.5\u00a0GB')
    const two = [{ name: 'a', size: 2 ** 30, vram: 2 ** 30, context: null }, { name: 'b', size: null, vram: null, context: null }]
    expect(doing(t, { ...on, loaded: two })).toBe('ai.rt.open|a · ai.rt.onCard|1\u00a0GB, b')
    // The screens with a list of what is in the memory don't repeat it here.
    expect(doing(t, ollama, false)).toBe('ai.rt.models|2')
    expect(doing(t, row('llama', { installed: true }))).toBe('ai.rt.onDemand')
    expect(doing(t, row('jan'))).toBe('')
  })

  it('compares who answers', () => {
    expect(sameTarget({ file: 'a' }, { file: 'a' })).toBe(true)
    expect(sameTarget({ runtime: 'ollama', model: 'a' }, { runtime: 'lmstudio', model: 'a' })).toBe(false)
    expect(sameTarget(null, { file: 'a' })).toBe(false)
  })

  it('names who answers without the folder of the file', () => {
    expect(speaker({ file: 'D:\\models\\Olá-8B.gguf' })).toBe('Olá-8B')
    expect(speaker({ runtime: 'ollama', model: 'qwen3.5:9b' })).toBe('qwen3.5:9b')
  })
})
