import { t } from '@/i18n'
/** Keyboard drawing by scan code, which is the physical position and doesn't change with the language. */

export interface KeyCap {
  code: number
  x: number
  y: number
  w: number
  h: number
  label: string
  /** Legend with Shift. */
  top?: string
}

export type LayoutId = 'abnt2' | 'ansi'

type Cell = [code: number, label: string, w?: number, top?: string]

/** Lays the keys side by side starting at `x`. */
function row(y: number, x: number, cells: (Cell | number)[]): KeyCap[] {
  const out: KeyCap[] = []
  for (const c of cells) {
    // A bare number is an empty space.
    if (typeof c === 'number') {
      x += c
      continue
    }
    const [code, label, w = 1, top] = c
    out.push({ code, label, x, y, w, h: 1, ...(top ? { top } : {}) })
    x += w
  }
  return out
}

const letters = (first: number, text: string): Cell[] => [...text].map((c, i) => [first + i, c])

const functionRow = row(0, 0, [
  [0x01, 'Esc'],
  1,
  ...([0x3b, 0x3c, 0x3d, 0x3e] as const).map((c, i): Cell => [c, `F${i + 1}`]),
  0.5,
  ...([0x3f, 0x40, 0x41, 0x42] as const).map((c, i): Cell => [c, `F${i + 5}`]),
  0.5,
  ...([0x43, 0x44, 0x57, 0x58] as const).map((c, i): Cell => [c, `F${i + 9}`]),
  0.25,
  [0xe037, 'PrtSc'],
  [0x46, 'ScrLk'],
  [0xe11d, 'Pause'],
])

const NAV = 15.25
const PAD = 18.5

const side: KeyCap[] = [
  ...row(1.25, NAV, [[0xe052, 'Ins'], [0xe047, 'Home'], [0xe049, 'PgUp']]),
  ...row(2.25, NAV, [[0xe053, 'Del'], [0xe04f, 'End'], [0xe051, 'PgDn']]),
  ...row(4.25, NAV + 1, [[0xe048, '↑']]),
  ...row(5.25, NAV, [[0xe04b, '←'], [0xe050, '↓'], [0xe04d, '→']]),
  ...row(1.25, PAD, [[0x45, 'Num'], [0xe035, '/'], [0x37, '*'], [0x4a, '−']]),
  ...row(2.25, PAD, [[0x47, '7'], [0x48, '8'], [0x49, '9']]),
  ...row(3.25, PAD, [[0x4b, '4'], [0x4c, '5'], [0x4d, '6']]),
  ...row(4.25, PAD, [[0x4f, '1'], [0x50, '2'], [0x51, '3']]),
]

const bottomRow = row(5.25, 0, [
  [0x1d, 'Ctrl', 1.25],
  [0xe05b, 'Win', 1.25],
  [0x38, 'Alt', 1.25],
  [0x39, '', 6.25],
  [0xe038, 'AltGr', 1.25],
  [0xe05c, 'Win', 1.25],
  [0xe05d, 'Menu', 1.25],
  [0xe01d, 'Ctrl', 1.25],
])

const digits = (tops: string): Cell[] => [...'1234567890'].map((c, i) => [0x02 + i, c, 1, tops[i]!])

const ANSI: KeyCap[] = [
  ...functionRow,
  ...row(1.25, 0, [[0x29, '`', 1, '~'], ...digits('!@#$%^&*()'), [0x0c, '-', 1, '_'], [0x0d, '=', 1, '+'], [0x0e, 'Backspace', 2]]),
  ...row(2.25, 0, [[0x0f, 'Tab', 1.5], ...letters(0x10, 'QWERTYUIOP'), [0x1a, '[', 1, '{'], [0x1b, ']', 1, '}'], [0x2b, '\\', 1.5, '|']]),
  ...row(3.25, 0, [[0x3a, 'Caps', 1.75], ...letters(0x1e, 'ASDFGHJKL'), [0x27, ';', 1, ':'], [0x28, "'", 1, '"'], [0x1c, 'Enter', 2.25]]),
  ...row(4.25, 0, [[0x2a, 'Shift', 2.25], ...letters(0x2c, 'ZXCVBNM'), [0x33, ',', 1, '<'], [0x34, '.', 1, '>'], [0x35, '/', 1, '?'], [0x36, 'Shift', 2.75]]),
  ...bottomRow,
  ...side,
  { code: 0x4e, label: '+', x: PAD + 3, y: 2.25, w: 1, h: 2 },
  { code: 0xe01c, label: 'Enter', x: PAD + 3, y: 4.25, w: 1, h: 2 },
  ...row(5.25, PAD, [[0x52, '0', 2], [0x53, '.']]),
]

const ABNT2: KeyCap[] = [
  ...functionRow,
  ...row(1.25, 0, [[0x29, "'", 1, '"'], ...digits('!@#$%¨&*()'), [0x0c, '-', 1, '_'], [0x0d, '=', 1, '+'], [0x0e, 'Backspace', 2]]),
  ...row(2.25, 0, [[0x0f, 'Tab', 1.5], ...letters(0x10, 'QWERTYUIOP'), [0x1a, '´', 1, '`'], [0x1b, '[', 1, '{']]),
  ...row(3.25, 0, [[0x3a, 'Caps', 1.75], ...letters(0x1e, 'ASDFGHJKL'), [0x27, 'Ç'], [0x28, '~', 1, '^'], [0x2b, ']', 1, '}']]),
  // Enter takes both rows; the lower part is the narrower one.
  { code: 0x1c, label: 'Enter', x: 13.75, y: 2.25, w: 1.25, h: 2 },
  ...row(4.25, 0, [[0x2a, 'Shift', 1.25], [0x56, '\\', 1, '|'], ...letters(0x2c, 'ZXCVBNM'), [0x33, ',', 1, '<'], [0x34, '.', 1, '>'], [0x35, ';', 1, ':'], [0x73, '/', 1, '?'], [0x36, 'Shift', 1.75]]),
  ...bottomRow,
  ...side,
  { code: 0x4e, label: '+', x: PAD + 3, y: 2.25, w: 1, h: 1 },
  ...row(3.25, PAD + 3, [[0x7e, '.']]),
  { code: 0xe01c, label: 'Enter', x: PAD + 3, y: 4.25, w: 1, h: 2 },
  ...row(5.25, PAD, [[0x52, '0', 2], [0x53, ',']]),
]

export const LAYOUTS: Record<LayoutId, KeyCap[]> = { abnt2: ABNT2, ansi: ANSI }
export const WIDTH = PAD + 4
export const HEIGHT = 6.25

const names = new Map([...ANSI, ...ABNT2].map((k) => [k.code, k.label]))
/** Only the space bar has no legend. */
export const keyName = (code: number): string => (names.has(code) ? names.get(code) || t('keyboard.space') : t('keyboard.key', { code: code.toString(16).toUpperCase() }))
