import { readdirSync, readFileSync } from 'node:fs'
import { expect, it } from 'vitest'

/** Every module of the backend that changes Windows signs its changes with a name. */
const signed = () => {
  const root = 'src-tauri/src'
  const files = readdirSync(root, { recursive: true, encoding: 'utf8' }).filter((f) => f.endsWith('.rs'))
  return files.flatMap((f) => [...readFileSync(`${root}/${f}`, 'utf8').matchAll(/const MODULE: &str = "(\w+)"/g)].map((m) => m[1]!))
}

it('the list of changes knows the name of every module', () => {
  const names = signed()
  expect(names.length).toBeGreaterThan(8)
  const screen = readFileSync('src/modules/app/Changes.tsx', 'utf8')
  expect(names.filter((n) => !new RegExp(`^  ${n}: \\[?'`, 'm').test(screen))).toEqual([])
})
