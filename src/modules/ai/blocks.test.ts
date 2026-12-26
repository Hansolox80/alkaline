import { describe, expect, it } from 'vitest'
import { inline, parse } from './blocks'

describe('answers of the models', () => {
  it('separates paragraphs, titles and lists', () => {
    expect(parse('# Plan\nFirst line\nsecond line\n\nAnother one\n- a\n- b\n  still b\n1. one\n2) two')).toEqual([
      { kind: 'title', text: 'Plan' },
      { kind: 'text', text: 'First line\nsecond line' },
      { kind: 'text', text: 'Another one' },
      { kind: 'list', ordered: false, start: 1, items: [{ depth: 0, text: 'a' }, { depth: 0, text: 'b\nstill b' }] },
      { kind: 'list', ordered: true, start: 1, items: [{ depth: 0, text: 'one' }, { depth: 0, text: 'two' }] },
    ])
  })

  it('keeps the numbers of a list that is interrupted by code', () => {
    const blocks = parse('1. Open the terminal\n\n```powershell\nipconfig /all\n```\n\n2. Read the answer')
    expect(blocks.map((b) => b.kind)).toEqual(['list', 'code', 'list'])
    expect(blocks[1]).toEqual({ kind: 'code', lang: 'powershell', text: 'ipconfig /all' })
    expect(blocks[2]).toMatchObject({ start: 2 })
  })

  it('knows the depth of the items', () => {
    expect(parse('- a\n    - b\n- c')).toEqual([{ kind: 'list', ordered: false, start: 1, items: [{ depth: 0, text: 'a' }, { depth: 1, text: 'b' }, { depth: 0, text: 'c' }] }])
  })

  it('shows code that is still being written', () => {
    expect(parse('Look:\n```rust\nfn main() {\n    // # not a title')).toEqual([
      { kind: 'text', text: 'Look:' },
      { kind: 'code', lang: 'rust', text: 'fn main() {\n    // # not a title' },
    ])
  })

  it('reads tables', () => {
    expect(parse('| GPU | VRAM |\n|:---|---:|\n| RTX 3060 | 6 GB |\n| `a|b` | |\n\nEnd')).toEqual([
      { kind: 'table', head: ['GPU', 'VRAM'], sides: ['left', 'right'], rows: [['RTX 3060', '6 GB'], ['`a|b`', '']] },
      { kind: 'text', text: 'End' },
    ])
    // Without colons, a column starts at the left, as everything else.
    expect(parse('a | b | c\n--- | :-: | ---\n1 | 2 | 3')).toEqual([{ kind: 'table', head: ['a', 'b', 'c'], sides: ['left', 'center', 'left'], rows: [['1', '2', '3']] }])
    // A single line with a bar is only a text.
    expect(parse('a | b')).toEqual([{ kind: 'text', text: 'a | b' }])
  })

  it('finds the emphasis inside a text', () => {
    expect(inline('Use **bold**, *italic* and `a * b`.')).toEqual([{ text: 'Use ' }, { text: 'bold', style: 'strong' }, { text: ', ' }, { text: 'italic', style: 'em' }, { text: ' and ' }, { text: 'a * b', style: 'code' }, { text: '.' }])
  })

  it("doesn't invent emphasis", () => {
    for (const text of ['2 * 3 * 4', 'my_file_name.txt', 'a ** b', '<b>tag</b>', '**still open']) expect(inline(text)).toEqual([{ text }])
  })
  it('keeps a number and its unit in the same line, except in code', () => {
    expect(inline('Try 850 mV, **not 900 mV**, with `sleep 5 s`.')).toEqual([{ text: 'Try 850\u00a0mV, ' }, { text: 'not 900\u00a0mV', style: 'strong' }, { text: ', with ' }, { text: 'sleep 5 s', style: 'code' }, { text: '.' }])
  })
})
