import type { AiMessage, AiStats } from '@/types/ai'

export interface Turn {
  role: 'user' | 'assistant'
  content: string
  thinking?: string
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
