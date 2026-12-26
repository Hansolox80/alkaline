import { useSyncExternalStore } from 'react'
import { t } from '@/i18n'
import { api, errorText } from '@/lib/ipc'
import { go } from '@/lib/nav'
import { createStore } from '@/lib/store'
import type { AiMessage, AiTarget } from '@/types/ai'
import type { Target } from './runtimes'
import { setAi } from './shared'
import { history, type Turn } from './transcript'

export interface Talk {
  turns: Turn[]
  /** Instructions of a conversation opened by another screen, in place of the person's own. */
  system: string | null
  phase: 'idle' | 'opening' | 'reading' | 'writing'
  /** Tokens already read, out of the total. */
  reading: [number, number] | null
}

const EMPTY: Talk = { turns: [], system: null, phase: 'idle', reading: null }

/** The conversation outlives the screen, but not the app: it's never written to the disk. */
export const talk = createStore<Talk>(EMPTY)

/** Who answers in the chat and in the diagnosis of the PC. */
export const target = createStore<Target | null>(null)

/** What the Playground shows. */
export const PLAY = ['chat', 'arena', 'diagnosis', 'commands', 'tokens'] as const
export const playing = createStore<(typeof PLAY)[number]>('chat')

/** Opens the chat with this model. */
export function talkTo(who: Target): void {
  target.set(who)
  playing.set('chat')
  go('ai.playground')
}

/** Someone is answering now. For the screens that don't follow each word. */
export const useTalking = () => useSyncExternalStore(talk.subscribe, () => talk.get().phase !== 'idle')

const nap = (ms: number) => new Promise((r) => setTimeout(r, ms))
let stopping = false

/** Opens the file in the managed server, unless it's already there. */
async function open(file: string): Promise<AiTarget | null> {
  const mine: AiTarget = { runtime: 'llama', model: null }
  let s = await api('ai.server')
  const there = s.launch?.model === file
  if (s.phase === 'ready' && there) return mine
  const { server } = await api('ai.settings')
  if (server.model !== file) setAi(await api('ai.save', { server: { ...server, model: file, gpuLayers: null, cpuMoe: null } }))
  if (s.phase !== 'loading' || !there) s = await api('ai.serverStart', { message: true })
  while (s.phase === 'loading') {
    await nap(400)
    if (stopping) return null
    s = await api('ai.server')
  }
  if (s.phase !== 'ready') throw new Error(s.error ?? t('ai.server.failed'))
  return mine
}

/** Asks and follows the answer until its end. The screen may close in the meantime. */
export async function send(text: string, who: Target, name: string): Promise<void> {
  const before = talk.get()
  if (before.phase !== 'idle') return
  stopping = false
  talk.set({ ...before, phase: 'opening', reading: null, turns: [...before.turns, { role: 'user', content: text }, { role: 'assistant', content: '', name }] })
  const answer = (change: (a: Turn) => Turn) => talk.set((s) => ({ ...s, turns: [...s.turns.slice(0, -1), change(s.turns.at(-1)!)] }))
  try {
    const to = 'file' in who ? await open(who.file) : who
    if (!to || stopping) return
    const system: AiMessage[] = before.system ? [{ role: 'system', content: before.system }] : []
    const { sampling } = await api('ai.settings')
    answer((a) => ({ ...a, think: sampling.think }))
    let r = await api('ai.ask', { to, messages: [...system, ...history(before.turns), { role: 'user', content: text }] })
    for (;;) {
      const now = r
      answer((a) => ({
        ...a,
        content: a.content + now.text,
        thinking: (a.thinking ?? '') + now.thinking,
        stats: now.stats,
        context: now.context,
        vram: now.vram,
        ...(now.error && { error: now.error }),
      }))
      const phase = now.text || now.thinking || talk.get().phase === 'writing' ? 'writing' : 'reading'
      talk.set((s) => ({ ...s, phase, reading: now.reading }))
      if (!now.running) break
      await nap(document.hidden ? 1000 : 120)
      const [seen, thought] = now.have
      r = await api(stopping ? 'ai.stopAnswer' : 'ai.answer', { text: seen, thinking: thought })
    }
  } catch (e) {
    answer((a) => ({ ...a, error: errorText(e) }))
  } finally {
    talk.set((s) => ({ ...s, phase: 'idle', reading: null }))
  }
}

export function stop(): void {
  stopping = true
}

/** Asks the last question again. */
export async function again(who: Target, name: string): Promise<void> {
  const s = talk.get()
  const question = s.turns.at(-2)
  if (s.phase !== 'idle' || !question) return
  talk.set({ ...s, turns: s.turns.slice(0, -2) })
  await send(question.content, who, name)
}

/** Starts another conversation, with the instructions of the person or with others. */
export function fresh(system: string | null = null): void {
  if (talk.get().phase === 'idle') talk.set({ ...EMPTY, system })
}
