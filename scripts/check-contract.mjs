// Confere as respostas reais do backend contra os tipos de src/types/ipc.ts.
//   alkaline.exe --cli @scripts/contract-steps.json > saida.txt
//   node scripts/check-contract.mjs saida.txt
// Cada resposta vira um literal TypeScript: campos ausentes, sobrando ou de tipo errado falham.
import { spawnSync } from 'node:child_process'
import { readFileSync, rmSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('..', import.meta.url))
const file = `${root}src/contract.generated.ts`
const raw = readFileSync(process.argv[2])
// O PowerShell grava redirecionamentos em UTF-16.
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
for (const f of failed) console.log('sem resposta ·', f)
console.log((r.stdout || '').split('\n').map((l) => (l.length > 400 ? `${l.slice(0, 400)}…` : l)).join('\n').trim())
console.log(r.status === 0 ? `contrato confere em ${seen.length} comandos` : 'CONTRATO DIVERGENTE')
process.exit(r.status === 0 ? 0 : 1)
