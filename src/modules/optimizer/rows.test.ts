import { describe, expect, it } from 'vitest'
import type { TweakPlanned, TweakRow } from '@/types/ipc'
import { isOn, sections, split, TOOLS, type ToolId } from './rows'

const row = (id: TweakRow['id'], more: Partial<TweakRow> = {}): TweakRow => ({
  id,
  group: 'graphics',
  level: 'safe',
  title: id,
  detail: '',
  more: '',
  writes: [],
  choices: [
    { id: 'off', name: 'Off' },
    { id: 'on', name: 'On' },
  ],
  value: 'off',
  note: null,
  fixed: false,
  needsAdmin: false,
  starts: 'now',
  pending: false,
  changed: null,
  ...more,
})
const turbo = row('turbo', {
  group: 'processor',
  level: 'advanced',
  value: 'default',
  choices: [
    { id: 'default', name: 'Default' },
    { id: 'efficient', name: 'Efficient' },
    { id: 'off', name: 'Off' },
  ],
})
const nagle = row('nagle', { group: 'network', level: 'advanced', title: 'Send at once', writes: ['TcpAckFrequency'], value: 'on' })
const rows = [row('game_mode', { title: 'Modo de Jogo', value: 'on' }), turbo, nagle]
const words = (tool: ToolId) => ({ dns: 'Servidores DNS' })[tool as string] ?? tool
const shown = (filter: Parameters<typeof sections>[1], text = '') => sections(rows, filter, text, words).map((s) => [s.group, s.rows.map((r) => r.id), s.tools])

describe('sections', () => {
  it('shows every group, in order, with its tools', () => {
    expect(shown('all')).toEqual([
      ['graphics', ['game_mode'], []],
      ['processor', ['turbo'], []],
      ['memory', [], ['standby', 'trim']],
      ['network', ['nagle'], ['dns', 'cards']],
      ['input', [], ['timer']],
      ['privacy', [], ['integrity', 'services']],
    ])
  })

  it('the filter leaves out the groups that have nothing', () => {
    expect(shown('advanced')).toEqual([
      ['processor', ['turbo'], []],
      ['network', ['nagle'], ['cards']],
      ['privacy', [], ['services']],
    ])
    expect(shown('safe').flatMap((s) => s[1])).toEqual(['game_mode'])
  })

  it('finds by name, without accents, by what it writes in Windows and among the tools', () => {
    expect(shown('all', ' MODO de jógo ')).toEqual([['graphics', ['game_mode'], []]])
    expect(shown('all', 'tcpack')).toEqual([['network', ['nagle'], []]])
    expect(shown('all', 'dns')).toEqual([['network', [], ['dns']]])
    expect(shown('all', 'nothing like this')).toEqual([])
  })

  it('the count is of the whole group, whatever the search shows', () => {
    const network = sections([...rows, row('network_throttling', { group: 'network' })], 'all', 'tcpack', words)[0]!
    expect([network.on, network.total]).toEqual([1, 2])
  })

  it('every tool is in one group', () => {
    const all = Object.values(TOOLS).flat()
    expect(new Set(all).size).toBe(all.length)
  })
})

describe('isOn', () => {
  it('counts what goes beyond how Windows comes', () => {
    expect(rows.map(isOn)).toEqual([true, false, true])
    expect(isOn({ ...turbo, value: 'off' })).toBe(true)
    // Something that isn't any of the choices.
    expect(isOn({ ...turbo, value: null })).toBe(false)
  })
})

describe('split', () => {
  const plan = (id: TweakPlanned['id'], more: Partial<TweakPlanned> = {}): TweakPlanned => ({
    id,
    value: 'on',
    title: id,
    name: 'On',
    lines: [{ what: 'x', place: null, before: '0', after: '1' }],
    reason: null,
    needsAdmin: false,
    starts: 'now',
    ...more,
  })
  const all = [
    plan('game_mode'),
    plan('nagle', { needsAdmin: true, starts: 'restart' }),
    plan('hags', { needsAdmin: true, lines: [] }),
    plan('turbo', { lines: [], reason: 'No turbo here' }),
  ]
  const ids = (l: TweakPlanned[]) => l.map((p) => p.id)

  it('separates what changes from what is already like that and from what this PC does not have', () => {
    const s = split(all, true)
    expect([ids(s.todo), ids(s.locked), ids(s.done), ids(s.out)]).toEqual([['game_mode', 'nagle'], [], ['hags'], ['turbo']])
  })

  it('without Administrator, says what stays out for that reason', () => {
    const s = split(all, false)
    expect([ids(s.todo), ids(s.locked)]).toEqual([['game_mode'], ['nagle']])
  })
})
