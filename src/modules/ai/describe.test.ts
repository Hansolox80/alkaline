import { describe, expect, it } from 'vitest'
import type { AiCard, AiFit, AiMedia, AiTask } from '@/types/ai'
import { attention, linesFor } from './describe'

const card = (id: string, tasks: AiTask[], rank: number, fit: AiFit): AiCard =>
  ({ id, name: id, maker: 'M', license: 'MIT', tasks, rank, billions: 8, best: 0, files: [{ quant: 'Q4_K_M', bytes: 5e9, plan: { fit, tokens: null } }] }) as unknown as AiCard
const media = {
  images: [{ id: 'flux', name: 'FLUX', maker: 'BFL', license: 'X', best: null, formats: [{ id: 'FP16', bytes: 9e9, fit: 'no' }, { id: 'Q4_K_M', bytes: 4e9, fit: 'split' }] }],
  audio: ['tiny', 'large'].map((id) => ({ id, name: id, best: 'FP16', formats: [{ id: 'FP16', bytes: 1e8, fit: 'gpu' }] })),
} as unknown as AiMedia

describe('recommended models', () => {
  const cards = [card('small', ['chat'], 10, 'gpu'), card('huge', ['chat'], 90, 'no'), card('good', ['chat'], 40, 'gpu'), card('half', ['chat'], 60, 'split'), card('other', ['code'], 99, 'gpu')]

  it('come with what runs best here first, and then the most capable', () => {
    expect(linesFor('chat', cards, undefined).map((l) => l.id)).toEqual(['good', 'small', 'half', 'huge'])
  })

  it('include the models that draw and that listen', () => {
    // Without a format that fits on the card, the smallest one shows.
    expect(linesFor('image', cards, media)).toMatchObject([{ id: 'flux', fit: 'split', file: expect.stringContaining('Q4_K_M') as string }])
    expect(linesFor('audio', cards, media).map((l) => l.id)).toEqual(['large', 'tiny'])
    expect(linesFor('chat', cards, media)).toHaveLength(4)
  })
})

describe('attention heads', () => {
  it('say how many share the same keys and values', () => {
    expect(attention(32, [8, 8])).toEqual({ kv: '8', ratio: 4 })
    // One for each head: nothing is shared.
    expect(attention(32, [32, 32])).toEqual({ kv: '32', ratio: null })
    // It changes from one layer to another.
    expect(attention(32, [4, 8])).toEqual({ kv: '4–8', ratio: null })
    expect(attention(0, [8, 8])).toBeNull()
    expect(attention(32, null)).toBeNull()
  })
})
