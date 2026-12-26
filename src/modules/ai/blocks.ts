import { together } from '@/i18n/fill'

/** The part of Markdown that the models use in their answers. It becomes elements of the screen, never HTML. */

export type Side = 'left' | 'center' | 'right'

export type Block =
  | { kind: 'title' | 'text' | 'quote'; text: string }
  | { kind: 'code'; lang: string; text: string }
  | { kind: 'list'; ordered: boolean; start: number; items: { depth: number; text: string }[] }
  | { kind: 'table'; head: string[]; sides: Side[]; rows: string[][] }
  | { kind: 'line' }

const FENCE = /^\s*(```+|~~~+)\s*([\w+#.-]*)/
const TITLE = /^\s{0,3}#{1,6}\s+(.*?)\s*#*$/
const ITEM = /^(\s*)(?:([-*•+])|(\d+)[.)])\s+(.*)$/
const RULE = /^\s*([-*_])(\s*\1){2,}\s*$/
const BELOW_HEAD = /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/

/** The bars inside code don't separate cells. */
function cells(line: string): string[] {
  const parts = line.trim().replace(/^\|/, '').replace(/\|$/, '')
  return (parts.match(/(?:`[^`]*`|\\\||[^|])+|(?<=\|)(?=\|)|(?<=\|)$/g) ?? []).map((c) => c.trim().replace(/\\\|/g, '|'))
}

/** The colons of the line below the head say where each column leans: `---:` is the right. */
const sideOf = (rule: string): Side => (!rule.endsWith(':') ? 'left' : rule.startsWith(':') ? 'center' : 'right')

/** Works on an unfinished text too: the answer is shown while it's being written. */
export function parse(text: string): Block[] {
  const lines = text.replace(/\r\n?/g, '\n').split('\n')
  const out: Block[] = []
  let open: Block | null = null
  const add = (b: Block) => {
    out.push(b)
    return b
  }
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]!
    const fence = FENCE.exec(line)
    if (fence) {
      const body: string[] = []
      while (++i < lines.length && !lines[i]!.trim().startsWith(fence[1]!)) body.push(lines[i]!)
      add({ kind: 'code', lang: fence[2]!, text: body.join('\n').replace(/\s+$/, '') })
      open = null
      continue
    }
    if (!line.trim()) {
      // A list goes on after an empty line; everything else ends there.
      if (open?.kind !== 'list') open = null
      continue
    }
    const title = TITLE.exec(line)
    if (title) {
      add({ kind: 'title', text: title[1]! })
      open = null
      continue
    }
    if (RULE.test(line)) {
      add({ kind: 'line' })
      open = null
      continue
    }
    const item = ITEM.exec(line)
    if (item) {
      const [, space, , number, body] = item
      const ordered = number !== undefined
      const indent = Math.min(3, Math.floor(space!.replace(/\t/g, '    ').length / 2))
      if (open?.kind !== 'list' || (open.ordered !== ordered && indent === 0)) open = add({ kind: 'list', ordered, start: ordered ? Number(number) : 1, items: [] })
      const list: Extract<Block, { kind: 'list' }> = open as Extract<Block, { kind: 'list' }>
      // Some models use two spaces for each level and others four: a level is never more than one below the previous.
      const before = list.items.at(-1)?.depth ?? -1
      list.items.push({ depth: Math.min(indent, before + 1), text: body! })
      continue
    }
    if (line.includes('|') && open?.kind !== 'list' && BELOW_HEAD.test(lines[i + 1] ?? '') && lines[i + 1]!.includes('-')) {
      const table: Extract<Block, { kind: 'table' }> = { kind: 'table', head: cells(line), sides: cells(lines[++i]!).map(sideOf), rows: [] }
      while (lines[i + 1]?.includes('|')) table.rows.push(cells(lines[++i]!))
      add(table)
      open = null
      continue
    }
    const quote = /^\s*>\s?(.*)$/.exec(line)
    const kind = quote ? 'quote' : 'text'
    const said = quote ? quote[1]! : line.trim()
    if (open?.kind === 'list') {
      // Text with an indent, or right below an item, still belongs to it.
      if (/^\s{2,}/.test(line) || lines[i - 1]!.trim()) {
        const last = open.items.at(-1)!
        last.text += `\n${line.trim()}`
        continue
      }
      open = null
    }
    if (open && open.kind === kind) (open as { text: string }).text += `\n${said}`
    else open = add({ kind, text: said })
  }
  return out
}

export interface Piece {
  text: string
  style?: 'strong' | 'em' | 'code'
}

const MARKS = /(`+)(.+?)\1|\*\*(?!\s)(.+?)(?<!\s)\*\*|(?<!\w)__(?!\s)(.+?)(?<!\s)__(?!\w)|(?<![\w*])\*(?![\s*])(.+?)(?<![\s*])\*(?!\w)|(?<!\w)_(?![\s_])(.+?)(?<![\s_])_(?!\w)/gs

/** Emphasis inside one text. Outside of code, a number stays in the same line as its unit. */
export function inline(text: string): Piece[] {
  const out: Piece[] = []
  const say = (words: string, style?: 'strong' | 'em') => out.push({ text: together(words), ...(style && { style }) })
  let at = 0
  for (const m of text.matchAll(MARKS)) {
    if (m.index > at) say(text.slice(at, m.index))
    const [all, , code, b1, b2, i1, i2] = m
    if (code !== undefined) out.push({ text: code, style: 'code' })
    else if ((b1 ?? b2) !== undefined) say((b1 ?? b2)!, 'strong')
    else say((i1 ?? i2)!, 'em')
    at = m.index + all.length
  }
  if (at < text.length) say(text.slice(at))
  return out
}
