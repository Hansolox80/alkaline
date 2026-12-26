import { beforeAll, describe, expect, it } from 'vitest'
import { loadLang } from '@/i18n'
import type { GameProfile } from '@/types/ipc'
import { summary } from './summary'

const none: GameProfile = { id: 1, name: 'Game', exe: 'C:\\Games\\game.exe', enabled: true, power: null, close: [], reopen: false, overlay: false, gpu: null, fanCurve: null, rgb: null }
const known = { plans: [{ guid: 'high', name: 'High performance', active: false }], curves: [{ id: 3, name: 'Quiet' }], lights: [{ id: 2, name: 'Night' }] }

describe('summary of a profile', () => {
  beforeAll(() => loadLang('en'))

  it('says each thing that changes, in words', () => {
    const all = { ...none, power: 'high', gpu: 'max' as const, fanCurve: 3, rgb: 2, overlay: true, close: ['chrome.exe', 'C:\\Tools\\Sync.EXE'] }
    expect(summary(all, known)).toBe('High performance power plan, GPU at the maximum level, fans on the Quiet curve, lights on the Night preset, turns on the overlay, closes chrome, Sync')
  })

  it('tells what no longer exists', () => {
    expect(summary({ ...none, power: 'gone', fanCurve: 9, rgb: 9 }, known)).toBe('A power plan that no longer exists, fans on a curve that was deleted, lights on a preset that was deleted')
  })

  it('says that nothing changes', () => {
    expect(summary(none, known)).toBe('No adjustments chosen')
  })
})
