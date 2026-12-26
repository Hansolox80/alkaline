/** What the screens say about a model, without anything of the interface. */

import type { I18n } from '@/i18n'
import { list, mem, num } from '@/lib/format'
import type { AiCard, AiFit, AiMedia, AiMediaFormat, AiTask, AiVram, Range } from '@/types/ai'

export interface Line {
  id: string
  name: string
  hint: string
  about: string | null
  /** Billions of parameters. `null` in the ones that aren't about text. */
  billions: number | null
  context: number | null
  /** Billions that work on each token, in a mixture of experts. */
  active: number | null
  fit: AiFit
  file: string
  speed: Range | null
  page: string
}

const ofCard = (c: AiCard): Line => {
  const f = c.files[c.best]!
  return {
    id: c.id,
    name: c.name,
    hint: `${c.maker} · ${c.license}`,
    about: c.about,
    billions: c.billions,
    context: c.context,
    active: c.active,
    fit: f.plan.fit,
    file: `${f.quant} · ${mem(f.bytes)}`,
    speed: f.plan.tokens,
    page: c.page,
  }
}

const ofMedia = (m: { id: string; name: string; page: string; formats: AiMediaFormat[]; best: string | null }, hint: string): Line => {
  const f = m.formats.find((x) => x.id === m.best) ?? m.formats.at(-1)!
  return { id: m.id, name: m.name, hint, about: null, billions: null, context: null, active: null, fit: f.fit, file: `${f.id} · ${mem(f.bytes)}`, speed: null, page: m.page }
}

const ORDER: AiFit[] = ['gpu', 'split', 'ram', 'no']

/** The recommended models for a task: what runs best on this PC first and, among equals, the most capable. */
export function linesFor(task: AiTask, cards: readonly AiCard[], m: AiMedia | undefined): Line[] {
  const list = cards
    .filter((c) => c.tasks.includes(task))
    .sort((a, b) => b.rank - a.rank)
    .map(ofCard)
  if (task === 'image') list.push(...(m?.images ?? []).map((x) => ofMedia(x, `${x.maker} · ${x.license}`)))
  // From the largest to the smallest.
  if (task === 'audio') list.push(...(m?.audio ?? []).map((x) => ofMedia(x, 'OpenAI')).reverse())
  return list.sort((a, b) => ORDER.indexOf(a.fit) - ORDER.indexOf(b.fit))
}

/** What happens to the programs that the person chose to close. The ones without a window can't ask about unsaved work. */
export function closing(t: I18n['t'], users: AiVram['users']): string {
  const names = (window: boolean) => users.filter((u) => u.window === window).map((u) => u.title)
  const [asked, ended] = [names(true), names(false)]
  return [asked.length > 0 && t('ai.hogs.closeBody', { names: list(asked) }), ended.length > 0 && t('ai.hogs.closeNow', { names: list(ended), n: ended.length })].filter(Boolean).join(' ')
}

/** What the full reading of the copies of a model found, part by part. `null` = it didn't reach the end. */
export function compared(checked: readonly { path: string; sha256: string }[], copies: readonly (readonly string[])[]): 'same' | 'different' | null {
  const read = copies.map((files) => files.map((f) => checked.find((c) => c.path === f)?.sha256))
  if (!read.length || read.some((h) => h.includes(undefined))) return null
  return new Set(read.map((h) => h.join('+'))).size === 1 ? 'same' : 'different'
}

/** Heads that hold keys and values. `ratio` = how many heads share each one (GQA). `null` = none do, or it changes by layer. */
export function attention(heads: number, kv: Range | null): { kv: string; ratio: number | null } | null {
  if (!kv || !heads) return null
  const same = kv[0] === kv[1]
  const ratio = heads / Math.max(1, kv[1])
  return { kv: same ? num(kv[0]) : `${num(kv[0])}–${num(kv[1])}`, ratio: same && ratio > 1 ? ratio : null }
}
