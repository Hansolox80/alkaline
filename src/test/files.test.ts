import { expect, it } from 'vitest'

it('no two files have names that Windows would confuse', () => {
  // Without its extension, `./Card` also finds `card.ts` there, and the build takes the wrong file.
  const names = Object.keys(import.meta.glob('/src/**/*.{ts,tsx}'))
    .filter((f) => !f.endsWith('.test.ts'))
    .map((f) => f.replace(/\.tsx?$/, '').toLowerCase())
  expect(names.length).toBeGreaterThan(100)
  expect(names.filter((n, i) => names.indexOf(n) !== i)).toEqual([])
})
