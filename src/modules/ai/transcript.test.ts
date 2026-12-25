import { describe, expect, it } from 'vitest'
import { history, toJson, toMarkdown, type Turn } from './transcript'

const turns: Turn[] = [
  { role: 'user', content: 'Hi' },
  { role: 'assistant', content: 'Hello!', thinking: 'A greeting', name: 'Qwen3.5-4B' },
  { role: 'user', content: 'Lost' },
  { role: 'assistant', content: '', name: 'Qwen3.5-4B', error: 'The server closed' },
  { role: 'user', content: 'Again?' },
  { role: 'assistant', content: 'Yes', name: 'Gemma 4', stats: { first: 200, speed: 41, reading: null, prompt: 30, tokens: 2, load: null, approx: false, end: 'done' } },
]

describe('the conversation', () => {
  it('sends only questions that have an answer, without the reasoning', () => {
    // Many models refuse two questions in a row.
    expect(history(turns)).toEqual([
      { role: 'user', content: 'Hi' },
      { role: 'assistant', content: 'Hello!' },
      { role: 'user', content: 'Again?' },
      { role: 'assistant', content: 'Yes' },
    ])
  })

  it('becomes a Markdown file with the numbers of each answer', () => {
    const md = toMarkdown(turns, { title: 'Conversation with Gemma 4', you: 'You', foot: 'Everything ran here.', numbers: (t) => (t.stats ? '41 tok/s' : '') })
    expect(md).toBe(
      '# Conversation with Gemma 4\n\n## You\n\nHi\n\n## Qwen3.5-4B\n\nHello!\n\n## You\n\nLost\n\n## Qwen3.5-4B\n\n> The server closed\n\n## You\n\nAgain?\n\n## Gemma 4\n\nYes\n\n*41 tok/s*\n\n---\n\nEverything ran here.\n',
    )
  })

  it('becomes a JSON file that keeps every number', () => {
    const j = JSON.parse(toJson('chat', { turns }, 1_700_000_000_000)) as { app: string; kind: string; exportedAt: string; turns: Turn[] }
    expect(j).toMatchObject({ app: 'alkaline', kind: 'chat', exportedAt: '2023-11-14T22:13:20.000Z' })
    expect(j.turns[5]?.stats?.speed).toBe(41)
    expect(j.turns[1]?.thinking).toBe('A greeting')
  })
})
