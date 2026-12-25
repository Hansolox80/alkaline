import { describe, expect, it } from 'vitest'
import type { AiLive } from '@/types/ipc'
import { news } from './ainews'

const server = (x: Partial<AiLive> = {}): AiLive => ({ model: 'm', active: false, speed: null, vram: null, used: 0, context: 4096, hot: false, spilled: false, ...x })

describe('news of the local AI server', () => {
  it('come when something starts, not while it goes on', () => {
    expect(news(server(), server({ hot: true }))).toEqual(['hot'])
    expect(news(server({ hot: true }), server({ hot: true, spilled: true }))).toEqual(['spill'])
    expect(news(server({ hot: true, spilled: true }), server())).toEqual([])
  })

  it('include what was already wrong when the app started to look', () => {
    expect(news(null, server({ spilled: true }))).toEqual(['spill'])
    expect(news(null, server())).toEqual([])
    expect(news(null, null)).toEqual([])
  })

  it('say when the server is gone, whoever closed it', () => {
    expect(news(server({ hot: true }), null)).toEqual(['gone'])
  })
})
