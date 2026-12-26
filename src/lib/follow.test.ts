import { expect, test } from 'vitest'
import { atEnd } from './follow'

test('someone who scrolled up is left where they are reading', () => {
  const box = { scrollHeight: 1000, clientHeight: 200 }
  expect(atEnd({ ...box, scrollTop: 800 })).toBe(true)
  // The wheel moves a little at the end, and a line that just arrived is still below.
  expect(atEnd({ ...box, scrollTop: 760 })).toBe(true)
  expect(atEnd({ ...box, scrollTop: 600 })).toBe(false)
  // What fits whole has nothing to follow.
  expect(atEnd({ scrollHeight: 100, clientHeight: 200, scrollTop: 0 })).toBe(true)
})
