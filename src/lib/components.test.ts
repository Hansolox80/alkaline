import { describe, expect, it } from 'vitest'
import type { Component, ComponentsStatus, ComponentTask } from '@/types/ipc'
import { names, speed, stateOf, summary, taskOf } from './components'

const item = (id: Component['id'], state: Component['state'], more: Partial<Component> = {}): Component => ({
  id,
  name: id.toUpperCase(),
  state,
  version: null,
  latest: null,
  pending: state === 'missing',
  bytes: 100,
  admin: true,
  note: null,
  page: 'https://example.com',
  ...more,
})
const task = (id: Component['id'], step: ComponentTask['step']): ComponentTask => ({ id, step, done: 0, total: null, error: null, restart: false, log: [] })

describe('components', () => {
  it('counts what is installed and what is left', () => {
    const s = summary([
      item('pawnio', 'missing'),
      item('webview2', 'installed'),
      item('llama', 'missing', { admin: false, bytes: 500 }),
      // It works: an update is optional and doesn't count as missing.
      item('openrgb', 'outdated'),
      // Too old for what needs it.
      item('vcredist', 'outdated', { pending: true, bytes: 20 }),
      item('sensors', 'blocked'),
    ])
    expect(s).toEqual({ installed: 2, total: 6, pending: ['pawnio', 'llama', 'vcredist'], bytes: 620, admin: true })
    expect(summary([item('llama', 'missing', { admin: false })]).admin).toBe(false)
  })

  it('what waits for a restart is already here, and what is optional is not missing', () => {
    const items = [item('vcredist', 'restart'), item('pawnio', 'installed'), item('llama', 'missing', { pending: false })]
    expect(summary(items)).toMatchObject({ installed: 2, total: 3, pending: [] })
    expect(items.map(stateOf)).toEqual(['restart', 'installed', 'optional'])
    expect(stateOf(item('llama', 'missing'))).toBe('missing')
  })

  it('shows a task while it runs and, later, only if it failed', () => {
    const status = (running: boolean, step: ComponentTask['step']): ComponentsStatus => ({
      running,
      tasks: [task('pawnio', step)],
      items: [item('pawnio', 'missing')],
      online: { checkedMs: null, error: null },
    })
    expect(taskOf(status(true, 'done'), 'pawnio')?.step).toBe('done')
    expect(taskOf(status(false, 'done'), 'pawnio')).toBeUndefined()
    expect(taskOf(status(false, 'failed'), 'pawnio')?.step).toBe('failed')
    expect(taskOf(status(true, 'queued'), 'llama')).toBeUndefined()
    expect(names(status(false, 'failed'), (t) => t.step === 'failed')).toEqual(['PAWNIO'])
  })

  it('measures the speed of a download', () => {
    let s = speed(null, 0, 0)
    expect(s.rate).toBe(0)
    s = speed(s, 1_000_000, 500)
    expect(s.rate).toBe(2_000_000)
    s = speed(s, 1_000_000, 1000)
    expect(s.rate).toBeCloseTo(1_600_000)
    // The next file starts from zero.
    expect(speed(s, 10, 1500).rate).toBe(0)
  })
})
