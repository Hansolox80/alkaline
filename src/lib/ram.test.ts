import { afterEach, describe, expect, it } from 'vitest'
import { loadLang } from '@/i18n'
import type { Dimm, SystemInfo } from '@/types/ipc'
import { plain } from './format'
import { programName, ramChannels, ramModel, ramSlots, ramStatus } from './ram'

const GB = 1024 ** 3
const dimm = (size: number | null) => ({ size: size && size * GB }) as Dimm
type Memory = SystemInfo['memory']
const pc = (sizes: (number | null)[], memory: Partial<Memory> = {}) => ({
  smbios: { memory: sizes.map(dimm) } as SystemInfo['smbios'],
  memory: { total: 15.7 * GB, installed: 16 * GB, kind: 'DDR4', configured: 3200, channels: 2, mode: 'rated', timings: [], ...memory } as Memory,
})
const spd = (text: string) => ({ slot: 'A', text })

afterEach(() => loadLang('en'))

describe('memory of the dashboard', () => {
  it('describes the kit the way it is sold', () => {
    expect(plain(ramModel(pc([8, 8])))).toBe('2×8 GB DDR4 · 3200 MT/s')
    expect(plain(ramModel(pc([16, null, 16, null], { kind: 'DDR5', configured: 6000 })))).toBe('2×16 GB DDR5 · 6000 MT/s')
    expect(plain(ramModel(pc([8, 16])))).toBe('16 GB + 8 GB DDR4 · 3200 MT/s')
    expect(plain(ramModel(pc([8, 8, 4])))).toBe('2×8 GB + 4 GB DDR4 · 3200 MT/s')
  })
  it('shows the total when there are no modules to count', () => {
    // Soldered memory appears as eight chips of 2 GB.
    const soldered = pc(Array<number>(8).fill(2), { kind: 'LPDDR5', configured: 6400, channels: 8 })
    expect(plain(ramModel(soldered))).toBe('16 GB LPDDR5 · 6400 MT/s')
    expect(ramSlots(soldered)).toBeNull()
    expect(plain(ramModel(pc([], { kind: null, configured: null, installed: 0 })))).toBe('16 GB')
  })
  it('counts channels and slots', async () => {
    expect(ramChannels(pc([8], { channels: 1 }))).toBe('Single Channel')
    expect(ramChannels(pc([8, 8]))).toBe('Dual Channel')
    expect(ramChannels(pc([8, 8], { channels: null }))).toBeNull()
    expect(ramSlots(pc([8, null, 8, null]))).toBe('2/4 slots')
    expect(ramSlots(pc([]))).toBeNull()
    await loadLang('pt-BR')
    expect(ramChannels(pc([8, 8, 8], { channels: 3 }))).toBe('3 canais')
  })
  it('only shows the recorded latency when it is the one in use', () => {
    const timings = [spd('22-22-22-52 @ 3200 MT/s (JEDEC)'), spd('22-22-22-52 @ 3200 MT/s (JEDEC)')]
    expect(ramStatus(pc([8, 8], { timings }))?.text).toBe('CL22')
    // With XMP on, the timings in use are others, and nobody reports them.
    expect(ramStatus(pc([8, 8], { timings, configured: 3600, mode: 'profile' }))?.text).toBe('XMP/EXPO active')
    expect(ramStatus(pc([8, 8], { timings: [spd('?')] }))?.text).toBe('Rated speed')
    expect(ramStatus(pc([8, 8], { mode: 'base' }))).toMatchObject({ text: 'Base speed', warn: true })
    expect(ramStatus(pc([8, 8], { mode: null }))).toBeNull()
  })
})

describe('name of a program', () => {
  it('is the one that the program gives itself, or the file without its extension', () => {
    expect(programName({ name: 'chrome.exe', title: 'Google Chrome' })).toBe('Google Chrome')
    expect(programName({ name: 'Discord.exe', title: null })).toBe('Discord')
    expect(programName({ name: 'Registry', title: null })).toBe('Registry')
  })
})
