import { expect, test } from 'vitest'
import type { CleanItem } from '@/types/ipc'
import { isChosen } from './choice'

const item = (more: Partial<CleanItem>): CleanItem => ({ id: 'a', group: 'temp', title: '', detail: '', paths: [], bytes: 1, files: 1, recent: 0, needsAdmin: false, optional: false, ...more })

test('what does not come back only goes when the person chooses it', () => {
  expect(isChosen(item({}), {})).toBe(true)
  expect(isChosen(item({}), { a: false })).toBe(false)
  expect(isChosen(item({ optional: true }), {})).toBe(false)
  expect(isChosen(item({ optional: true }), { a: true })).toBe(true)
})

test('nothing to delete, or nothing that can be deleted, is never chosen', () => {
  expect(isChosen(item({ bytes: 0 }), { a: true })).toBe(false)
  expect(isChosen(item({ needsAdmin: true }), { a: true })).toBe(false)
})
