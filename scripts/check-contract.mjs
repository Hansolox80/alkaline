// Checks the real answers of the backend against the types in src/types/ipc.ts.
//   alkaline.exe --cli @scripts/contract-steps.json > output.txt
//   node scripts/check-contract.mjs output.txt
// Each answer becomes a TypeScript literal: missing, extra or mistyped fields fail.
import { spawnSync } from 'node:child_process'
import { readFileSync, rmSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('..', import.meta.url))
const file = `${root}src/contract.generated.ts`
const raw = readFileSync(process.argv[2])
// PowerShell writes redirections in UTF-16.
const text = raw[0] === 0xff && raw[1] === 0xfe ? raw.toString('utf16le') : raw.toString('utf8')

const parts = text.split(/^### (\S+) \(\d+ ms\)\r?$/m).slice(1)
let ts = "import type { Commands } from '@/types/ipc'\n"
const failed = []
const seen = []
for (let i = 0; i < parts.length; i += 2) {
  const cmd = parts[i]
  const value = JSON.parse(parts[i + 1])
  if (value && typeof value === 'object' && 'error' in value && value.error?.code) {
    failed.push(`${cmd}: ${value.error.code}: ${value.error.message}`)
    continue
  }
  seen.push(cmd)
  ts += `export const c${i}: Commands[${JSON.stringify(cmd)}]['res'] = ${JSON.stringify(value)}\n`
}
writeFileSync(file, ts)
const r = spawnSync(process.execPath, [`${root}node_modules/typescript/bin/tsc`, '--noEmit', '-p', root], { encoding: 'utf8' })
rmSync(file)
for (const f of failed) console.log('no answer ·', f)
// One line for each problem of a command, however many rows have it. The first line of the file is the import.
const problems = Map.groupBy(
  (r.stdout || '').split('\n').filter(Boolean),
  (l) => l.replace(/^src.contract\.generated\.ts\((\d+),\d+\): error TS\d+/, (_, line) => seen[line - 2] ?? 'the file').slice(0, 400),
)
for (const [what, rows] of problems) console.log(rows.length > 1 ? `${what} (${rows.length} times)` : what)
console.log(r.status === 0 ? `the contract holds in ${new Set(seen).size} commands` : 'THE CONTRACT DOES NOT MATCH')
process.exit(r.status === 0 ? 0 : 1)
