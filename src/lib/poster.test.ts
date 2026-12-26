import { afterEach, expect, it, vi } from 'vitest'
import { drawPoster } from './poster'

afterEach(() => vi.unstubAllGlobals())

it('leaves the canvas of a screen that closed empty, as the screen left it', async () => {
  let loaded = () => {}
  const letters = new Promise<void>((r) => (loaded = r))
  vi.stubGlobal('document', { fonts: { load: () => letters } })
  const canvas = { width: 1600, height: 900, getContext: () => expect.fail('drew on it') }
  const drawing = drawPoster(canvas as unknown as HTMLCanvasElement, { brand: 'alkaline', cells: [], foot: '' })
  // What `Canvas` does when its screen closes.
  Object.assign(canvas, { width: 0, height: 0 })
  loaded()
  await drawing
  expect([canvas.width, canvas.height]).toEqual([0, 0])
})
