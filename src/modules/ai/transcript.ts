import type { AiMessage, AiStats } from '@/types/ai'

export interface Turn {
  role: 'user' | 'assistant'
  content: string
  thinking?: string
  /** Whether the person let the model reason. */
  think?: boolean
  /** Model that answered. */
  name?: string
  stats?: AiStats
  /** Size of the conversation, in tokens. */
  context?: number | null
  /** Bytes in use on the card at the end of the answer. */
  vram?: number | null
  error?: string
}

/** What the model needs to know of the conversation so far. */
export function history(turns: readonly Turn[]): AiMessage[] {
  const out: AiMessage[] = []
  for (let i = 0; i + 1 < turns.length; i += 2) {
    const [question, answer] = [turns[i]!, turns[i + 1]!]
    if (answer.content.trim()) out.push({ role: 'user', content: question.content }, { role: 'assistant', content: answer.content })
  }
  return out
}

type Said = Pick<Turn, 'content' | 'thinking' | 'stats' | 'context' | 'error'>

/** How much of the context is taken after an answer, from 0 to 1. */
export const taken = (x?: Said): number => (x?.stats && x.context ? ((x.stats.prompt ?? 0) + (x.stats.tokens ?? 0)) / x.context : 0)

/** What is missing in an answer: its end, the whole of it because the reasoning used every token, or everything. */
export function ending(x: Said): 'cut' | 'cutThinking' | 'nothing' | null {
  // An error and a full context have their own warnings.
  if (x.error || taken(x) > 0.99) return null
  const empty = !x.content.trim()
  if (x.stats?.end === 'length') return empty && x.thinking?.trim() ? 'cutThinking' : 'cut'
  return empty && x.stats?.end !== 'stopped' ? 'nothing' : null
}

interface Words {
  title: string
  you: string
  foot: string
  /** The numbers of an answer, in one line. */
  numbers: (t: Turn) => string
}

export function toMarkdown(turns: readonly Turn[], w: Words): string {
  const parts = turns.flatMap((x) => {
    const numbers = x.role === 'assistant' ? w.numbers(x) : ''
    return [`## ${x.role === 'user' ? w.you : (x.name ?? '')}`, x.content.trim(), x.error ? `> ${x.error}` : '', numbers && `*${numbers}*`].filter(Boolean)
  })
  return [`# ${w.title}`, ...parts, '---', w.foot].join('\n\n') + '\n'
}

/** The same with every number, for other programs. */
export const toJson = (kind: 'chat' | 'arena', data: object, now = Date.now()): string => JSON.stringify({ app: 'alkaline', kind, exportedAt: new Date(now).toISOString(), ...data }, null, 2)
