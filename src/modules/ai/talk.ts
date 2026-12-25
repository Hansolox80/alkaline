import { t } from '@/i18n'
import { api, errorText } from '@/lib/ipc'
import { createStore } from '@/lib/store'
import type { AiMessage, AiServer, AiTarget } from '@/types/ai'
import { setAi } from './shared'
import { history, type Turn } from './transcript'

/** Who answers: a file that alkaline opens, or a model of a server that is already on. */
export type Target = { file: string } | { server: AiTarget }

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

const nap = (ms: number) => new Promise((r) => setTimeout(r, ms))
let stopping = false

/** Opens the file in the managed server, unless it's already there. */
async function open(file: string): Promise<AiTarget | null> {
  const at = (s: AiServer): AiTarget => ({ port: s.launch!.port, kind: 'llama', model: null })
  let s = await api('ai.server')
  const there = s.launch?.model === file
  if (s.phase === 'ready' && there) return at(s)
  const { server } = await api('ai.settings')
  if (server.model !== file) setAi(await api('ai.save', { server: { ...server, model: file, gpuLayers: null, cpuMoe: null } }))
  if (s.phase !== 'loading' || !there) s = await api('ai.serverStart', { message: true })
  while (s.phase === 'loading') {
    await nap(400)
    if (stopping) return null
    s = await api('ai.server')
  }
  if (s.phase !== 'ready') throw new Error(s.error ?? t('ai.server.failed'))
  return at(s)
}

/** Asks and follows the answer until its end. The screen may close in the meantime. */
export async function send(text: string, to: Target, name: string): Promise<void> {
  const before = talk.get()
  if (before.phase !== 'idle') return
  stopping = false
  talk.set({ ...before, phase: 'opening', reading: null, turns: [...before.turns, { role: 'user', content: text }, { role: 'assistant', content: '', name }] })
  const answer = (change: (a: Turn) => Turn) => talk.set((s) => ({ ...s, turns: [...s.turns.slice(0, -1), change(s.turns.at(-1)!)] }))
  try {
    const server = 'file' in to ? await open(to.file) : to.server
    if (!server || stopping) return
    const system: AiMessage[] = before.system ? [{ role: 'system', content: before.system }] : []
    const { sampling } = await api('ai.settings')
    answer((a) => ({ ...a, think: sampling.think }))
    let r = await api('ai.ask', { server, messages: [...system, ...history(before.turns), { role: 'user', content: text }] })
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
export async function again(to: Target, name: string): Promise<void> {
  const s = talk.get()
  const question = s.turns.at(-2)
  if (s.phase !== 'idle' || !question) return
  talk.set({ ...s, turns: s.turns.slice(0, -2) })
  await send(question.content, to, name)
}

/** Starts another conversation, with the instructions of the person or with others. */
export function fresh(system: string | null = null): void {
  if (talk.get().phase === 'idle') talk.set({ ...EMPTY, system })
}
