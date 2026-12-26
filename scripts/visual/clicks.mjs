// What the example PCs answer when something is clicked. Nothing that a click asks for reaches the real program, so an
// answer without content would only show how the screens deal with a broken program.
//
// Most of the actions give back the status that their screen already reads: `twins()` finds which one in the contract.
// The others are written here, and the ones of the AI programs in `engines.mjs`.
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const GB = 1024 ** 3
const MB = 1024 ** 2
const contract = readFileSync(fileURLToPath(new URL('../../src/types/ipc.ts', import.meta.url)), 'utf8')

/** The type that each command gives back, as the contract writes it. */
export const GIVES = new Map(
  contract
    .slice(contract.indexOf('export interface Commands'))
    .split(/^ {2}(?=')/m)
    .slice(1)
    .map((entry) => {
      const name = entry.match(/^'([\w.]+)'/)[1]
      const type = entry.match(/\bres: (.+)$/m)[1]
      // In a command written in one line, the last bracket closes the command.
      return [name, entry.split('\n')[0].includes('res: ') ? type.replace(/ \}$/, '') : type]
    }),
)

/**
 * Which question has the answer of each action: the one of the same screen that gives back the same type. `examples` = the
 * commands that already have an answer of their own.
 */
export function twins(questions, examples) {
  const all = new Map()
  for (const [action, type] of GIVES) {
    if (questions.has(action) || examples.has(action) || !/^(Ai\.)?[A-Z]\w+(\[\])?( \| null)?$/.test(type)) continue
    const twin = [...questions].find((q) => q.split('.')[0] === action.split('.')[0] && GIVES.get(q) === type.replace(' | null', ''))
    if (twin) all.set(action, twin)
  }
  return all
}

/** The answers that no question has. */
export function clicked(pc) {
  const ram = pc.ram * GB
  return {
    'app.window': () => false,
    'app.pickFolder': () => 'D:\\Models\\a folder with a long name for the models',
    'app.createRestorePoint': (_, a) => ({ id: 41, name: a?.name ?? 'alkaline', ts: Date.now() }),
    'app.revertAll': () => ({ count: 12, errors: [] }),
    'overview.fix': () => ({ changed: 1, needsReboot: false }),
    'assistant.apply': () => ({ changed: 5, needsReboot: true, failed: [] }),
    'assistant.undo': () => 5,
    'profiles.pickExe': () => 'D:\\Games\\Example Game\\bin\\x64\\ExampleGame.exe',
    'bench.beat': () => true,
    'estimate.online': () => ({ avg: 78, low1: 61 }),
    'library.clean': () => ({ bytes: 1.6 * GB, files: 2291, kept: 3, keptBytes: 12 * MB }),
    'optimizer.set': () => ({ changed: 6, needsReboot: true, failed: [] }),
    'optimizer.undo': () => 1,
    'optimizer.undoAll': () => ({ count: 12, errors: [] }),
    'optimizer.emptyStandby': () => ({ before: { standby: ram * 0.19, free: ram * 0.07 }, after: { standby: ram * 0.02, free: ram * 0.24 } }),
    'optimizer.close': (_, a) => ({ closed: a?.apps ?? [], kept: [], freed: 1.1 * GB }),
    'optimizer.reopen': () => [],
    'optimizer.testDns': () =>
      [
        [null, '192.168.0.1', 18.2],
        ['cloudflare', '1.1.1.1', 9.4],
        ['google', '8.8.8.8', 14.7],
        ['quad9', '9.9.9.9', 22.9],
      ].map(([id, server, ms], i) => ({ id, server, ms, lost: i === 3 ? 1 : 0, asked: 5 })),
    'ai.measureDrive': () => ({ letter: 'C:', model: 'Samsung SSD 9100 PRO with Heatsink 4TB', bus: 'NVMe', media: 'ssd', speed: { value: 6240, source: 'measured' } }),
    'ai.closeVram': (_, a) => ({ closed: a?.names ?? [], kept: [] }),
    'ai.chooseFile': () => 'D:\\Models\\Qwen3-8B-Q4_K_M.gguf',
    'ai.deleteFiles': (_, a) => ({ paths: a?.paths ?? [], names: [], bytes: 3.1 * GB, tooBig: [], failed: [] }),
    'ai.official': () => [{ file: 'Qwen3-8B-Q4_K_M.gguf', sha256: 'd98cdcbd03e17ce47681435b5150e34c1417f50b5c0019dd560e4882c5745785', bytes: 5_027_783_488 }],
    'ai.freeMemory': () => null,
    'export.save': (_, a) => ({ path: `C:\\Users\\example\\Documents\\alkaline\\${a?.name ?? 'alkaline'}.${a?.ext ?? 'html'}` }),
  }
}
